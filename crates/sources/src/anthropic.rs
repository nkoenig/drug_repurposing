//! Claude as an extraction reader — the model half of `OQ-13`.
//!
//! Invariant 5 lets a model **retrieve, extract and critique** and never
//! produce a rank or a score. This client is the extraction half, and the shape
//! of its return type is the invariant made structural: it yields a
//! [`RawProposal`], which is a *reading* of one passage and not evidence. It
//! carries no [`dr_core::Provenance`], no accession and no confidence, so there
//! is nothing here that a scorer could consume by accident.
//!
//! `dr_layer2::extract` is the other half: it checks a proposal against the
//! article it claims to come from before anything downstream may see it.
//!
//! # Why a structured proposal rather than prose
//!
//! `D-041`'s hand-read of 40 candidate statements put deterministic extraction
//! at 18/40 and sorted the 22 failures into five classes, every one of which is
//! a question about a sentence's experimental structure:
//!
//! | class | the question it asks |
//! |---|---|
//! | `agent_measurand_swap` | which noun was administered, and which read out |
//! | `another_agent_owns_the_number` | whose number is it, when two agents appear |
//! | `not_an_effect_size` | is this a change, or a residual level or a dose |
//! | `measurand_is_not_a_gene_product` | is the thing measured this gene's product |
//! | `agent_is_a_control_or_not_a_compound` | is the agent a compound at all |
//!
//! So the schema makes the model name the roles **before** it gives a number,
//! and name what it measured rather than asserting a measurand. Those fields
//! are what `verify` then rejects on. The alternative — asking for a magnitude
//! and a measurand and trusting them — reproduces the deterministic route's
//! failure mode with a larger bill.
//!
//! # What is and is not checked against the article
//!
//! Only two things are: the quote appears verbatim in the retrieved text, and
//! the section it appears in can report a measured result. The rest of the
//! judgement is the model's, expressed in fields a reader can audit. This
//! distinction matters because `D-042`'s lesson was that a report must name
//! what actually decided, so the record keeps the model's role assignment and
//! its stated reason even when the outcome is a rejection.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::cache::{CacheKey, CachedResponse};
use crate::http::{FetchError, Fetcher};
use dr_core::provenance::DbSource;

/// The model this route is scored with.
///
/// Pinned rather than configurable: `bench/extract/effect_size_gold.yaml` is a
/// fixed target, and a precision figure means nothing without the model that
/// produced it. Changing this is a new measurement, not a tweak.
pub const MODEL: &str = "claude-opus-5-5";

/// `anthropic-version`. A request that omits it is not reproducible.
pub const API_VERSION: &str = "2026-10-21";

const ENDPOINT: &str = "https://api.anthropic.com/v1/messages";

/// Explicit because Claude Opus 5.5 defaults to `medium`, and this task is a
/// judgement about experimental structure rather than a lookup.
const EFFORT: &str = "high";

/// Comfortably above the schema's output. Adaptive thinking is always on for
/// this model and its tokens count against this ceiling, so the headroom is
/// sized for the reasoning rather than the JSON. A truncated response is an
/// error here, not a partial answer, so headroom is the cheap side of the trade.
const MAX_TOKENS: u32 = 16_000;

/// Server-side fallback on a policy decline, so a refusal on one passage does
/// not end a 40-row measurement run.
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

/// Model calls are slower than the REST sources this crate otherwise speaks to,
/// and `Fetcher`'s 60 s default would turn a slow answer into a retry. A caller
/// must build its fetcher with [`Fetcher::with_timeout`] and this value.
pub const TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    /// No credential. Deliberately not a soft failure: a run that silently
    /// skipped the model would report a precision figure for a route that never
    /// ran, which is `D-028`'s defect — a flag that did not reach the thing it
    /// was supposed to configure.
    #[error(
        "ANTHROPIC_API_KEY is not set; extraction needs it. \
         Export it, or run `ant auth login` and export a token."
    )]
    NoApiKey,
    #[error(transparent)]
    Fetch(#[from] FetchError),
    /// The API returned 200 with `stop_reason: refusal`. A distinct state
    /// because "the model declined" and "the passage supports no effect size"
    /// are different claims about the world, and collapsing the first into the
    /// second would report an abstention the model never made.
    #[error("the model declined this passage ({category}): {explanation}")]
    Refused {
        category: String,
        explanation: String,
    },
    /// `stop_reason: max_tokens`. The JSON is incomplete, so it is not a
    /// reading at all.
    #[error("the response was truncated at {max_tokens} tokens")]
    Truncated { max_tokens: u32 },
    #[error("the response carried no text block")]
    NoTextBlock,
    #[error("the proposal did not parse: {reason}")]
    Unparseable { reason: String },
}

/// How a number relates to a baseline.
///
/// `ResidualLevel` exists to be rejected: "restored to 83% of control" states
/// where something ended, not how far it moved, and five of `D-041`'s 22 wrong
/// rows are that shape. Making it a value the model can return — rather than
/// hoping the model declines — means the reading is recorded and the rejection
/// is attributable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MagnitudeKind {
    /// n-fold, or a ratio against the control.
    Fold,
    /// A percentage change from the control.
    PercentChange,
    /// A level expressed as a fraction of control, not a change.
    ResidualLevel,
    /// A number that is not any of the above: a dose, an n, a p-value, a
    /// dispersion statistic, a time.
    NotAMagnitudeOfChange,
    /// No number for this pair.
    None,
}

impl MagnitudeKind {
    /// Whether a number of this kind can be an effect size at all.
    pub const fn is_a_change(&self) -> bool {
        matches!(self, Self::Fold | Self::PercentChange)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposedDirection {
    Increase,
    Decrease,
    NoChange,
    NotStated,
}

/// The model's reading of what was measured.
///
/// Deliberately a separate type from [`dr_core::evidence::Measurand`]: this is
/// a proposal, that is evidence, and the conversion happens in
/// `dr_layer2::extract` after verification. Invariant 2's shape — a lower tier
/// does not become a higher one by being passed along.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposedMeasurand {
    Transcript,
    Protein,
    TranscriptAndProtein,
    PromoterReporter,
    Activity,
    NotAGeneProduct,
    Unspecified,
}

/// One reading of one passage, as the model returns it.
///
/// Every field is required by the schema, including the ones that only matter
/// on a refusal, so a reading cannot be silently incomplete.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawProposal {
    /// The model's own verdict. False is a correct and common answer.
    pub supports_effect_size: bool,
    /// The noun that was administered or applied, verbatim. Empty on a refusal.
    pub agent: String,
    /// Whether that agent is a compound, as opposed to a genetic perturbation,
    /// a control, a receptor-class stimulation or a disease model.
    pub agent_is_a_compound: bool,
    /// The noun that was read out, verbatim. Empty on a refusal.
    pub measured_entity: String,
    /// Whether that is the candidate gene's transcript, protein or activity.
    pub measured_entity_is_the_gene_product: bool,
    pub magnitude: Option<f64>,
    pub magnitude_kind: MagnitudeKind,
    pub direction: ProposedDirection,
    pub measurand: ProposedMeasurand,
    /// A span copied character-for-character from the passage. Checked.
    pub quote: String,
    /// Which rule decided, when `supports_effect_size` is false.
    pub rejection_reason: String,
}

/// The JSON Schema the response is constrained to.
///
/// Structured outputs reject numerical and string constraints, so the bounds
/// that matter are enforced in `verify` rather than declared here.
fn response_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": [
            "supports_effect_size", "agent", "agent_is_a_compound",
            "measured_entity", "measured_entity_is_the_gene_product",
            "magnitude", "magnitude_kind", "direction", "measurand",
            "quote", "rejection_reason"
        ],
        "properties": {
            "supports_effect_size": { "type": "boolean" },
            "agent": { "type": "string" },
            "agent_is_a_compound": { "type": "boolean" },
            "measured_entity": { "type": "string" },
            "measured_entity_is_the_gene_product": { "type": "boolean" },
            "magnitude": { "anyOf": [{ "type": "number" }, { "type": "null" }] },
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
            "quote": { "type": "string" },
            "rejection_reason": { "type": "string" }
        }
    })
}

/// The task definition.
///
/// Written against `D-041`'s five error classes rather than against the idea of
/// extraction, and it names no gene, compound or paper, so it is the same
/// prompt for the gold set and for production. The gold set is a fixed target
/// (`bench/extract/effect_size_gold.yaml`); a prompt tuned on its rows would
/// stop measuring anything.
pub const SYSTEM_PROMPT: &str = r#"You read biomedical article text and extract compound-on-gene effect sizes for a drug-repurposing pipeline.

You are given one passage from one article and one candidate pair: a chemical mention and a gene mention that an automated tagger found near each other. Decide whether the passage states, as this article's own measured result, by how much that chemical changed that gene's product.

Six rules decide almost every case.

1. Name the roles before you read the number. The AGENT is what was administered or applied; the MEASURED ENTITY is what was read out. A tagger cannot tell them apart. "AngII increased muscle triglyceride by 78%" pairs a chemical and a gene in which the gene is the agent and the chemical is not the measured entity at all.

2. The number must belong to THIS agent. Passages often apply two agents, or report a magnitude for one and its reversal by another. If the magnitude belongs to a different agent than the candidate chemical, this pair has no effect size, even when both appear in the sentence.

3. A magnitude is not always an effect size. A residual level ("restored to 83% of control", "increased to 40% of the control value") says where something ended, not how far it moved. A dose, a concentration, an n, a p-value, a dispersion statistic, a time course and a percentage of subjects are not effect sizes either.

4. The measured entity must be this gene's own product. A muscle mass, a current amplitude, a channel open probability, a cell count, a tumour volume and a serum metabolite are not the gene's transcript, protein or activity, however tightly the article links them.

5. The agent must be a compound. A scrambled-siRNA or vehicle control, a genetic knockout or knockdown, a receptor-class stimulation such as "beta-adrenergic", a diet and a disease model are not compounds.

6. State the measurand from what the sentence says was measured, never from a nearby word. Transcript, protein, both, a promoter-reporter construct, or catalytic activity. A sentence can report several measurands for the same compound and gene and be right about all of them, so if this sentence does not say which, answer "unspecified" — that is an honest reading and not a failure.

Quote exactly. `quote` must be a span copied character-for-character from the passage you were given, long enough to contain the agent, the measured entity and the number. It is checked against the article by exact match after whitespace normalisation. Do not paraphrase, correct typography, translate symbols or join text across an ellipsis.

Refusing is a correct and valuable answer, and it is the right answer more often than not. When the passage supports no effect size for this pair, set supports_effect_size to false, leave agent and measured_entity empty, set magnitude to null with magnitude_kind "none", and name in rejection_reason which rule above decided it."#;

/// What the model is asked about: one passage, one candidate pair.
#[derive(Debug, Clone)]
pub struct ExtractionRequest<'a> {
    pub pmid: u32,
    /// The section the passage sits in, as the article labels it.
    pub section: &'a str,
    /// The passage text. The whole passage rather than the sentence, because
    /// rule 2 cannot be applied without the surrounding experiment.
    pub passage: &'a str,
    /// The chemical mention the tagger found, verbatim.
    pub chemical: &'a str,
    /// The gene mention the tagger found, verbatim.
    pub gene: &'a str,
}

impl ExtractionRequest<'_> {
    fn user_message(&self) -> String {
        format!(
            "PMID: {}\nSection: {}\nCandidate chemical mention: {}\nCandidate gene mention: {}\n\nPassage:\n{}",
            self.pmid, self.section, self.chemical, self.gene, self.passage
        )
    }

    fn body(&self) -> serde_json::Value {
        json!({
            "model": MODEL,
            "max_tokens": MAX_TOKENS,
            "system": SYSTEM_PROMPT,
            "fallbacks": "default",
            "output_config": {
                "effort": EFFORT,
                "format": { "type": "json_schema", "schema": response_schema() }
            },
            "messages": [{ "role": "user", "content": self.user_message() }]
        })
    }
}

/// Only the response fields this client reads. A model response carries more,
/// and parsing only what is used keeps a new field from breaking a run.
#[derive(Debug, Deserialize)]
struct MessageResponse {
    #[serde(default)]
    content: Vec<ContentBlock>,
    #[serde(default)]
    stop_reason: Option<String>,
    #[serde(default)]
    stop_details: Option<StopDetails>,
}

#[derive(Debug, Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
}

#[derive(Debug, Deserialize)]
struct StopDetails {
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    explanation: Option<String>,
}

/// Read the credential from the environment.
///
/// Never logged, never cached, never part of a cache key.
pub fn api_key_from_env() -> Result<String, ModelError> {
    match std::env::var("ANTHROPIC_API_KEY") {
        Ok(k) if !k.trim().is_empty() => Ok(k),
        _ => Err(ModelError::NoApiKey),
    }
}

/// The cache key for one extraction.
///
/// The key is the **request body**, not the passage: the prompt, the model, the
/// effort and the schema all decide the answer, so a change to any of them has
/// to miss the cache. Invariant 4 with the query being the whole question.
fn cache_key(body: &serde_json::Value) -> CacheKey {
    CacheKey::today(
        DbSource::Other("anthropic-extraction".into()),
        body.to_string(),
    )
}

/// Ask the model to read one passage.
///
/// Cached by request body and date, so re-scoring a gold set costs nothing and
/// a run months later reports the date it actually asked.
///
/// `api_key` is optional because a reading already in the cache **is** the
/// answer: changing the scorer and re-reading a run must not need a
/// credential, for the same reason `--dry-run` does not. The credential is
/// required only on a miss, and a miss is where the money is spent.
pub async fn extract(
    fetcher: &Fetcher,
    api_key: Option<&str>,
    request: &ExtractionRequest<'_>,
) -> Result<(RawProposal, CachedResponse), ModelError> {
    let body = request.body();
    let key = cache_key(&body);

    if let Ok(Some(hit)) = fetcher.cache().get(&key) {
        return Ok((parse_response(&hit.body)?, hit));
    }

    let api_key = api_key.ok_or(ModelError::NoApiKey)?;
    let headers = [
        ("x-api-key", api_key.to_string()),
        ("anthropic-version", API_VERSION.to_string()),
        ("anthropic-beta", FALLBACK_BETA.to_string()),
    ];
    let response = fetcher
        .post_json_with_headers(&key, ENDPOINT, &body.to_string(), &headers)
        .await?;
    let proposal = parse_response(&response.body)?;
    Ok((proposal, response))
}

/// Separate from [`extract`] so the response contract is testable without a
/// network or a credential.
pub fn parse_response(body: &str) -> Result<RawProposal, ModelError> {
    let parsed: MessageResponse =
        serde_json::from_str(body).map_err(|e| ModelError::Unparseable {
            reason: format!("response envelope: {e}"),
        })?;

    // Checked before the content, because a refusal and a truncation both
    // carry content that looks like an answer and is not one.
    match parsed.stop_reason.as_deref() {
        Some("refusal") => {
            let d = parsed.stop_details.unwrap_or(StopDetails {
                category: None,
                explanation: None,
            });
            return Err(ModelError::Refused {
                category: d.category.unwrap_or_else(|| "unstated".into()),
                explanation: d.explanation.unwrap_or_else(|| "none given".into()),
            });
        }
        Some("max_tokens") => {
            return Err(ModelError::Truncated {
                max_tokens: MAX_TOKENS,
            });
        }
        _ => {}
    }

    // Thinking blocks come back alongside text and carry no answer, so the
    // text blocks are concatenated rather than indexed into.
    let text: String = parsed
        .content
        .iter()
        .filter(|b| b.kind == "text")
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join("");
    if text.trim().is_empty() {
        return Err(ModelError::NoTextBlock);
    }

    serde_json::from_str(text.trim()).map_err(|e| ModelError::Unparseable {
        reason: format!("proposal: {e}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope(stop_reason: &str, text: &str) -> String {
        json!({
            "id": "msg_test",
            "type": "message",
            "role": "assistant",
            "model": MODEL,
            "stop_reason": stop_reason,
            "content": [
                { "type": "thinking", "thinking": "" },
                { "type": "text", "text": text }
            ]
        })
        .to_string()
    }

    const USABLE: &str = r#"{
        "supports_effect_size": true,
        "agent": "nabumetone",
        "agent_is_a_compound": true,
        "measured_entity": "utrophin protein",
        "measured_entity_is_the_gene_product": true,
        "magnitude": 1.2,
        "magnitude_kind": "fold",
        "direction": "increase",
        "measurand": "protein",
        "quote": "nabumetone treatment resulted in a 1.2-fold increase in utrophin protein",
        "rejection_reason": ""
    }"#;

    #[test]
    fn a_proposal_round_trips_through_the_response_envelope() {
        let p = parse_response(&envelope("end_turn", USABLE)).expect("should parse");
        assert!(p.supports_effect_size);
        assert_eq!(p.agent, "nabumetone");
        assert_eq!(p.magnitude, Some(1.2));
        assert_eq!(p.magnitude_kind, MagnitudeKind::Fold);
        assert_eq!(p.measurand, ProposedMeasurand::Protein);
        assert!(p.magnitude_kind.is_a_change());
    }

    #[test]
    fn a_refusal_is_not_an_empty_reading() {
        // The distinction `ModelError::Refused` exists for: a declined request
        // must never be reported as "this passage supports no effect size".
        let body = json!({
            "stop_reason": "refusal",
            "stop_details": { "type": "refusal", "category": "bio", "explanation": "declined" },
            "content": []
        })
        .to_string();
        match parse_response(&body) {
            Err(ModelError::Refused {
                category,
                explanation,
            }) => {
                assert_eq!(category, "bio");
                assert_eq!(explanation, "declined");
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn a_truncated_response_is_an_error_and_not_a_partial_reading() {
        // The content block holds valid-looking JSON; the stop reason is what
        // says it is not an answer. Checking content first would accept it.
        let body = envelope("max_tokens", USABLE);
        assert!(matches!(
            parse_response(&body),
            Err(ModelError::Truncated { .. })
        ));
    }

    #[test]
    fn a_residual_level_is_not_a_change() {
        assert!(!MagnitudeKind::ResidualLevel.is_a_change());
        assert!(!MagnitudeKind::NotAMagnitudeOfChange.is_a_change());
        assert!(!MagnitudeKind::None.is_a_change());
        assert!(MagnitudeKind::Fold.is_a_change());
        assert!(MagnitudeKind::PercentChange.is_a_change());
    }

    #[test]
    fn the_cache_key_is_the_whole_request_and_never_the_credential() {
        let a = ExtractionRequest {
            pmid: 22028826,
            section: "results",
            passage: "nabumetone treatment resulted in a 1.2-fold increase",
            chemical: "nabumetone",
            gene: "utrophin",
        };
        let mut b = a.clone();
        b.gene = "dystrophin";
        let ka = cache_key(&a.body());
        let kb = cache_key(&b.body());
        assert_ne!(
            ka.relative_path(),
            kb.relative_path(),
            "a different question must not hit the same cache entry"
        );
        // The prompt, the model and the effort are all part of the key, so
        // editing any of them invalidates every cached reading rather than
        // mixing two prompts into one measurement. Compared against a fragment
        // because the key holds the JSON-escaped body, not the raw constant.
        assert!(ka.query.contains("The AGENT is what was administered"));
        assert!(ka.query.contains(MODEL));
        assert!(ka.query.contains(EFFORT));
        assert!(!ka.query.contains("x-api-key"));
    }

    #[test]
    fn the_schema_requires_every_field_it_declares() {
        let s = response_schema();
        let required: Vec<&str> = s["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        let declared: Vec<&str> = s["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(|k| k.as_str())
            .collect();
        for d in &declared {
            assert!(required.contains(d), "{d} is declared but not required");
        }
        assert_eq!(required.len(), declared.len());
        assert_eq!(s["additionalProperties"], serde_json::Value::Bool(false));
    }
}
