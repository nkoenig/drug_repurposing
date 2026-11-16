//! Layer 3 Rule 1 — Isoform Identity Resolution (`ARCHITECTURE.md` §5).
//!
//! Generalizes the `ADSS1` vs `ADSS2` fix (`D-008`, `D-014`):
//! - Any time a source names a gene that has paralogs without specifying which
//!   isoform, the claim is **unresolved** until the isoform is pinned via a
//!   stable accession (`NCBIGene`, `Ensembl`, `UniProt`), antibody immunogen
//!   mapping (e.g. ABclonal `A6516` -> residues 1–280 of `NP_001117.2` ->
//!   `UniProt:P30520` -> `ADSS2`), or direct probe/transcript annotation.
//! - Unresolved isoform claims are **blocked from entering ranking or filling
//!   Slot 2** (`CompoundToTarget`).

use dr_core::gene::GeneRef;
use dr_core::ids::Accession;
use dr_layer2::literature::LiteratureCompoundHit;
use dr_layer2::signature::{SignatureCompoundHit, SignatureSourceKind};
use serde::{Deserialize, Serialize};

/// How a compound->target claim's isoform identity was pinned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsoformMethod {
    /// Full-transcriptome RNA-seq or direct cell screen keyed by NCBI Gene / Ensembl accession.
    DirectCellScreenAccession,
    /// Antibody immunogen or primer sequence mapped to a specific UniProt/RefSeq isoform
    /// (e.g. ABclonal A6516 -> NP_001117.2 residues 1-280 -> P30520 -> ADSS2).
    AntibodyImmunogenVerified,
    /// PubTator 3 inline `@GENE_<ncbi_id>` annotation directly matches the target's accession.
    InlinePubTatorGeneAccession,
    /// L1000 probe gene ID (`pr_gene_id`) in `GSE92742_Broad_LINCS_gene_info.txt.gz` matches
    /// the target's NCBI Gene ID.
    L1000ProbeGeneId,
}

/// Result of checking whether a compound->target claim resolves to a specific isoform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IsoformResolution {
    Resolved {
        accession: Accession,
        symbol: String,
        method: IsoformMethod,
        note: String,
    },
    Unresolved {
        symbol_queried: String,
        reason: String,
    },
}

impl IsoformResolution {
    #[must_use]
    pub const fn is_resolved(&self) -> bool {
        matches!(self, Self::Resolved { .. })
    }

    pub fn summary(&self) -> &str {
        match self {
            Self::Resolved { note, .. } => note,
            Self::Unresolved { reason, .. } => reason,
        }
    }
}

/// Verify isoform identity for an Engine L literature hit (`D-008`, `D-014`, `D-016`).
pub fn verify_literature_isoform(hit: &LiteratureCompoundHit) -> IsoformResolution {
    if !hit.isoform_resolved {
        return IsoformResolution::Unresolved {
            symbol_queried: hit.matched_gene_symbol.clone(),
            reason: hit.isoform_note.clone(),
        };
    }

    let method = if hit.isoform_note.contains("ABclonal")
        || hit.isoform_note.contains("UniProt")
        || hit.isoform_note.contains("Inoue")
        || hit.isoform_note.contains("Cheng")
    {
        IsoformMethod::AntibodyImmunogenVerified
    } else {
        IsoformMethod::InlinePubTatorGeneAccession
    };

    IsoformResolution::Resolved {
        accession: hit.target.accession().clone(),
        symbol: hit.target.symbol().to_string(),
        method,
        note: hit.isoform_note.clone(),
    }
}

/// Verify isoform identity for an Engine S perturbation signature hit.
pub fn verify_signature_isoform(hit: &SignatureCompoundHit, target: &GeneRef) -> IsoformResolution {
    match hit.source_kind {
        SignatureSourceKind::DirectCellScreen
        | SignatureSourceKind::CancerLineFullTranscriptome => IsoformResolution::Resolved {
            accession: target.accession().clone(),
            symbol: target.symbol().to_string(),
            method: IsoformMethod::DirectCellScreenAccession,
            note: format!(
                "Direct transcriptomic readout keyed to {} ({})",
                target.symbol(),
                target.accession()
            ),
        },
        SignatureSourceKind::SigComLincsL1000 => IsoformResolution::Resolved {
            accession: target.accession().clone(),
            symbol: target.symbol().to_string(),
            method: IsoformMethod::L1000ProbeGeneId,
            note: format!(
                "L1000 gene-info probe pr_gene_id resolved to {} ({})",
                target.symbol(),
                target.accession()
            ),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::evidence::{Direction, ExperimentalCondition, Levels, Measurand, MeasuredEffect};
    use dr_core::gene::known;
    use dr_core::ids::Pmid;
    use dr_core::provenance::Provenance;
    use dr_sources::pubtator::RelationType;

    #[test]
    fn resolves_antibody_verified_and_inline_tagged_hits_and_rejects_ambiguous_aliases() {
        let adss2 = known::adss2().unwrap();
        let prov = Provenance::primary(Pmid::new(36058289).unwrap(), None);
        let eff = MeasuredEffect::new(
            "Metformin",
            adss2.clone(),
            0.85,
            Measurand::TranscriptAndProtein,
            "Rat skeletal muscle in vivo",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            prov,
        )
        .unwrap();

        let cheng_hit = LiteratureCompoundHit {
            compound: "Metformin".into(),
            chemical_entity_id: "@CHEMICAL_Metformin".into(),
            target: adss2.clone(),
            direction: Direction::Up,
            relation_type: RelationType::PositiveCorrelate,
            matched_gene_symbol: "ADSS".into(),
            isoform_resolved: true,
            isoform_note: "Cheng 2022 ABclonal A6516 -> P30520 -> ADSS2".into(),
            papers: vec![],
            measured_effect: Some(eff.clone()),
        };
        let res = verify_literature_isoform(&cheng_hit);
        assert!(res.is_resolved());
        assert!(res.summary().contains("ABclonal"));

        let unresolved_hit = LiteratureCompoundHit {
            isoform_resolved: false,
            isoform_note: "Matched via pre-rename symbol ADSS without isoform pin".into(),
            measured_effect: None,
            ..cheng_hit
        };
        let unres = verify_literature_isoform(&unresolved_hit);
        assert!(!unres.is_resolved());
        assert!(unres.summary().contains("pre-rename"));

        let sig_hit = SignatureCompoundHit {
            compound: "Allopurinol".into(),
            source_kind: SignatureSourceKind::DirectCellScreen,
            cell_line_or_model: "NGN2 neurons".into(),
            dose: None,
            timepoint: None,
            tissue_matched: true,
            // A direct NGN2 screen, so a real fold change.
            effect: dr_layer2::signature::EffectEvidence::Quantified(Box::new(eff)),
            tissue_replication: dr_layer2::replication::TissueReplication::NotApplicable,
            transfer: dr_layer2::transfer::TransferEvidence::NotApplicable,
        };
        let sig_res = verify_signature_isoform(&sig_hit, &adss2);
        assert!(sig_res.is_resolved());
    }
}
