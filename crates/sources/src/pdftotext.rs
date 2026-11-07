//! PDF to text by shelling out to Poppler's `pdftotext`, as Foldseek is
//! shelled out to.
//!
//! A downloaded PDF is untrusted input. Each conversion:
//!
//! - checks the `%PDF-` signature before anything runs, so an HTML paywall
//!   page served under a PDF link is refused rather than converted;
//! - bounds the input size ([`PdfToText::max_input_bytes`]), the run time
//!   ([`PdfToText::timeout`], after which the process is killed) and the output
//!   size ([`PdfToText::max_output_bytes`]);
//! - writes the PDF into its **own new, empty directory**, created for this
//!   call and removed after it, passes its path as an argument, and runs the
//!   converter with that directory as its working directory. Nothing in the
//!   directory is ever executed; the only program run is the converter.
//!
//! The text is what gets cached, never the PDF.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Where Poppler installs it on Debian and Ubuntu.
pub const DEFAULT_BINARY: &str = "/usr/bin/pdftotext";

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
    #[error("pdftotext wrote {bytes} bytes of text, over the {limit}-byte limit")]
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
    pub timeout: Duration,
}

impl Default for PdfToText {
    /// 40 MB in, 4 MB out, 60 s. A research article with figures is rarely
    /// over 10 MB, and its text rarely over 300 KB.
    fn default() -> Self {
        Self {
            binary: PathBuf::from(DEFAULT_BINARY),
            max_input_bytes: 40 * 1024 * 1024,
            max_output_bytes: 4 * 1024 * 1024,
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

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// A directory created for one conversion and removed when dropped.
struct Workdir(PathBuf);

impl Workdir {
    fn create() -> Result<Self, PdfError> {
        let n = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("dr-pdftotext-{}-{n}-{nanos}", std::process::id()));
        // `create_dir`, not `create_dir_all`: it fails if the path exists, so
        // the directory is new and empty and nobody else's.
        std::fs::create_dir(&dir).map_err(|e| PdfError::Io(e.to_string()))?;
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
    pub fn is_available(&self) -> bool {
        self.binary.is_file()
    }

    /// Convert `pdf` to UTF-8 text in reading order.
    ///
    /// `-nopgbrk` drops form feeds between pages; `-q` keeps the converter's
    /// warnings about a malformed file off the terminal (they are in the
    /// error, if it fails).
    pub async fn convert(&self, pdf: &[u8]) -> Result<String, PdfError> {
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
        let output = work.path().join("out.txt");
        std::fs::write(&input, pdf).map_err(|e| PdfError::Io(e.to_string()))?;

        let child = tokio::process::Command::new(&self.binary)
            .arg("-enc")
            .arg("UTF-8")
            .arg("-nopgbrk")
            .arg("-q")
            .arg(&input)
            .arg(&output)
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

        let finished = tokio::time::timeout(self.timeout, child.wait_with_output()).await;
        let out = match finished {
            // Dropping the timed-out future drops the child, and
            // `kill_on_drop` kills it.
            Err(_) => {
                return Err(PdfError::TimedOut {
                    seconds: self.timeout.as_secs(),
                });
            }
            Ok(r) => r.map_err(|e| PdfError::Io(e.to_string()))?,
        };
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(PdfError::ToolFailed {
                status: out.status.to_string(),
                stderr: stderr.chars().take(400).collect(),
            });
        }

        let len = std::fs::metadata(&output)
            .map_err(|e| PdfError::Io(e.to_string()))?
            .len() as usize;
        if len > self.max_output_bytes {
            return Err(PdfError::OutputTooLarge {
                bytes: len,
                limit: self.max_output_bytes,
            });
        }
        let bytes = std::fs::read(&output).map_err(|e| PdfError::Io(e.to_string()))?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if text.trim().is_empty() {
            return Err(PdfError::NoText);
        }
        Ok(text)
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
    fn each_conversion_gets_a_new_empty_directory_that_is_removed() {
        let a = Workdir::create().unwrap();
        let b = Workdir::create().unwrap();
        assert_ne!(a.path(), b.path());
        assert_eq!(std::fs::read_dir(a.path()).unwrap().count(), 0);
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
        assert_eq!(
            p.convert(b"%PDF-1.4\n").await,
            Err(PdfError::OutputTooLarge { bytes: 8, limit: 4 })
        );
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
