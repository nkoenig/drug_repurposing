//! Prints the text this program reads out of a PDF, for
//! `bench/extract/pdf_text_agreement.py` to compare against Poppler's
//! (`D-098`). Not part of the pipeline and not a command anyone runs for a
//! result.
//!
//! ```text
//! cargo build --release -p dr-sources --example pdftext
//! DR_PDF_PROBE=target/release/examples/pdftext \
//!   python3 -I bench/extract/pdf_text_agreement.py <dir of PDFs>
//! ```

#[tokio::main]
async fn main() {
    let path = std::env::args().nth(1).expect("usage: pdftext <file.pdf>");
    let bytes = std::fs::read(&path).expect("reading the PDF");
    match dr_sources::pdftotext::PdfToText::default()
        .convert(&bytes)
        .await
    {
        Ok(text) => print!("{text}"),
        Err(e) => eprintln!("{path}: {e}"),
    }
}
