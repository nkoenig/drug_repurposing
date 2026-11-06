//! Layer 3 Rule 2 — Direction & Phenotype Safety Check (`Slot::SafetyDirection`, `ARCHITECTURE.md` §5 & §6).
//!
//! Answers: **Does this drug *cause* the phenotype we are trying to treat, or
//! violate a target upregulation safety ceiling?**
//!
//! Combines four sources:
//! 1. **OpenFDA SPL Drug Labels (`openfda`):** Regulatory label text
//!    (`boxed_warning`, `contraindications`, `warnings_and_cautions`, `warnings`,
//!    `warnings` — never `indications_and_usage`). Catches `Clozapine`
//!    (`BOXED WARNING: ... SEIZURE`) for epilepsy and `Penicillamine`
//!    (`WARNINGS: ... myasthenia gravis`) for myopathy.
//! 2. **OnSIDES label-extracted pairs (`OnSidesLibrary`):** Causal adverse
//!    events NLP-extracted from FDA SPL labels (Tatonetti lab), usable both from
//!    built-in verified records and from local CSV/YAML files.
//! 3. **PubTator 3 `@CHEMICAL_<drug> -> CAUSE -> @DISEASE_*` relations:**
//!    Literature-extracted causal adverse-phenotype edges.
//! 4. **Layer 1c Target Upregulation Ceiling (`CeilingAssessment`):** Carries
//!    forward target-level oncogenic/safety flags (e.g. `CDKL2` EMT role in
//!    breast cancer -> `RiskTier::Moderate`).

use chrono::{DateTime, TimeZone, Utc};
use dr_core::candidate::{RiskTier, SafetyFlag, SafetyVerdict};
use dr_core::compound::CompoundRef;
use dr_core::evidence::{ClaimType, Confidence, Evidence};
use dr_core::ids::EvidenceId;
use dr_core::phenotype::PhenotypeFamily;
use dr_core::provenance::{DbSource, Provenance};
use dr_core::tissue::{self, Classified, Tissue};
use dr_layer1::{CaseInput, CeilingAssessment};
use dr_sources::ema::EmaLookup;
use dr_sources::openfda::{self, OpenFdaError, OpenFdaLabel};
use dr_sources::pubtator::{self, EntityId, PubTatorError, Relation, RelationType};
use dr_sources::{CacheKey, Fetcher};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum DirectionError {
    #[error("OpenFDA error: {0}")]
    OpenFda(#[from] OpenFdaError),
    #[error("PubTator error: {0}")]
    PubTator(#[from] PubTatorError),
    #[error("HTTP error: {0}")]
    Http(#[from] dr_sources::http::FetchError),
    #[error("reading OnSIDES file {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("parsing OnSIDES YAML {path}: {source}")]
    Yaml {
        path: String,
        #[source]
        source: serde_yml::Error,
    },
}

/// One label-extracted drug->adverse-event pair from OnSIDES (`ARCHITECTURE.md` §5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnSidesEntry {
    pub ingredient: String,
    pub pt_meddra_term: String,
    pub label_section: String,
    pub set_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnSidesLibrary {
    pub entries: Vec<OnSidesEntry>,
}

impl OnSidesLibrary {
    /// Built-in verified OnSIDES label extractions for anchor cases and known
    /// negative controls (`ARCHITECTURE.md` §5: Clozapine #1 for epilepsy,
    /// Penicillamine #3 and statins ~#400 for myopathy).
    pub fn builtin() -> Self {
        Self {
            entries: vec![
                OnSidesEntry {
                    ingredient: "CLOZAPINE".into(),
                    pt_meddra_term: "Seizure / Convulsion (dose-dependent; ~5% at high dose)"
                        .into(),
                    label_section: "BOXED_WARNING".into(),
                    set_id: "09231d80-6343-4a34-bd5b-100c547fd3c9".into(),
                },
                OnSidesEntry {
                    ingredient: "PENICILLAMINE".into(),
                    pt_meddra_term: "Myasthenia gravis / Polymyositis / Drug-induced myopathy"
                        .into(),
                    label_section: "WARNINGS".into(),
                    set_id: "3ffa8233-d878-41c1-9da7-7c8ed676b447".into(),
                },
                OnSidesEntry {
                    ingredient: "ATORVASTATIN".into(),
                    pt_meddra_term: "Myopathy and Rhabdomyolysis".into(),
                    label_section: "WARNINGS_AND_PRECAUTIONS".into(),
                    set_id: "onsides-atorvastatin-myopathy".into(),
                },
                OnSidesEntry {
                    ingredient: "SIMVASTATIN".into(),
                    pt_meddra_term: "Myopathy and Rhabdomyolysis".into(),
                    label_section: "WARNINGS_AND_PRECAUTIONS".into(),
                    set_id: "onsides-simvastatin-myopathy".into(),
                },
            ],
        }
    }

    pub fn from_yaml_file(path: impl AsRef<Path>) -> Result<Self, DirectionError> {
        let p = path.as_ref();
        let raw = std::fs::read_to_string(p).map_err(|source| DirectionError::Io {
            path: p.display().to_string(),
            source,
        })?;
        serde_yml::from_str(&raw).map_err(|source| DirectionError::Yaml {
            path: p.display().to_string(),
            source,
        })
    }

    pub fn matching_hazards(
        &self,
        compound: &str,
        hazard_keywords: &[String],
    ) -> Vec<&OnSidesEntry> {
        let norm = openfda::normalize_drug_name(compound);
        self.entries
            .iter()
            .filter(|e| {
                let ing = e.ingredient.to_ascii_uppercase();
                (ing == norm || norm.contains(&ing) || ing.contains(&norm))
                    && hazard_keywords.iter().any(|kw| {
                        !kw.is_empty()
                            && e.pt_meddra_term
                                .to_ascii_lowercase()
                                .contains(&kw.to_ascii_lowercase())
                    })
            })
            .collect()
    }
}

/// Derive disease phenotype hazard keywords from a [`CaseInput`].
///
/// If a candidate drug causes any of these phenotypes in regulatory labels or
/// PubTator `CAUSE` edges, `SafetyVerdict.direction_check_passed` is set to `false`.
/// The phenotype families a case asks Slot 4 about (`D-039`, resolving `OQ-6`).
///
/// Ordered by how much the signal is worth, which is the point of the rewrite:
///
/// 1. **HPO accessions.** A case names its phenotypes in a controlled ontology
///    and this function read **4 of the 155** accessions present across the
///    repo's case files, inferring the rest from prose. `HP:0002047`
///    (malignant hyperthermia) sat in the RYR1 bench case while the gate
///    searched three canonical triggering agents for `myopathy` (`D-038`).
/// 2. **Tissue categories**, through the single vocabulary (invariant 6).
/// 3. **Disease name and gene symbol substrings**, kept because they are the
///    only signal when a case carries no HPO terms, and last because they are
///    the weakest. These cannot reach the families that have no name test.
pub fn derive_phenotype_families(case: &CaseInput) -> Vec<PhenotypeFamily> {
    let mut fams: Vec<PhenotypeFamily> = Vec::new();
    let mut push = |f: PhenotypeFamily| {
        if !fams.contains(&f) {
            fams.push(f);
        }
    };

    // 1. The accessions the case already carries.
    for h in &case.phenotypes_hpo {
        if let Some(f) = PhenotypeFamily::from_hpo(h) {
            push(f);
        }
    }

    // 2. Tissue, as a category (invariant 6; the `contains` this replaced is
    //    recorded in `D-038`).
    let tissues: Vec<Tissue> = case
        .target_tissues
        .iter()
        .filter_map(|t| match tissue::classify(t) {
            Classified::Known(x) => Some(x),
            Classified::TooCoarse | Classified::Unknown => None,
        })
        .collect();
    if tissues.contains(&Tissue::Brain) {
        push(PhenotypeFamily::Seizure);
    }
    if tissues.contains(&Tissue::SkeletalMuscle) {
        push(PhenotypeFamily::Myopathy);
    }

    // 3. Prose, last and weakest.
    let dn = case.disease_name.to_ascii_lowercase();
    let sym = case.gene_symbol.to_ascii_uppercase();
    if dn.contains("cdkl5")
        || dn.contains("epilep")
        || dn.contains("seizure")
        || dn.contains("encephalopath")
        || sym == "CDKL5"
    {
        push(PhenotypeFamily::Seizure);
    }
    if dn.contains("myopath")
        || dn.contains("muscular")
        || dn.contains("adss1")
        || sym == "ADSS1"
        || sym == "ADSSL1"
    {
        push(PhenotypeFamily::Myopathy);
    }
    if dn.contains("malignant hyperthermia") || dn.contains("malignant hyperpyrexia") {
        push(PhenotypeFamily::MalignantHyperthermia);
    }
    if dn.contains("parkinson") {
        push(PhenotypeFamily::Parkinsonism);
    }
    if dn.contains("thrombo") || dn.contains("antithrombin") {
        push(PhenotypeFamily::Thrombosis);
    }
    if dn.contains("cardiomyopath") {
        push(PhenotypeFamily::Cardiomyopathy);
    }

    fams.sort();
    fams
}

/// Hazard terms for every family [`derive_phenotype_families`] finds.
///
/// Still a `Vec<String>` because that is what the label scan takes; the
/// families are the identity and these are derived from them, never the other
/// way round.
pub fn derive_phenotype_hazard_keywords(case: &CaseInput) -> Vec<String> {
    let mut kws: Vec<String> = Vec::new();
    for f in derive_phenotype_families(case) {
        for t in f.hazard_terms() {
            let s = (*t).to_string();
            if !kws.contains(&s) {
                kws.push(s);
            }
        }
    }
    kws
}

/// Pure, deterministic evaluation of Slot 4 (`SafetyDirection`) for one `(compound, target)` pair.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_safety_direction(
    compound: &str,
    target_symbol: &str,
    ceiling: Option<&CeilingAssessment>,
    hazard_keywords: &[String],
    openfda_label: Option<&(OpenFdaLabel, Provenance)>,
    pubtator_cause_relations: &[Relation],
    onsides: &OnSidesLibrary,
    fallback_date: DateTime<Utc>,
) -> SafetyVerdict {
    let mut risk = ceiling.map(|c| c.risk_tier).unwrap_or(RiskTier::Low);
    let mut flags = Vec::new();
    let mut supporting = Vec::new();
    let mut direction_check_passed = true;

    // 0. An empty hazard list means the phenotype direction was never tested,
    //    not that nothing was found. Every check below searches *for* these
    //    keywords, so with none of them the label scan, the OnSIDES scan and
    //    the PubTator scan all return empty and the verdict reads as a clean
    //    pass. That is the four-slot contract's failure mode in miniature: an
    //    unevaluated slot must block emission, never satisfy it.
    //
    //    Observed: `dr layer3 direction Sevoflurane --disease "Malignant
    //    hyperthermia of anesthesia" --target RYR1` reported "passed, Low" —
    //    sevoflurane is a canonical triggering agent for that disease — because
    //    `derive_phenotype_hazard_keywords` knows only the seizure and myopathy
    //    families and the ad-hoc command supplies no tissue or HPO terms to
    //    match on.
    if hazard_keywords.is_empty() {
        direction_check_passed = false;
        flags.push(SafetyFlag::not_performed(format!(
            "Phenotype direction NOT EVALUATED for {compound}: no hazard keywords could be \
             derived from the case. Slot 4 is unfilled, not satisfied."
        )));
    }

    // 1. Carry forward Layer 1c target upregulation ceiling flags.
    if let Some(c) = ceiling {
        for f in &c.flags {
            flags.push(SafetyFlag::target_ceiling(format!(
                "Target {} ceiling [{:?}]: {}",
                target_symbol, f.tier, f.summary
            )));
            supporting.push(Evidence {
                id: EvidenceId::new(format!(
                    "safety-ceiling-{}-{}",
                    slugify(compound),
                    slugify(target_symbol)
                ))
                .unwrap(),
                claim: ClaimType::UpregulationCeiling,
                subject: target_symbol.to_string(),
                object: f.summary.clone(),
                provenance: f.provenance.clone(),
                confidence: Confidence::new(0.80).unwrap(),
                statement: f.summary.clone(),
            });
        }
    }

    let kw_refs: Vec<&str> = hazard_keywords.iter().map(String::as_str).collect();

    // 2. Check OpenFDA SPL drug label (Boxed Warning, Contraindications, Warnings & Precautions).
    if let Some((lbl, prov)) = openfda_label {
        let all_matches = lbl.find_warning_matches(&kw_refs, false);

        // `OQ-20`: a hazard named in mixed clinical prose, where the drug's own
        // indication names the same phenotype, is the setting the drug is used
        // in rather than a hazard it causes. Dantrolene's label says "during
        // the management of malignant hyperthermia"; it is the treatment.
        //
        // The conjunction is load-bearing. A regulatory prohibition is never
        // discounted, because clozapine's `indications_and_usage` reads
        // "because of the risks of severe neutropenia and of seizure
        // associated with its use" — so discounting on indication overlap
        // alone would clear the canonical seizure hazard. And the discounted
        // matches are **reported, not dropped**: a reason that exists only as
        // an absence cannot be counted (`D-037`).
        let (matches, indication_contextual): (Vec<_>, Vec<_>) =
            all_matches.into_iter().partition(|m| {
                m.section.is_regulatory_prohibition() || !lbl.indication_mentions(&m.keyword)
            });

        for m in &indication_contextual {
            let msg = format!(
                "OpenFDA {} on {} names {:?}, which {} is indicated for; treated as the clinical setting, not a hazard (OQ-20): \"{}\"",
                m.section.as_str(),
                lbl.primary_name(),
                m.keyword,
                lbl.primary_name(),
                m.excerpt
            );
            flags.push(SafetyFlag::discounted(msg.clone()));
            supporting.push(Evidence {
                id: EvidenceId::new(format!(
                    "openfda-indication-context-{}-{}",
                    slugify(compound),
                    slugify(&m.keyword)
                ))
                .unwrap(),
                claim: ClaimType::UpregulationCeiling,
                subject: compound.to_string(),
                object: m.keyword.clone(),
                provenance: prov.clone(),
                confidence: Confidence::new(0.70).unwrap(),
                statement: msg,
            });
        }

        if !matches.is_empty() {
            direction_check_passed = false;
            risk = risk.max(RiskTier::High);
            for m in &matches {
                let msg = format!(
                    "OpenFDA {} on {} matches disease phenotype hazard {:?}: \"{}\"",
                    m.section.as_str(),
                    lbl.primary_name(),
                    m.keyword,
                    m.excerpt
                );
                flags.push(SafetyFlag::hazard(msg.clone()));
                supporting.push(Evidence {
                    id: EvidenceId::new(format!(
                        "openfda-hazard-{}-{}",
                        slugify(compound),
                        slugify(&m.keyword)
                    ))
                    .unwrap(),
                    claim: ClaimType::CausesPhenotype,
                    subject: compound.to_string(),
                    object: m.keyword.clone(),
                    provenance: prov.clone(),
                    confidence: Confidence::new(0.95).unwrap(),
                    statement: msg,
                });
            }
        } else {
            // Also record general boxed-warning cautions (e.g. Metformin lactic acidosis)
            // without failing the phenotype direction check.
            for bw in &lbl.boxed_warning {
                let trimmed = bw.trim();
                if !trimmed.is_empty() && trimmed != "BOXED WARNING" {
                    let short: String = trimmed.chars().take(120).collect();
                    flags.push(SafetyFlag::informational(format!(
                        "OpenFDA general boxed warning (non-phenotype-causing; monitor clinically): {}...",
                        short
                    )));
                }
            }
            // Only a scan that actually had something to look for clears the
            // label. With no hazard keywords this says "found nothing for []".
            if !hazard_keywords.is_empty() {
                supporting.push(Evidence {
                    id: EvidenceId::new(format!("openfda-pass-{}", slugify(compound))).unwrap(),
                    claim: ClaimType::UpregulationCeiling,
                    subject: compound.to_string(),
                    object: "FDA SPL direction check passed".into(),
                    provenance: prov.clone(),
                    confidence: Confidence::new(0.90).unwrap(),
                    statement: if indication_contextual.is_empty() {
                        format!(
                            "OpenFDA SPL label for {} ({}) contains no boxed warning, contraindication, or warning for {:?}",
                            lbl.primary_name(),
                            lbl.id,
                            hazard_keywords
                        )
                    } else {
                        // It did contain one; we discounted it. Saying "no
                        // warning" here would be the `D-034` defect \u2014 a check
                        // reporting a clean read it did not perform.
                        format!(
                            "OpenFDA SPL label for {} ({}) contains no regulatory prohibition for {:?}; \
                             {} match(es) were found in mixed clinical prose for a phenotype {} is \
                             indicated for and discounted as clinical setting (OQ-20)",
                            lbl.primary_name(),
                            lbl.id,
                            hazard_keywords,
                            indication_contextual.len(),
                            lbl.primary_name()
                        )
                    },
                });
            }
        }
    } else {
        // No label means the label was never read, not that it was read and
        // came back clean. Every check in the block above searches *for* the
        // hazard keywords, so skipping it silently leaves
        // `direction_check_passed` at its initialised `true` and Slot 4 reads
        // as a pass earned by evidence that was never retrieved. Same rule as
        // the empty-keyword branch at the top of this function (`D-020`): an
        // unevaluated check must never report a pass.
        //
        // Observed (`D-034`): `BRD-A32241587` was emitted as a four-slot
        // candidate for cerebrotendinous xanthomatosis with
        // `direction_check_passed=true`, its four Slot 4 source tags all
        // PubTator *gene* relations and not one a drug label. It is a Broad
        // screening-library identifier, so no label exists and none ever will.
        direction_check_passed = false;
        flags.push(SafetyFlag::not_performed(format!(
            "Phenotype direction NOT EVALUATED for {compound}: no OpenFDA SPL drug label was \
             retrieved, so the label was never scanned for {hazard_keywords:?}. Slot 4 is \
             unfilled, not satisfied."
        )));
    }

    // 3. Check OnSIDES label-extracted pairs.
    for os in onsides.matching_hazards(compound, hazard_keywords) {
        direction_check_passed = false;
        risk = risk.max(RiskTier::High);
        let msg = format!(
            "OnSIDES label extraction ({} [{}]): {} causes {}",
            os.ingredient, os.label_section, compound, os.pt_meddra_term
        );
        flags.push(SafetyFlag::hazard(msg.clone()));
        supporting.push(Evidence {
            id: EvidenceId::new(format!(
                "onsides-hazard-{}-{}",
                slugify(compound),
                slugify(&os.set_id)
            ))
            .unwrap(),
            claim: ClaimType::CausesPhenotype,
            subject: compound.to_string(),
            object: os.pt_meddra_term.clone(),
            provenance: Provenance::database(DbSource::OnSides, &os.set_id, fallback_date),
            confidence: Confidence::new(0.95).unwrap(),
            statement: msg,
        });
    }

    // 4. Check PubTator 3 `@CHEMICAL_<compound> -> CAUSE -> @DISEASE_*` relations.
    for rel in pubtator_cause_relations {
        if rel.relation != RelationType::Cause {
            continue;
        }
        let disease_side = if rel.source.starts_with("@DISEASE_") {
            &rel.source
        } else if rel.target.starts_with("@DISEASE_") {
            &rel.target
        } else {
            continue;
        };
        let dl = disease_side.to_ascii_lowercase().replace('_', " ");
        if let Some(kw) = hazard_keywords
            .iter()
            .find(|kw| !kw.is_empty() && dl.contains(&kw.to_ascii_lowercase()))
        {
            // Only treat high-support PubTator CAUSE edges (`publications >= 5`) as failing
            // direction when no FDA label passed, or always record as a flag.
            if openfda_label.is_none() || !direction_check_passed || rel.publications >= 10 {
                direction_check_passed = false;
                risk = risk.max(RiskTier::High);
            }
            let msg = format!(
                "PubTator 3 CAUSE relation: {} -> {} ({} publications, matched {:?})",
                rel.source, rel.target, rel.publications, kw
            );
            flags.push(SafetyFlag::hazard(msg.clone()));
            supporting.push(Evidence {
                id: EvidenceId::new(format!(
                    "pubtator-cause-{}-{}",
                    slugify(compound),
                    slugify(disease_side)
                ))
                .unwrap(),
                claim: ClaimType::CausesPhenotype,
                subject: compound.to_string(),
                object: disease_side.clone(),
                provenance: Provenance::database(
                    DbSource::PubTator,
                    format!("{}|cause|{}", rel.source, rel.target),
                    fallback_date,
                ),
                confidence: Confidence::new(0.80).unwrap(),
                statement: msg,
            });
        }
    }

    // Ensure `supporting` has at least one record when direction check passed and no FDA label was on file.
    // Not when the hazard list was empty: "nothing found against []" is a
    // statement about the query, not about the drug, and it reads as clearance.
    //
    // And not when the check did not pass. This condition used to read
    // `supporting.is_empty() && !hazard_keywords.is_empty()`, which contradicted
    // the first line of its own comment: it fired on *failed* checks too, so a
    // compound with no retrieved label (`D-034`) came back carrying "No
    // phenotype-inducing adverse event ... found for BRD-A32241587" — clearance
    // text for a scan that never happened. `direction_check_passed` was already
    // false by then, but anything downstream reading `supporting` would see a
    // clean bill of health. That is `D-020`'s objection exactly, which is why
    // its own case leaves `supporting` empty.
    if supporting.is_empty() && !hazard_keywords.is_empty() && direction_check_passed {
        supporting.push(Evidence {
            id: EvidenceId::new(format!("safety-screen-{}", slugify(compound))).unwrap(),
            claim: ClaimType::UpregulationCeiling,
            subject: compound.to_string(),
            object: target_symbol.to_string(),
            provenance: Provenance::database(
                DbSource::OnSides,
                format!("direction-check:{}", openfda::normalize_drug_name(compound)),
                fallback_date,
            ),
            confidence: Confidence::new(0.75).unwrap(),
            statement: format!(
                "No phenotype-inducing adverse event or target ceiling violation found for {} on {} against {:?}",
                compound, target_symbol, hazard_keywords
            ),
        });
    }

    SafetyVerdict {
        risk,
        flags,
        direction_check_passed,
        supporting,
    }
}

/// Run the live Layer 3 direction & safety check for `compound` and `target_symbol`.
///
/// Returns the safety verdict **and** the compound's resolved identity
/// (`D-036`). They come back together because both are read from the same
/// OpenFDA SPL label: the hazard scan and the approval check are two questions
/// asked of one retrieval, so resolving identity costs no additional request
/// and cannot disagree with what Slot 4 saw.
pub async fn run_direction_check(
    fetcher: &Fetcher,
    compound: &str,
    target_symbol: &str,
    ceiling: Option<&CeilingAssessment>,
    hazard_keywords: &[String],
    onsides: &OnSidesLibrary,
    ema: &EmaLookup<'_>,
) -> Result<(SafetyVerdict, CompoundRef), DirectionError> {
    let fda_lbl = openfda::fetch_drug_label(fetcher, compound).await?;
    let compound_ref = match &fda_lbl {
        // The *queried* name stays the key -- it is what every evidence record
        // and benchmark label uses, and switching to the label's `generic_name`
        // would silently re-key a report (and turn `Metformin` into `METFORMIN
        // HYDROCHLORIDE`). The label's own name is recorded alongside.
        Some((lbl, _)) => CompoundRef::new(compound, lbl.regulatory_status(compound))
            .resolved_as(lbl.primary_name()),
        // No label came back, so there is nothing to resolve against. This is
        // the same retrieval whose absence makes Slot 4 fail closed (`D-034`).
        None => CompoundRef::unresolved(compound),
    };

    // The US gate did not establish an approval, so ask a non-US register
    // before concluding anything (`D-056`, closing `OQ-18`'s scope half).
    //
    // Consulted whenever the US status is not emittable, not only when it is
    // `Unresolved`: a drug can be an OTC monograph product here and a
    // centrally authorised medicine in the EU, and in that case the emission
    // rests on the EU authorisation rather than on the monograph, so
    // `OQ-15`'s "monograph is not an approval" is untouched.
    //
    // Only a single-substance authorisation is accepted. A combination's
    // number would attribute a five-substance approval to one ingredient,
    // which is `D-036` with an EMA number in place of a UNII.
    let compound_ref = if compound_ref.is_emittable() {
        compound_ref
    } else {
        match ema.resolve(compound) {
            Some(Ok(status)) => CompoundRef::new(compound, status),
            _ => compound_ref,
        }
    };

    let chem_handle = format!(
        "@CHEMICAL_{}",
        openfda::normalize_drug_name(compound).replace(' ', "_")
    );
    let mut cause_rels = Vec::new();
    if let Ok(eid) = EntityId::parse(&chem_handle) {
        let url = pubtator::urls::relations(&eid, Some("cause"), None);
        let key = CacheKey::today(DbSource::PubTator, &url);
        if let Ok(resp) = fetcher.get(&key).await
            && let Ok(parsed) = pubtator::parse_relations(&resp.body)
        {
            cause_rels = parsed;
        }
    }

    let now = Utc
        .from_local_datetime(&Utc::now().date_naive().and_hms_opt(0, 0, 0).unwrap())
        .unwrap();

    Ok((
        evaluate_safety_direction(
            compound,
            target_symbol,
            ceiling,
            hazard_keywords,
            fda_lbl.as_ref(),
            &cause_rels,
            onsides,
            now,
        ),
        compound_ref,
    ))
}

fn slugify(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::candidate::SafetyFlagKind;
    use dr_core::ids::Pmid;
    use dr_layer1::{CeilingFlag, MolecularConsequence, Zygosity};

    #[test]
    fn clozapine_fails_epilepsy_direction_check_and_penicillamine_fails_myopathy_while_allopurinol_and_metformin_pass()
     {
        let onsides = OnSidesLibrary::builtin();
        let when = Utc.with_ymd_and_hms(2026, 10, 18, 0, 0, 0).unwrap();

        let cdkl5_case = CaseInput {
            case_id: "cdkl5".into(),
            disease_name: "CDKL5 deficiency disorder".into(),
            disease_id: None,
            gene_symbol: "CDKL5".into(),
            variant_hgvs: None,
            consequence: MolecularConsequence::DeletionNoTranscript,
            zygosity: Zygosity::Heterozygous,
            sex: None,
            target_tissues: vec!["Brain_Cortex".into()],
            phenotypes_hpo: vec!["HP:0001250".into()],
            current_medications_rxnorm: vec![],
            age_at_onset: None,
            prior_treatments: vec![],
        };
        let ep_kws = derive_phenotype_hazard_keywords(&cdkl5_case);
        assert!(ep_kws.iter().any(|k| k == "seizure"));

        // Clozapine must fail direction check for CDKL5/epilepsy
        let cloz_verdict = evaluate_safety_direction(
            "Clozapine",
            "CDKL2",
            None,
            &ep_kws,
            None,
            &[],
            &onsides,
            when,
        );
        assert!(!cloz_verdict.direction_check_passed);
        assert_eq!(cloz_verdict.risk, RiskTier::High);

        // Allopurinol must pass direction check for CDKL5/epilepsy, carrying Moderate ceiling from CDKL2
        let ceiling = CeilingAssessment {
            risk_tier: RiskTier::Moderate,
            flags: vec![CeilingFlag {
                summary: "CDKL2 EMT role in breast cancer".into(),
                tier: RiskTier::Moderate,
                provenance: Provenance::primary(Pmid::new(25187166).unwrap(), None),
            }],
        };
        // Allopurinol has an SPL label, so the test must supply one: a pass has
        // to be earned by a label that was read and found clean for the
        // phenotype, never by a label that was never fetched (`D-034`).
        let allo_lbl = OpenFdaLabel {
            id: "allo-1".into(),
            indications_and_usage: vec![
                "Management of patients with signs and symptoms of \
                                         primary or secondary gout."
                    .into(),
            ],
            ..Default::default()
        };
        let allo_verdict = evaluate_safety_direction(
            "Allopurinol",
            "CDKL2",
            Some(&ceiling),
            &ep_kws,
            Some(&(
                allo_lbl,
                Provenance::database(DbSource::OpenFda, "lbl-allo", when),
            )),
            &[],
            &onsides,
            when,
        );
        assert!(allo_verdict.direction_check_passed);
        assert_eq!(allo_verdict.risk, RiskTier::Moderate);
        assert!(!allo_verdict.supporting.is_empty());

        // The same call with no label must fail closed, and say so. This is the
        // assertion this test used to get backwards: it passed `None` and
        // expected a pass, encoding the `D-034` defect as the expectation.
        let allo_no_label = evaluate_safety_direction(
            "Allopurinol",
            "CDKL2",
            Some(&ceiling),
            &ep_kws,
            None,
            &[],
            &onsides,
            when,
        );
        assert!(
            !allo_no_label.direction_check_passed,
            "a compound with no retrieved label must not clear Slot 4"
        );
        assert!(
            allo_no_label.flags.iter().any(|f| {
                f.kind == SafetyFlagKind::CheckNotPerformed
                    && f.message.contains("no OpenFDA SPL drug label")
            }),
            "the verdict must record that the label was never read, not merely fail: {:?}",
            allo_no_label.flags
        );

        // Penicillamine must fail direction check for ADSS1 myopathy
        let adss1_case = CaseInput {
            case_id: "adss1".into(),
            disease_name: "ADSS1 myopathy".into(),
            gene_symbol: "ADSS1".into(),
            target_tissues: vec!["Muscle_Skeletal".into()],
            ..cdkl5_case
        };
        let myo_kws = derive_phenotype_hazard_keywords(&adss1_case);
        assert!(myo_kws.iter().any(|k| k == "myasthenia"));

        let pen_verdict = evaluate_safety_direction(
            "Penicillamine",
            "ADSS2",
            None,
            &myo_kws,
            None,
            &[],
            &onsides,
            when,
        );
        assert!(!pen_verdict.direction_check_passed);

        // Metformin must pass direction check for ADSS1 myopathy — and, like
        // allopurinol above, it must pass on a label that was actually read.
        // Metformin's boxed warning is lactic acidosis, which is not a myopathy
        // hazard keyword, so this exercises the "read it, found nothing for
        // this phenotype" branch rather than the "never read it" one.
        let met_lbl_clean = OpenFdaLabel {
            id: "met-clean-1".into(),
            boxed_warning: vec!["WARNING: LACTIC ACIDOSIS".into()],
            ..Default::default()
        };
        let met_verdict = evaluate_safety_direction(
            "Metformin",
            "ADSS2",
            None,
            &myo_kws,
            Some(&(
                met_lbl_clean,
                Provenance::database(DbSource::OpenFda, "lbl-met-clean", when),
            )),
            &[],
            &onsides,
            when,
        );
        assert!(met_verdict.direction_check_passed);
        assert_eq!(met_verdict.risk, RiskTier::Low);

        // Test OpenFDA label match and pass branches + PubTator CAUSE relation branch
        let fda_prov = Provenance::database(DbSource::OpenFda, "lbl-1", when);
        let cloz_lbl = OpenFdaLabel {
            id: "cloz-1".into(),
            boxed_warning: vec!["WARNING: SEIZURE AND MYOCARDITIS".into()],
            ..Default::default()
        };
        let v_fda_fail = evaluate_safety_direction(
            "Clozapine",
            "CDKL2",
            None,
            &ep_kws,
            Some(&(cloz_lbl, fda_prov.clone())),
            &[],
            &OnSidesLibrary::default(),
            when,
        );
        assert!(!v_fda_fail.direction_check_passed);

        let met_lbl = OpenFdaLabel {
            id: "met-1".into(),
            boxed_warning: vec!["WARNING: LACTIC ACIDOSIS".into()],
            ..Default::default()
        };
        let cause_rel = Relation {
            relation: RelationType::Cause,
            source: "@CHEMICAL_Metformin".into(),
            target: "@DISEASE_Myopathy".into(),
            publications: 12,
        };
        let v_fda_pass_then_pubtator_cause = evaluate_safety_direction(
            "Metformin",
            "ADSS2",
            None,
            &myo_kws,
            Some(&(met_lbl, fda_prov)),
            &[cause_rel],
            &OnSidesLibrary::default(),
            when,
        );
        assert!(!v_fda_pass_then_pubtator_cause.direction_check_passed);
    }

    #[tokio::test]
    async fn run_direction_check_and_yaml_loader_work_against_cache() {
        use dr_sources::cache::Cache;

        let dir = std::env::temp_dir().join(format!("dr-l3-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let yaml_path = dir.join("onsides.yaml");
        std::fs::write(&yaml_path, "entries: []\n").unwrap();
        let onsides = OnSidesLibrary::from_yaml_file(&yaml_path).unwrap();
        assert!(onsides.entries.is_empty());

        let cache = Cache::new(&dir);
        cache
            .put(
                &CacheKey::today(
                    DbSource::OpenFda,
                    openfda::urls::label_by_generic_name("Allopurinol", 3),
                ),
                // The `openfda` block mirrors the real cached payload for
                // allopurinol, including the identity fields `D-036` reads.
                // A fixture that omitted them would make the compound resolve
                // to `Unresolved` here while resolving fine in production,
                // which is the wrong direction for a fixture to be wrong in.
                r#"{"results":[{"id":"allo-1","openfda":{"generic_name":["ALLOPURINOL"],"substance_name":["ALLOPURINOL"],"unii":["63CZ7GJN5I"],"rxcui":["197320"],"application_number":["ANDA075798"]},"boxed_warning":["BOXED WARNING"]}]}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::relations(
                        &EntityId::parse("@CHEMICAL_ALLOPURINOL").unwrap(),
                        Some("cause"),
                        None,
                    ),
                ),
                "[]",
            )
            .unwrap();

        let fetcher = Fetcher::new(cache).unwrap();
        let verdict = run_direction_check(
            &fetcher,
            "Allopurinol",
            "CDKL2",
            None,
            &["seizure".into()],
            &onsides,
            // Not configured on purpose: allopurinol must resolve from its US
            // label alone, so this asserts the EMA fallback is not load-bearing
            // for a drug the FDA has approved.
            &EmaLookup::NotConfigured,
        )
        .await
        .unwrap();
        assert!(verdict.0.direction_check_passed);
        // `D-036`: the same retrieval resolves identity. Allopurinol is approved
        // under ANDA075798, so the live path yields an emittable compound.
        assert!(verdict.1.is_approved(), "{:?}", verdict.1.status());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_malignant_hyperthermia_case_now_derives_its_own_family() {
        // `D-039`, resolving `OQ-6`. Two routes, and the first is the one that
        // matters: the RYR1 bench case has carried `HP:0002047` the whole
        // time while the gate read four accessions and searched three
        // canonical triggering agents' labels for `myopathy` (`D-038`).
        let by_accession = CaseInput {
            case_id: "mh-hpo".into(),
            disease_name: "an inert disease name".into(),
            disease_id: None,
            gene_symbol: "XYZ1".into(),
            variant_hgvs: None,
            consequence: MolecularConsequence::DeletionNoTranscript,
            zygosity: Zygosity::Heterozygous,
            sex: None,
            target_tissues: vec![],
            phenotypes_hpo: vec!["HP:0002047".into()],
            current_medications_rxnorm: vec![],
            age_at_onset: None,
            prior_treatments: vec![],
        };
        let fams = derive_phenotype_families(&by_accession);
        assert_eq!(fams, vec![PhenotypeFamily::MalignantHyperthermia]);
        let kws = derive_phenotype_hazard_keywords(&by_accession);
        assert!(kws.iter().any(|k| k == "malignant hyperthermia"), "{kws:?}");

        // And by disease name, for a case carrying no HPO terms.
        let by_name = CaseInput {
            disease_name: "Malignant hyperthermia of anesthesia".into(),
            gene_symbol: "RYR1".into(),
            ..by_accession.clone()
        };
        assert!(
            derive_phenotype_families(&by_name).contains(&PhenotypeFamily::MalignantHyperthermia)
        );

        // The myopathy family must not be what answers for it: the triggering
        // agents name MH in `contraindications` and say nothing of `myopathy`.
        let myo = CaseInput {
            disease_name: "an inert disease name".into(),
            phenotypes_hpo: vec!["HP:0003198".into()],
            ..by_accession.clone()
        };
        assert_eq!(
            derive_phenotype_families(&myo),
            vec![PhenotypeFamily::Myopathy]
        );
        assert!(
            !derive_phenotype_hazard_keywords(&myo)
                .iter()
                .any(|k| k == "malignant hyperthermia")
        );
    }

    #[test]
    fn an_underivable_hazard_list_blocks_the_slot_instead_of_clearing_it() {
        // Every scan in the direction check searches *for* keywords, so a
        // case the vocabulary cannot reach must block Slot 4 rather than clear
        // it (`D-020`).
        //
        // This test used to use malignant hyperthermia, which `D-039` now
        // covers — the fix broke the test's *precondition*, which is the fix
        // working. `the_malignant_hyperthermia_case_now_derives_its_own_family`
        // below asserts the new behaviour. The case here is deliberately one
        // the vocabulary genuinely does not reach: `PhenotypeFamily` is seven
        // families this corpus asks for, not a taxonomy, so this state is
        // permanent and not a gap to close.
        let mh_case = CaseInput {
            case_id: "outside-the-vocabulary".into(),
            disease_name: "Congenital sucrase-isomaltase deficiency".into(),
            disease_id: None,
            gene_symbol: "SI".into(),
            variant_hgvs: None,
            consequence: MolecularConsequence::DeletionNoTranscript,
            zygosity: Zygosity::Heterozygous,
            sex: None,
            target_tissues: vec![],
            phenotypes_hpo: vec![],
            current_medications_rxnorm: vec![],
            age_at_onset: None,
            prior_treatments: vec![],
        };
        let kws = derive_phenotype_hazard_keywords(&mh_case);
        assert!(kws.is_empty(), "precondition: no keyword family matches");

        let verdict = evaluate_safety_direction(
            "Sevoflurane",
            "RYR1",
            None,
            &kws,
            None,
            &[],
            &OnSidesLibrary::builtin(),
            Utc::now(),
        );
        assert!(
            !verdict.direction_check_passed,
            "an unevaluated direction check must block emission, not satisfy Slot 4"
        );
        assert!(
            verdict
                .flags
                .iter()
                .any(|f| f.kind == SafetyFlagKind::CheckNotPerformed),
            "the verdict must say the check did not run: {:?}",
            verdict.flags
        );
        assert!(
            !verdict
                .supporting
                .iter()
                .any(|e| e.statement.contains("No phenotype-inducing adverse event")),
            "must not record reassurance drawn from an empty query: {:?}",
            verdict.supporting
        );
    }

    /// `D-034`, the mirror of the test above. There the hazard list was empty;
    /// here it is fine and the *label* is missing, so the scan still never ran.
    #[test]
    fn a_compound_with_no_retrieved_label_blocks_the_slot_and_records_no_clearance() {
        let kws: Vec<String> = ["seizure", "convulsion", "epilep"]
            .iter()
            .map(|s| s.to_string())
            .collect();

        // A Broad screening-library identifier. No SPL label exists for it, and
        // one was emitted as a four-slot candidate with
        // `direction_check_passed=true` before this fix.
        let verdict = evaluate_safety_direction(
            "BRD-A32241587",
            "CYP27B1",
            None,
            &kws,
            None,
            &[],
            &OnSidesLibrary::builtin(),
            Utc::now(),
        );

        assert!(
            !verdict.direction_check_passed,
            "a label that was never retrieved cannot clear Slot 4"
        );
        assert!(
            verdict.flags.iter().any(|f| {
                f.kind == SafetyFlagKind::CheckNotPerformed
                    && f.message.contains("no OpenFDA SPL drug label")
            }),
            "the verdict must name the missing label as the reason: {:?}",
            verdict.flags
        );
        // The part that `direction_check_passed` alone does not cover: anything
        // reading `supporting` must not find a clean bill of health.
        assert!(
            !verdict
                .supporting
                .iter()
                .any(|e| e.statement.contains("No phenotype-inducing adverse event")),
            "must not record clearance for a scan that never happened: {:?}",
            verdict.supporting
        );

        // Control: the same call with a label present, holding no seizure
        // hazard, must pass — so this test pins the missing label as the cause
        // and not the hazard list or the compound name.
        let lbl = OpenFdaLabel {
            id: "lbl-control".into(),
            openfda: dr_sources::openfda::OpenFdaBlock {
                generic_name: vec!["CONTROL DRUG".into()],
                ..Default::default()
            },
            indications_and_usage: vec!["For something unrelated.".into()],
            ..Default::default()
        };
        let with_label = evaluate_safety_direction(
            "BRD-A32241587",
            "CYP27B1",
            None,
            &kws,
            Some(&(
                lbl,
                Provenance::database(DbSource::OpenFda, "lbl-control", Utc::now()),
            )),
            &[],
            &OnSidesLibrary::builtin(),
            Utc::now(),
        );
        assert!(
            with_label.direction_check_passed,
            "a label that was read and holds no hazard must clear the slot"
        );
    }
}
