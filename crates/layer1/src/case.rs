//! Layer 1a — Case normalization and variant molecular consequence (`ARCHITECTURE.md` §3.1a).
//!
//! Molecular consequence gates everything downstream:
//! - Nonsense / frameshift with NMD -> paralog upregulation and (when a functional
//!   allele remains) direct upregulation open; flags endogenous transcriptional
//!   adaptation potential (Falcucci et al., *Nature* 2025).
//! - Exon/whole-gene deletion with no mutant transcript -> paralog upregulation
//!   open; no PTC transcript for NMD-driven adaptation (the N=1 CDKL5 exon-1
//!   deletion example).
//! - Hypomorphic missense -> direct upregulation of the disease gene preferred,
//!   paralog upregulation also open.
//! - Dominant-negative or gain-of-function (hypermorphic) -> **paralog
//!   upregulation is contraindicated**; routes to inhibition/knockdown or
//!   downstream pathway only.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum CaseError {
    #[error("reading case file {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("parsing YAML case definition: {0}")]
    Yaml(#[from] serde_yml::Error),
    #[error("gene_symbol in case {case_id:?} must not be empty")]
    EmptyGeneSymbol { case_id: String },
}

/// Functional molecular consequence of the patient's causal variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MolecularConsequence {
    /// Premature termination codon (nonsense or frameshift) subject to NMD.
    NonsenseOrFrameshiftWithNmd,
    /// Multi-exon, promoter/exon-1, or whole-gene deletion producing no mutant mRNA.
    DeletionNoTranscript,
    /// Canonical splice-site loss of function.
    CanonicalSpliceLoss,
    /// Missense variant with partial residual protein function.
    HypomorphicMissense,
    /// Mutant polypeptide poisons wild-type or paralog complexes.
    DominantNegative,
    /// Constitutive or hypermorphic gain of function.
    GainOfFunction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zygosity {
    Heterozygous,
    Homozygous,
    CompoundHeterozygous,
    Hemizygous,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BiologicalSex {
    Female,
    Male,
}

/// Normalized input for one monogenic disease case (`cases/*.yaml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseInput {
    pub case_id: String,
    pub disease_name: String,
    #[serde(default)]
    pub disease_id: Option<String>,
    pub gene_symbol: String,
    #[serde(default)]
    pub variant_hgvs: Option<String>,
    pub consequence: MolecularConsequence,
    pub zygosity: Zygosity,
    #[serde(default)]
    pub sex: Option<BiologicalSex>,
    /// Primary affected GTEx tissue substrings, e.g. `["Brain_Cortex", "Brain_Frontal_Cortex_BA9"]`
    /// or `["Muscle_Skeletal"]`.
    #[serde(default)]
    pub target_tissues: Vec<String>,
    #[serde(default)]
    pub phenotypes_hpo: Vec<String>,
    #[serde(default)]
    pub current_medications_rxnorm: Vec<String>,
    /// Age at symptom onset, as the referring clinician stated it.
    ///
    /// Carried, not yet read. It is the input a developmental window resolves
    /// from, and a basal expression profile with no window is matched to the
    /// wrong life stage without anything in the record saying so -- GTEx is
    /// adult post-mortem tissue and the anchor case is five years old. Nothing
    /// in this repo consumes it yet; it is here so the case file stops
    /// discarding it at the input boundary.
    #[serde(default)]
    pub age_at_onset: Option<String>,
    /// Treatments already tried and failed, by name.
    ///
    /// Carried, not yet read, and deliberately **not** an accession list:
    /// invariant 3 applies the moment anything reads this, and the names below
    /// came from a case document rather than a resolver. A candidate that is
    /// pharmacologically a repeat of a failed drug is not a new option, and an
    /// adjunct is a different proposition from a replacement.
    #[serde(default)]
    pub prior_treatments: Vec<String>,
}

impl CaseInput {
    pub fn from_yaml_str(yaml: &str) -> Result<Self, CaseError> {
        let case: Self = serde_yml::from_str(yaml)?;
        case.validate()?;
        Ok(case)
    }

    pub fn from_yaml_file(path: impl AsRef<Path>) -> Result<Self, CaseError> {
        let p = path.as_ref();
        let raw = std::fs::read_to_string(p).map_err(|source| CaseError::Io {
            path: p.display().to_string(),
            source,
        })?;
        Self::from_yaml_str(&raw)
    }

    pub fn validate(&self) -> Result<(), CaseError> {
        if self.gene_symbol.trim().is_empty() {
            return Err(CaseError::EmptyGeneSymbol {
                case_id: self.case_id.clone(),
            });
        }
        Ok(())
    }
}

/// Output of Layer 1a's deterministic variant-consequence gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariantAssessment {
    pub consequence: MolecularConsequence,
    pub is_x_linked: bool,
    /// True when the case is an X-linked heterozygous female, where random X
    /// inactivation means mutant-expressing cells carry no wild-type allele on
    /// their active X chromosome (`OQ-2`).
    pub x_linked_mosaic: bool,
    /// Whether affected cells retain a wild-type or hypomorphic copy of the
    /// disease gene that could be directly upregulated.
    pub functional_allele_in_affected_cells: bool,
    /// Whether paralog compensation (upregulating a functional paralog) is
    /// mechanistically appropriate.
    pub paralog_upregulation_permitted: bool,
    /// Whether direct upregulation of the disease gene itself is appropriate.
    pub direct_upregulation_permitted: bool,
    /// Whether direct inhibition/knockdown of the disease gene is indicated
    /// (gain-of-function / dominant-negative).
    pub direct_inhibition_permitted: bool,
    /// Whether NMD-triggered endogenous transcriptional adaptation (Falcucci
    /// et al., *Nature* 2025) may already be partially upregulating a paralog.
    pub endogenous_adaptation_plausible: bool,
    pub rationale: String,
}

impl VariantAssessment {
    pub fn evaluate(case: &CaseInput, is_x_linked: bool) -> Self {
        let x_linked_mosaic = is_x_linked
            && case.zygosity == Zygosity::Heterozygous
            && case.sex != Some(BiologicalSex::Male);

        // Does an affected cell have a functional or hypomorphic allele of the
        // disease gene itself on an active chromosome?
        let functional_allele_in_affected_cells = match case.consequence {
            MolecularConsequence::HypomorphicMissense => true,
            MolecularConsequence::DominantNegative | MolecularConsequence::GainOfFunction => false,
            MolecularConsequence::NonsenseOrFrameshiftWithNmd
            | MolecularConsequence::DeletionNoTranscript
            | MolecularConsequence::CanonicalSpliceLoss => match case.zygosity {
                // Autosomal heterozygous haploinsufficiency has one intact wild-type allele;
                // X-linked heterozygous female is mosaic (affected cells silence the WT X).
                Zygosity::Heterozygous => !x_linked_mosaic,
                Zygosity::Homozygous | Zygosity::CompoundHeterozygous | Zygosity::Hemizygous => {
                    false
                }
            },
        };

        let (
            paralog_upregulation_permitted,
            direct_upregulation_permitted,
            direct_inhibition_permitted,
            endogenous_adaptation_plausible,
            rationale,
        ) = match case.consequence {
            MolecularConsequence::DeletionNoTranscript => {
                let mosaic_note = if x_linked_mosaic {
                    "X-linked heterozygous female is cellularly mosaic; affected cells carry no active wild-type allele. "
                } else {
                    ""
                };
                (
                    true,
                    functional_allele_in_affected_cells,
                    false,
                    false,
                    format!(
                        "{mosaic_note}Exon/gene deletion leaves no PTC-bearing transcript to trigger NMD adaptation (Falcucci 2025); paralog upregulation is the primary compensatory route."
                    ),
                )
            }
            MolecularConsequence::NonsenseOrFrameshiftWithNmd => (
                true,
                functional_allele_in_affected_cells,
                false,
                true,
                "PTC-bearing loss-of-function variant subject to NMD: paralog upregulation is open, and endogenous UPF1/SMG6-dependent transcriptional adaptation (Falcucci 2025) may already be partially active.".into(),
            ),
            MolecularConsequence::CanonicalSpliceLoss => (
                true,
                functional_allele_in_affected_cells,
                false,
                false,
                "Canonical splice loss-of-function variant: paralog compensation route is open.".into(),
            ),
            MolecularConsequence::HypomorphicMissense => (
                true,
                true,
                false,
                false,
                "Hypomorphic missense variant with residual activity: direct upregulation/stabilization of the disease gene is preferred alongside paralog compensation.".into(),
            ),
            MolecularConsequence::DominantNegative => (
                false,
                false,
                true,
                false,
                "Dominant-negative variant: upregulating the disease gene or a shared-complex paralog is contraindicated; route to allele knockdown or downstream pathway repair.".into(),
            ),
            MolecularConsequence::GainOfFunction => (
                false,
                false,
                true,
                false,
                "Gain-of-function (hypermorphic) variant: paralog upregulation is contraindicated; route to direct inhibition (Direction::Down) or downstream pathway modulation.".into(),
            ),
        };

        Self {
            consequence: case.consequence,
            is_x_linked,
            x_linked_mosaic,
            functional_allele_in_affected_cells,
            paralog_upregulation_permitted,
            direct_upregulation_permitted,
            direct_inhibition_permitted,
            endogenous_adaptation_plausible,
            rationale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cdkl5_case() -> CaseInput {
        CaseInput {
            case_id: "cdkl5_n1".into(),
            disease_name: "CDKL5 deficiency disorder".into(),
            disease_id: Some("MONDO:0010396".into()),
            gene_symbol: "CDKL5".into(),
            variant_hgvs: Some("NC_000023.11:g.(?_18443700)_(18453700_?)del".into()),
            consequence: MolecularConsequence::DeletionNoTranscript,
            zygosity: Zygosity::Heterozygous,
            sex: Some(BiologicalSex::Female),
            target_tissues: vec!["Brain_Cortex".into(), "Brain_Frontal_Cortex_BA9".into()],
            phenotypes_hpo: vec!["HP:0001250".into()],
            current_medications_rxnorm: vec![],
            age_at_onset: None,
            prior_treatments: vec![],
        }
    }

    #[test]
    fn cdkl5_n1_deletion_selects_clean_paralog_route_without_ptc_adaptation() {
        // ARCHITECTURE.md §3.1a worked example: 10kB deletion of CDKL5 exon 1,
        // heterozygous, de novo. No functional allele in affected cells (X-linked
        // mosaic), no PTC to trigger adaptation -> clean paralog case.
        let v = VariantAssessment::evaluate(&cdkl5_n1_from_yaml(), true);
        assert!(v.x_linked_mosaic);
        assert!(!v.functional_allele_in_affected_cells);
        assert!(v.paralog_upregulation_permitted);
        assert!(!v.direct_upregulation_permitted);
        assert!(!v.endogenous_adaptation_plausible);
    }

    fn cdkl5_n1_from_yaml() -> CaseInput {
        let yaml = serde_yml::to_string(&cdkl5_case()).unwrap();
        CaseInput::from_yaml_str(&yaml).unwrap()
    }

    #[test]
    fn ptc_with_nmd_flags_falcucci_transcriptional_adaptation() {
        let mut c = cdkl5_case();
        c.gene_symbol = "ADSS1".into();
        c.consequence = MolecularConsequence::NonsenseOrFrameshiftWithNmd;
        c.zygosity = Zygosity::CompoundHeterozygous;
        let v = VariantAssessment::evaluate(&c, false);
        assert!(v.paralog_upregulation_permitted);
        assert!(!v.direct_upregulation_permitted);
        assert!(v.endogenous_adaptation_plausible);
    }

    #[test]
    fn hypomorphic_missense_and_splice_loss_and_dominant_negative_and_gof_behave_as_specified() {
        let mut c = cdkl5_case();
        c.consequence = MolecularConsequence::HypomorphicMissense;
        let hm = VariantAssessment::evaluate(&c, false);
        assert!(hm.direct_upregulation_permitted);
        assert!(hm.paralog_upregulation_permitted);

        c.consequence = MolecularConsequence::CanonicalSpliceLoss;
        let sp = VariantAssessment::evaluate(&c, false);
        assert!(sp.paralog_upregulation_permitted);
        assert!(sp.direct_upregulation_permitted); // autosomal heterozygous

        c.consequence = MolecularConsequence::DominantNegative;
        let dn = VariantAssessment::evaluate(&c, false);
        assert!(!dn.paralog_upregulation_permitted);
        assert!(!dn.direct_upregulation_permitted);
        assert!(dn.direct_inhibition_permitted);

        c.consequence = MolecularConsequence::GainOfFunction;
        let gof = VariantAssessment::evaluate(&c, false);
        assert!(!gof.paralog_upregulation_permitted);
        assert!(gof.direct_inhibition_permitted);
    }

    #[test]
    fn rejects_empty_gene_symbol_and_missing_file() {
        let mut c = cdkl5_case();
        c.gene_symbol = "   ".into();
        assert!(matches!(
            c.validate(),
            Err(CaseError::EmptyGeneSymbol { .. })
        ));
        assert!(CaseInput::from_yaml_file("/nonexistent/case.yaml").is_err());
    }
}
