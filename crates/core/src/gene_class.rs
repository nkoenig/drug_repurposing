//! What a gene's product does, and therefore what counts as showing it works.
//!
//! Slot 2 asks by how much a compound changed a gene. It has never asked
//! whether the thing it changed is the thing that has to change. For CDKL5 the
//! answer matters: it is a kinase, so "working" means its substrates get
//! phosphorylated, and a transcript measurement on its paralog says how much
//! message is present, not whether any substrate was tagged.
//!
//! `D-043` made the measurand impossible to omit. This module makes the gap
//! between a measurand and a *functional* readout visible, because the same
//! measurand is a different kind of evidence depending on what the gene does:
//! for a transcription factor a transcriptional assay can read the thing that
//! matters, and for a kinase no transcriptional assay ever can.
//!
//! **This labels; it does not block.** [`EvidenceCeiling::ExpressionProxy`] is
//! not a failed slot. Gating on it would withdraw both anchors on the strength
//! of a classification rule, and the cost of gating is a measurement nobody
//! has taken yet (`D-044`).

use serde::{Deserialize, Serialize};
use std::fmt;

/// What a gene's product does, to the resolution that decides what "working"
/// means for it.
///
/// Deliberately coarse. These are not GO terms and not a protein family
/// taxonomy; they are the distinctions that change which experiment answers
/// Slot 2. A finer vocabulary would not make the readout question sharper and
/// would make `Unclassified` rarer without making it rarer *honestly*.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeneClass {
    /// Transcription factor or chromatin regulator.
    TranscriptionFactorOrChromatin,
    /// Protein kinase or phosphatase. CDKL5 and CDKL2 are both here.
    KinaseOrPhosphatase,
    /// Metabolic enzyme. ADSS1, ADSS2 and XDH are here.
    MetabolicEnzyme,
    /// Structural or scaffolding protein. Dystrophin and utrophin are here.
    StructuralOrScaffold,
    /// Transporter or channel.
    TransporterOrChannel,
    /// Receptor.
    Receptor,
    /// Not determined. The honest state, and the default: a classification we
    /// could not source is not a class, and this must not quietly behave like
    /// one that happens to have no consequences.
    #[default]
    Unclassified,
}

/// Whether a transcriptional assay can, in principle, read this class's
/// functional readout.
///
/// A planning answer rather than a verdict on any one measurement: it says
/// whether a better experiment is reachable by the kind of literature
/// `OQ-13` extracts from, or whether it needs the kind of assay `OQ-14` wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptReach {
    /// The functional readout is itself transcriptional — the controlled genes
    /// change. A transcriptomic experiment can show function for this class.
    Reaches,
    /// No transcriptional readout shows this class's function. Phospho-
    /// occupancy, flux, stoichiometry and conductance are not transcript.
    DoesNotReach,
    /// Only where the pathway has a transcriptional arm.
    ReachesOnlyViaPathwayArm,
    /// Class unknown, so this is unknown.
    Undetermined,
}

/// How close an available measurement gets to showing the gene product works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceCeiling {
    /// The measurand is the class's functional readout, or reads the product's
    /// own activity.
    Functional,
    /// The measurement says how much product is present where what matters is
    /// what the product does. A real result at a lower ceiling, not a failure.
    ExpressionProxy,
    /// The class or the measurand is unknown, so the ceiling cannot be stated.
    /// Never silently the same as `Functional`.
    Undetermined,
}

impl EvidenceCeiling {
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Functional => "functional",
            Self::ExpressionProxy => "expression_proxy",
            Self::Undetermined => "undetermined",
        }
    }

    pub const fn is_functional(&self) -> bool {
        matches!(self, Self::Functional)
    }
}

impl fmt::Display for EvidenceCeiling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl GeneClass {
    /// What has to be true for this gene's product to be working.
    pub const fn working_means(&self) -> &'static str {
        match self {
            Self::TranscriptionFactorOrChromatin => "controlled genes change",
            Self::KinaseOrPhosphatase => "substrates are tagged or untagged",
            Self::MetabolicEnzyme => "pathway flux changes",
            Self::StructuralOrScaffold => "the complex assembles at correct stoichiometry",
            Self::TransporterOrChannel => "flux or conductance changes",
            Self::Receptor => "downstream signalling fires",
            Self::Unclassified => "not determined",
        }
    }

    /// The measurement that would show it.
    pub const fn functional_readout(&self) -> &'static str {
        match self {
            Self::TranscriptionFactorOrChromatin => "target gene program",
            Self::KinaseOrPhosphatase => "substrate phospho-occupancy",
            Self::MetabolicEnzyme => "flux or metabolite pool",
            Self::StructuralOrScaffold => "complex stoichiometry",
            Self::TransporterOrChannel => "conductance, ion or solute flux",
            Self::Receptor => "pathway activation",
            Self::Unclassified => "none",
        }
    }

    pub const fn transcript_reach(&self) -> TranscriptReach {
        match self {
            Self::TranscriptionFactorOrChromatin => TranscriptReach::Reaches,
            Self::Receptor => TranscriptReach::ReachesOnlyViaPathwayArm,
            Self::KinaseOrPhosphatase
            | Self::MetabolicEnzyme
            | Self::StructuralOrScaffold
            | Self::TransporterOrChannel => TranscriptReach::DoesNotReach,
            Self::Unclassified => TranscriptReach::Undetermined,
        }
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::TranscriptionFactorOrChromatin => "transcription factor / chromatin regulator",
            Self::KinaseOrPhosphatase => "kinase / phosphatase",
            Self::MetabolicEnzyme => "metabolic enzyme",
            Self::StructuralOrScaffold => "structural / scaffold",
            Self::TransporterOrChannel => "transporter / channel",
            Self::Receptor => "receptor",
            Self::Unclassified => "unclassified",
        }
    }

    /// Classify from UniProt keyword names.
    ///
    /// Returns the class and the keyword that decided it, so a report can name
    /// its basis instead of asserting a class. [`GeneClass::Unclassified`] with
    /// no keyword is the answer whenever nothing matched, including when the
    /// list is empty: an unclassified gene and a gene we never looked up are
    /// the same claim here, and both are `Undetermined` downstream.
    ///
    /// Order matters. A gene carrying both `Kinase` and `Transferase` is a
    /// kinase; one carrying `Receptor` and `Kinase` is a receptor kinase whose
    /// disease-relevant function is usually the catalytic one, so `Kinase`
    /// wins. Where a gene genuinely has two functions this returns the first
    /// match and the caller keeps the keyword, which is the audit trail for
    /// re-deciding it.
    pub fn from_uniprot_keywords(keywords: &[String]) -> (Self, Option<String>) {
        const RULES: &[(&str, GeneClass)] = &[
            ("kinase", GeneClass::KinaseOrPhosphatase),
            ("phosphatase", GeneClass::KinaseOrPhosphatase),
            (
                "serine/threonine-protein kinase",
                GeneClass::KinaseOrPhosphatase,
            ),
            ("tyrosine-protein kinase", GeneClass::KinaseOrPhosphatase),
            ("dna-binding", GeneClass::TranscriptionFactorOrChromatin),
            (
                "transcription regulation",
                GeneClass::TranscriptionFactorOrChromatin,
            ),
            ("activator", GeneClass::TranscriptionFactorOrChromatin),
            ("repressor", GeneClass::TranscriptionFactorOrChromatin),
            (
                "chromatin regulator",
                GeneClass::TranscriptionFactorOrChromatin,
            ),
            ("ion channel", GeneClass::TransporterOrChannel),
            ("ion transport", GeneClass::TransporterOrChannel),
            ("transport", GeneClass::TransporterOrChannel),
            ("symport", GeneClass::TransporterOrChannel),
            ("antiport", GeneClass::TransporterOrChannel),
            ("receptor", GeneClass::Receptor),
            ("g-protein coupled receptor", GeneClass::Receptor),
            ("ligase", GeneClass::MetabolicEnzyme),
            ("lyase", GeneClass::MetabolicEnzyme),
            ("oxidoreductase", GeneClass::MetabolicEnzyme),
            ("transferase", GeneClass::MetabolicEnzyme),
            ("hydrolase", GeneClass::MetabolicEnzyme),
            ("isomerase", GeneClass::MetabolicEnzyme),
            ("purine biosynthesis", GeneClass::MetabolicEnzyme),
            ("nucleotide biosynthesis", GeneClass::MetabolicEnzyme),
            ("cytoskeleton", GeneClass::StructuralOrScaffold),
            ("structural protein", GeneClass::StructuralOrScaffold),
            ("muscle protein", GeneClass::StructuralOrScaffold),
            ("cell adhesion", GeneClass::StructuralOrScaffold),
        ];

        for (needle, class) in RULES {
            if let Some(kw) = keywords
                .iter()
                .find(|k| k.to_ascii_lowercase().contains(needle))
            {
                return (*class, Some(kw.clone()));
            }
        }
        (Self::Unclassified, None)
    }
}

impl fmt::Display for GeneClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kw(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_kinase_is_classified_and_names_the_keyword_that_did_it() {
        // CDKL5's own UniProt keyword set, reduced to the relevant entries.
        let (class, basis) = GeneClass::from_uniprot_keywords(&kw(&[
            "ATP-binding",
            "Kinase",
            "Serine/threonine-protein kinase",
            "Transferase",
        ]));
        assert_eq!(class, GeneClass::KinaseOrPhosphatase);
        assert_eq!(basis.as_deref(), Some("Kinase"));
    }

    #[test]
    fn kinase_beats_transferase_because_order_decides_a_multi_function_gene() {
        // Every protein kinase is also a transferase. Reversing the rule order
        // would classify every kinase in the genome as a metabolic enzyme and
        // hand it the wrong functional readout.
        let (class, _) = GeneClass::from_uniprot_keywords(&kw(&["Transferase", "Kinase"]));
        assert_eq!(class, GeneClass::KinaseOrPhosphatase);
    }

    #[test]
    fn nothing_matching_is_unclassified_with_no_basis() {
        let (class, basis) =
            GeneClass::from_uniprot_keywords(&kw(&["Acetylation", "Phosphoprotein"]));
        assert_eq!(class, GeneClass::Unclassified);
        assert_eq!(basis, None);

        // And an empty list is the same answer, not a different one.
        let (empty_class, empty_basis) = GeneClass::from_uniprot_keywords(&[]);
        assert_eq!(empty_class, GeneClass::Unclassified);
        assert_eq!(empty_basis, None);
    }

    #[test]
    fn a_transcriptional_assay_reaches_a_transcription_factor_and_never_a_kinase() {
        // The distinction the whole module exists for. It is what decides
        // whether OQ-13's extraction route could ever fill a functional Slot 2
        // for a given target, or whether that target needs OQ-14's assay.
        assert_eq!(
            GeneClass::TranscriptionFactorOrChromatin.transcript_reach(),
            TranscriptReach::Reaches
        );
        assert_eq!(
            GeneClass::KinaseOrPhosphatase.transcript_reach(),
            TranscriptReach::DoesNotReach
        );
        assert_eq!(
            GeneClass::Receptor.transcript_reach(),
            TranscriptReach::ReachesOnlyViaPathwayArm
        );
        assert_eq!(
            GeneClass::Unclassified.transcript_reach(),
            TranscriptReach::Undetermined
        );
    }

    #[test]
    fn every_class_states_what_working_means_and_how_to_read_it() {
        // `Unclassified` is the only one allowed to say "none", and it must say
        // so rather than borrowing another class's readout.
        for c in [
            GeneClass::TranscriptionFactorOrChromatin,
            GeneClass::KinaseOrPhosphatase,
            GeneClass::MetabolicEnzyme,
            GeneClass::StructuralOrScaffold,
            GeneClass::TransporterOrChannel,
            GeneClass::Receptor,
        ] {
            assert_ne!(c.functional_readout(), "none", "{c} has no readout");
            assert_ne!(c.working_means(), "not determined");
        }
        assert_eq!(GeneClass::Unclassified.functional_readout(), "none");
        assert_eq!(GeneClass::default(), GeneClass::Unclassified);
    }

    #[test]
    fn a_ceiling_is_reported_by_its_own_name_and_only_one_is_functional() {
        let all = [
            EvidenceCeiling::Functional,
            EvidenceCeiling::ExpressionProxy,
            EvidenceCeiling::Undetermined,
        ];
        assert_eq!(
            all.map(|c| c.to_string()),
            ["functional", "expression_proxy", "undetermined"]
        );
        assert_eq!(all.map(|c| c.is_functional()), [true, false, false]);
    }

    #[test]
    fn every_class_has_a_distinct_label_and_unclassified_admits_it() {
        let all = [
            GeneClass::TranscriptionFactorOrChromatin,
            GeneClass::KinaseOrPhosphatase,
            GeneClass::MetabolicEnzyme,
            GeneClass::StructuralOrScaffold,
            GeneClass::TransporterOrChannel,
            GeneClass::Receptor,
            GeneClass::Unclassified,
        ];
        let labels: Vec<String> = all.iter().map(|c| c.to_string()).collect();
        assert_eq!(
            labels,
            [
                "transcription factor / chromatin regulator",
                "kinase / phosphatase",
                "metabolic enzyme",
                "structural / scaffold",
                "transporter / channel",
                "receptor",
                "unclassified"
            ]
        );
        assert_eq!(GeneClass::Unclassified.working_means(), "not determined");
    }
}
