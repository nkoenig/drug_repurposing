//! Figures: the image a caption describes, and a model's reading of it
//! (`D-068`, building `D-058` step 4).
//!
//! A number that appears only in a chart has no sentence to quote, so the
//! text route's one article-side check — the quote is in the retrieved text —
//! cannot run. This module gets the image and asks the model to read it; what
//! comes back is a [`RawFigureReading`], a *reading* and not evidence, with no
//! provenance, accession or confidence (invariant 5, as with
//! [`crate::anthropic::RawProposal`]). `dr_layer2::figure` checks what can be
//! checked against the article and gates what may reach Slot 2.
//!
//! Two image sources:
//!
//! - **PMC figure files.** PubTator's export names each caption's image file
//!   in BioC's `file` infon ([`crate::bioc::FigureFile`]). PMC serves it at
//!   [`pmc_figure_url`], which redirects to NCBI's CDN.
//! - **Free-copy PDFs** (`D-064`). The legend's page is found from the PDF's
//!   own text ([`legend_page`]) and rendered with `pdftoppm`
//!   ([`crate::pdftotext::PdfPageRenderer`]). The model sees the whole page.
//!
//! Every image is cached under `(figure-image, URL, date)`, base64-encoded,
//! with its SHA-256, so a reading can always be traced to the exact bytes the
//! model saw (invariant 4). The model reading is cached by its whole request
//! body, image included, as the text route's is.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::anthropic::{
    self, EFFORT, FALLBACK_BETA, MAX_TOKENS, MODEL, MagnitudeKind, ModelError, ProposedDirection,
    ProposedMeasurand,
};
use crate::cache::{CacheKey, CachedResponse};
use crate::http::{Fetcher, refusal_of_host};
use crate::pdftotext::{PdfError, PdfPageRenderer, PdfToText};
use dr_core::provenance::DbSource;

/// The source figure images are cached under.
pub fn image_source() -> DbSource {
    DbSource::Other("figure-image".into())
}

/// The source figure readings are cached under. Separate from the text
/// route's, because the two are different questions.
pub fn reading_source() -> DbSource {
    DbSource::Other("anthropic-figure-reading".into())
}

/// The largest image sent to the model. The Messages API refuses a larger
/// base64 image.
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

/// Where PMC serves a figure file: `instance/<digits>` redirects to the CDN
/// copy. Checked by a `HEAD` request on 2026-11-14 against PMC10689064, which
/// answered 301 then 200 `image/jpeg`.
///
/// `None` unless `pmcid` is a PMC id and `file` a bare file name: both come
/// from a response, and neither may steer the request elsewhere.
pub fn pmc_figure_url(pmcid: &str, file: &str) -> Option<String> {
    let digits = pmcid.trim().strip_prefix("PMC").unwrap_or(pmcid.trim());
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let file = file.trim();
    let bare = !file.is_empty()
        && !file.starts_with('.')
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    bare.then(|| format!("https://pmc.ncbi.nlm.nih.gov/articles/instance/{digits}/bin/{file}"))
}

/// The image formats the model accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageMediaType {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageMediaType {
    /// From the bytes' signature, not from a header or a file name.
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else {
            None
        }
    }

    pub const fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }
}

/// One figure image, as the model will see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FigureImage {
    /// The URL asked for: a PMC figure URL, or a PDF URL with `#page=N`.
    pub requested: String,
    /// Where the bytes came from after redirects.
    pub fetched_from: String,
    pub media_type: ImageMediaType,
    /// Hex SHA-256 of `bytes`.
    pub sha256: String,
    pub bytes: Vec<u8>,
    /// The date in the image's cache key.
    pub retrieved: NaiveDate,
}

impl FigureImage {
    fn from_bytes(
        requested: &str,
        fetched_from: String,
        bytes: Vec<u8>,
        retrieved: NaiveDate,
    ) -> Result<Self, ImageError> {
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(ImageError::TooLarge {
                bytes: bytes.len(),
                limit: MAX_IMAGE_BYTES,
            });
        }
        let media_type = ImageMediaType::sniff(&bytes).ok_or(ImageError::NotAnImage)?;
        Ok(Self {
            requested: requested.to_string(),
            fetched_from,
            media_type,
            sha256: sha256_hex(&bytes),
            bytes,
            retrieved,
        })
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    crate::cache::hex_lower(&Sha256::digest(bytes))
}

/// Why no image was obtained. None of these is a claim about the paper.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ImageError {
    #[error("download failed: {reason}")]
    Download { reason: String },
    #[error("the bytes are not a PNG, JPEG, GIF or WebP image")]
    NotAnImage,
    #[error("the image is {bytes} bytes, over the {limit}-byte limit")]
    TooLarge { bytes: usize, limit: usize },
    #[error("the legend's page was not found in the PDF's text")]
    LegendPageNotFound,
    #[error("{0}")]
    Pdf(PdfError),
    #[error("cache: {reason}")]
    Cache { reason: String },
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedImage {
    fetched_from: String,
    sha256: String,
    base64: String,
}

fn cached_image(fetcher: &Fetcher, key: &CacheKey) -> Option<FigureImage> {
    let hit = fetcher.cached(key).ok().flatten()?;
    let c: CachedImage = serde_json::from_str(&hit.body).ok()?;
    let bytes = BASE64.decode(c.base64.as_bytes()).ok()?;
    // A cached image whose bytes no longer hash to the recorded value is not
    // the image any reading was made from.
    if sha256_hex(&bytes) != c.sha256 {
        return None;
    }
    FigureImage::from_bytes(&key.query, c.fetched_from, bytes, key.date).ok()
}

fn store_image(fetcher: &Fetcher, key: &CacheKey, image: &FigureImage) -> Result<(), ImageError> {
    let body = serde_json::to_string(&CachedImage {
        fetched_from: image.fetched_from.clone(),
        sha256: image.sha256.clone(),
        base64: BASE64.encode(&image.bytes),
    })
    .map_err(|e| ImageError::Cache {
        reason: e.to_string(),
    })?;
    fetcher
        .store(key, &body)
        .map(|_| ())
        .map_err(|e| ImageError::Cache {
            reason: e.to_string(),
        })
}

/// The cache body for an image, for seeding a cache in tests and tools.
pub fn cached_image_body(fetched_from: &str, bytes: &[u8]) -> String {
    serde_json::to_string(&CachedImage {
        fetched_from: fetched_from.to_string(),
        sha256: sha256_hex(bytes),
        base64: BASE64.encode(bytes),
    })
    .unwrap_or_default()
}

/// A figure image, from the cache or by downloading it. Nothing that is not
/// an image is cached.
pub async fn fetch_image(fetcher: &Fetcher, url: &str) -> Result<FigureImage, ImageError> {
    let key = CacheKey::today(image_source(), url);
    if let Some(hit) = cached_image(fetcher, &key) {
        return Ok(hit);
    }
    let refused = reqwest::Url::parse(url)
        .map_err(|_| "not a URL".to_string())
        .and_then(|u| match refusal_of_host(u.host_str().unwrap_or("")) {
            Some(r) => Err(r),
            None => Ok(()),
        })
        .err();
    #[cfg(test)]
    let refused = refused.filter(|_| !tests::LOOPBACK_IMAGES_ALLOWED.with(|a| a.get()));
    if let Some(reason) = refused {
        return Err(ImageError::Download { reason });
    }
    let (bytes, fetched_from) = fetcher
        .get_bytes(&image_source(), url, "image/*", MAX_IMAGE_BYTES + 1)
        .await
        .map_err(|e| ImageError::Download {
            reason: e.to_string(),
        })?;
    let image = FigureImage::from_bytes(url, fetched_from, bytes, key.date)?;
    store_image(fetcher, &key, &image)?;
    Ok(image)
}

/// Collapse whitespace, for comparing a legend with a page's text.
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Which page (1-based) carries `legend`: the first page whose text contains
/// the legend's opening, whitespace collapsed. The opening is its first 80
/// characters, long enough to tell "Figure 2." from a reference to it.
pub fn legend_page(pages: &[String], legend: &str) -> Option<u32> {
    let opening: String = squash(legend).chars().take(80).collect();
    if opening.len() < 12 {
        return None;
    }
    pages
        .iter()
        .position(|p| squash(p).contains(&opening))
        .and_then(|i| u32::try_from(i + 1).ok())
}

/// The page of a free copy's PDF that carries `legend`, rendered to PNG.
///
/// The PDF is downloaded again, because the free-copy route caches its text
/// and not its bytes; the rendered page is cached under `<pdf url>#page=N`.
pub async fn pdf_legend_image(
    fetcher: &Fetcher,
    pdf_url: &str,
    legend: &str,
    text: &PdfToText,
    renderer: &PdfPageRenderer,
) -> Result<FigureImage, ImageError> {
    let pdf = fetcher
        .get_bytes(
            &image_source(),
            pdf_url,
            "application/pdf",
            text.max_input_bytes,
        )
        .await
        .map_err(|e| ImageError::Download {
            reason: e.to_string(),
        })?
        .0;
    let pages = text.convert_pages(&pdf).await.map_err(ImageError::Pdf)?;
    let page = legend_page(&pages, legend).ok_or(ImageError::LegendPageNotFound)?;
    let requested = format!("{pdf_url}#page={page}");
    let key = CacheKey::today(image_source(), &requested);
    if let Some(hit) = cached_image(fetcher, &key) {
        return Ok(hit);
    }
    let png = renderer.render(&pdf, page).await.map_err(ImageError::Pdf)?;
    let image = FigureImage::from_bytes(&requested, requested.clone(), png, key.date)?;
    store_image(fetcher, &key, &image)?;
    Ok(image)
}

/// How the model got the number off the chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadingBasis {
    /// The figure prints the value: a number above a bar, in a table inset.
    PrintedValue,
    /// Estimated from the mark's position against the axis ticks.
    ReadAgainstAxis,
    /// No number was read.
    NotRead,
}

/// One reading of one figure, as the model returns it. A reading, not
/// evidence: `dr_layer2::figure::verify_figure` decides what it is worth.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawFigureReading {
    pub supports_effect_size: bool,
    /// The panel the number is read from, as the figure labels it (`B`).
    /// Empty for a figure with one panel.
    pub panel: String,
    /// What was administered, as the figure or legend names it.
    pub agent: String,
    pub agent_is_a_compound: bool,
    /// What was read out, as the axis or legend names it.
    pub measured_entity: String,
    pub measured_entity_is_the_gene_product: bool,
    /// The y-axis (or value) label, verbatim: "Relative Utrn mRNA".
    pub axis_quantity: String,
    pub reading_basis: ReadingBasis,
    /// The control's value on that axis, when the panel shows one.
    pub control_value: Option<f64>,
    /// The treated value on that axis.
    pub treated_value: Option<f64>,
    pub magnitude: Option<f64>,
    pub magnitude_kind: MagnitudeKind,
    pub direction: ProposedDirection,
    pub measurand: ProposedMeasurand,
    pub system: String,
    pub condition: String,
    pub rejection_reason: String,
}

fn figure_schema() -> serde_json::Value {
    let number_or_null = json!({ "anyOf": [{ "type": "number" }, { "type": "null" }] });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": [
            "supports_effect_size", "panel", "agent", "agent_is_a_compound",
            "measured_entity", "measured_entity_is_the_gene_product",
            "axis_quantity", "reading_basis", "control_value", "treated_value",
            "magnitude", "magnitude_kind", "direction", "measurand",
            "system", "condition", "rejection_reason"
        ],
        "properties": {
            "supports_effect_size": { "type": "boolean" },
            "panel": { "type": "string" },
            "agent": { "type": "string" },
            "agent_is_a_compound": { "type": "boolean" },
            "measured_entity": { "type": "string" },
            "measured_entity_is_the_gene_product": { "type": "boolean" },
            "axis_quantity": { "type": "string" },
            "reading_basis": {
                "type": "string",
                "enum": ["printed_value", "read_against_axis", "not_read"]
            },
            "control_value": number_or_null,
            "treated_value": number_or_null,
            "magnitude": number_or_null,
            "magnitude_kind": {
                "type": "string",
                "enum": ["fold", "percent_change", "residual_level",
                         "not_a_magnitude_of_change", "none"]
            },
            "direction": {
                "type": "string",
                "enum": ["increase", "decrease", "no_change", "not_stated"]
            },
            "measurand": {
                "type": "string",
                "enum": ["transcript", "protein", "transcript_and_protein",
                         "promoter_reporter", "activity", "not_a_gene_product",
                         "unspecified"]
            },
            "system": { "type": "string" },
            "condition": { "type": "string" },
            "rejection_reason": { "type": "string" }
        }
    })
}

/// The task definition. Names no gene, compound or paper, so it is the same
/// prompt for the figure gold set and for production.
pub const FIGURE_SYSTEM_PROMPT: &str = r#"You read figures in biomedical articles and extract compound-on-gene effect sizes for a drug-repurposing pipeline.

You are given one figure image, its legend as the article prints it, and one candidate pair: a chemical and a gene that both appear in the legend. Decide whether a panel of this figure shows, as this article's own measurement, by how much that chemical changed that gene's product, and if so read the number.

Rules.

1. Find the panel first. Name it exactly as the figure labels it ("B"). Leave panel empty only when the figure has a single panel. If no panel shows this chemical's effect on this gene's product, refuse.

2. Name the roles before the number. The AGENT is what was administered; the MEASURED ENTITY is what the axis reads out. The agent must be the candidate chemical and a compound: a vehicle, an siRNA, a knockout, a diet or a disease model is not. The measured entity must be this gene's own transcript, protein or activity: a cell count, a muscle mass, a current or a metabolite is not.

3. Read, do not infer. Copy the y-axis label into axis_quantity verbatim. If the figure prints the values, use them and set reading_basis to "printed_value". Otherwise read the control and treated marks against the axis ticks, set reading_basis to "read_against_axis", and report the values you read in control_value and treated_value. Never read a value off an axis you cannot see the ticks of; refuse instead. If the axis is logarithmic, read the values it shows, not their logarithms.

4. A magnitude is a change against the panel's own control: a fold change (treated / control) or a percent change. A residual level ("% of control" with no change stated), a dose, an n, a p-value or a time is not. When the axis is already normalised to control (control = 1 or 100%), the treated value is the fold change or percentage.

5. State the measurand from the axis and legend: transcript (mRNA, qPCR), protein (western blot quantification, immunostaining intensity), both, promoter reporter (luciferase driven by the gene's promoter), or activity. If neither says, answer "unspecified".

6. Name the system (cell line, primary cell, tissue or organism) and the condition (dose, duration, molecular form) from the legend. If the legend does not say where the measurement was made, refuse.

When several bars show the chemical at several doses or times, read the one the legend or the figure singles out, or the highest dose, and name it in condition.

Refusing is a correct and common answer. When the figure supports no effect size for this pair, set supports_effect_size to false, leave the other strings empty, set the numbers to null, magnitude_kind "none", reading_basis "not_read", and name in rejection_reason which rule decided."#;

/// What the model is asked about: one figure, its legend, one pair.
#[derive(Debug, Clone)]
pub struct FigureRequest<'a> {
    pub pmid: u32,
    /// The figure's label or id: `Figure 3`, `fig3`.
    pub figure: &'a str,
    pub legend: &'a str,
    pub chemical: &'a str,
    pub gene: &'a str,
    pub image: &'a FigureImage,
}

impl FigureRequest<'_> {
    fn user_message(&self) -> String {
        format!(
            "PMID: {}\nFigure: {}\nCandidate chemical: {}\nCandidate gene: {}\n\nLegend:\n{}",
            self.pmid, self.figure, self.chemical, self.gene, self.legend
        )
    }

    pub fn body(&self) -> serde_json::Value {
        json!({
            "model": MODEL,
            "max_tokens": MAX_TOKENS,
            "system": FIGURE_SYSTEM_PROMPT,
            "fallbacks": "default",
            "output_config": {
                "effort": EFFORT,
                "format": { "type": "json_schema", "schema": figure_schema() }
            },
            "messages": [{
                "role": "user",
                "content": [
                    {
                        "type": "image",
                        "source": {
                            "type": "base64",
                            "media_type": self.image.media_type.mime(),
                            "data": BASE64.encode(&self.image.bytes)
                        }
                    },
                    { "type": "text", "text": self.user_message() }
                ]
            }]
        })
    }
}

/// The SHA-256 of the prompt and schema together, which with [`MODEL`] names
/// the reader a figure precision was measured for. A trust score measured
/// under another prompt is not this reader's precision.
pub fn reader_fingerprint() -> String {
    sha256_hex(format!("{MODEL}\n{FIGURE_SYSTEM_PROMPT}\n{}", figure_schema()).as_bytes())
}

fn cache_key(body: &serde_json::Value, as_of: Option<NaiveDate>) -> CacheKey {
    match as_of {
        Some(d) => CacheKey::new(reading_source(), body.to_string(), d),
        None => CacheKey::today(reading_source(), body.to_string()),
    }
}

/// Parse a figure reading out of a Messages API response.
pub fn parse_figure_response(body: &str) -> Result<RawFigureReading, ModelError> {
    let text = anthropic::message_text(body)?;
    serde_json::from_str(text.trim()).map_err(|e| ModelError::Unparseable {
        reason: format!("figure reading: {e}"),
    })
}

/// Ask the model to read one figure. Cached by request body and date, read at
/// `as_of` when named and written under today, as
/// [`anthropic::extract_as_of`] is. `api_key` is needed only on a miss.
pub async fn read_figure(
    fetcher: &Fetcher,
    api_key: Option<&str>,
    request: &FigureRequest<'_>,
    as_of: Option<NaiveDate>,
) -> Result<(RawFigureReading, CachedResponse), ModelError> {
    read_figure_at(fetcher, anthropic::ENDPOINT, api_key, request, as_of).await
}

async fn read_figure_at(
    fetcher: &Fetcher,
    endpoint: &str,
    api_key: Option<&str>,
    request: &FigureRequest<'_>,
    as_of: Option<NaiveDate>,
) -> Result<(RawFigureReading, CachedResponse), ModelError> {
    let body = request.body();
    let read_key = cache_key(&body, as_of);
    let write_key = cache_key(&body, None);
    if let Ok(Some(hit)) = fetcher.cache().get(&read_key) {
        return Ok((parse_figure_response(&hit.body)?, hit));
    }
    if as_of.is_some()
        && let Ok(Some(hit)) = fetcher.cache().get(&write_key)
    {
        return Ok((parse_figure_response(&hit.body)?, hit));
    }
    let api_key = api_key.ok_or(ModelError::NoApiKey)?;
    let headers = [
        ("x-api-key", api_key.to_string()),
        ("anthropic-version", anthropic::API_VERSION.to_string()),
        ("anthropic-beta", FALLBACK_BETA.to_string()),
    ];
    let response = fetcher
        .post_json_with_headers(&write_key, endpoint, &body.to_string(), &headers)
        .await?;
    let reading = parse_figure_response(&response.body)?;
    Ok((reading, response))
}

/// The cache key a figure reading is stored under today, for seeding a cache
/// in tests and tools.
pub fn reading_cache_key(request: &FigureRequest<'_>) -> CacheKey {
    cache_key(&request.body(), None)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_support::{Seeded, serve};

    thread_local! {
        /// These tests serve images from 127.0.0.1, which production refuses.
        pub(crate) static LOOPBACK_IMAGES_ALLOWED: std::cell::Cell<bool> =
            const { std::cell::Cell::new(false) };
    }

    /// A one-pixel PNG's signature followed by filler: enough for the sniffer,
    /// which is all these tests ask of it.
    pub(crate) fn png() -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        b.extend_from_slice(b"fixture image bytes");
        b
    }

    fn image() -> FigureImage {
        FigureImage::from_bytes(
            "https://example.org/f.png",
            "https://example.org/f.png".into(),
            png(),
            NaiveDate::from_ymd_opt(2026, 11, 14).unwrap(),
        )
        .unwrap()
    }

    fn request(image: &FigureImage) -> FigureRequest<'_> {
        FigureRequest {
            pmid: 1,
            figure: "fig2",
            legend: "Figure 2. (A) Compound X increases GENE1 mRNA in C2C12 myotubes.",
            chemical: "compound X",
            gene: "GENE1",
            image,
        }
    }

    pub(crate) fn reading_json(supports: bool) -> serde_json::Value {
        json!({
            "supports_effect_size": supports,
            "panel": if supports { "A" } else { "" },
            "agent": if supports { "compound X" } else { "" },
            "agent_is_a_compound": supports,
            "measured_entity": if supports { "GENE1 mRNA" } else { "" },
            "measured_entity_is_the_gene_product": supports,
            "axis_quantity": if supports { "Relative GENE1 mRNA" } else { "" },
            "reading_basis": if supports { "read_against_axis" } else { "not_read" },
            "control_value": if supports { json!(1.0) } else { json!(null) },
            "treated_value": if supports { json!(1.8) } else { json!(null) },
            "magnitude": if supports { json!(1.8) } else { json!(null) },
            "magnitude_kind": if supports { "fold" } else { "none" },
            "direction": if supports { "increase" } else { "not_stated" },
            "measurand": if supports { "transcript" } else { "unspecified" },
            "system": if supports { "C2C12 myotubes" } else { "" },
            "condition": "",
            "rejection_reason": if supports { "" } else { "rule 1: no panel shows it" }
        })
    }

    pub(crate) fn envelope(reading: &serde_json::Value) -> String {
        json!({
            "id": "msg_fixture",
            "type": "message",
            "role": "assistant",
            "model": MODEL,
            "stop_reason": "end_turn",
            "content": [
                { "type": "thinking", "thinking": "", "signature": "x" },
                { "type": "text", "text": reading.to_string() }
            ]
        })
        .to_string()
    }

    #[test]
    fn a_pmc_figure_url_is_built_only_from_a_pmcid_and_a_bare_file_name() {
        assert_eq!(
            pmc_figure_url("PMC10689064", "CRIONM2023-7904950.001.jpg").as_deref(),
            Some(
                "https://pmc.ncbi.nlm.nih.gov/articles/instance/10689064/bin/CRIONM2023-7904950.001.jpg"
            )
        );
        assert_eq!(
            pmc_figure_url("10689064", "a.jpg")
                .as_deref()
                .map(|u| u.contains("/10689064/")),
            Some(true)
        );
        assert_eq!(pmc_figure_url("PMCX1", "a.jpg"), None);
        assert_eq!(pmc_figure_url("PMC1", "../a.jpg"), None);
        assert_eq!(pmc_figure_url("PMC1", "a/b.jpg"), None);
        assert_eq!(pmc_figure_url("PMC1", "a.jpg?x=1"), None);
    }

    #[test]
    fn an_image_is_recognised_by_its_bytes_not_its_name() {
        assert_eq!(ImageMediaType::sniff(&png()), Some(ImageMediaType::Png));
        assert_eq!(
            ImageMediaType::sniff(&[0xff, 0xd8, 0xff, 0xe0]),
            Some(ImageMediaType::Jpeg)
        );
        assert_eq!(
            ImageMediaType::sniff(b"GIF89a.."),
            Some(ImageMediaType::Gif)
        );
        assert_eq!(
            ImageMediaType::sniff(b"RIFF\0\0\0\0WEBPVP8 "),
            Some(ImageMediaType::Webp)
        );
        assert_eq!(ImageMediaType::sniff(b"<html>"), None);
        // TIFF, which PMC sometimes stores, is not a format the model takes.
        assert_eq!(ImageMediaType::sniff(b"II*\0"), None);
    }

    #[test]
    fn a_legend_is_found_on_its_own_page_and_not_where_it_is_cited() {
        let legend =
            "Figure 2. Nabumetone increases utrophin mRNA in C2C12 myotubes treated for 24 h.";
        let pages = vec![
            "Results. As Figure 2 shows, nabumetone increases utrophin.".to_string(),
            "Figure 2. Nabumetone increases\nutrophin mRNA in C2C12   myotubes treated for 24 h. (A) ...".to_string(),
        ];
        assert_eq!(legend_page(&pages, legend), Some(2));
        assert_eq!(
            legend_page(&pages, "Figure 9. Not here at all, anywhere."),
            None
        );
        assert_eq!(legend_page(&pages, "Fig 2"), None, "too short to place");
    }

    #[test]
    fn the_request_carries_the_image_and_the_key_carries_the_whole_request() {
        let img = image();
        let body = request(&img).body();
        let content = &body["messages"][0]["content"];
        assert_eq!(content[0]["type"], "image");
        assert_eq!(content[0]["source"]["media_type"], "image/png");
        assert_eq!(
            BASE64
                .decode(content[0]["source"]["data"].as_str().unwrap())
                .unwrap(),
            png()
        );
        assert!(
            content[1]["text"]
                .as_str()
                .unwrap()
                .contains("Candidate gene: GENE1")
        );
        // A different image is a different question.
        let mut other = img.clone();
        other.bytes.push(0);
        assert_ne!(
            reading_cache_key(&request(&img)).relative_path(),
            reading_cache_key(&request(&other)).relative_path()
        );
        assert!(!body.to_string().contains("x-api-key"));
        assert_eq!(reader_fingerprint().len(), 64);
    }

    #[test]
    fn the_schema_requires_every_field_the_reading_declares() {
        let schema = figure_schema();
        let required: Vec<&str> = schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        let declared = serde_json::to_value(
            serde_json::from_value::<RawFigureReading>(reading_json(true)).unwrap(),
        )
        .unwrap();
        for k in declared.as_object().unwrap().keys() {
            assert!(required.contains(&k.as_str()), "{k} is not required");
        }
        assert_eq!(required.len(), declared.as_object().unwrap().len());
    }

    #[test]
    fn a_reading_parses_and_a_refusal_or_truncation_is_not_one() {
        let r = parse_figure_response(&envelope(&reading_json(true))).unwrap();
        assert_eq!(r.panel, "A");
        assert_eq!(r.reading_basis, ReadingBasis::ReadAgainstAxis);
        let refused = json!({"stop_reason": "refusal", "content": []}).to_string();
        assert!(matches!(
            parse_figure_response(&refused),
            Err(ModelError::Refused { .. })
        ));
        let cut = json!({"stop_reason": "max_tokens", "content": [{"type":"text","text":"{"}]})
            .to_string();
        assert!(matches!(
            parse_figure_response(&cut),
            Err(ModelError::Truncated { .. })
        ));
    }

    #[tokio::test]
    async fn a_miss_is_sent_once_with_the_key_in_a_header_and_then_served_from_cache() {
        let (root, seen) = serve(vec![("200 OK", "", envelope(&reading_json(true)))]).await;
        let s = Seeded::new("figure-reading");
        let img = image();
        let req = request(&img);
        let endpoint = format!("{root}/v1/messages");
        let (r, resp) = read_figure_at(&s.fetcher, &endpoint, Some("test-key"), &req, None)
            .await
            .unwrap();
        assert!(r.supports_effect_size);
        assert!(!resp.from_cache);
        let sent = &seen.requests()[0];
        assert!(sent.to_ascii_lowercase().contains("x-api-key: test-key"));
        let stored = s.cache.get(&reading_cache_key(&req)).unwrap().unwrap();
        assert!(
            !stored.body.contains("test-key"),
            "the credential is never cached"
        );
        // A cached reading needs no credential.
        let (again, hit) = read_figure_at(&s.fetcher, &endpoint, None, &req, None)
            .await
            .unwrap();
        assert_eq!(again, r);
        assert!(hit.from_cache);
        assert_eq!(seen.hits(), 1);
        // And a miss without one is no credential, not an empty reading.
        let mut other = img.clone();
        other.bytes.push(1);
        let miss = read_figure_at(&s.fetcher, &endpoint, None, &request(&other), None).await;
        assert!(matches!(miss, Err(ModelError::NoApiKey)));
    }

    #[tokio::test]
    async fn an_image_is_downloaded_once_cached_with_its_hash_and_refused_if_it_is_not_one() {
        // A GIF, because its signature is ASCII and the local server speaks text.
        let png = b"GIF89a fixture image bytes".to_vec();
        let (root, seen) = serve(vec![(
            "200 OK",
            "Content-Type: image/gif\r\n",
            String::from_utf8(png.clone()).unwrap(),
        )])
        .await;
        let s = Seeded::new("figure-image");
        LOOPBACK_IMAGES_ALLOWED.with(|a| a.set(true));
        let url = format!("{root}/bin/f.png");
        let got = fetch_image(&s.fetcher, &url).await.unwrap();
        assert_eq!(got.bytes, png);
        assert_eq!(got.sha256, sha256_hex(&png));
        let again = fetch_image(&s.fetcher, &url).await.unwrap();
        assert_eq!(again, got);
        assert_eq!(seen.hits(), 1, "the second read is the cache");

        let (root, _) = serve(vec![("200 OK", "", "<html>login</html>".into())]).await;
        let html = fetch_image(&s.fetcher, &format!("{root}/bin/g.png")).await;
        assert_eq!(html, Err(ImageError::NotAnImage));
        assert!(
            s.cache
                .get(&CacheKey::today(
                    image_source(),
                    format!("{root}/bin/g.png")
                ))
                .unwrap()
                .is_none(),
            "a page that is not an image is not cached"
        );
        LOOPBACK_IMAGES_ALLOWED.with(|a| a.set(false));
        let local = fetch_image(&s.fetcher, &format!("{root}/bin/h.png")).await;
        assert!(
            matches!(local, Err(ImageError::Download { .. })),
            "{local:?}"
        );
    }

    #[tokio::test]
    async fn a_cached_image_whose_bytes_no_longer_match_its_hash_is_not_served() {
        let s = Seeded::new("figure-image-tamper");
        let key = CacheKey::today(image_source(), "https://example.org/x.png");
        let mut body: serde_json::Value =
            serde_json::from_str(&cached_image_body("https://example.org/x.png", &png())).unwrap();
        body["sha256"] = json!("00".repeat(32));
        s.put(&key, &body.to_string());
        assert!(cached_image(&s.fetcher, &key).is_none());
        s.put(
            &key,
            &cached_image_body("https://example.org/x.png", &png()),
        );
        assert!(cached_image(&s.fetcher, &key).is_some());
    }
}
