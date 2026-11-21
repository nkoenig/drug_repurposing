//! PDF to text by shelling out to Poppler's `pdftotext`, as Foldseek is
//! shelled out to.
//!
//! A downloaded PDF is untrusted input. Each conversion:
//!
//! - checks the `%PDF-` signature before anything runs, so an HTML paywall
//!   page served under a PDF link is refused rather than converted;
//! - bounds the input size ([`PdfToText::max_input_bytes`]), the pages read
//!   ([`PdfToText::max_pages`], passed as `-l`), the run time
//!   ([`PdfToText::timeout`]), and the output while it is written: text goes
//!   to a pipe, not a file, and the converter is killed the moment it passes
//!   [`PdfToText::max_output_bytes`]. Its error stream is read and kept to
//!   [`STDERR_KEPT`] bytes. A killed converter is waited for, so nothing of
//!   it outlives the call;
//! - writes the PDF into its **own new directory**, named from the system's
//!   random source and readable by this user only (mode 0700), passes its
//!   path as an argument, and runs the converter with that directory as its
//!   working directory and an empty environment. Nothing in the directory is
//!   ever executed; the only program run is the converter.
//!
//! The text is what gets cached, never the PDF.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;

/// Where Poppler installs it on Debian and Ubuntu.
pub const DEFAULT_BINARY: &str = "/usr/bin/pdftotext";

/// Bytes of the converter's error stream kept for an error message. The rest
/// is read and dropped, so a converter that floods it cannot block on a full
/// pipe or fill memory.
pub const STDERR_KEPT: usize = 4096;

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum PdfError {
    /// The bytes do not start with `%PDF-`. Usually a landing or paywall page.
    #[error("not a PDF (the first bytes are not %PDF-)")]
    NotAPdf,
    #[error("PDF is {bytes} bytes, over the {limit}-byte limit")]
    TooLarge { bytes: usize, limit: usize },
    #[error("pdftotext was not found at {binary}")]
    ToolMissing { binary: String },
    #[error("pdftotext did not finish within {seconds} s and was killed")]
    TimedOut { seconds: u64 },
    #[error("pdftotext exited with {status}: {stderr}")]
    ToolFailed { status: String, stderr: String },
    /// The converter wrote more than the limit and was killed; `bytes` is
    /// how much had been read when it was.
    #[error("pdftotext wrote over {limit} bytes of text ({bytes} read) and was killed")]
    OutputTooLarge { bytes: usize, limit: usize },
    /// The conversion ran and produced no text: usually a scanned PDF with no
    /// text layer. Not evidence that the paper says nothing.
    #[error("pdftotext produced no text (a scanned PDF has no text layer)")]
    NoText,
    #[error("io: {0}")]
    Io(String),
}

/// How to run the converter, and its limits.
#[derive(Debug, Clone)]
pub struct PdfToText {
    pub binary: PathBuf,
    pub max_input_bytes: usize,
    pub max_output_bytes: usize,
    /// Pages converted, from the first. A research article's text, figures
    /// and references fit well inside it; a supplement bundled after them may
    /// not, and is not read.
    pub max_pages: u32,
    pub timeout: Duration,
}

impl Default for PdfToText {
    /// 40 MB in, 4 MB out, 100 pages, 60 s. A research article with figures
    /// is rarely over 10 MB, and its text rarely over 300 KB.
    fn default() -> Self {
        Self {
            binary: PathBuf::from(DEFAULT_BINARY),
            max_input_bytes: 40 * 1024 * 1024,
            max_output_bytes: 4 * 1024 * 1024,
            max_pages: 100,
            timeout: Duration::from_secs(60),
        }
    }
}

/// Whether `bytes` carry the PDF signature. The specification allows up to
/// 1024 bytes of leading junk, which is tolerated.
pub fn looks_like_pdf(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    head.windows(5).any(|w| w == b"%PDF-")
}

/// A directory created for one conversion and removed when dropped.
struct Workdir(PathBuf);

impl Workdir {
    /// A new directory under the system temporary directory, named by 128
    /// random bits and created with mode 0700: another user can neither
    /// predict its name nor read what is written in it.
    ///
    /// The bits come from the operating system's random source through
    /// `getrandom`, on every platform. They used to be read from
    /// `/dev/urandom`, which does not exist on Windows, so this compiled there
    /// and failed every conversion with a bare I/O error (`D-080`).
    fn create() -> Result<Self, PdfError> {
        let io = |e: std::io::Error| PdfError::Io(e.to_string());
        let mut random = [0u8; 16];
        getrandom::fill(&mut random)
            .map_err(|e| PdfError::Io(format!("no random source for a scratch directory: {e}")))?;
        let name: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let dir = std::env::temp_dir().join(format!("dr-pdftotext-{name}"));
        // `create`, not `recursive`: it fails if the path exists, so the
        // directory is new and nobody else's.
        #[cfg(unix)]
        let builder = {
            let mut b = std::fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            b
        };
        #[cfg(not(unix))]
        let builder = std::fs::DirBuilder::new();
        builder.create(&dir).map_err(io)?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Workdir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Read `stream` to its end, keeping the first `keep` bytes.
async fn read_capped<R: tokio::io::AsyncRead + Unpin>(mut stream: R, keep: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 8192];
    while let Ok(n) = stream.read(&mut chunk).await {
        if n == 0 {
            break;
        }
        let room = keep.saturating_sub(kept.len());
        kept.extend_from_slice(&chunk[..n.min(room)]);
    }
    kept
}

/// What happened to a converter's standard output.
enum Run {
    Finished(Vec<u8>, std::process::ExitStatus),
    Overflowed(usize),
}

impl PdfToText {
    pub fn is_available(&self) -> bool {
        self.binary.is_file()
    }

    /// Convert `pdf` to UTF-8 text in reading order.
    ///
    /// `-nopgbrk` drops form feeds between pages; `-q` keeps the converter's
    /// warnings about a malformed file off the terminal (they are in the
    /// error, if it fails); `-l` stops at [`PdfToText::max_pages`]; `-` sends
    /// the text to standard output, where it is counted as it arrives.
    pub async fn convert(&self, pdf: &[u8]) -> Result<String, PdfError> {
        self.run(pdf, false).await
    }

    /// The text of each page, in order: [`PdfToText::convert`] without
    /// `-nopgbrk`, split on the form feeds it then writes between pages. For
    /// finding which page a figure legend is on (`D-068`).
    pub async fn convert_pages(&self, pdf: &[u8]) -> Result<Vec<String>, PdfError> {
        let text = self.run(pdf, true).await?;
        let mut pages: Vec<String> = text.split('\u{c}').map(str::to_string).collect();
        // pdftotext ends the last page with a form feed too.
        if pages.len() > 1 && pages.last().is_some_and(|p| p.trim().is_empty()) {
            pages.pop();
        }
        Ok(pages)
    }

    async fn run(&self, pdf: &[u8], page_breaks: bool) -> Result<String, PdfError> {
        if pdf.len() > self.max_input_bytes {
            return Err(PdfError::TooLarge {
                bytes: pdf.len(),
                limit: self.max_input_bytes,
            });
        }
        if !looks_like_pdf(pdf) {
            return Err(PdfError::NotAPdf);
        }
        if !self.is_available() {
            return Err(PdfError::ToolMissing {
                binary: self.binary.display().to_string(),
            });
        }

        let work = Workdir::create()?;
        let input = work.path().join("in.pdf");
        std::fs::write(&input, pdf).map_err(|e| PdfError::Io(e.to_string()))?;

        let mut child = tokio::process::Command::new(&self.binary)
            .arg("-enc")
            .arg("UTF-8")
            .args((!page_breaks).then_some("-nopgbrk"))
            .arg("-q")
            .arg("-l")
            .arg(self.max_pages.max(1).to_string())
            .arg(&input)
            .arg("-")
            .current_dir(work.path())
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => PdfError::ToolMissing {
                    binary: self.binary.display().to_string(),
                },
                _ => PdfError::Io(e.to_string()),
            })?;
        let (Some(mut stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
            let _ = child.kill().await;
            return Err(PdfError::Io("the converter's output was not piped".into()));
        };
        let stderr = tokio::spawn(read_capped(stderr, STDERR_KEPT));

        let limit = self.max_output_bytes;
        let run = tokio::time::timeout(self.timeout, async {
            let mut out = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let n = stdout.read(&mut chunk).await?;
                if n == 0 {
                    break;
                }
                if out.len() + n > limit {
                    return Ok(Run::Overflowed(out.len() + n));
                }
                out.extend_from_slice(&chunk[..n]);
            }
            let status = child.wait().await?;
            Ok::<_, std::io::Error>(Run::Finished(out, status))
        })
        .await;

        let (out, status) = match run {
            Ok(Ok(Run::Finished(out, status))) => (out, status),
            stopped => {
                // Killed and waited for, so the process is gone, not a zombie.
                let _ = child.kill().await;
                stderr.abort();
                return Err(match stopped {
                    Err(_) => PdfError::TimedOut {
                        seconds: self.timeout.as_secs(),
                    },
                    Ok(Ok(Run::Overflowed(bytes))) => PdfError::OutputTooLarge { bytes, limit },
                    Ok(Err(e)) => PdfError::Io(e.to_string()),
                    Ok(Ok(Run::Finished(..))) => unreachable!("handled above"),
                });
            }
        };
        let stderr = stderr.await.unwrap_or_default();
        if !status.success() {
            let stderr = String::from_utf8_lossy(&stderr);
            return Err(PdfError::ToolFailed {
                status: status.to_string(),
                stderr: stderr.chars().take(400).collect(),
            });
        }
        let text = String::from_utf8_lossy(&out).into_owned();
        if text.trim().is_empty() {
            return Err(PdfError::NoText);
        }
        Ok(text)
    }
}

/// Renders one page of a PDF to a PNG with `pdftoppm`, for showing a model
/// the figure a free copy's legend describes (`D-068`). Bounded the way
/// [`PdfToText`] is: input size, output size and run time.
#[derive(Debug, Clone)]
pub struct PdfPageRenderer {
    pub binary: PathBuf,
    /// Dots per inch. 150 keeps a full page under the model's image limits
    /// while leaving axis labels legible.
    pub resolution: u32,
    pub max_input_bytes: usize,
    pub max_output_bytes: usize,
    pub timeout: Duration,
}

impl Default for PdfPageRenderer {
    fn default() -> Self {
        Self {
            binary: PathBuf::from("/usr/bin/pdftoppm"),
            resolution: 150,
            max_input_bytes: 40 * 1024 * 1024,
            max_output_bytes: 8 * 1024 * 1024,
            timeout: Duration::from_secs(60),
        }
    }
}

impl PdfPageRenderer {
    pub fn is_available(&self) -> bool {
        self.binary.is_file()
    }

    /// Page `page` (1-based) of `pdf`, as PNG bytes.
    pub async fn render(&self, pdf: &[u8], page: u32) -> Result<Vec<u8>, PdfError> {
        if pdf.len() > self.max_input_bytes {
            return Err(PdfError::TooLarge {
                bytes: pdf.len(),
                limit: self.max_input_bytes,
            });
        }
        if !looks_like_pdf(pdf) {
            return Err(PdfError::NotAPdf);
        }
        if !self.is_available() {
            return Err(PdfError::ToolMissing {
                binary: self.binary.display().to_string(),
            });
        }
        let work = Workdir::create()?;
        let input = work.path().join("in.pdf");
        std::fs::write(&input, pdf).map_err(|e| PdfError::Io(e.to_string()))?;
        let page = page.max(1).to_string();
        let child = tokio::process::Command::new(&self.binary)
            .arg("-png")
            .arg("-r")
            .arg(self.resolution.to_string())
            .arg("-f")
            .arg(&page)
            .arg("-l")
            .arg(&page)
            .arg("-singlefile")
            .arg(&input)
            .arg(work.path().join("out"))
            .current_dir(work.path())
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => PdfError::ToolMissing {
                    binary: self.binary.display().to_string(),
                },
                _ => PdfError::Io(e.to_string()),
            })?;
        let out = tokio::time::timeout(self.timeout, child.wait_with_output())
            .await
            .map_err(|_| PdfError::TimedOut {
                seconds: self.timeout.as_secs(),
            })?
            .map_err(|e| PdfError::Io(e.to_string()))?;
        if !out.status.success() {
            return Err(PdfError::ToolFailed {
                status: out.status.to_string(),
                stderr: String::from_utf8_lossy(&out.stderr)
                    .chars()
                    .take(400)
                    .collect(),
            });
        }
        let png = work.path().join("out.png");
        let size = std::fs::metadata(&png)
            .map_err(|e| PdfError::Io(format!("no page image was written: {e}")))?
            .len() as usize;
        if size > self.max_output_bytes {
            return Err(PdfError::OutputTooLarge {
                bytes: size,
                limit: self.max_output_bytes,
            });
        }
        std::fs::read(&png).map_err(|e| PdfError::Io(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_html_page_is_not_a_pdf() {
        assert!(!looks_like_pdf(b"<!DOCTYPE html><html>Subscribe</html>"));
        assert!(looks_like_pdf(b"%PDF-1.7\n..."));
        assert!(looks_like_pdf(b"\xef\xbb\xbf  %PDF-1.4"));
    }

    #[tokio::test]
    async fn an_html_page_never_reaches_the_converter() {
        let p = PdfToText {
            binary: PathBuf::from("/nonexistent/pdftotext"),
            ..PdfToText::default()
        };
        assert_eq!(
            p.convert(b"<html>paywall</html>").await,
            Err(PdfError::NotAPdf)
        );
    }

    #[tokio::test]
    async fn an_oversized_input_is_refused_before_it_is_written() {
        let p = PdfToText {
            max_input_bytes: 8,
            ..PdfToText::default()
        };
        assert!(matches!(
            p.convert(b"%PDF-1.7 and then a great deal more").await,
            Err(PdfError::TooLarge { limit: 8, .. })
        ));
    }

    #[tokio::test]
    async fn a_missing_converter_is_its_own_state() {
        let p = PdfToText {
            binary: PathBuf::from("/nonexistent/pdftotext"),
            ..PdfToText::default()
        };
        assert!(matches!(
            p.convert(b"%PDF-1.7\n").await,
            Err(PdfError::ToolMissing { .. })
        ));
    }

    #[test]
    fn each_conversion_gets_a_new_private_directory_that_is_removed() {
        let a = Workdir::create().unwrap();
        let b = Workdir::create().unwrap();
        assert_ne!(a.path(), b.path());
        assert_eq!(std::fs::read_dir(a.path()).unwrap().count(), 0);
        // Named by 128 random bits, not by anything another user can guess.
        let name = a.path().file_name().unwrap().to_string_lossy().into_owned();
        let suffix = name.strip_prefix("dr-pdftotext-").unwrap();
        assert_eq!(suffix.len(), 32, "{name}");
        assert!(suffix.bytes().all(|c| c.is_ascii_hexdigit()), "{name}");
        assert!(!name.contains(&std::process::id().to_string()), "{name}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(a.path()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{mode:o}");
        }
        let kept = a.path().to_path_buf();
        drop(a);
        assert!(!kept.exists());
    }

    fn bin(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/bin")
            .join(name)
    }

    /// `tests/fixtures/bin/fake-pdftotext` writes one word, or only
    /// whitespace when the PDF's first line says `no-text`.
    fn fake() -> PdfToText {
        PdfToText {
            binary: bin("fake-pdftotext"),
            ..PdfToText::default()
        }
    }

    #[tokio::test]
    async fn the_text_the_converter_writes_is_returned() {
        assert_eq!(
            fake().convert(b"%PDF-1.4\n").await.unwrap().trim(),
            "Results"
        );
    }

    #[tokio::test]
    async fn a_pdf_with_no_text_layer_is_no_text_not_an_empty_paper() {
        assert_eq!(
            fake().convert(b"%PDF-1.4 no-text\n").await,
            Err(PdfError::NoText)
        );
    }

    #[tokio::test]
    async fn text_over_the_output_limit_is_refused() {
        let p = PdfToText {
            max_output_bytes: 4,
            ..fake()
        };
        let got = p.convert(b"%PDF-1.4\n").await;
        assert!(
            matches!(got, Err(PdfError::OutputTooLarge { limit: 4, .. })),
            "{got:?}"
        );
    }

    /// A stand-in converter: a shell script in its own directory, run in
    /// place of `pdftotext` so a test can make it misbehave on purpose. The
    /// directory is removed when the stand-in drops. Unix only, like the
    /// tests that use it: a shell script with an executable mode is not a
    /// program on Windows.
    #[cfg(unix)]
    struct StandIn {
        dir: tempfile::TempDir,
        binary: PathBuf,
    }

    #[cfg(unix)]
    impl StandIn {
        fn new(name: &str, script: &str) -> Self {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::Builder::new()
                .prefix(&format!("dr-pdftotext-standin-{name}-"))
                .tempdir()
                .unwrap();
            let binary = dir.path().join("pdftotext");
            std::fs::write(&binary, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
            Self { dir, binary }
        }

        fn converter(&self) -> PdfToText {
            PdfToText {
                binary: self.binary.clone(),
                timeout: Duration::from_secs(20),
                ..PdfToText::default()
            }
        }
    }

    const PDF: &[u8] = b"%PDF-1.4\n";

    /// Runs a stand-in that a test has just written. Another test thread
    /// forking in the moment after the write holds the file open for writing
    /// and makes exec fail with ETXTBSY; that says nothing about the
    /// converter, so it is retried.
    async fn run(p: &PdfToText) -> Result<String, PdfError> {
        for _ in 0..50 {
            match p.convert(PDF).await {
                Err(PdfError::Io(m)) if m.contains("os error 26") => {
                    tokio::time::sleep(Duration::from_millis(20)).await
                }
                other => return other,
            }
        }
        p.convert(PDF).await
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn pages_are_split_on_the_form_feeds_written_between_them() {
        // Without `-nopgbrk`, pdftotext ends every page with a form feed.
        let s = StandIn::new(
            "pages",
            r#"case "$*" in *-nopgbrk*) echo "page breaks were dropped"; exit 1;; esac
printf 'page one\fFigure 2. Legend\f'"#,
        );
        let mut got = Err(PdfError::NoText);
        for _ in 0..50 {
            got = s.converter().convert_pages(PDF).await;
            if !matches!(&got, Err(PdfError::Io(m)) if m.contains("os error 26")) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(got.unwrap(), vec!["page one", "Figure 2. Legend"]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_renderer_asks_for_one_page_and_returns_the_image_it_wrote() {
        // A stand-in pdftoppm: checks it was asked for page 3 alone and writes
        // `<prefix>.png`, where `-singlefile` puts it.
        let s = StandIn::new(
            "pdftoppm",
            r#"for last; do :; done
case "$*" in *"-f 3 -l 3 -singlefile"*) printf 'PNGBYTES' > "$last.png";; *) exit 2;; esac"#,
        );
        let r = PdfPageRenderer {
            binary: s.binary.clone(),
            timeout: Duration::from_secs(20),
            ..PdfPageRenderer::default()
        };
        let mut got = Err(PdfError::NoText);
        for _ in 0..50 {
            got = r.render(PDF, 3).await;
            if !matches!(&got, Err(PdfError::Io(m)) if m.contains("os error 26")) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(got.unwrap(), b"PNGBYTES");
        assert_eq!(r.render(b"<html>", 1).await, Err(PdfError::NotAPdf));
        let small = PdfPageRenderer {
            max_input_bytes: 2,
            ..r.clone()
        };
        assert!(matches!(
            small.render(PDF, 1).await,
            Err(PdfError::TooLarge { .. })
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_converter_is_asked_for_a_page_limit_and_writes_to_a_pipe() {
        let s = StandIn::new("args", r#"echo "$@""#);
        let p = PdfToText {
            max_pages: 7,
            ..s.converter()
        };
        let args = run(&p).await.unwrap();
        let args: Vec<&str> = args.split_whitespace().collect();
        let l = args.iter().position(|a| *a == "-l").expect("-l is passed");
        assert_eq!(args[l + 1], "7");
        assert_eq!(args.last(), Some(&"-"), "text goes to standard output");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_converter_that_floods_its_output_is_killed_at_the_limit() {
        // Writes forever. Bounded only by the run time, it would write for the
        // whole of it; the limit stops it as soon as it is passed.
        let s = StandIn::new(
            "flood",
            "while :; do echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx; done",
        );
        let p = PdfToText {
            max_output_bytes: 64 * 1024,
            ..s.converter()
        };
        let started = std::time::Instant::now();
        let got = run(&p).await;
        assert!(
            matches!(got, Err(PdfError::OutputTooLarge { limit, .. }) if limit == 64 * 1024),
            "{got:?}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "stopped at the limit, not at the timeout: {:?}",
            started.elapsed()
        );
    }

    /// Whether a process is still running: present in `/proc` and not a
    /// zombie.
    fn running(pid: u32) -> bool {
        std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
            stat.rsplit(')')
                .next()
                .is_some_and(|r| !r.trim_start().starts_with('Z'))
        })
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_converter_that_outlives_its_limit_is_killed_and_reaped() {
        let s = StandIn::new("sleep", "");
        let pidfile = s.dir.path().join("pid");
        std::fs::write(
            &s.binary,
            format!(
                "#!/bin/sh\necho $$ > {}\nexec /bin/sleep 30\n",
                pidfile.display()
            ),
        )
        .unwrap();
        let p = PdfToText {
            timeout: Duration::from_millis(500),
            ..s.converter()
        };
        let started = std::time::Instant::now();
        let got = run(&p).await;
        assert!(matches!(got, Err(PdfError::TimedOut { .. })), "{got:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
        let pid: u32 = std::fs::read_to_string(&pidfile)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(!running(pid), "the converter {pid} is still running");
        assert!(
            !std::path::Path::new(&format!("/proc/{pid}")).exists(),
            "the converter {pid} was not waited for"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_converter_that_floods_its_error_stream_is_reported_in_brief() {
        let s = StandIn::new(
            "stderr",
            "i=0; while [ $i -lt 20000 ]; do echo eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee >&2; i=$((i+1)); done; exit 3",
        );
        let got = run(&s.converter()).await;
        match got {
            Err(PdfError::ToolFailed { status, stderr }) => {
                assert!(status.contains('3'), "{status}");
                assert!(stderr.len() <= 400, "{}", stderr.len());
            }
            other => panic!("expected ToolFailed, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_failed_conversion_reports_its_status_and_stderr() {
        match fake().convert(b"%PDF-1.4 fails\n").await {
            Err(PdfError::ToolFailed { status, stderr }) => {
                assert!(status.contains('1'), "{status}");
                assert_eq!(stderr, "Syntax Error: Couldn't read xref table\n");
            }
            other => panic!("expected ToolFailed, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_conversion_past_its_time_limit_is_killed_not_awaited() {
        let p = PdfToText {
            timeout: Duration::from_millis(50),
            ..fake()
        };
        let started = std::time::Instant::now();
        assert_eq!(
            p.convert(b"%PDF-1.4 slow\n").await,
            Err(PdfError::TimedOut { seconds: 0 })
        );
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn a_converter_that_cannot_be_started_is_told_apart_from_a_missing_one() {
        // Present but with no interpreter behind it: the spawn says NotFound,
        // which is the converter missing.
        let p = PdfToText {
            binary: bin("fake-missing-interpreter"),
            ..PdfToText::default()
        };
        assert!(matches!(
            p.convert(b"%PDF-1.4\n").await,
            Err(PdfError::ToolMissing { .. })
        ));
        // Present and not executable: an I/O failure, not a missing tool.
        let p = PdfToText {
            binary: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/pdftotext_22028826.txt"),
            ..PdfToText::default()
        };
        assert!(p.is_available(), "the file exists");
        assert!(
            matches!(p.convert(b"%PDF-1.4\n").await, Err(PdfError::Io(_))),
            "a file that cannot be executed"
        );
    }
}
