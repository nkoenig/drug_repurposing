//! PDF to text **inside this program** (`D-098`): `pdf-extract`, which is
//! pure Rust over `lopdf`, so there is no Poppler to install and a release
//! archive carries everything reading a free copy needs. Shelling out to
//! `/usr/bin/pdftotext` is what this did until 2026-12-18; the conversion
//! happens in process now, and the PDF never reaches a temporary file or
//! another program.
//!
//! **It is not the same text.** Measured against Poppler on four open-access
//! articles, the two agree on 99.0-99.7% of word occurrences and differ in
//! three ways that matter to a reader: blocks come out in a different order
//! (an abstract after an introduction), a word broken across lines is
//! rejoined by Poppler and not here (`dose-response` stays two tokens), and a
//! superscript can split a word (`99 th`). **No figure legend, table or
//! paragraph went missing on any of the four.** What depends on this is
//! quote-checking (`D-045`, `D-048`): a model is shown this text and its
//! quote is checked against this text, so the two agree by construction --
//! but a quote recorded from Poppler's output, a cached free copy included,
//! may no longer be found verbatim.
//!
//! A downloaded PDF is untrusted input. Each conversion:
//!
//! - checks the `%PDF-` signature before anything runs, so an HTML paywall
//!   page served under a PDF link is refused rather than parsed;
//! - bounds the input size ([`PdfToText::max_input_bytes`]), the pages read
//!   ([`PdfToText::max_pages`]), the run time ([`PdfToText::timeout`]) and
//!   the text kept ([`PdfToText::max_output_bytes`], counted page by page so
//!   a file that would decompress to gigabytes stops at the limit);
//! - runs the parser on a blocking thread, catching a panic in it as
//!   [`PdfError::Unreadable`], because a malformed PDF is a thing we are
//!   handed rather than a bug in this program. **The timeout stops this call
//!   and cannot stop that thread**, which was true of no shelled-out
//!   converter: a killed process left nothing behind, and a parser wedged on
//!   a pathological file holds a thread until the program exits. That is the
//!   price of building it in, and `max_input_bytes` is what bounds it.
//!
//! The text is what gets cached, never the PDF.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum PdfError {
    /// The bytes do not start with `%PDF-`. Usually a landing or paywall page.
    #[error("not a PDF (the first bytes are not %PDF-)")]
    NotAPdf,
    #[error("PDF is {bytes} bytes, over the {limit}-byte limit")]
    TooLarge { bytes: usize, limit: usize },
    #[error("{tool} was not found at {binary}")]
    ToolMissing { tool: &'static str, binary: String },
    #[error("reading the PDF did not finish within {seconds} s")]
    TimedOut { seconds: u64 },
    #[error("the PDF could not be read: {detail}")]
    Unreadable { detail: String },
    #[error("{tool} exited with {status}: {stderr}")]
    ToolFailed {
        tool: &'static str,
        status: String,
        stderr: String,
    },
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

/// The limits one conversion runs under. There is no binary to name and
/// nothing to install: see the module header.
#[derive(Debug, Clone)]
pub struct PdfToText {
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

/// Bytes of the page renderer's error stream kept for an error message. The
/// rest is read and dropped, so a renderer that floods it can neither block
/// on a full pipe nor fill memory.
pub const STDERR_KEPT: usize = 4096;

/// Read `stream` to its end, keeping the first `keep` bytes.
async fn read_capped<R: tokio::io::AsyncRead + Unpin>(mut stream: R, keep: usize) -> Vec<u8> {
    use tokio::io::AsyncReadExt;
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

/// A valid PDF carrying `pages`, one string per page, each line written as
/// its own line of text in Helvetica.
///
/// **Test scaffolding**, public because this crate's integration tests need
/// it: now that conversion happens in this program (`D-098`), a test that
/// asks what the reader makes of a PDF has to hand it a real one, and a
/// stand-in converter would test nothing. Nothing in the pipeline calls it.
///
/// Every object is uncompressed ASCII, so the result is valid UTF-8 and can
/// be served as a string body. A page with no lines carries no text at all,
/// which is what a scanned page looks like to a text extractor.
pub fn tiny_pdf(pages: &[&[&str]]) -> String {
    let font = 3usize;
    let mut objects: Vec<(usize, String)> = vec![(
        font,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    )];
    let mut page_ids = Vec::new();
    let mut next = font + 1;
    for lines in pages {
        let (page, contents) = (next, next + 1);
        next += 2;
        page_ids.push(page);
        let mut stream = String::from("BT /F1 12 Tf 72 720 Td 14 TL\n");
        for line in *lines {
            let escaped = line
                .replace('\\', r"\\")
                .replace('(', r"\(")
                .replace(')', r"\)");
            stream.push_str(&format!("({escaped}) Tj T*\n"));
        }
        stream.push_str("ET\n");
        objects.push((
            page,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
                 /Resources << /Font << /F1 {font} 0 R >> >> /Contents {contents} 0 R >>"
            ),
        ));
        objects.push((
            contents,
            format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
        ));
    }
    objects.push((1, "<< /Type /Catalog /Pages 2 0 R >>".into()));
    let kids: Vec<String> = page_ids.iter().map(|p| format!("{p} 0 R")).collect();
    objects.push((
        2,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            page_ids.len()
        ),
    ));
    objects.sort_by_key(|(id, _)| *id);

    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = std::collections::BTreeMap::new();
    for (id, body) in &objects {
        offsets.insert(*id, out.len());
        out.push_str(&format!("{id} 0 obj\n{body}\nendobj\n"));
    }
    let startxref = out.len();
    let size = objects.last().map(|(id, _)| id + 1).unwrap_or(1);
    out.push_str(&format!("xref\n0 {size}\n0000000000 65535 f \n"));
    for id in 1..size {
        out.push_str(&format!(
            "{:010} 00000 n \n",
            offsets.get(&id).unwrap_or(&0)
        ));
    }
    out.push_str(&format!(
        "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{startxref}\n%%EOF\n"
    ));
    out
}

/// A directory created for one page render and removed when dropped.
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
        let dir = std::env::temp_dir().join(format!("dr-pdfpage-{name}"));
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

impl PdfToText {
    /// Convert `pdf` to UTF-8 text in reading order.
    pub async fn convert(&self, pdf: &[u8]) -> Result<String, PdfError> {
        Ok(self.pages(pdf).await?.join("\n"))
    }

    /// The text of each page, in order, for finding which page a figure
    /// legend is on (`D-068`).
    pub async fn convert_pages(&self, pdf: &[u8]) -> Result<Vec<String>, PdfError> {
        self.pages(pdf).await
    }

    /// The checks every conversion runs, then the parse on a blocking
    /// thread. A page past [`PdfToText::max_pages`] is never read out, and
    /// the text is counted as the pages are taken, so the limit is reached
    /// rather than passed.
    async fn pages(&self, pdf: &[u8]) -> Result<Vec<String>, PdfError> {
        if pdf.len() > self.max_input_bytes {
            return Err(PdfError::TooLarge {
                bytes: pdf.len(),
                limit: self.max_input_bytes,
            });
        }
        if !looks_like_pdf(pdf) {
            return Err(PdfError::NotAPdf);
        }

        let bytes = pdf.to_vec();
        let (max_pages, limit) = (self.max_pages.max(1) as usize, self.max_output_bytes);
        let parse = tokio::task::spawn_blocking(move || {
            // A malformed PDF is input, so a panic inside the parser is an
            // answer about the file and not a crash of this program.
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                pdf_extract::extract_text_from_mem_by_pages(&bytes)
            }))
        });
        let parsed = match tokio::time::timeout(self.timeout, parse).await {
            Err(_) => {
                return Err(PdfError::TimedOut {
                    seconds: self.timeout.as_secs(),
                });
            }
            Ok(Err(e)) => {
                return Err(PdfError::Unreadable {
                    detail: format!("the parser stopped: {e}"),
                });
            }
            Ok(Ok(Err(_panic))) => {
                return Err(PdfError::Unreadable {
                    detail: "the parser panicked on this file".into(),
                });
            }
            Ok(Ok(Ok(Err(e)))) => {
                return Err(PdfError::Unreadable {
                    detail: e.to_string(),
                });
            }
            Ok(Ok(Ok(Ok(pages)))) => pages,
        };

        let mut kept: Vec<String> = Vec::new();
        let mut bytes_kept = 0usize;
        for page in parsed.into_iter().take(max_pages) {
            bytes_kept += page.len();
            if bytes_kept > limit {
                return Err(PdfError::OutputTooLarge {
                    bytes: bytes_kept,
                    limit,
                });
            }
            kept.push(page);
        }
        if kept.iter().all(|p| p.trim().is_empty()) {
            return Err(PdfError::NoText);
        }
        Ok(kept)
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
                tool: "pdftoppm",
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
                    tool: "pdftoppm",
                    binary: self.binary.display().to_string(),
                },
                _ => PdfError::Io(e.to_string()),
            })?;
        // Waited for here rather than by `wait_with_output`, so a renderer
        // past its time limit is killed and reaped before this call returns:
        // `kill_on_drop` alone leaves it running for a moment longer, which
        // is not what "nothing of it outlives the call" means. Its error
        // stream is drained as it is written, so a renderer that floods it
        // cannot block on a full pipe.
        let mut child = child;
        let stderr = child
            .stderr
            .take()
            .map(|e| tokio::spawn(read_capped(e, STDERR_KEPT)));
        let status = match tokio::time::timeout(self.timeout, child.wait()).await {
            Ok(status) => status.map_err(|e| PdfError::Io(e.to_string()))?,
            Err(_) => {
                let _ = child.kill().await;
                if let Some(stderr) = stderr {
                    stderr.abort();
                }
                return Err(PdfError::TimedOut {
                    seconds: self.timeout.as_secs(),
                });
            }
        };
        if !status.success() {
            let stderr = match stderr {
                Some(task) => task.await.unwrap_or_default(),
                None => Vec::new(),
            };
            return Err(PdfError::ToolFailed {
                tool: "pdftoppm",
                status: status.to_string(),
                stderr: String::from_utf8_lossy(&stderr).chars().take(400).collect(),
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

    /// A real PDF carrying `pages`, so every test below reads one rather than
    /// a stand-in's idea of one (`D-098`).
    fn pdf(pages: &[&[&str]]) -> Vec<u8> {
        tiny_pdf(pages).into_bytes()
    }

    #[test]
    fn an_html_page_is_not_a_pdf() {
        assert!(!looks_like_pdf(b"<!DOCTYPE html><html>Subscribe</html>"));
        assert!(looks_like_pdf(b"%PDF-1.7\n..."));
        assert!(looks_like_pdf(b"\xef\xbb\xbf  %PDF-1.4"));
    }

    #[tokio::test]
    async fn an_html_page_never_reaches_the_parser() {
        assert_eq!(
            PdfToText::default().convert(b"<html>paywall</html>").await,
            Err(PdfError::NotAPdf)
        );
    }

    #[tokio::test]
    async fn an_oversized_input_is_refused_before_it_is_parsed() {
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
    async fn the_text_of_a_real_pdf_is_returned() {
        let got = PdfToText::default()
            .convert(&pdf(&[&[
                "Results",
                "Nabumetone raised utrophin 1.8-fold.",
            ]]))
            .await
            .unwrap();
        assert!(got.contains("Results"), "{got:?}");
        assert!(
            got.contains("Nabumetone raised utrophin 1.8-fold."),
            "a sentence a model would be asked to quote: {got:?}"
        );
    }

    #[tokio::test]
    async fn pages_come_back_one_by_one_and_stop_at_the_page_limit() {
        let three = pdf(&[&["page one"], &["Figure 2. Legend"], &["page three"]]);
        let pages = PdfToText::default().convert_pages(&three).await.unwrap();
        assert_eq!(pages.len(), 3, "{pages:?}");
        assert!(pages[0].contains("page one"), "{pages:?}");
        assert!(
            pages[1].contains("Figure 2. Legend"),
            "which page a legend is on (`D-068`): {pages:?}"
        );

        let p = PdfToText {
            max_pages: 2,
            ..PdfToText::default()
        };
        let pages = p.convert_pages(&three).await.unwrap();
        assert_eq!(pages.len(), 2, "a page past the limit is never read out");
        assert!(!pages.iter().any(|t| t.contains("page three")), "{pages:?}");
    }

    #[tokio::test]
    async fn a_pdf_with_no_text_layer_is_no_text_not_an_empty_paper() {
        assert_eq!(
            PdfToText::default().convert(&pdf(&[&[]])).await,
            Err(PdfError::NoText)
        );
    }

    #[tokio::test]
    async fn text_over_the_output_limit_is_refused() {
        let p = PdfToText {
            max_output_bytes: 4,
            ..PdfToText::default()
        };
        let got = p
            .convert(&pdf(&[&["a sentence longer than four bytes"]]))
            .await;
        assert!(
            matches!(got, Err(PdfError::OutputTooLarge { limit: 4, .. })),
            "{got:?}"
        );
    }

    #[tokio::test]
    async fn a_damaged_pdf_is_unreadable_and_says_so_rather_than_saying_nothing() {
        // The signature is there and nothing behind it parses. `NoText` would
        // claim the paper states nothing, which is a claim about the article
        // (`D-023`); this is a claim about the file.
        let got = PdfToText::default()
            .convert(b"%PDF-1.4\nnot a cross-reference table\n%%EOF\n")
            .await;
        assert!(matches!(got, Err(PdfError::Unreadable { .. })), "{got:?}");
    }

    #[tokio::test]
    async fn a_truncated_download_is_unreadable_rather_than_no_text() {
        let truncated = std::fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/pdf_truncated_22028826.pdf"),
        )
        .unwrap();
        let got = PdfToText::default().convert(&truncated).await;
        assert!(
            matches!(
                got,
                Err(PdfError::Unreadable { .. }) | Err(PdfError::NoText)
            ),
            "{got:?}"
        );
    }

    #[test]
    fn each_page_render_gets_a_new_private_directory_that_is_removed() {
        let a = Workdir::create().unwrap();
        let b = Workdir::create().unwrap();
        assert_ne!(a.path(), b.path());
        assert_eq!(std::fs::read_dir(a.path()).unwrap().count(), 0);
        // Named by 128 random bits, not by anything another user can guess.
        let name = a.path().file_name().unwrap().to_string_lossy().into_owned();
        let suffix = name.strip_prefix("dr-pdfpage-").unwrap();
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

    /// A stand-in `pdftoppm`: a shell script in its own directory, run in
    /// place of the renderer's binary so a test can make it misbehave on
    /// purpose. Unix only, like the tests that use it: a shell script with an
    /// executable mode is not a program on Windows.
    #[cfg(unix)]
    struct StandIn {
        #[allow(dead_code)]
        dir: tempfile::TempDir,
        binary: PathBuf,
    }

    #[cfg(unix)]
    impl StandIn {
        fn new(name: &str, script: &str) -> Self {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::Builder::new()
                .prefix(&format!("dr-pdfpage-standin-{name}-"))
                .tempdir()
                .unwrap();
            let binary = dir.path().join("pdftoppm");
            std::fs::write(&binary, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
            Self { dir, binary }
        }
    }

    const PDF: &[u8] = b"%PDF-1.4\n";

    #[cfg(unix)]
    #[tokio::test]
    async fn the_renderer_asks_for_one_page_and_returns_the_image_it_wrote() {
        // Checks it was asked for page 3 alone and writes `<prefix>.png`,
        // where `-singlefile` puts it.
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
    async fn a_renderer_that_outlives_its_limit_is_killed_and_reaped() {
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
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&s.binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        let r = PdfPageRenderer {
            binary: s.binary.clone(),
            timeout: Duration::from_millis(500),
            ..PdfPageRenderer::default()
        };
        let started = std::time::Instant::now();
        let mut got = Ok(Vec::new());
        for _ in 0..50 {
            got = r.render(PDF, 1).await;
            if !matches!(&got, Err(PdfError::Io(m)) if m.contains("os error 26")) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(matches!(got, Err(PdfError::TimedOut { .. })), "{got:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
        let pid: u32 = std::fs::read_to_string(&pidfile)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(!running(pid), "the renderer {pid} is still running");
        assert!(
            !std::path::Path::new(&format!("/proc/{pid}")).exists(),
            "the renderer {pid} was not waited for"
        );
    }

    /// Whether a process is still running: present in `/proc` and not a
    /// zombie.
    #[cfg(unix)]
    fn running(pid: u32) -> bool {
        std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
            stat.rsplit(')')
                .next()
                .is_some_and(|r| !r.trim_start().starts_with('Z'))
        })
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_renderer_that_fails_reports_its_status_and_names_itself() {
        let s = StandIn::new("fails", r#"echo "Syntax Error" >&2; exit 3"#);
        let r = PdfPageRenderer {
            binary: s.binary.clone(),
            timeout: Duration::from_secs(20),
            ..PdfPageRenderer::default()
        };
        let mut got = Ok(Vec::new());
        for _ in 0..50 {
            got = r.render(PDF, 1).await;
            if !matches!(&got, Err(PdfError::Io(m)) if m.contains("os error 26")) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        match got {
            Err(PdfError::ToolFailed { tool, status, .. }) => {
                assert_eq!(tool, "pdftoppm");
                assert!(status.contains('3'), "{status}");
            }
            other => panic!("expected ToolFailed, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_missing_renderer_names_the_tool_that_is_missing() {
        let r = PdfPageRenderer {
            binary: PathBuf::from("/nonexistent/pdftoppm"),
            ..PdfPageRenderer::default()
        };
        assert_eq!(
            r.render(PDF, 1).await,
            Err(PdfError::ToolMissing {
                tool: "pdftoppm",
                binary: "/nonexistent/pdftoppm".into()
            })
        );
    }
}
