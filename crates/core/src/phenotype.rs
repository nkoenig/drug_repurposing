//! Phenotype families, as categories rather than strings (`OQ-6`, `D-039`).
//!
//! Slot 4 asks whether a drug's label warns about **the phenotype we are
//! treating**. Answering that needs a vocabulary, and this project has already
//! learned twice what happens when a vocabulary is a hand-rolled keyword list
//! compared with `contains`: invariant 3 for genes, invariant 6 for tissues.
//! This is the same shape for phenotypes.
//!
//! Three things follow from that, and each corresponds to a defect already made
//! here:
//!
//! 1. **The accession is the identity.** A case already names its phenotypes as
//!    HPO accessions, and `derive_phenotype_hazard_keywords` read **4 of the
//!    155** present across this repo's case files, guessing the rest from
//!    disease-name substrings. `bench/cases/bench_ryr1_0018493.yaml` has carried
//!    `HP:0002047 # Malignant hyperthermia` the whole time, while the gate
//!    searched three canonical triggering agents' labels for `myopathy`. The
//!    typed signal was present and ignored.
//! 2. **A family is a category, not its name.** `Seizure` and
//!    `MalignantHyperthermia` are different claims about the world and neither
//!    is a substring of the other.
//! 3. **Every term here has been observed in a cached label**, with its record
//!    count in the comment. Adding a term means having seen it, not having
//!    imagined it — `hypercoagulable` and `prothrombotic` were in the first
//!    draft of this list and appear in **0** of 5,902 cached label records, so
//!    they are not here.

use serde::{Deserialize, Serialize};

/// A phenotype family a drug label can warn about.
///
/// The list is what this repo's own corpus needs, not a taxonomy: every variant
/// is a family some case file actually asks for, which is why there is no
/// `Hepatotoxicity` here. Extending it is routine; it is the `Tissue` precedent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhenotypeFamily {
    Seizure,
    Myopathy,
    /// Kept separate from [`PhenotypeFamily::Myopathy`] on purpose. MH is a
    /// pharmacogenetic crisis triggered by specific agents, not a chronic
    /// muscle disease, and the agents that trigger it say so in their
    /// `contraindications` while saying nothing about `myopathy`. Folding the
    /// two together is what let desflurane, isoflurane and sevoflurane clear
    /// Slot 4 on a malignant-hyperthermia case (`D-038`).
    MalignantHyperthermia,
    Parkinsonism,
    Thrombosis,
    Cardiomyopathy,
    Arrhythmia,
}

impl PhenotypeFamily {
    pub const ALL: [Self; 7] = [
        Self::Seizure,
        Self::Myopathy,
        Self::MalignantHyperthermia,
        Self::Parkinsonism,
        Self::Thrombosis,
        Self::Cardiomyopathy,
        Self::Arrhythmia,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Seizure => "seizure",
            Self::Myopathy => "myopathy",
            Self::MalignantHyperthermia => "malignant hyperthermia",
            Self::Parkinsonism => "parkinsonism",
            Self::Thrombosis => "thrombosis",
            Self::Cardiomyopathy => "cardiomyopathy",
            Self::Arrhythmia => "arrhythmia",
        }
    }

    /// Terms that, found in a label's warning sections, mean the drug may cause
    /// or worsen this family.
    ///
    /// Counts are records out of the 5,902 cached OpenFDA label records holding
    /// any warning text, measured 2026-10-30. They are here so a later reader
    /// can tell a grounded term from an invented one.
    pub const fn hazard_terms(self) -> &'static [&'static str] {
        match self {
            // seizure 1,316 · convulsion 487 · epilep 1,007 · encephalopathy 322
            Self::Seizure => &[
                "seizure",
                "convulsion",
                "epilep",
                "status epilepticus",
                "encephalopathy",
            ],
            // myopathy 198 · rhabdomyolysis 331 · myasthenia 219 · myositis 94
            Self::Myopathy => &[
                "myopathy",
                "rhabdomyolysis",
                "myasthenia",
                "polymyositis",
                "myositis",
                "muscle necrosis",
            ],
            // malignant hyperthermia 100 · hyperthermia 306 · hyperpyrexia 147
            // · hypermetabolic 65 · malignant hyperpyrexia 5
            Self::MalignantHyperthermia => &[
                "malignant hyperthermia",
                "malignant hyperpyrexia",
                "hyperthermia",
                "hyperpyrexia",
                "hypermetabolic",
            ],
            // parkinson 200 · extrapyramidal 124 · neuroleptic malignant 140
            // · tardive dyskinesia 87 · akathisia 74 · bradykinesia 4.
            // Bare `rigidity` (316) is deliberately absent: its commonest use
            // is `nuchal rigidity`, which is meningeal and not parkinsonian.
            Self::Parkinsonism => &[
                "parkinson",
                "extrapyramidal",
                "neuroleptic malignant",
                "tardive dyskinesia",
                "akathisia",
                "bradykinesia",
            ],
            // thrombosis 467 · thrombotic 398 · embolism 394 · thromboembolism
            // 191 · thrombophlebitis 90
            Self::Thrombosis => &[
                "thrombosis",
                "thrombotic",
                "thromboembolism",
                "embolism",
                "thrombophlebitis",
            ],
            // heart failure 1,298 · cardiomyopathy 263 · myocarditis 191
            // · ejection fraction 156 · cardiotoxicity 64
            Self::Cardiomyopathy => &[
                "cardiomyopathy",
                "cardiotoxicity",
                "myocarditis",
                "heart failure",
                "ejection fraction",
            ],
            // arrhythmia 1,042 · bradycardia 424 · qt prolongation 250
            // · torsade 241 · qtc 194 · ventricular tachycardia 90
            Self::Arrhythmia => &[
                "arrhythmia",
                "torsade",
                "qt prolongation",
                "qtc",
                "ventricular tachycardia",
                "bradycardia",
            ],
        }
    }

    /// The family an HPO accession belongs to, if this vocabulary knows it.
    ///
    /// Only terms observed in this repo's own case files are mapped, and the
    /// comment on each is the label the case file itself carries. An unmapped
    /// accession returns `None`, which is a statement about this table and not
    /// about the patient — the same distinction `TissueMatch::UnknownTerm`
    /// draws.
    pub fn from_hpo(accession: &str) -> Option<Self> {
        let acc = accession.trim();
        Some(match acc {
            // Seizure
            "HP:0001250" // Seizure
            | "HP:0011097" // Epileptic spasms
            | "HP:0002353" // EEG abnormality
            | "HP:0011188" // Focal EEG discharges with secondary generalization
            | "HP:0010841" // Multifocal epileptiform discharges
            | "HP:0002376" // Developmental regression
            => Self::Seizure,

            // Myopathy
            "HP:0003198" // Myopathy
            | "HP:0001324" // Muscle weakness
            | "HP:0003202" // Skeletal muscle atrophy
            | "HP:0002460" // Distal muscle weakness
            | "HP:0003323" // Progressive muscle weakness
            | "HP:0003236" // Elevated circulating creatine kinase concentration
            | "HP:0003394" // Muscle spasm
            | "HP:0011964" // Intermittent painful muscle spasms
            | "HP:0003552" // Muscle stiffness
            => Self::Myopathy,

            // Malignant hyperthermia. `HP:0003552` (muscle stiffness) is
            // deliberately *not* here: rigidity is one sign of an MH crisis and
            // on its own it is a myopathy finding, so mapping it would make
            // every myopathy case an MH case.
            "HP:0002047" => Self::MalignantHyperthermia, // Malignant hyperthermia

            // Parkinsonism
            "HP:0001300" // Parkinsonism
            | "HP:0002063" // Rigidity
            | "HP:0002067" // Bradykinesia
            | "HP:0002322" // Resting tremor
            | "HP:0001332" // Dystonia
            | "HP:0000338" // Hypomimic face
            => Self::Parkinsonism,

            // Thrombosis
            "HP:0002625" // Deep venous thrombosis
            | "HP:0002204" // Pulmonary embolism
            | "HP:0004831" // Recurrent thromboembolism
            | "HP:0004420" // Arterial thrombosis
            | "HP:0002638" // Superficial thrombophlebitis
            | "HP:0030242" // Portal vein thrombosis
            | "HP:0030243" // Hepatic vein thrombosis
            | "HP:0012636" // Retinal vein occlusion
            | "HP:0001976" // Reduced antithrombin III activity
            | "HP:0040246" // Reduced antithrombin antigen
            => Self::Thrombosis,

            // Cardiomyopathy
            "HP:0001638" // Cardiomyopathy
            | "HP:0001722" // High-output congestive heart failure
            | "HP:0031320" // Cardiomyocyte mitochondrial proliferation
            => Self::Cardiomyopathy,

            // Arrhythmia
            "HP:0011675" // Arrhythmia
            | "HP:0004755" // Supraventricular tachycardia
            | "HP:0004756" // Ventricular tachycardia
            | "HP:0003115" // Abnormal EKG
            => Self::Arrhythmia,

            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_accession_the_ryr1_case_has_always_carried_resolves() {
        // `bench/cases/bench_ryr1_0018493.yaml` line 29. The gate ignored it
        // and searched isoflurane's label for `myopathy` instead (`D-038`).
        assert_eq!(
            PhenotypeFamily::from_hpo("HP:0002047"),
            Some(PhenotypeFamily::MalignantHyperthermia)
        );
    }

    #[test]
    fn malignant_hyperthermia_is_not_a_myopathy() {
        // Separate families because they are separate claims, and because the
        // triggering agents name one and not the other.
        let mh = PhenotypeFamily::MalignantHyperthermia.hazard_terms();
        let myo = PhenotypeFamily::Myopathy.hazard_terms();
        assert!(mh.contains(&"malignant hyperthermia"));
        assert!(!myo.contains(&"malignant hyperthermia"));
        assert!(!mh.contains(&"myopathy"));

        // Muscle stiffness is an MH sign and a myopathy finding; mapping it to
        // MH would make every myopathy case an MH case.
        assert_eq!(
            PhenotypeFamily::from_hpo("HP:0003552"),
            Some(PhenotypeFamily::Myopathy)
        );
    }

    #[test]
    fn an_unmapped_accession_is_none_rather_than_a_guess() {
        // A statement about this table, not about the patient.
        assert_eq!(PhenotypeFamily::from_hpo("HP:0000280"), None); // Coarse facial features
        assert_eq!(PhenotypeFamily::from_hpo("HP:9999999"), None);
        assert_eq!(PhenotypeFamily::from_hpo(""), None);
        assert_eq!(PhenotypeFamily::from_hpo("seizure"), None);
    }

    #[test]
    fn every_family_has_grounded_terms_and_a_distinct_label() {
        let mut labels = std::collections::HashSet::new();
        for f in PhenotypeFamily::ALL {
            assert!(!f.hazard_terms().is_empty(), "{f:?} has no hazard terms");
            for t in f.hazard_terms() {
                assert!(!t.is_empty());
                assert_eq!(*t, t.to_ascii_lowercase(), "{t:?} must be lowercase");
            }
            assert!(labels.insert(f.label()), "duplicate label for {f:?}");
        }
        assert_eq!(labels.len(), 7);
    }

    #[test]
    fn terms_measured_at_zero_are_not_in_the_vocabulary() {
        // Both were in the first draft and appear in 0 of 5,902 cached label
        // records. The rule is the same as `tissue`'s: having seen it, not
        // having imagined it.
        for f in PhenotypeFamily::ALL {
            for banned in ["hypercoagulable", "prothrombotic"] {
                assert!(
                    !f.hazard_terms().contains(&banned),
                    "{banned:?} has never been observed in a cached label"
                );
            }
        }
        // And the ambiguous one, dropped because `nuchal rigidity` is meningeal.
        assert!(
            !PhenotypeFamily::Parkinsonism
                .hazard_terms()
                .contains(&"rigidity")
        );
    }
}
