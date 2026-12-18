//! OpenFDA SPL Drug Label client (`https://api.fda.gov/drug/label.json`).
//!
//! Used by Layer 3's label-based direction check (`ARCHITECTURE.md` §5):
//!
//! - Regulatory drug labels (`boxed_warning`, `contraindications`,
//!   `warnings_and_cautions`, `warnings`, `precautions`, `adverse_reactions`)
//!   establish causal drug-induced phenotypes by regulation (the upstream
//!   corpus of OnSIDES), whereas raw FAERS spontaneous reports confound a
//!   drug's own indications with adverse reactions.
//! - **The section names are the API's, not SPL's prose names** (`OQ-19`).
//!   This module declared `warnings_and_precautions` for a year; openFDA calls
//!   that section `warnings_and_cautions`, so the field deserialized empty on
//!   every modern label and the scan read a vector that was always empty.
//!   Measured over 5,902 cached label records: `warnings_and_precautions`
//!   present on **0**, `warnings_and_cautions` on **2,301 (39.0%)**, and
//!   **1,472 (24.9%)** carrying a seizure or myopathy keyword that the old
//!   field list could not see. A field here is only as real as the key the
//!   API actually sends.
//! - Crucially, this module **never** searches `indications_and_usage` when
//!   checking whether a drug *causes* a phenotype, preventing the classic
//!   pharmacovigilance trap where an anti-epileptic's indication text mentions
//!   "seizures" and gets falsely vetoed.

use crate::cache::CacheKey;
use crate::http::{FetchError, Fetcher};
use dr_core::compound::{ApprovalPathway, CompoundAccession, RegulatoryStatus};
use dr_core::provenance::{DbSource, Provenance};
use serde::{Deserialize, Serialize};

pub const API_ROOT: &str = "https://api.fda.gov/drug/label.json";

#[derive(Debug, thiserror::Error)]
pub enum OpenFdaError {
    #[error("HTTP error querying OpenFDA: {0}")]
    Http(#[from] FetchError),
    #[error("malformed OpenFDA JSON: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenFdaBlock {
    #[serde(default)]
    pub generic_name: Vec<String>,
    #[serde(default)]
    pub brand_name: Vec<String>,
    #[serde(default)]
    pub substance_name: Vec<String>,
    #[serde(default)]
    pub rxcui: Vec<String>,
    /// FDA Unique Ingredient Identifier. Present on 1,678 of the 1,705 cached
    /// labels that carry results, which makes it the best available substance
    /// identity (`D-036`).
    #[serde(default)]
    pub unii: Vec<String>,
    /// `NDA…`, `ANDA…`, `BLA…`, or a monograph reference like `M005` /
    /// `part331`. **Present on only 1,276 of 1,705** — its absence is a fact
    /// about the product, not a gap in the payload, and is what distinguishes
    /// an approved drug from a lawfully marketed homeopathic preparation.
    #[serde(default)]
    pub application_number: Vec<String>,
}

/// One FDA SPL drug label record from `/drug/label.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenFdaLabel {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub set_id: Option<String>,
    #[serde(default)]
    pub openfda: OpenFdaBlock,
    #[serde(default)]
    pub boxed_warning: Vec<String>,
    #[serde(default)]
    pub boxed_warning_table: Vec<String>,
    #[serde(default)]
    pub contraindications: Vec<String>,
    /// The PLR-format warnings section. The openFDA key is
    /// `warnings_and_cautions`; `warnings_and_precautions`, which this struct
    /// declared until `OQ-19`, is not a key openFDA sends (0 of 5,902 cached
    /// records) and scanning it read an always-empty vector.
    #[serde(default)]
    pub warnings_and_cautions: Vec<String>,
    #[serde(default)]
    pub warnings_and_cautions_table: Vec<String>,
    /// The pre-PLR warnings section. Present on 57.6% of cached records, so
    /// both formats have to be read; neither supersedes the other in practice.
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub warnings_table: Vec<String>,
    /// Pre-PLR labels split hazards across WARNINGS and PRECAUTIONS. The
    /// second is not a weaker claim, it is the other half of the same one:
    /// `precautions` alone hides a hazard keyword on 371 cached records.
    #[serde(default)]
    pub precautions: Vec<String>,
    #[serde(default)]
    pub precautions_table: Vec<String>,
    #[serde(default)]
    pub general_precautions: Vec<String>,
    #[serde(default)]
    pub general_precautions_table: Vec<String>,
    /// Occupational handling (cytotoxics, mostly). Scanned, but reported as
    /// its own section: a hazard to the person preparing a dose is a different
    /// claim from a hazard to the patient taking it, and a reader of a Slot 4
    /// verdict has to be able to tell which one matched.
    #[serde(default)]
    pub safe_handling_warning: Vec<String>,
    #[serde(default)]
    pub adverse_reactions: Vec<String>,
    #[serde(default)]
    pub adverse_reactions_table: Vec<String>,
    /// **Never scanned for a causal hazard.** See the module doc.
    #[serde(default)]
    pub indications_and_usage: Vec<String>,
    /// Section 12.3. Present on 658 of 1,371 distinct cached labels on
    /// 2026-12-12; older labels put the same text in the next field.
    #[serde(default)]
    pub pharmacokinetics: Vec<String>,
    #[serde(default)]
    pub clinical_pharmacology: Vec<String>,
    /// Section 11, where a label states its ingredient's molecular weight.
    #[serde(default)]
    pub description: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct OpenFdaEnvelope {
    #[serde(default)]
    results: Vec<OpenFdaLabel>,
}

/// Which regulatory label section matched a hazard keyword.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelSection {
    BoxedWarning,
    Contraindications,
    /// PLR format: `warnings_and_cautions`.
    WarningsAndCautions,
    /// Pre-PLR format: `warnings`.
    Warnings,
    /// Pre-PLR format: `precautions` / `general_precautions`.
    Precautions,
    SafeHandlingWarning,
    AdverseReactions,
}

impl LabelSection {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BoxedWarning => "boxed_warning",
            Self::Contraindications => "contraindications",
            Self::WarningsAndCautions => "warnings_and_cautions",
            Self::Warnings => "warnings",
            Self::Precautions => "precautions",
            Self::SafeHandlingWarning => "safe_handling_warning",
            Self::AdverseReactions => "adverse_reactions",
        }
    }

    /// Whether this section is a **regulatory prohibition** rather than mixed
    /// clinical prose (`OQ-20`, `D-039`).
    ///
    /// A boxed warning and a contraindication state that the drug must not be
    /// used in a situation. The warnings and precautions sections state that
    /// plus management advice, drug interactions and efficacy prose, all inside
    /// the clinical setting the drug is *used in*. The distinction is what
    /// separates the three cases that decided `OQ-20`:
    ///
    /// - **Isoflurane** names malignant hyperthermia in `contraindications` —
    ///   a hazard, and nothing about its indications may explain that away.
    /// - **Clozapine** names seizure in its `boxed_warning` — likewise, and
    ///   this is why the rule is not "the indication mentions it": clozapine's
    ///   own `indications_and_usage` says *"because of the risks of severe
    ///   neutropenia and of seizure associated with its use"*, so an
    ///   indication-overlap rule would have **cleared the project's canonical
    ///   seizure hazard**.
    /// - **Dantrolene** names malignant hyperthermia only in `warnings`, in the
    ///   sentence *"during the management of malignant hyperthermia"*, and in
    ///   its `indications_and_usage`. It is the treatment, not the trigger.
    pub const fn is_regulatory_prohibition(self) -> bool {
        matches!(self, Self::BoxedWarning | Self::Contraindications)
    }
}

/// A match of a phenotype/hazard keyword inside a warning or adverse-reaction section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelWarningMatch {
    pub section: LabelSection,
    pub keyword: String,
    pub excerpt: String,
}

impl OpenFdaLabel {
    /// Primary generic or substance name for display.
    pub fn primary_name(&self) -> &str {
        self.openfda
            .generic_name
            .first()
            .or_else(|| self.openfda.substance_name.first())
            .map(String::as_str)
            .unwrap_or("unknown")
    }

    /// Resolve this label to a compound identity and regulatory standing
    /// (`D-036`, implementing `OQ-15`).
    ///
    /// Costs no network call: the label is already fetched for the Slot 4
    /// direction check, and every field read here came back in that same
    /// response.
    ///
    /// The ordering matters. A monograph reference (`M005`, `part331`) is a
    /// route to *lawful marketing*, not an approval, so it is checked before
    /// the pathway classification and never reported as one. A label with
    /// neither an application number nor a monograph is
    /// `MarketedWithoutApproval` — 429 of the 1,705 cached labels, mostly
    /// homeopathic products, every one of which used to clear Slot 4 exactly
    /// as allopurinol does.
    pub fn regulatory_status(&self, queried_as: &str) -> RegulatoryStatus {
        // A fixed-dose combination's `unii[0]` names one of several
        // ingredients, so it is not this compound's identity.
        // `parse_best_label` already prefers a single-ingredient result; this
        // handles the case where none of the three was one.
        if !self.is_single_ingredient() {
            return RegulatoryStatus::AmbiguousCombination {
                label_name: self.primary_name().to_string(),
                substance_count: self.openfda.substance_name.len().max(1),
            };
        }
        // UNII identifies the substance, RxCUI a clinical drug concept, so
        // UNII first. Exactly one cached label has neither.
        let accession = self
            .openfda
            .unii
            .first()
            .and_then(|u| CompoundAccession::unii(u).ok())
            .or_else(|| {
                self.openfda
                    .rxcui
                    .first()
                    .and_then(|r| CompoundAccession::rxcui(r).ok())
            });
        let Some(accession) = accession else {
            return RegulatoryStatus::Unresolved {
                queried_as: queried_as.to_string(),
            };
        };

        for app in &self.openfda.application_number {
            let upper = app.trim().to_ascii_uppercase();
            if upper.is_empty() {
                continue;
            }
            if ApprovalPathway::is_monograph_reference(&upper) {
                return RegulatoryStatus::MarketedUnderMonograph {
                    reference: app.trim().to_string(),
                    accession,
                };
            }
            if let Some(pathway) = ApprovalPathway::from_application_number(&upper) {
                return RegulatoryStatus::Approved {
                    pathway,
                    application_number: app.trim().to_string(),
                    accession,
                };
            }
        }
        RegulatoryStatus::MarketedWithoutApproval { accession }
    }

    /// True if this label is for a single-ingredient product rather than a fixed-dose combination.
    pub fn is_single_ingredient(&self) -> bool {
        self.openfda.substance_name.len() <= 1
            && !self.primary_name().to_ascii_uppercase().contains(" AND ")
    }

    /// Whether the label's **own indication** names this term.
    ///
    /// Used only to *discount* a hazard found in mixed prose, never to create
    /// one, and never on its own — see
    /// [`LabelSection::is_regulatory_prohibition`] for why the conjunction
    /// matters and what it would otherwise clear.
    pub fn indication_mentions(&self, keyword: &str) -> bool {
        let kw = keyword.trim().to_ascii_lowercase();
        if kw.is_empty() {
            return false;
        }
        self.indications_and_usage
            .iter()
            .any(|s| s.to_ascii_lowercase().contains(&kw))
    }

    /// Scan every warning-bearing section of the label for any of the
    /// case-insensitive `keywords`, optionally including `adverse_reactions`.
    ///
    /// Deliberately **never** scans `indications_and_usage`: that is the one
    /// exclusion this method exists to guarantee, and the reason is in the
    /// module doc.
    ///
    /// Every other `Vec<String>` section on [`OpenFdaLabel`] must appear here.
    /// `crates/sources/tests/every_warning_section_is_read.rs` fails the build
    /// if one is declared and not scanned, which is the defect `OQ-19` was:
    /// a section the struct named, the doc comment promised, and nothing read.
    pub fn find_warning_matches(
        &self,
        keywords: &[&str],
        include_adverse_reactions: bool,
    ) -> Vec<LabelWarningMatch> {
        let mut out = Vec::new();
        let mut sections: Vec<(LabelSection, &[String])> = vec![
            (LabelSection::BoxedWarning, &self.boxed_warning),
            (LabelSection::BoxedWarning, &self.boxed_warning_table),
            (LabelSection::Contraindications, &self.contraindications),
            (
                LabelSection::WarningsAndCautions,
                &self.warnings_and_cautions,
            ),
            (
                LabelSection::WarningsAndCautions,
                &self.warnings_and_cautions_table,
            ),
            (LabelSection::Warnings, &self.warnings),
            (LabelSection::Warnings, &self.warnings_table),
            (LabelSection::Precautions, &self.precautions),
            (LabelSection::Precautions, &self.precautions_table),
            (LabelSection::Precautions, &self.general_precautions),
            (LabelSection::Precautions, &self.general_precautions_table),
            (
                LabelSection::SafeHandlingWarning,
                &self.safe_handling_warning,
            ),
        ];
        if include_adverse_reactions {
            sections.push((LabelSection::AdverseReactions, &self.adverse_reactions));
            sections.push((
                LabelSection::AdverseReactions,
                &self.adverse_reactions_table,
            ));
        }

        for (section, paragraphs) in sections {
            for para in paragraphs {
                let lower = para.to_ascii_lowercase();
                for &kw in keywords {
                    let kw_lower = kw.to_ascii_lowercase();
                    if kw_lower.is_empty() {
                        continue;
                    }
                    if let Some(pos) = find_hazard_mention(&lower, &kw_lower) {
                        let excerpt = excerpt_around(para, pos, kw.len(), 140);
                        out.push(LabelWarningMatch {
                            section,
                            keyword: kw.to_string(),
                            excerpt,
                        });
                        break;
                    }
                }
            }
        }
        out
    }
}

/// First occurrence of `needle` in `haystack` that is not an `anti-` compound.
///
/// `OQ-19`: once `warnings_and_cautions` became readable, the keyword `epilep`
/// started matching **`antiepileptic`** — a drug *class name*, the opposite of
/// a hazard. Measured over the 1,381 cached label records the section fix newly
/// exposes, 19 are this artifact and nothing else.
///
/// Deliberately **not** a word-boundary rule. A boundary test would also reject
/// `leukoencephalopathy`, `dermatomyositis` and `cardiomyopathy`, which are real
/// hazards named by a longer word, so it would trade 19 false hazards for an
/// unknown number of missed ones. `anti` is the only prefix observed to negate.
///
/// Both arguments must already be lowercase.
fn find_hazard_mention(haystack: &str, needle: &str) -> Option<usize> {
    let mut from = 0usize;
    while let Some(rel) = haystack[from..].find(needle) {
        let pos = from + rel;
        let preceded_by_anti =
            haystack[..pos].ends_with("anti") || haystack[..pos].ends_with("anti-");
        if !preceded_by_anti {
            return Some(pos);
        }
        from = pos + needle.len();
    }
    None
}

fn excerpt_around(text: &str, byte_pos: usize, match_len: usize, radius: usize) -> String {
    let start = text
        .char_indices()
        .map(|(i, _)| i)
        .rfind(|&i| i <= byte_pos.saturating_sub(radius))
        .unwrap_or(0);
    let target_end = byte_pos.saturating_add(match_len).saturating_add(radius);
    let end = text
        .char_indices()
        .map(|(i, _)| i)
        .find(|&i| i >= target_end)
        .unwrap_or(text.len());
    // The `*_table` sections are HTML; a report quotes the words. A cut that
    // lands inside a tag is moved out of it first.
    let start = tag_around(text, start).map_or(start, |(_, close)| close);
    let end = tag_around(text, end)
        .map_or(end, |(open, _)| open)
        .max(start);
    let raw = &text[start..end];
    let plain = dr_core::markup::without_tags(raw);
    let matched = &text[byte_pos..(byte_pos + match_len).min(text.len())];
    if plain.contains(matched) {
        plain
    } else {
        // The match was inside a tag. Quote what was matched as it is.
        raw.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// The tag `at` falls strictly inside, as the byte range from its `<` to
/// just past its `>`.
fn tag_around(text: &str, at: usize) -> Option<(usize, usize)> {
    let open = text[..at].rfind('<')?;
    if text[open..at].contains('>') {
        return None;
    }
    let opens_a_tag = text[open + 1..]
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '/');
    let close = at + text[at..].find(['<', '>'])?;
    (opens_a_tag && text[close..].starts_with('>')).then_some((open, close + 1))
}

/// Normalize a compound name for OpenFDA lookup (strip salts/punctuation and uppercase).
pub fn normalize_drug_name(raw: &str) -> String {
    let before_comma = raw.split(',').next().unwrap_or(raw).trim();
    let upper = before_comma.to_ascii_uppercase();
    for suffix in [
        " HYDROCHLORIDE",
        " HCL",
        " SODIUM",
        " POTASSIUM",
        " SULFATE",
        " MALEATE",
    ] {
        if let Some(stripped) = upper.strip_suffix(suffix) {
            return stripped.trim().to_string();
        }
    }
    upper
}

pub mod urls {
    use super::{API_ROOT, normalize_drug_name};

    pub fn label_by_generic_name(compound: &str, limit: usize) -> String {
        let norm = normalize_drug_name(compound);
        let q = format!("openfda.generic_name:\"{norm}\"");
        format!(
            "{API_ROOT}?search={}&limit={limit}",
            urlencoding::encode(&q)
        )
    }
}

/// Parse an OpenFDA `/drug/label.json` response, preferring single-ingredient
/// SPL records over combination products when multiple records are returned.
pub fn parse_best_label(body: &str) -> Result<Option<OpenFdaLabel>, OpenFdaError> {
    let env: OpenFdaEnvelope = serde_json::from_str(body)?;
    if env.results.is_empty() {
        return Ok(None);
    }
    if let Some(single) = env.results.iter().find(|r| r.is_single_ingredient()) {
        return Ok(Some(single.clone()));
    }
    Ok(env.results.into_iter().next())
}

/// Fetch and cache the best single-ingredient OpenFDA SPL label for `compound`.
///
/// If OpenFDA returns HTTP 404 (`"No matches found!"` — common for experimental
/// tool compounds or drugs approved only outside the US such as imeglimin), we
/// cache `{"results":[]}` under today's `CacheKey` so repeat runs stay offline
/// and return `Ok(None)`.
pub async fn fetch_drug_label(
    fetcher: &Fetcher,
    compound: &str,
) -> Result<Option<(OpenFdaLabel, Provenance)>, OpenFdaError> {
    fetch_label_at(fetcher, &urls::label_by_generic_name(compound, 3)).await
}

/// [`fetch_drug_label`] for an already-built query URL.
async fn fetch_label_at(
    fetcher: &Fetcher,
    url: &str,
) -> Result<Option<(OpenFdaLabel, Provenance)>, OpenFdaError> {
    let key = CacheKey::today(DbSource::OpenFda, url);
    let resp = match fetcher.get(&key).await {
        Ok(r) => r,
        Err(FetchError::Status { status: 404, .. }) => fetcher
            .cache()
            .put(&key, r#"{"results":[]}"#)
            .map_err(FetchError::Cache)?,
        Err(e) => return Err(OpenFdaError::Http(e)),
    };
    let parsed = parse_best_label(&resp.body)?;
    Ok(parsed.map(|lbl| (lbl, resp.provenance)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::Cache;

    const SAMPLE_MULTI_LABEL: &str = r#"{
      "results": [
        {
          "id": "combo-1",
          "openfda": {
            "generic_name": ["SITAGLIPTIN AND METFORMIN HYDROCHLORIDE"],
            "substance_name": ["SITAGLIPTIN", "METFORMIN HYDROCHLORIDE"]
          },
          "boxed_warning": ["WARNING: LACTIC ACIDOSIS"]
        },
        {
          "id": "single-1",
          "set_id": "set-metformin",
          "openfda": {
            "generic_name": ["METFORMIN HYDROCHLORIDE"],
            "substance_name": ["METFORMIN HYDROCHLORIDE"]
          },
          "boxed_warning": ["WARNING: LACTIC ACIDOSIS"],
          "contraindications": ["Severe renal impairment (eGFR below 30 mL/min/1.73 m2)."],
          "indications_and_usage": ["Indicated for type 2 diabetes mellitus and myopathy test word."]
        }
      ]
    }"#;

    const CLOZAPINE_LABEL: &str = r#"{
      "results": [{
        "id": "cloz-1",
        "openfda": {
          "generic_name": ["CLOZAPINE"],
          "substance_name": ["CLOZAPINE"]
        },
        "boxed_warning": [
          "WARNING: SEVERE NEUTROPENIA; ORTHOSTATIC HYPOTENSION, BRADYCARDIA, AND SYNCOPE; SEIZURE; MYOCARDITIS"
        ]
      }]
    }"#;

    #[test]
    fn normalizes_salts_and_prefers_single_ingredient_label() {
        assert_eq!(normalize_drug_name("Metformin, HCl"), "METFORMIN");
        assert_eq!(normalize_drug_name("ALLOPURINOL SODIUM"), "ALLOPURINOL");
        assert_eq!(
            urls::label_by_generic_name("Allopurinol", 3),
            "https://api.fda.gov/drug/label.json?search=openfda.generic_name%3A%22ALLOPURINOL%22&limit=3"
        );

        let lbl = parse_best_label(SAMPLE_MULTI_LABEL).unwrap().unwrap();
        assert_eq!(lbl.id, "single-1");
        assert!(lbl.is_single_ingredient());
        assert_eq!(lbl.primary_name(), "METFORMIN HYDROCHLORIDE");

        // `indications_and_usage` contains "myopathy test word", which must NEVER be matched!
        let matches = lbl.find_warning_matches(&["myopathy"], true);
        assert!(matches.is_empty());

        let la_matches = lbl.find_warning_matches(&["lactic acidosis"], false);
        assert_eq!(la_matches.len(), 1);
        assert_eq!(la_matches[0].section, LabelSection::BoxedWarning);
        assert_eq!(la_matches[0].section.as_str(), "boxed_warning");
    }

    #[test]
    fn detects_clozapine_seizure_boxed_warning_and_handles_empty_results() {
        let lbl = parse_best_label(CLOZAPINE_LABEL).unwrap().unwrap();
        let hits = lbl.find_warning_matches(&["seizure", "epilepsy"], false);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].section, LabelSection::BoxedWarning);
        assert!(hits[0].excerpt.contains("SEIZURE"));

        assert!(parse_best_label(r#"{"results":[]}"#).unwrap().is_none());
    }

    #[tokio::test]
    async fn fetch_drug_label_reads_from_cache() {
        let (_tmp, dir) = crate::test_support::scratch("openfda");
        let cache = Cache::new(&dir);
        let url = urls::label_by_generic_name("Clozapine", 3);
        cache
            .put(&CacheKey::today(DbSource::OpenFda, &url), CLOZAPINE_LABEL)
            .unwrap();

        let fetcher = Fetcher::new(cache).unwrap();
        let (lbl, prov) = fetch_drug_label(&fetcher, "Clozapine")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(lbl.primary_name(), "CLOZAPINE");
        assert!(prov.citation().contains("openfda"));
    }

    // `openfda_regulatory_states.json` bundles eight responses from the live
    // cache, one per regulatory state; `openfda_label_haloperidol.json` is a
    // three-label response whose second label carries every pre-PLR warning
    // section. Both keep openFDA's keys and identifiers verbatim and cut long
    // text, so a misspelled field name fails here as it would against the API
    // (`D-038`).
    use crate::test_support::{Seeded, fixture, serve};

    fn best(case: &str) -> OpenFdaLabel {
        let bundle: serde_json::Value =
            serde_json::from_str(&fixture("openfda_regulatory_states.json")).unwrap();
        parse_best_label(&bundle[case].to_string())
            .unwrap()
            .unwrap_or_else(|| panic!("{case} has a label"))
    }

    #[test]
    fn an_nda_label_is_an_approval_with_its_application_number() {
        let lbl = best("helium_nda");
        match lbl.regulatory_status("helium") {
            RegulatoryStatus::Approved {
                pathway,
                application_number,
                accession,
            } => {
                assert_eq!(pathway, ApprovalPathway::NewDrug);
                assert_eq!(application_number, "NDA205843");
                assert_eq!(accession, CompoundAccession::unii("206GF3GB41").unwrap());
            }
            other => panic!("expected Approved, got {other:?}"),
        }
    }

    #[test]
    fn an_unrecognised_application_prefix_is_still_an_approval_and_names_its_prefix() {
        // `BN770923`: a blood-establishment licence, neither NDA, ANDA nor BLA.
        match best("sodium_citrate_bn").regulatory_status("sodium citrate") {
            RegulatoryStatus::Approved {
                pathway,
                application_number,
                ..
            } => {
                assert_eq!(
                    pathway,
                    ApprovalPathway::Other {
                        prefix: "BN".into()
                    }
                );
                assert_eq!(application_number, "BN770923");
            }
            other => panic!("expected Approved, got {other:?}"),
        }
    }

    #[test]
    fn a_monograph_reference_is_lawful_marketing_and_never_an_approval() {
        for (case, reference) in [
            ("smelling_salts_monograph", "M011"),
            ("hypochlorous_acid_505g", "505G(a)(3)"),
        ] {
            match best(case).regulatory_status(case) {
                RegulatoryStatus::MarketedUnderMonograph {
                    reference: r,
                    accession,
                } => {
                    assert_eq!(r, reference, "{case}");
                    assert!(matches!(accession, CompoundAccession::Unii(_)), "{case}");
                }
                other => panic!("{case}: expected a monograph, got {other:?}"),
            }
        }
    }

    #[test]
    fn a_label_with_no_application_number_establishes_nothing() {
        // The homeopathic population: a genuine label, an identity, and no
        // approval of any kind.
        assert_eq!(
            best("coumarin_no_application").regulatory_status("coumarin"),
            RegulatoryStatus::MarketedWithoutApproval {
                accession: CompoundAccession::unii("A4VZ22K1WT").unwrap()
            }
        );
    }

    #[test]
    fn with_no_unii_the_rxcui_is_the_identity() {
        let lbl = best("hydroquinone_rxcui_only");
        assert!(lbl.openfda.unii.is_empty());
        assert_eq!(
            lbl.regulatory_status("hydroquinone"),
            RegulatoryStatus::MarketedWithoutApproval {
                accession: CompoundAccession::rxcui("197795").unwrap()
            }
        );
    }

    #[test]
    fn a_label_with_no_identifier_is_unresolved_under_the_name_asked() {
        // Sodium iodide I-131 carries an ANDA and neither a UNII nor an RxCUI:
        // an application number with no substance identity cannot be emitted.
        let lbl = best("sodium_iodide_i131_no_identifier");
        assert_eq!(lbl.primary_name(), "SODIUM IODIDE I-131");
        assert_eq!(
            lbl.regulatory_status("Sodium iodide I 131"),
            RegulatoryStatus::Unresolved {
                queried_as: "Sodium iodide I 131".into()
            }
        );
    }

    #[test]
    fn a_combination_cannot_pin_one_substance() {
        let lbl = best("soy_isoflavones_combination");
        assert!(!lbl.is_single_ingredient());
        assert_eq!(
            lbl.regulatory_status("soy isoflavones"),
            RegulatoryStatus::AmbiguousCombination {
                label_name: "SOY ISOFLAVONES".into(),
                substance_count: 3,
            }
        );
    }

    #[test]
    fn a_label_naming_nothing_is_unknown_and_resolves_to_nothing() {
        let lbl: OpenFdaLabel = serde_json::from_str(r#"{"id":"x"}"#).unwrap();
        assert_eq!(lbl.primary_name(), "unknown");
        assert!(!lbl.indication_mentions("seizure"));
        assert!(lbl.find_warning_matches(&["seizure"], true).is_empty());
    }

    fn haloperidol() -> OpenFdaLabel {
        let env: serde_json::Value =
            serde_json::from_str(&fixture("openfda_label_haloperidol.json")).unwrap();
        serde_json::from_value(env["results"][1].clone()).unwrap()
    }

    #[test]
    fn every_pre_plr_section_is_scanned_and_reported_under_its_own_name() {
        let lbl = haloperidol();
        assert!(!lbl.safe_handling_warning.is_empty());
        assert!(!lbl.general_precautions.is_empty());
        let kws = [
            "",
            "mortality",
            "comatose",
            "neutropenia",
            "bronchopneumonia",
            "overdosage",
            "tachycardia",
        ];
        let with_adverse = lbl.find_warning_matches(&kws, true);
        let sections: std::collections::BTreeSet<LabelSection> =
            with_adverse.iter().map(|m| m.section).collect();
        for s in [
            LabelSection::BoxedWarning,
            LabelSection::Contraindications,
            LabelSection::Warnings,
            LabelSection::Precautions,
            LabelSection::SafeHandlingWarning,
            LabelSection::AdverseReactions,
        ] {
            assert!(sections.contains(&s), "no match reported in {s:?}");
        }
        assert!(
            with_adverse.iter().all(|m| !m.keyword.is_empty()),
            "an empty keyword matches nothing"
        );
        let bronch = with_adverse
            .iter()
            .find(|m| m.keyword == "bronchopneumonia")
            .unwrap();
        assert_eq!(bronch.section, LabelSection::Precautions);

        let without = lbl.find_warning_matches(&kws, false);
        assert!(
            without
                .iter()
                .all(|m| m.section != LabelSection::AdverseReactions)
        );
        assert_eq!(
            without.len() + 1,
            with_adverse.len(),
            "adverse reactions add exactly the one paragraph"
        );
    }

    #[test]
    fn the_indication_is_read_only_to_discount_and_a_blank_term_names_nothing() {
        let lbl = haloperidol();
        assert!(lbl.indication_mentions("Psychotic Disorders"));
        assert!(!lbl.indication_mentions("seizure"));
        assert!(!lbl.indication_mentions("   "));
        // The indication names psychotic disorders; no scan of any section may
        // report a match from it.
        let hits = lbl.find_warning_matches(&["manifestations of psychotic disorders"], true);
        assert!(hits.is_empty(), "{hits:?}");
    }

    #[test]
    fn a_section_reports_the_key_openfda_sends_and_only_two_are_prohibitions() {
        for s in [
            LabelSection::BoxedWarning,
            LabelSection::Contraindications,
            LabelSection::WarningsAndCautions,
            LabelSection::Warnings,
            LabelSection::Precautions,
            LabelSection::SafeHandlingWarning,
            LabelSection::AdverseReactions,
        ] {
            assert_eq!(
                serde_json::to_value(s).unwrap(),
                serde_json::Value::String(s.as_str().into()),
                "{s:?}"
            );
            assert_eq!(
                s.is_regulatory_prohibition(),
                matches!(
                    s,
                    LabelSection::BoxedWarning | LabelSection::Contraindications
                ),
                "{s:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_404_is_cached_as_no_label_and_the_next_run_stays_offline() {
        // `D-029`: a 404 is openFDA saying it has no label, which is an answer.
        let (root, seen) = serve(vec![(
            "404 Not Found",
            "",
            r#"{"error":{"code":"NOT_FOUND","message":"No matches found!"}}"#.into(),
        )])
        .await;
        let s = Seeded::new("openfda-404");
        let url = format!("{root}/drug/label.json?search=x");
        assert_eq!(fetch_label_at(&s.fetcher, &url).await.unwrap(), None);
        assert_eq!(s.fetcher.traffic().absent, 1);
        assert_eq!(
            s.cache
                .get(&CacheKey::today(DbSource::OpenFda, &url))
                .unwrap()
                .unwrap()
                .body,
            r#"{"results":[]}"#
        );
        assert_eq!(fetch_label_at(&s.fetcher, &url).await.unwrap(), None);
        assert_eq!(seen.hits(), 1, "the second ask is answered from the cache");
    }

    #[tokio::test]
    async fn a_host_failure_is_an_http_error_and_is_not_cached_as_no_label() {
        let (root, _) = serve(vec![("503 Service Unavailable", "", "down".into())]).await;
        let s = Seeded::new("openfda-503");
        let url = format!("{root}/drug/label.json?search=x");
        let err = fetch_label_at(&s.fetcher, &url).await.unwrap_err();
        assert!(
            matches!(
                err,
                OpenFdaError::Http(FetchError::Status { status: 503, .. })
            ),
            "{err}"
        );
        assert!(err.to_string().starts_with("HTTP error querying OpenFDA"));
        assert!(
            s.cache
                .get(&CacheKey::today(DbSource::OpenFda, &url))
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn a_body_that_is_not_an_openfda_envelope_is_a_json_error() {
        let s = Seeded::new("openfda-html");
        let url = urls::label_by_generic_name("Allopurinol", 3);
        s.put(
            &CacheKey::today(DbSource::OpenFda, &url),
            "<html>maintenance</html>",
        );
        let err = fetch_drug_label(&s.fetcher, "Allopurinol")
            .await
            .unwrap_err();
        assert!(matches!(err, OpenFdaError::Json(_)), "{err}");
    }

    #[test]
    fn an_excerpt_from_a_table_section_quotes_words_and_keeps_the_match() {
        let table = r#"<table><thead><tr><th styleCode="Lrule">Event</th></tr></thead><tbody><tr><td styleCode="Rrule">Seizure</td><td>3.4</td></tr></tbody></table>"#;
        let at = table.find("Seizure").unwrap();
        // A radius that lands both cuts inside a tag.
        assert_eq!(excerpt_around(table, at, 7, 3), "Seizure");
        assert_eq!(excerpt_around(table, at, 7, 400), "Event Seizure 3.4");
        // Prose with a bare `<` is quoted whole.
        let prose = "Neutrophil counts <LLN were seen; seizure occurred";
        let at = prose.find("seizure").unwrap();
        assert_eq!(excerpt_around(prose, at, 7, 400), prose);
        // A match inside a tag is quoted as it is.
        let inside = r#"<td title="seizure">x</td>"#;
        let at = inside.find("seizure").unwrap();
        assert!(excerpt_around(inside, at, 7, 400).contains("seizure"));
    }
}
