//! Layer 3 Rule 2 — Direction & Phenotype Safety Check (`Slot::SafetyDirection`, `ARCHITECTURE.md` §5 & §6).
//!
//! Answers: **Does this drug *cause* the phenotype we are trying to treat, or
//! violate a target upregulation safety ceiling?**
//!
//! Combines four sources:
//! 1. **OpenFDA SPL Drug Labels (`openfda`):** Regulatory label text
//!    (`boxed_warning`, `contraindications`, `warnings_and_precautions`,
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
use dr_core::candidate::{RiskTier, SafetyVerdict};
use dr_core::evidence::{ClaimType, Confidence, Evidence};
use dr_core::ids::EvidenceId;
use dr_core::provenance::{DbSource, Provenance};
use dr_layer1::{CaseInput, CeilingAssessment};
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
pub fn derive_phenotype_hazard_keywords(case: &CaseInput) -> Vec<String> {
    let mut kws = Vec::new();
    let dn = case.disease_name.to_ascii_lowercase();
    let sym = case.gene_symbol.to_ascii_uppercase();
    let tissues = case.target_tissues.join(" ").to_ascii_lowercase();

    if dn.contains("cdkl5")
        || dn.contains("epilep")
        || dn.contains("seizure")
        || dn.contains("encephalopath")
        || sym == "CDKL5"
        || tissues.contains("brain")
        || case
            .phenotypes_hpo
            .iter()
            .any(|h| h == "HP:0001250" || h == "HP:0002376")
    {
        for w in [
            "seizure",
            "convulsion",
            "epilep",
            "status epilepticus",
            "encephalopathy",
        ] {
            kws.push(w.to_string());
        }
    }

    if dn.contains("myopath")
        || dn.contains("muscular")
        || dn.contains("adss1")
        || sym == "ADSS1"
        || sym == "ADSSL1"
        || tissues.contains("muscle")
        || case
            .phenotypes_hpo
            .iter()
            .any(|h| h == "HP:0003198" || h == "HP:0001324")
    {
        for w in [
            "myopathy",
            "rhabdomyolysis",
            "myasthenia",
            "polymyositis",
            "myositis",
            "muscle necrosis",
        ] {
            kws.push(w.to_string());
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
        flags.push(format!(
            "Phenotype direction NOT EVALUATED for {compound}: no hazard keywords could be \
             derived from the case. Slot 4 is unfilled, not satisfied."
        ));
    }

    // 1. Carry forward Layer 1c target upregulation ceiling flags.
    if let Some(c) = ceiling {
        for f in &c.flags {
            flags.push(format!(
                "Target {} ceiling [{:?}]: {}",
                target_symbol, f.tier, f.summary
            ));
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
        let matches = lbl.find_warning_matches(&kw_refs, false);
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
                flags.push(msg.clone());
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
                    flags.push(format!(
                        "OpenFDA general boxed warning (non-phenotype-causing; monitor clinically): {}...",
                        short
                    ));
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
                    statement: format!(
                        "OpenFDA SPL label for {} ({}) contains no boxed warning, contraindication, or warning for {:?}",
                        lbl.primary_name(),
                        lbl.id,
                        hazard_keywords
                    ),
                });
            }
        }
    }

    // 3. Check OnSIDES label-extracted pairs.
    for os in onsides.matching_hazards(compound, hazard_keywords) {
        direction_check_passed = false;
        risk = risk.max(RiskTier::High);
        let msg = format!(
            "OnSIDES label extraction ({} [{}]): {} causes {}",
            os.ingredient, os.label_section, compound, os.pt_meddra_term
        );
        flags.push(msg.clone());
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
            flags.push(msg.clone());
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
    if supporting.is_empty() && !hazard_keywords.is_empty() {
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
pub async fn run_direction_check(
    fetcher: &Fetcher,
    compound: &str,
    target_symbol: &str,
    ceiling: Option<&CeilingAssessment>,
    hazard_keywords: &[String],
    onsides: &OnSidesLibrary,
) -> Result<SafetyVerdict, DirectionError> {
    let fda_lbl = openfda::fetch_drug_label(fetcher, compound).await?;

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

    Ok(evaluate_safety_direction(
        compound,
        target_symbol,
        ceiling,
        hazard_keywords,
        fda_lbl.as_ref(),
        &cause_rels,
        onsides,
        now,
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
        let allo_verdict = evaluate_safety_direction(
            "Allopurinol",
            "CDKL2",
            Some(&ceiling),
            &ep_kws,
            None,
            &[],
            &onsides,
            when,
        );
        assert!(allo_verdict.direction_check_passed);
        assert_eq!(allo_verdict.risk, RiskTier::Moderate);
        assert!(!allo_verdict.supporting.is_empty());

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

        // Metformin must pass direction check for ADSS1 myopathy
        let met_verdict = evaluate_safety_direction(
            "Metformin",
            "ADSS2",
            None,
            &myo_kws,
            None,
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
                r#"{"results":[{"id":"allo-1","openfda":{"generic_name":["ALLOPURINOL"],"substance_name":["ALLOPURINOL"]},"boxed_warning":["BOXED WARNING"]}]}"#,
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
        )
        .await
        .unwrap();
        assert!(verdict.direction_check_passed);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_underivable_hazard_list_blocks_the_slot_instead_of_clearing_it() {
        // `derive_phenotype_hazard_keywords` covers the seizure and myopathy
        // families. A disease outside both yields no keywords, and every scan
        // in the direction check searches *for* keywords — so the verdict used
        // to come back "passed, Low" having tested nothing. The live example
        // was sevoflurane against malignant hyperthermia, the canonical
        // triggering agent for that disease.
        let mh_case = CaseInput {
            case_id: "mh".into(),
            disease_name: "Malignant hyperthermia of anesthesia".into(),
            disease_id: None,
            gene_symbol: "RYR1".into(),
            variant_hgvs: None,
            consequence: MolecularConsequence::DeletionNoTranscript,
            zygosity: Zygosity::Heterozygous,
            sex: None,
            target_tissues: vec![],
            phenotypes_hpo: vec![],
            current_medications_rxnorm: vec![],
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
            verdict.flags.iter().any(|f| f.contains("NOT EVALUATED")),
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
}
