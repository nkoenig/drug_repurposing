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

use chrono::NaiveDate;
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

pub(crate) const ENDPOINT: &str = "https://api.anthropic.com/v1/messages";

/// Explicit because Claude Opus 5.5 defaults to `medium`, and this task is a
/// judgement about experimental structure rather than a lookup.
pub(crate) const EFFORT: &str = "high";

/// Comfortably above the schema's output. Adaptive thinking is always on for
/// this model and its tokens count against this ceiling, so the headroom is
/// sized for the reasoning rather than the JSON. A truncated response is an
/// error here, not a partial answer, so headroom is the cheap side of the trade.
pub const MAX_TOKENS: u32 = 16_000;

/// Server-side fallback on a policy decline, so a refusal on one passage does
/// not end a 40-row measurement run.
pub(crate) const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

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
    /// No credential for a provider other than Anthropic (`D-081`).
    #[error("{env} is not set; reading with {provider} needs it")]
    NoKeyFor { provider: String, env: String },
    /// A command-line reader that cannot run here (`D-081`).
    #[error("{provider} cannot read here: {why}")]
    ToolUnavailable { provider: String, why: String },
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
    /// The biological system the measurement was made in: cell line, primary
    /// cell, tissue or organism, verbatim. Empty on a refusal.
    ///
    /// Required because [`dr_core::evidence::MeasuredEffect`] requires a
    /// context and will not take a section label or a paraphrase in its place.
    pub system: String,
    /// Which experiment inside `system` produced the number: dose or
    /// concentration, duration, and the molecular form or panel where the
    /// passage distinguishes them (`D-048`).
    ///
    /// Empty is a legitimate answer — a passage often states a magnitude
    /// without its conditions — and maps to
    /// [`dr_core::evidence::ExperimentalCondition::Unstated`].
    pub condition: String,
    /// A span copied character-for-character from the passage. Checked.
    pub quote: String,
    /// Which rule decided, when `supports_effect_size` is false.
    pub rejection_reason: String,
}

/// The JSON Schema the response is constrained to.
///
/// Structured outputs reject numerical and string constraints, so the bounds
/// that matter are enforced in `verify` rather than declared here.
pub(crate) fn response_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": [
            "supports_effect_size", "agent", "agent_is_a_compound",
            "measured_entity", "measured_entity_is_the_gene_product",
            "magnitude", "magnitude_kind", "direction", "measurand",
            "system", "condition", "quote", "rejection_reason"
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
            "system": { "type": "string" },
            "condition": { "type": "string" },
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

Seven rules decide almost every case.

1. Name the roles before you read the number. The AGENT is what was administered or applied; the MEASURED ENTITY is what was read out. A tagger cannot tell them apart. "AngII increased muscle triglyceride by 78%" pairs a chemical and a gene in which the gene is the agent and the chemical is not the measured entity at all.

2. The number must belong to THIS agent. Passages often apply two agents, or report a magnitude for one and its reversal by another. If the magnitude belongs to a different agent than the candidate chemical, this pair has no effect size, even when both appear in the sentence.

3. A magnitude is not always an effect size. A residual level ("restored to 83% of control", "increased to 40% of the control value") says where something ended, not how far it moved. A dose, a concentration, an n, a p-value, a dispersion statistic, a time course and a percentage of subjects are not effect sizes either.

4. The measured entity must be this gene's own product. A muscle mass, a current amplitude, a channel open probability, a cell count, a tumour volume and a serum metabolite are not the gene's transcript, protein or activity, however tightly the article links them.

5. The agent must be a compound. A scrambled-siRNA or vehicle control, a genetic knockout or knockdown, a receptor-class stimulation such as "beta-adrenergic", a diet and a disease model are not compounds.

6. State the measurand from what the sentence says was measured, never from a nearby word. Transcript, protein, both, a promoter-reporter construct, or catalytic activity. A sentence can report several measurands for the same compound and gene and be right about all of them, so if this sentence does not say which, answer "unspecified" — that is an honest reading and not a failure.

7. Name the system and the experiment separately. `system` is where the measurement was made: the cell line, primary cell, tissue or organism. `condition` is which experiment inside it produced this number: dose or concentration, duration, and the molecular form or panel where the passage distinguishes them. One passage can report the same compound and gene twice under two conditions and be right both times -- total versus phosphorylated protein at one dose, or two doses of one compound -- so a number without its condition is ambiguous between two true values. If the passage states no condition, leave `condition` empty; that is an honest reading. `system` is not optional in the same way: if the passage does not say where the measurement was made, this pair has no usable effect size, so refuse.

Quote exactly. `quote` must be a span copied character-for-character from the passage you were given, long enough to contain the agent, the measured entity and the number. It is checked against the article by exact match after whitespace normalisation. Do not paraphrase, correct typography, translate symbols or join text across an ellipsis.

Refusing is a correct and valuable answer, and it is the right answer more often than not. When the passage supports no effect size for this pair, set supports_effect_size to false, leave agent, measured_entity, system and condition empty, set magnitude to null with magnitude_kind "none", and name in rejection_reason which rule above decided it."#;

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
    pub(crate) fn user_message(&self) -> String {
        format!(
            "PMID: {}\nSection: {}\nCandidate chemical mention: {}\nCandidate gene mention: {}\n\nPassage:\n{}",
            self.pmid, self.section, self.chemical, self.gene, self.passage
        )
    }

    #[cfg(test)]
    pub(crate) fn body(&self) -> serde_json::Value {
        self.body_for(MODEL)
    }

    /// The request for `model`. For [`MODEL`] it is byte-identical to the
    /// request every cached reading was keyed on, so choosing the scored
    /// model explicitly still finds them.
    pub(crate) fn body_for(&self, model: &str) -> serde_json::Value {
        json!({
            "model": model,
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
    api_key_from(std::env::var("ANTHROPIC_API_KEY").ok())
}

/// A blank value is no credential.
fn api_key_from(value: Option<String>) -> Result<String, ModelError> {
    match value {
        Some(k) if !k.trim().is_empty() => Ok(k),
        _ => Err(ModelError::NoApiKey),
    }
}

/// The cache key for one extraction.
///
/// The key is the **request body**, not the passage: the prompt, the model, the
/// effort and the schema all decide the answer, so a change to any of them has
/// to miss the cache. Invariant 4 with the query being the whole question.
///
/// `as_of` names the date to read, and defaults to today. It exists because the
/// date is part of the key and a reading is **immutable**: the same prompt, the
/// same passage and the same model gave that answer, and no later date makes it
/// a different answer. Without this, a measured run stopped being re-scoreable
/// the moment the clock passed midnight — which is what had happened to the
/// 40-row `D-045` run by the time anyone re-read it (`D-048`).
///
/// This is not `D-029`'s rejected stale-cache fallback. Nothing is served from
/// another date unless a caller names that date; a miss is still a miss, and
/// the provenance still carries the date the question was actually asked.
pub(crate) fn cache_key(body: &serde_json::Value, as_of: Option<NaiveDate>) -> CacheKey {
    let source = DbSource::Other("anthropic-extraction".into());
    match as_of {
        Some(d) => CacheKey::new(source, body.to_string(), d),
        None => CacheKey::today(source, body.to_string()),
    }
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
    extract_as_of(fetcher, api_key, request, None).await
}

/// [`extract`], reading a named cache date rather than today.
///
/// A cache miss still writes under today's date, so re-scoring an old run never
/// back-dates a new reading.
pub async fn extract_as_of(
    fetcher: &Fetcher,
    api_key: Option<&str>,
    request: &ExtractionRequest<'_>,
    as_of: Option<NaiveDate>,
) -> Result<(RawProposal, CachedResponse), ModelError> {
    extract_at(fetcher, ENDPOINT, api_key, request, as_of).await
}

/// [`extract_as_of`] with another Claude model. A reading from any model
/// other than [`MODEL`] is unmeasured until the gold set is scored with it
/// (`D-081`); `dr_layer2::extract::ReadingTrust` is what says so.
pub async fn extract_with_model(
    fetcher: &Fetcher,
    model: &str,
    api_key: Option<&str>,
    request: &ExtractionRequest<'_>,
    as_of: Option<NaiveDate>,
) -> Result<(RawProposal, CachedResponse), ModelError> {
    extract_model_at(fetcher, ENDPOINT, model, api_key, request, as_of).await
}

/// [`extract_as_of`], sending a miss to `endpoint`.
async fn extract_at(
    fetcher: &Fetcher,
    endpoint: &str,
    api_key: Option<&str>,
    request: &ExtractionRequest<'_>,
    as_of: Option<NaiveDate>,
) -> Result<(RawProposal, CachedResponse), ModelError> {
    extract_model_at(fetcher, endpoint, MODEL, api_key, request, as_of).await
}

async fn extract_model_at(
    fetcher: &Fetcher,
    endpoint: &str,
    model: &str,
    api_key: Option<&str>,
    request: &ExtractionRequest<'_>,
    as_of: Option<NaiveDate>,
) -> Result<(RawProposal, CachedResponse), ModelError> {
    let body = request.body_for(model);
    // Two keys, and the difference is invariant 4. The read may be directed at
    // an earlier date, because a reading is immutable. The write never is: a
    // question asked today is recorded as asked today, so `--as-of` can never
    // back-date a fresh answer into a run it was not part of.
    let read_key = cache_key(&body, as_of);
    let write_key = cache_key(&body, None);

    if let Ok(Some(hit)) = fetcher.cache().get(&read_key) {
        return Ok((parse_response(&hit.body)?, hit));
    }
    if as_of.is_some()
        && let Ok(Some(hit)) = fetcher.cache().get(&write_key)
    {
        return Ok((parse_response(&hit.body)?, hit));
    }

    let api_key = api_key.ok_or(ModelError::NoApiKey)?;
    let headers = [
        ("x-api-key", api_key.to_string()),
        ("anthropic-version", API_VERSION.to_string()),
        ("anthropic-beta", FALLBACK_BETA.to_string()),
    ];
    let response = fetcher
        .post_json_with_headers(&write_key, endpoint, &body.to_string(), &headers)
        .await?;
    let proposal = parse_response(&response.body)?;
    Ok((proposal, response))
}

/// Separate from [`extract`] so the response contract is testable without a
/// network or a credential.
pub fn parse_response(body: &str) -> Result<RawProposal, ModelError> {
    let text = message_text(body)?;
    serde_json::from_str(text.trim()).map_err(|e| ModelError::Unparseable {
        reason: format!("proposal: {e}"),
    })
}

/// The answer text of a Messages API response, after refusing a refusal and a
/// truncation. Shared by every reader that asks for structured output.
pub(crate) fn message_text(body: &str) -> Result<String, ModelError> {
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
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cache;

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

    const PASSAGE_FOR_KEY: &str =
        "In Figure 5B-C, nabumetone treatment resulted in a 1.2-fold increase in utrophin protein.";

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
        "system": "mdx mouse primary myoblasts",
        "condition": "1 nM nabumetone, 24 h, total protein (Figure 1 b)",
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
        // `D-048`: the system and the experiment are separate answers, because
        // one passage can report this pair twice under two conditions and be
        // right both times.
        assert_eq!(p.system, "mdx mouse primary myoblasts");
        assert_eq!(
            p.condition,
            "1 nM nabumetone, 24 h, total protein (Figure 1 b)"
        );
    }

    /// A reading is immutable, so a run stays re-scoreable after its own day.
    ///
    /// The defect this covers (`D-048`): the cache key carries the date, so the
    /// 40-row `D-045` run became unreachable at midnight and `extract score`
    /// reported every row "not attempted" while the readings sat on disk. The
    /// claim in `CLAUDE.md` that re-scoring is free was true only on the day of
    /// the run.
    #[tokio::test]
    async fn a_dated_run_can_be_rescored_and_a_fresh_answer_is_never_backdated() {
        let (_tmp, dir) = crate::test_support::scratch("anthropic");
        let cache = Cache::new(&dir);

        let request = ExtractionRequest {
            pmid: 22028826,
            section: "RESULTS",
            passage: PASSAGE_FOR_KEY,
            chemical: "nabumetone",
            gene: "UTRN",
        };
        let body = request.body();
        let then = NaiveDate::from_ymd_opt(2026, 11, 4).unwrap();
        cache
            .put(&cache_key(&body, Some(then)), &envelope("end_turn", USABLE))
            .unwrap();

        let fetcher = Fetcher::new(cache).unwrap();

        // Today's key does not see it, which is the behaviour that broke the
        // re-score. No credential, so a miss is an error rather than a request.
        assert!(matches!(
            extract(&fetcher, None, &request).await,
            Err(ModelError::NoApiKey)
        ));

        // Naming the date reads it, with no credential and no request.
        let (p, hit) = extract_as_of(&fetcher, None, &request, Some(then))
            .await
            .expect("the reading cached on that date is the answer");
        assert_eq!(p.agent, "nabumetone");
        assert!(hit.from_cache);

        // And the date travels with the claim: invariant 4 is why the write
        // key is always today, so `--as-of` cannot back-date a new answer.
        assert_ne!(cache_key(&body, Some(then)), cache_key(&body, None));
    }

    /// Both new fields are required by the schema, so a response that omits
    /// them is a protocol error and not a reading with blanks in it.
    #[test]
    fn a_response_without_the_system_and_condition_does_not_parse() {
        let missing = USABLE
            .replace("\"system\": \"mdx mouse primary myoblasts\",", "")
            .replace(
                "\"condition\": \"1 nM nabumetone, 24 h, total protein (Figure 1 b)\",",
                "",
            );
        assert!(parse_response(&envelope("end_turn", &missing)).is_err());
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
        let ka = cache_key(&a.body(), None);
        let kb = cache_key(&b.body(), None);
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

    use crate::test_support::{Seeded, fixture, serve};

    #[test]
    fn a_blank_credential_is_no_credential() {
        assert!(matches!(api_key_from(None), Err(ModelError::NoApiKey)));
        assert!(matches!(
            api_key_from(Some("  \n".into())),
            Err(ModelError::NoApiKey)
        ));
        assert_eq!(
            api_key_from(Some("sk-test-not-a-key".into())).unwrap(),
            "sk-test-not-a-key"
        );
        // Whatever this machine has set, the reader agrees with the rule.
        let set = std::env::var("ANTHROPIC_API_KEY").is_ok_and(|k| !k.trim().is_empty());
        assert_eq!(api_key_from_env().is_ok(), set);
        assert!(
            ModelError::NoApiKey
                .to_string()
                .contains("ANTHROPIC_API_KEY")
        );
    }

    fn nabumetone_request() -> ExtractionRequest<'static> {
        ExtractionRequest {
            pmid: 22028826,
            section: "RESULTS",
            passage: PASSAGE_FOR_KEY,
            chemical: "nabumetone",
            gene: "UTRN",
        }
    }

    #[tokio::test]
    async fn a_named_date_with_no_reading_falls_back_to_todays() {
        // A reading made today is the answer for a re-score that names an
        // earlier date and finds nothing there.
        let s = Seeded::new("anthropic-as-of-today");
        let request = nabumetone_request();
        s.put(
            &cache_key(&request.body(), None),
            &fixture("anthropic_message_nabumetone_utrn.json"),
        );
        let then = NaiveDate::from_ymd_opt(2026, 11, 4).unwrap();
        let (p, hit) = extract_as_of(&s.fetcher, None, &request, Some(then))
            .await
            .unwrap();
        assert!(hit.from_cache);
        assert_eq!(p.system, "C2C12 cells");
        assert_eq!(s.fetcher.traffic().live_fetches, 0);
    }

    #[tokio::test]
    async fn a_miss_is_sent_with_the_credential_in_a_header_and_cached_without_it() {
        // The response served is a real one, cached by `extract score` on
        // 2026-11-06 for this pair.
        let (root, seen) = serve(vec![(
            "200 OK",
            "Content-Type: application/json\r\n",
            fixture("anthropic_message_nabumetone_utrn.json"),
        )])
        .await;
        let s = Seeded::new("anthropic-live");
        let request = nabumetone_request();
        let endpoint = format!("{root}/v1/messages");
        let (p, resp) = extract_at(
            &s.fetcher,
            &endpoint,
            Some("sk-test-not-a-key"),
            &request,
            None,
        )
        .await
        .unwrap();
        assert!(!resp.from_cache);
        assert!(p.supports_effect_size);
        assert_eq!(p.magnitude, Some(1.2));
        assert_eq!(p.measurand, ProposedMeasurand::Protein);
        assert_eq!(p.condition, "4 days");

        let sent = seen.requests()[0].to_ascii_lowercase();
        assert!(sent.starts_with("post /v1/messages"), "{sent}");
        assert!(sent.contains("x-api-key: sk-test-not-a-key"), "{sent}");
        assert!(
            sent.contains(&format!("anthropic-version: {API_VERSION}")),
            "{sent}"
        );
        assert!(
            sent.contains(&format!("anthropic-beta: {FALLBACK_BETA}")),
            "{sent}"
        );
        assert!(sent.contains(&format!("\"model\":\"{MODEL}\"")), "{sent}");

        let cached = s
            .cache
            .get(&cache_key(&request.body(), None))
            .unwrap()
            .expect("cached under today's key");
        assert!(!cached.body.contains("sk-test"));
        assert!(
            !cache_key(&request.body(), None).query.contains("sk-test"),
            "the credential is never part of the key"
        );

        // Asked again, it is answered from the cache with no credential.
        let (again, hit) = extract_at(&s.fetcher, &endpoint, None, &request, None)
            .await
            .unwrap();
        assert!(hit.from_cache);
        assert_eq!(again, p);
        assert_eq!(seen.hits(), 1);
    }

    #[tokio::test]
    async fn a_failed_request_is_a_fetch_error_and_nothing_is_cached() {
        let (root, _) = serve(vec![(
            "529 Overloaded",
            "",
            r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#.into(),
        )])
        .await;
        let s = Seeded::new("anthropic-529");
        let request = nabumetone_request();
        let err = extract_at(
            &s.fetcher,
            &format!("{root}/v1/messages"),
            Some("sk-test-not-a-key"),
            &request,
            None,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(
                err,
                ModelError::Fetch(FetchError::Status { status: 529, .. })
            ),
            "{err}"
        );
        assert!(
            s.cache
                .get(&cache_key(&request.body(), None))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_body_that_is_not_a_message_is_unparseable_at_the_envelope() {
        match parse_response("<html>502 Bad Gateway</html>") {
            Err(ModelError::Unparseable { reason }) => {
                assert!(reason.starts_with("response envelope"), "{reason}")
            }
            other => panic!("expected Unparseable, got {other:?}"),
        }
    }

    #[test]
    fn a_message_with_only_thinking_carries_no_reading() {
        let body = json!({
            "stop_reason": "end_turn",
            "content": [{ "type": "thinking", "thinking": "..." }]
        })
        .to_string();
        assert!(matches!(
            parse_response(&body),
            Err(ModelError::NoTextBlock)
        ));
    }

    #[test]
    fn a_refusal_without_details_says_so_rather_than_inventing_them() {
        let body = json!({ "stop_reason": "refusal", "content": [] }).to_string();
        match parse_response(&body) {
            Err(ModelError::Refused {
                category,
                explanation,
            }) => {
                assert_eq!(category, "unstated");
                assert_eq!(explanation, "none given");
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
}
