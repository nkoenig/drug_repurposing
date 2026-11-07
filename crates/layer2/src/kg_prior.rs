//! Engine K — Knowledge-graph prior (`ARCHITECTURE.md` §4, demoted).
//!
//! # Architectural firewall
//!
//! Knowledge-graph predictions (`TxGNN` / Every Cure `MATRIX`) are structurally
//! blind to paralog compensation (`Allopurinol` ranks #7,077/7,957 on CDKL5;
//! `Metformin` ranks #7,408/7,957 on ADSS1). Engine K is therefore **barred from
//! filling Slot 2 (`CompoundToTarget`)** and restricted to two uses:
//! 1. Symptomatic formulary baseline (`ClaimType::TreatsPhenotype`, `Provenance::Computed`).
//! 2. Contraindication signal (`ClaimType::AdverseEvent`, `Provenance::Computed`).
//!
//! Before any Engine K output is used, two mandatory corrections are applied:
//! - **Promiscuity filter:** Drugs ranking top-`k` (default 100) across unrelated
//!   diseases (e.g. `Nafarelin`, `Histrelin`, `Nilotinib`, `Tretinoin`, `Pimozide`
//!   in both distal myopathy and infantile epileptic encephalopathy) are flagged
//!   and down-weighted.
//! - **Identical-score / degree-collapse detector:** Blocks of `>= 3` drugs sharing
//!   an identical score within `1e-5` (e.g. the nine 11β-HSD1 compounds collapsed
//!   to `2.888651`) are flagged as degenerate embedding collapses.

use dr_core::evidence::{ClaimType, Confidence, Evidence};
use dr_core::ids::EvidenceId;
use dr_core::provenance::Provenance;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const ADSS1_INDICATION_CSV: &str = "txgnn/results/adss1_node1_idx15381_indication.csv";
pub const ADSS1_CONTRAINDICATION_CSV: &str =
    "txgnn/results/adss1_node1_idx15381_contraindication.csv";
pub const CDKL5_INDICATION_CSV: &str = "txgnn/results-initial/cdkl5_node1_idx35_indication.csv";
pub const CDKL5_CONTRAINDICATION_CSV: &str =
    "txgnn/results-initial/cdkl5_node1_idx35_contraindication.csv";

#[derive(Debug, thiserror::Error)]
pub enum KgPriorError {
    #[error("reading TxGNN CSV at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("malformed TxGNN CSV row at line {line}: {reason}")]
    MalformedCsv { line: usize, reason: String },
}

/// One row from a `txgnn/` prediction CSV (`rank,drug_id,drug,score,percentile`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KgPriorRow {
    pub rank: usize,
    pub drug_id: String,
    pub drug: String,
    pub score: f64,
    pub percentile: f64,
    /// True if this drug also ranks in the top `promiscuity_top_k` of an unrelated comparator disease.
    pub promiscuous_hub: bool,
    /// True if `>= 3` drugs share this exact score within `1e-5` (embedding collapse).
    pub collapsed_embedding: bool,
    /// Score after down-weighting promiscuous hubs and collapsed embeddings.
    pub adjusted_score: f64,
}

impl KgPriorRow {
    /// Structural firewall: a knowledge-graph score can **never** fill Slot 2
    /// (`CompoundToTarget`).
    #[must_use]
    pub const fn can_fill_compound_to_target_slot(&self) -> bool {
        false
    }

    /// Convert to a `Computed`-tier [`Evidence`] record for either the symptomatic
    /// formulary baseline (`is_contraindication = false`) or contraindication check (`true`).
    pub fn to_evidence(&self, disease_name: &str, is_contraindication: bool) -> Evidence {
        let claim = if is_contraindication {
            ClaimType::AdverseEvent
        } else {
            ClaimType::TreatsPhenotype
        };
        let conf_val = (self.percentile / 100.0).clamp(0.0, 1.0)
            * if self.promiscuous_hub || self.collapsed_embedding {
                0.25
            } else {
                0.50
            };
        let kind = if is_contraindication {
            "contraindication"
        } else {
            "indication"
        };
        Evidence {
            id: EvidenceId::new(format!("engine-k-{kind}-{}", self.drug_id)).unwrap(),
            claim,
            subject: self.drug.clone(),
            object: disease_name.to_string(),
            provenance: Provenance::computed("TxGNN", "0.1.0-primekg", self.rank as u64),
            confidence: Confidence::new(conf_val).unwrap(),
            statement: format!(
                "TxGNN {kind} prior for {} ({}): rank #{}, raw score {:.4} ({:.1}%ile, promiscuous={}, collapsed={})",
                self.drug,
                self.drug_id,
                self.rank,
                self.score,
                self.percentile,
                self.promiscuous_hub,
                self.collapsed_embedding
            ),
        }
    }
}

/// Summary of Engine K for a disease case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KgPriorReport {
    pub total_drugs_scored: usize,
    pub promiscuous_hubs_flagged: usize,
    pub collapsed_embeddings_flagged: usize,
    /// Top clean symptomatic indication priors (after filtering out promiscuous hubs & collapsed embeddings).
    pub top_indications: Vec<KgPriorRow>,
    /// Top contraindication signals.
    pub top_contraindications: Vec<KgPriorRow>,
    /// Audits of specific compounds of interest (e.g. Allopurinol, Metformin, Oxypurinol).
    pub audited_compounds: Vec<KgPriorRow>,
}

/// Parse a `txgnn/` CSV (`rank,drug_id,drug,score,percentile`).
pub fn parse_txgnn_csv(csv_text: &str) -> Result<Vec<KgPriorRow>, KgPriorError> {
    let mut rows = Vec::new();
    for (idx, raw_line) in csv_text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() || (line_no == 1 && line.starts_with("rank,")) {
            continue;
        }
        let cols = split_csv_line(line);
        if cols.len() < 5 {
            return Err(KgPriorError::MalformedCsv {
                line: line_no,
                reason: format!("expected 5 columns, got {}", cols.len()),
            });
        }
        let rank: usize = cols[0].parse().map_err(|_| KgPriorError::MalformedCsv {
            line: line_no,
            reason: format!("invalid rank {:?}", cols[0]),
        })?;
        let drug_id = cols[1].to_string();
        let drug = cols[2].to_string();
        let score: f64 = cols[3].parse().map_err(|_| KgPriorError::MalformedCsv {
            line: line_no,
            reason: format!("invalid score {:?}", cols[3]),
        })?;
        let percentile: f64 = cols[4].parse().map_err(|_| KgPriorError::MalformedCsv {
            line: line_no,
            reason: format!("invalid percentile {:?}", cols[4]),
        })?;

        rows.push(KgPriorRow {
            rank,
            drug_id,
            drug,
            score,
            percentile,
            promiscuous_hub: false,
            collapsed_embedding: false,
            adjusted_score: score,
        });
    }
    Ok(rows)
}

/// Apply the two mandatory `ARCHITECTURE.md` §4 corrections to `rows`:
/// 1. Flag any drug present in `comparator_top_k` (`rank <= top_k` in an unrelated disease).
/// 2. Flag any block of `>= 3` drugs sharing the same score rounded to `1e-5`.
pub fn apply_kg_corrections(
    rows: &mut [KgPriorRow],
    comparator_rows: &[KgPriorRow],
    promiscuity_top_k: usize,
) -> (usize, usize) {
    let comparator_hubs: BTreeSet<String> = comparator_rows
        .iter()
        .filter(|r| r.rank <= promiscuity_top_k)
        .map(|r| r.drug_id.clone())
        .collect();

    // Count rounded scores (to 5 decimal places) to detect identical-score blocks (e.g. 2.888651).
    let mut score_counts: BTreeMap<i64, usize> = BTreeMap::new();
    for r in rows.iter() {
        let bucket = (r.score * 100_000.0).round() as i64;
        *score_counts.entry(bucket).or_insert(0) += 1;
    }

    let mut promiscuous_count = 0;
    let mut collapsed_count = 0;

    for r in rows.iter_mut() {
        if r.rank <= promiscuity_top_k && comparator_hubs.contains(&r.drug_id) {
            r.promiscuous_hub = true;
            promiscuous_count += 1;
        }
        let bucket = (r.score * 100_000.0).round() as i64;
        if score_counts.get(&bucket).copied().unwrap_or(0) >= 3 {
            r.collapsed_embedding = true;
            collapsed_count += 1;
        }
        let mut penalty = 0.0;
        if r.promiscuous_hub {
            penalty += 2.5;
        }
        if r.collapsed_embedding {
            penalty += 1.5;
        }
        r.adjusted_score = r.score - penalty;
    }

    (promiscuous_count, collapsed_count)
}

/// Build a [`KgPriorReport`] from parsed indication, contraindication, and comparator rows.
pub fn build_kg_report(
    mut indications: Vec<KgPriorRow>,
    contraindications: Vec<KgPriorRow>,
    comparator_indications: &[KgPriorRow],
    promiscuity_top_k: usize,
    top_n: usize,
    audit_drug_names: &[&str],
) -> KgPriorReport {
    let total_drugs_scored = indications.len();
    let (promiscuous_hubs_flagged, collapsed_embeddings_flagged) =
        apply_kg_corrections(&mut indications, comparator_indications, promiscuity_top_k);

    let audited_compounds: Vec<KgPriorRow> = indications
        .iter()
        .filter(|r| {
            audit_drug_names
                .iter()
                .any(|name| r.drug.eq_ignore_ascii_case(name))
        })
        .cloned()
        .collect();

    let top_indications: Vec<KgPriorRow> = indications
        .into_iter()
        .filter(|r| !r.promiscuous_hub && !r.collapsed_embedding)
        .take(top_n)
        .collect();

    let top_contraindications: Vec<KgPriorRow> =
        contraindications.into_iter().take(top_n).collect();

    KgPriorReport {
        total_drugs_scored,
        promiscuous_hubs_flagged,
        collapsed_embeddings_flagged,
        top_indications,
        top_contraindications,
        audited_compounds,
    }
}

/// Load the pre-computed `txgnn/` CSVs on disk for `CDKL5` or `ADSS1` when available.
pub fn load_txgnn_for_gene(
    repo_root: impl AsRef<Path>,
    disease_gene_symbol: &str,
    top_n: usize,
) -> Result<Option<KgPriorReport>, KgPriorError> {
    let root = repo_root.as_ref();
    let sym = disease_gene_symbol.to_ascii_uppercase();
    let (ind_rel, contra_rel, comp_rel) = if sym == "ADSS1" || sym == "ADSSL1" {
        (
            ADSS1_INDICATION_CSV,
            ADSS1_CONTRAINDICATION_CSV,
            CDKL5_INDICATION_CSV,
        )
    } else if sym == "CDKL5" || sym == "STK9" {
        (
            CDKL5_INDICATION_CSV,
            CDKL5_CONTRAINDICATION_CSV,
            ADSS1_INDICATION_CSV,
        )
    } else {
        return Ok(None);
    };

    let ind_path = root.join(ind_rel);
    let contra_path = root.join(contra_rel);
    let comp_path = root.join(comp_rel);
    if !ind_path.exists() {
        return Ok(None);
    }

    let ind_rows = parse_txgnn_csv(&read_file(&ind_path)?)?;
    let contra_rows = if contra_path.exists() {
        parse_txgnn_csv(&read_file(&contra_path)?)?
    } else {
        Vec::new()
    };
    let comp_rows = if comp_path.exists() {
        parse_txgnn_csv(&read_file(&comp_path)?)?
    } else {
        Vec::new()
    };

    Ok(Some(build_kg_report(
        ind_rows,
        contra_rows,
        &comp_rows,
        100,
        top_n,
        &["Allopurinol", "Oxypurinol", "Metformin", "D-ribose"],
    )))
}

fn read_file(path: &Path) -> Result<String, KgPriorError> {
    std::fs::read_to_string(path).map_err(|source| KgPriorError::Io {
        path: path.display().to_string(),
        source,
    })
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut cols = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in line.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                cols.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    cols.push(cur.trim().to_string());
    cols
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::provenance::EvidenceTier;

    const SAMPLE_DISEASE_A: &str = "\
rank,drug_id,drug,score,percentile
1,DB001,Nafarelin,4.90000,100.0
2,DB002,CleanDrugA,4.50000,99.0
3,DB003,Collapsed1,2.888651,80.0
4,DB004,Collapsed2,2.888651,79.9
5,DB005,Collapsed3,2.888651,79.8
7077,DB00437,Allopurinol,-1.25000,11.1
";

    const SAMPLE_COMPARATOR_B: &str = "\
rank,drug_id,drug,score,percentile
1,DB001,Nafarelin,5.10000,100.0
2,DB099,OtherDrug,4.80000,99.0
";

    #[test]
    fn flags_promiscuous_hubs_and_identical_score_collapse_and_blocks_slot2() {
        let ind = parse_txgnn_csv(SAMPLE_DISEASE_A).unwrap();
        let comp = parse_txgnn_csv(SAMPLE_COMPARATOR_B).unwrap();
        let contra =
            parse_txgnn_csv("rank,drug_id,drug,score,percentile\n1,DB00363,Clozapine,4.2,99.9\n")
                .unwrap();

        let report = build_kg_report(ind, contra, &comp, 100, 5, &["Allopurinol"]);
        assert_eq!(report.total_drugs_scored, 6);
        assert_eq!(report.promiscuous_hubs_flagged, 1); // Nafarelin
        assert_eq!(report.collapsed_embeddings_flagged, 3); // 2.888651 block

        // Top clean indications excludes Nafarelin and Collapsed1..3, leaving CleanDrugA and Allopurinol
        assert_eq!(report.top_indications[0].drug, "CleanDrugA");
        assert!(!report.top_indications[0].can_fill_compound_to_target_slot());

        let ev = report.top_indications[0].to_evidence("ADSS1 myopathy", false);
        assert_eq!(ev.tier(), EvidenceTier::Computed);
        assert_eq!(ev.claim, ClaimType::TreatsPhenotype);

        let contra_ev = report.top_contraindications[0].to_evidence("CDKL5 deficiency", true);
        assert_eq!(contra_ev.claim, ClaimType::AdverseEvent);

        assert_eq!(report.audited_compounds.len(), 1);
        assert_eq!(report.audited_compounds[0].drug, "Allopurinol");
        assert_eq!(report.audited_compounds[0].rank, 7077);
    }

    #[test]
    fn loads_real_txgnn_csvs_for_adss1_and_cdkl5_on_disk() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let adss1 = load_txgnn_for_gene(repo_root, "ADSS1", 5).unwrap().unwrap();
        assert_eq!(adss1.total_drugs_scored, 7957);
        assert!(adss1.promiscuous_hubs_flagged > 0);
        assert!(adss1.collapsed_embeddings_flagged >= 9); // 2.888651 block!
        assert!(
            adss1
                .audited_compounds
                .iter()
                .any(|r| r.drug.eq_ignore_ascii_case("Metformin"))
        );

        let cdkl5 = load_txgnn_for_gene(repo_root, "CDKL5", 5).unwrap().unwrap();
        assert_eq!(cdkl5.total_drugs_scored, 7957);
        assert!(
            cdkl5
                .audited_compounds
                .iter()
                .any(|r| r.drug.eq_ignore_ascii_case("Allopurinol"))
        );
        assert!(
            load_txgnn_for_gene(repo_root, "UNKNOWN_GENE", 5)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn rejects_malformed_txgnn_csv() {
        assert!(matches!(
            parse_txgnn_csv("1,DB1,OnlyThreeCols"),
            Err(KgPriorError::MalformedCsv { .. })
        ));
        assert!(matches!(
            parse_txgnn_csv("not_a_rank,DB1,Drug,1.0,50.0"),
            Err(KgPriorError::MalformedCsv { .. })
        ));
        for (csv, field) in [
            ("1,DB1,Drug,not_a_score,50.0", "score"),
            ("1,DB1,Drug,1.0,not_a_percentile", "percentile"),
        ] {
            match parse_txgnn_csv(csv) {
                Err(KgPriorError::MalformedCsv { line, reason }) => {
                    assert_eq!(line, 1);
                    assert!(reason.contains(field), "{reason}");
                }
                other => panic!("expected a malformed {field}, got {other:?}"),
            }
        }
    }

    #[test]
    fn a_flagged_prior_carries_half_the_confidence_of_a_clean_one() {
        let mut rows = parse_txgnn_csv(SAMPLE_DISEASE_A).unwrap();
        let comp = parse_txgnn_csv(SAMPLE_COMPARATOR_B).unwrap();
        assert_eq!(apply_kg_corrections(&mut rows, &comp, 100), (1, 3));
        let clean = rows.iter().find(|r| r.drug == "CleanDrugA").unwrap();
        let hub = rows.iter().find(|r| r.drug == "Nafarelin").unwrap();
        let collapsed = rows.iter().find(|r| r.drug == "Collapsed1").unwrap();
        assert!(hub.promiscuous_hub && collapsed.collapsed_embedding);

        let c = |r: &KgPriorRow| r.to_evidence("ADSS1 myopathy", false).confidence.get();
        assert!((c(clean) - 0.99 * 0.50).abs() < 1e-9);
        assert!((c(hub) - 1.00 * 0.25).abs() < 1e-9);
        assert!((c(collapsed) - 0.80 * 0.25).abs() < 1e-9);
        // Whatever its confidence, a KG prior is computed and never Slot 2.
        assert_eq!(
            hub.to_evidence("ADSS1 myopathy", true).tier(),
            EvidenceTier::Computed
        );
        assert!(!hub.can_fill_compound_to_target_slot());
    }

    fn scratch_root(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("dr-kg-prior-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    fn write(root: &Path, rel: &str, body: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }

    #[test]
    fn a_missing_indication_file_means_no_report_and_missing_companions_mean_empty_lists() {
        let root = scratch_root("partial");
        assert!(load_txgnn_for_gene(&root, "STK9", 5).unwrap().is_none());

        // Indication only: contraindications and the comparator are empty
        // rather than an error, so no hub can be flagged against them.
        write(&root, CDKL5_INDICATION_CSV, SAMPLE_DISEASE_A);
        let r = load_txgnn_for_gene(&root, "stk9", 5).unwrap().unwrap();
        assert_eq!(r.total_drugs_scored, 6);
        assert!(r.top_contraindications.is_empty());
        assert_eq!(r.promiscuous_hubs_flagged, 0);

        // ADSSL1 is the pre-rename symbol and loads the ADSS1 files.
        write(&root, ADSS1_INDICATION_CSV, SAMPLE_COMPARATOR_B);
        let r = load_txgnn_for_gene(&root, "ADSSL1", 5).unwrap().unwrap();
        assert_eq!(r.total_drugs_scored, 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_unreadable_indication_file_is_an_io_error_naming_the_path() {
        let root = scratch_root("unreadable");
        // A directory where the CSV should be exists but cannot be read.
        std::fs::create_dir_all(root.join(ADSS1_INDICATION_CSV)).unwrap();
        match load_txgnn_for_gene(&root, "ADSS1", 5) {
            Err(KgPriorError::Io { path, .. }) => {
                assert!(path.ends_with(ADSS1_INDICATION_CSV), "{path}")
            }
            other => panic!("expected an IO error, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
