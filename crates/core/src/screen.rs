//! What a proposed wet-lab screen should measure, and what that measurement
//! would reach (`D-074`).
//!
//! `proposed_screens` is the output this system actually produces. Every
//! benchmark figure in this repository emits zero candidates, and `D-073`
//! measured that no corroboration between the available sources can change
//! that, so the screen proposal — which names the measurement that would — is
//! the part a reader acts on.
//!
//! It named one assay for every case. `D-044` built [`GeneClass`] to say what
//! "working" means for a gene and [`Measurand::ceiling_for`] to say how close
//! a measurement gets to showing it, and the proposal read neither: for a
//! kinase it recommended an abundance readout without saying that abundance is
//! a proxy for a kinase, while for a transcription factor the functional
//! readout is reachable from the same libraries and nothing said that either.
//!
//! Both arms are derived from the class here so that the two statements cannot
//! drift: an arm states its [`Measurand`] in the vocabulary Slot 2 requires
//! (`D-043`) and the ceiling is computed from it by existing code rather than
//! restated alongside it.
//!
//! This module **plans**; it does not gate. A screen whose abundance arm tops
//! out at [`EvidenceCeiling::ExpressionProxy`] is the screen to run anyway —
//! abundance is the quantity the paralog-upregulation route asks for, and
//! `D-044` measured that gating on the ceiling withdraws both anchors.

use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;

use crate::candidate::Slot;
use crate::compound::CompoundRef;
use crate::evidence::Measurand;
use crate::gene_class::{EvidenceCeiling, GeneClass, TranscriptReach};
use crate::tissue::Tissue;

/// One arm of a screen: what it measures, and the assay that measures it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenArm {
    /// What this arm measures, in the vocabulary Slot 2 requires (`D-043`).
    /// The ceiling it reaches is computed from this and the gene class and is
    /// deliberately not a field: two statements of one fact drift, which is
    /// how `D-033` happened twice.
    pub measurand: Measurand,
    /// The assay, in the words it would be ordered in.
    pub assay: String,
}

impl ScreenArm {
    /// How close a result from this arm would get to showing the product
    /// works, for a gene of `class` (`D-044`).
    pub fn ceiling(&self, class: GeneClass) -> EvidenceCeiling {
        self.measurand.ceiling_for(class)
    }

    /// Whether a magnitude from this arm could fill Slot 2 at all.
    pub const fn fills_slot2(&self) -> bool {
        self.measurand.can_fill_slot2()
    }
}

/// The cell model a screen should run in, and the tissue category that chose
/// it.
///
/// `basis` is [`Option`] rather than a defaulted [`Tissue`] because a case
/// naming no tissue this table covers gets the generic model, and such a
/// screen **cannot promise Slot 3**: tissue context is a match between two
/// categories (invariant 6), and there is no category here to match.
///
/// `resolved` is kept beside it so the two ways of having no basis stay apart
/// (`D-023`): a case whose labels resolved to a tissue this table has no model
/// for is short a model, and a case whose labels resolved to nothing is short
/// a tissue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellModel {
    pub resolved: Vec<Tissue>,
    pub basis: Option<Tissue>,
    pub model: String,
}

/// What a field carries when it comes from a report written before `D-074`.
/// Not an empty string and not a plausible value: an old record made a
/// different recommendation, under a field these types do not read.
pub const NOT_RECORDED: &str = "(not recorded)";

impl CellModel {
    /// The state of a screen deserialized from a report written before
    /// `D-074`. Not the generic model — that is a recommendation, and this is
    /// the absence of one.
    pub fn not_recorded() -> Self {
        Self {
            resolved: Vec::new(),
            basis: None,
            model: NOT_RECORDED.into(),
        }
    }

    /// Choose a model from the case's target tissues.
    ///
    /// Resolution goes through [`crate::tissue::resolve_all`] for `D-032`'s
    /// reason: the substring version of this function tested
    /// `contains("cortex")`, which GTEx's `Kidney_Cortex` satisfies, so a
    /// kidney case was recommended cortical neurons.
    pub fn for_tissues(target_tissues: &[String]) -> Self {
        let resolved = crate::tissue::resolve_all(target_tissues);
        for (tissue, model) in Self::TABLE {
            if resolved.contains(tissue) {
                return Self {
                    resolved,
                    basis: Some(*tissue),
                    model: (*model).into(),
                };
            }
        }
        Self {
            resolved,
            basis: None,
            model: "Patient-derived iPSC differentiated into disease-relevant primary cell type"
                .into(),
        }
    }

    /// Tissue category to cell model, in priority order. A case naming both
    /// brain and skeletal muscle gets the brain model, because the disease
    /// gene's own tissue is listed first in every case file this repository
    /// holds; the basis field says which one was used, so a reader can
    /// disagree with the choice rather than having to guess it was made.
    const TABLE: &'static [(Tissue, &'static str)] = &[
        (
            Tissue::Brain,
            "Human iPSC-derived NGN2 glutamatergic cortical neurons",
        ),
        (
            Tissue::SkeletalMuscle,
            "Human iPSC-derived skeletal myotubes / primary myoblasts",
        ),
        (Tissue::Heart, "Human iPSC-derived cardiomyocytes"),
        (
            Tissue::PeripheralNerve,
            "Human iPSC-derived peripheral sensory / motor neurons",
        ),
    ];

    /// Whether a result from this model can satisfy Slot 3 for the case it was
    /// proposed for.
    pub const fn can_satisfy_tissue_context(&self) -> bool {
        self.basis.is_some()
    }
}

/// The two arms of a screen for one gene, both derived from its class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenReadouts {
    /// The class every field below was derived from, so a reader can check the
    /// derivation instead of trusting it.
    pub class: GeneClass,
    /// The arm that fills Slot 2: a magnitude on how much gene product is
    /// present, which is the quantity the paralog-upregulation route asks for.
    /// Present for every class, including the ones for which it is a proxy.
    pub abundance: ScreenArm,
    /// The arm that would reach [`EvidenceCeiling::Functional`]. [`None`] only
    /// when the class is undetermined, which is a statement about our
    /// classification and not a claim that no such assay exists (`D-023`).
    pub functional: Option<ScreenArm>,
    /// Whether the functional arm reads out on the same platform as the
    /// abundance arm — the difference between a second analysis of one
    /// experiment and a second experiment.
    pub reach: TranscriptReach,
}

impl ScreenReadouts {
    pub fn for_class(class: GeneClass) -> Self {
        let abundance = ScreenArm {
            measurand: Measurand::TranscriptAndProtein,
            assay: "isoform-specific qPCR or bulk RNA-seq plus isoform-specific Western blot, \
                    with a viability control"
                .into(),
        };
        let functional = functional_assay(class).map(|assay| ScreenArm {
            measurand: Measurand::Activity,
            assay: assay.into(),
        });
        Self {
            class,
            abundance,
            functional,
            reach: class.transcript_reach(),
        }
    }

    /// The state of a screen deserialized from a report written before
    /// `D-074`. That report recommended one assay for every gene and recorded
    /// no class, so neither arm can be reconstructed: the measurand is
    /// [`Measurand::Unspecified`], which fills no slot, and the ceiling is
    /// [`EvidenceCeiling::Undetermined`] rather than a guess.
    pub fn not_recorded() -> Self {
        Self {
            class: GeneClass::Unclassified,
            abundance: ScreenArm {
                measurand: Measurand::Unspecified,
                assay: NOT_RECORDED.into(),
            },
            functional: None,
            reach: TranscriptReach::Undetermined,
        }
    }

    /// What the abundance arm alone would reach. [`EvidenceCeiling::ExpressionProxy`]
    /// for every determined class, because how much product exists is not what
    /// any of these classes' functional readout asks.
    pub fn abundance_ceiling(&self) -> EvidenceCeiling {
        self.abundance.ceiling(self.class)
    }

    /// One sentence saying why the functional arm is in the screen, in the
    /// terms the class makes available. [`None`] when the class is
    /// undetermined, where there is nothing to say and a guess would be worse
    /// than silence.
    pub fn why_functional(&self) -> Option<String> {
        let arm = self.functional.as_ref()?;
        let same_platform = match self.reach {
            TranscriptReach::Reaches => {
                " It reads out from the same libraries as the abundance arm, so it is an extra \
                 analysis and not an extra experiment."
            }
            TranscriptReach::ReachesOnlyViaPathwayArm => {
                " It reaches the abundance arm's platform only through this class's \
                 transcriptional arm."
            }
            TranscriptReach::DoesNotReach => {
                " No transcriptional readout reaches it, so it is a second experiment."
            }
            TranscriptReach::Undetermined => "",
        };
        Some(format!(
            "For a {}, working means {}, which the abundance arm cannot show: it reaches \
             {} at best. The arm that shows it measures {}.{}",
            self.class.label(),
            self.class.working_means(),
            EvidenceCeiling::ExpressionProxy,
            arm.assay,
            same_platform
        ))
    }
}

/// Approved drugs this run already considered for a screen's target, with what
/// blocks each one today.
///
/// Two states rather than a possibly-empty list, for `D-023`'s reason: Engine S
/// proposes a screen before any compound has been resolved, so an empty vector
/// at that point would read as "no drug is waiting on this measurement" when
/// what it means is that nobody has looked.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shortlist {
    /// The approval gate has not been applied. Filled by Layer 3, which is
    /// where invariant 7's resolution happens.
    #[default]
    NotAssembled,
    Assembled(AssembledShortlist),
}

impl Shortlist {
    /// The entries, or an empty slice when nothing was assembled. Callers that
    /// need to tell the two apart must match on the enum; this is for printing
    /// a list whose header already says which state it is in.
    pub fn entries(&self) -> &[ShortlistEntry] {
        match self {
            Self::NotAssembled => &[],
            Self::Assembled(a) => &a.entries,
        }
    }
}

/// A shortlist that has been through the approval gate, reported with its own
/// denominators (`D-019`: a tally has a population).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssembledShortlist {
    /// Every compound this run considered for the target, before the gate.
    pub considered: usize,
    /// How many of those are not emittable drugs (invariant 7). A screen
    /// shortlist is a list of things a bench can buy and dose, so these are
    /// counted and not listed.
    pub not_approved: usize,
    /// The same number split by state, keyed by [`crate::compound::RegulatoryStatus::kind`].
    /// Six states are six different claims and this one number would
    /// otherwise flatten them: measured on the CDKL5 anchor, one of the seven
    /// is `ambiguous_combination` — `Adenosine`, whose only matching SPL label
    /// is a two-ingredient topical product. Adenosine **is** an approved drug;
    /// what failed is our query, not its approval, and a bare "not approved"
    /// would have said the opposite (`D-023`).
    #[serde(default)]
    pub not_approved_by_kind: BTreeMap<String, usize>,
    /// The approved drugs, closest to emittable first. **The order is a stated
    /// basis and not a score**: fewest blocking slots first, then by name. A
    /// position in this list is not a rank (`D-042`), and there is no
    /// confidence to sort by, because a drug on this list has an unfilled slot
    /// by definition.
    pub entries: Vec<ShortlistEntry>,
    /// Drugs with a mechanistic rationale against the **disease gene's**
    /// pathway rather than against this screen's target (`D-079`).
    ///
    /// A separate population with its own denominators, never folded into
    /// `entries` or the counts above, because the two answer different
    /// questions: an entry above was considered *for this target* and has a
    /// slot record against it, while a comparator here has none and never
    /// will until something measures it. Folding them would be `D-019`'s
    /// error, and leaving them out is what made the blinded CDKL5 anchor
    /// propose a CDKL2 screen whose shortlist named four cytotoxics and not
    /// the drug the same report had already placed in this pathway.
    #[serde(default)]
    pub comparators: ComparatorList,
}

/// Pathway comparators for a screen, with their own denominators
/// (`D-079`; `D-019`: a tally has a population).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ComparatorList {
    /// Every comparator the run surfaced for the case, before the gate.
    pub considered: usize,
    /// How many of those are not emittable drugs (invariant 7). Counted and
    /// not listed, exactly as on the shortlist.
    pub not_approved: usize,
    /// The same number split by [`crate::compound::RegulatoryStatus::kind`].
    pub not_approved_by_kind: BTreeMap<String, usize>,
    /// The approved comparators. **The order is a stated basis and not a
    /// score**: by name, because a comparator has neither blocking slots to
    /// sort by nor a confidence, which is why the shortlist's own ordering
    /// basis does not apply here (`OQ-39`).
    pub entries: Vec<PathwayComparator>,
}

/// One drug with a pathway rationale against the disease gene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PathwayComparator {
    /// The resolved identity and regulatory standing (invariant 7).
    pub compound: CompoundRef,
    /// The pathway nodes it acts on — the reason it is here, and not this
    /// screen's target.
    ///
    /// A list, sorted and deduplicated, because one drug reaches a pathway
    /// through more than one node: on the ADSS1 anchor seven drugs arrive
    /// through both IMPDH1 and IMPDH2 (`D-078`). Showing one of them would
    /// make a line a human reads depend on the order Open Targets answered
    /// in, which is the tie `D-074` removed from the shortlist.
    pub pathway_nodes: Vec<String>,
    /// What it does to those nodes, sorted and deduplicated for the same
    /// reason. Usually one statement: Open Targets gives a drug the same
    /// mechanism string for every node of a family.
    pub mechanisms: Vec<String>,
}

impl PathwayComparator {
    /// One comparator from one Engine P row, before the merge in
    /// [`ComparatorList::assemble`].
    pub fn new(
        compound: CompoundRef,
        pathway_node: impl Into<String>,
        mechanism: impl Into<String>,
    ) -> Self {
        Self {
            compound,
            pathway_nodes: vec![pathway_node.into()],
            mechanisms: vec![mechanism.into()],
        }
    }
}

/// One drug on a screen's shortlist.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShortlistEntry {
    /// The resolved identity and regulatory standing (invariant 7). Never a
    /// bare name: the previous shortlist was a `Vec<String>` and could not
    /// express that an entry was a screening-library id rather than a drug,
    /// which is how `D-036` happened.
    pub compound: CompoundRef,
    /// The slots that block this drug today, in contract order.
    pub blocked_by: Vec<Slot>,
    /// Whether this screen's result is the only thing between this drug and
    /// emission — every slot that blocks it is one this screen fills.
    pub unblocked_by_this_screen: bool,
}

impl AssembledShortlist {
    /// Assemble from what a run already holds: one `(compound, blocking
    /// slots)` pair per candidate considered for this target, the slots this
    /// screen would fill, and the case's pathway comparators (`D-079`).
    ///
    /// Drops the compounds invariant 7 refuses and counts them, keeps one
    /// entry per compound, and orders by the basis
    /// [`AssembledShortlist::entries`] documents. The comparators go through
    /// [`ComparatorList::assemble`] and are counted separately throughout.
    pub fn assemble(
        considered: impl IntoIterator<Item = (CompoundRef, Vec<Slot>)>,
        fills: &[Slot],
        comparators: impl IntoIterator<Item = PathwayComparator>,
    ) -> Self {
        let mut total = 0usize;
        let mut not_approved = 0usize;
        let mut not_approved_by_kind: BTreeMap<String, usize> = BTreeMap::new();
        let mut entries: Vec<ShortlistEntry> = Vec::new();
        // Each entry's identity, held beside it rather than re-derived for
        // every entry on every record: the scan below is linear, and deriving
        // a key inside it made the dedup quadratic in allocations as well as
        // in comparisons.
        let mut keys: Vec<String> = Vec::new();
        for (compound, mut blocked_by) in considered {
            total += 1;
            if !compound.is_emittable() {
                not_approved += 1;
                *not_approved_by_kind
                    .entry(compound.status().kind().to_string())
                    .or_default() += 1;
                continue;
            }
            blocked_by.sort_unstable();
            blocked_by.dedup();
            let unblocked_by_this_screen =
                !blocked_by.is_empty() && blocked_by.iter().all(|s| fills.contains(s));
            // One rule for "the same drug", shared with the counts built from
            // this list (`D-078`): the accession where the label agrees with
            // the name, never a bare name. Matching on the name merged two
            // products that share one, and kept apart two records of one
            // product that two sources spell differently.
            let identity = compound.identity_key();
            if let Some(existing) = keys
                .iter()
                .position(|k| *k == identity)
                .map(|i| &mut entries[i])
            {
                // The same drug reaches a target through more than one engine.
                // Keep the record closest to emittable rather than whichever
                // engine ran last, and at equal distance keep the one this
                // screen completes: the entry answers whether *some* route for
                // this drug is one screen from emission, and resolving the tie
                // by engine order would make that answer -- and the run total
                // built from it -- depend on iteration order.
                let closer = blocked_by.len() < existing.blocked_by.len();
                let completed_at_equal_distance = blocked_by.len() == existing.blocked_by.len()
                    && unblocked_by_this_screen
                    && !existing.unblocked_by_this_screen;
                if closer || completed_at_equal_distance {
                    existing.blocked_by = blocked_by;
                    existing.unblocked_by_this_screen = unblocked_by_this_screen;
                }
                continue;
            }
            keys.push(identity);
            entries.push(ShortlistEntry {
                compound,
                blocked_by,
                unblocked_by_this_screen,
            });
        }
        entries.sort_by(|a, b| {
            a.blocked_by
                .len()
                .cmp(&b.blocked_by.len())
                .then_with(|| a.compound.name().cmp(b.compound.name()))
        });
        Self {
            considered: total,
            not_approved,
            not_approved_by_kind,
            entries,
            comparators: ComparatorList::assemble(comparators),
        }
    }

    /// How many entries this screen alone would unblock. The figure that says
    /// what running it buys.
    pub fn unblocked_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.unblocked_by_this_screen)
            .count()
    }

    /// Whether any listed drug's Slot 4 passed, i.e. whether the reader is
    /// being shown a drug this system has cleared on safety.
    ///
    /// True is exactly the case where [`SLOT4_ON_A_SHORTLISTED_DRUG`] has to
    /// be printed (`D-075`): a slot absent from `blocked_by` is one that is
    /// filled and passed, so the entry carries a safety result and the mark
    /// saying this screen is the only thing missing reads as a clearance.
    pub fn lists_a_drug_whose_safety_check_passed(&self) -> bool {
        self.entries
            .iter()
            .any(|e| !e.blocked_by.contains(&Slot::SafetyDirection))
    }
}

impl ComparatorList {
    /// Apply invariant 7, merge the rows that are one drug, and order by
    /// name.
    ///
    /// One drug reaches a pathway through more than one node, so those rows
    /// merge into one entry carrying both nodes. `D-078`'s `identity_key()`
    /// is the rule for "the same drug" — so `ALLOPURINOL SODIUM`, whose
    /// label names another product, stays a separate row rather than merging
    /// into allopurinol's, and that visible duplication is `OQ-38` rather
    /// than two drugs.
    pub fn assemble(comparators: impl IntoIterator<Item = PathwayComparator>) -> Self {
        let mut considered = 0usize;
        let mut not_approved = 0usize;
        let mut not_approved_by_kind: BTreeMap<String, usize> = BTreeMap::new();
        let mut entries: Vec<PathwayComparator> = Vec::new();
        let mut keys: Vec<String> = Vec::new();
        for c in comparators {
            considered += 1;
            if !c.compound.is_emittable() {
                not_approved += 1;
                *not_approved_by_kind
                    .entry(c.compound.status().kind().to_string())
                    .or_default() += 1;
                continue;
            }
            let identity = c.compound.identity_key();
            match keys.iter().position(|k| *k == identity) {
                Some(i) => {
                    let existing: &mut PathwayComparator = &mut entries[i];
                    existing.pathway_nodes.extend(c.pathway_nodes);
                    existing.mechanisms.extend(c.mechanisms);
                }
                None => {
                    keys.push(identity);
                    entries.push(c);
                }
            }
        }
        for e in &mut entries {
            e.pathway_nodes.sort();
            e.pathway_nodes.dedup();
            e.mechanisms.sort();
            e.mechanisms.dedup();
        }
        entries.sort_by(|a, b| a.compound.name().cmp(b.compound.name()));
        Self {
            considered,
            not_approved,
            not_approved_by_kind,
            entries,
        }
    }

    /// Whether Engine P surfaced nothing at all for this case, which is not
    /// the same claim as surfacing records of which none is a drug
    /// (`D-023`). The second case still has counts worth printing.
    pub fn nothing_surfaced(&self) -> bool {
        self.considered == 0
    }
}

/// What a pathway comparator on a screen's shortlist is and is not
/// (`D-079`).
///
/// Printed above the comparator block, because the list exists to answer "and
/// which drugs would this screen decide about" and the honest answer carries
/// its own caveat: nothing has measured these against this target, which is
/// the whole reason they are on a screen proposal and not in the shortlist
/// above it. On the blinded CDKL5 anchor the one that matters is allopurinol,
/// surfaced on XDH — the correct mechanism — and never on CDKL2, where no
/// public source names the pair at all (`D-046`, `D-057`).
pub const PATHWAY_COMPARATORS_ON_A_SCREEN: &str = "these act on the disease gene's own pathway and NOT on this screen's target; no source \
     measured any of them against this target, the run proposed none of them for it, and a \
     comparator here has no slot record to be one screen away from — dosing it is a question \
     this screen could answer, not a candidate it would complete (`D-079`)";

/// What a screen result has to carry before it can become a
/// [`crate::evidence::MeasuredEffect`], and therefore before it can fill
/// Slot 2.
///
/// These are the required arguments of `MeasuredEffect::new` stated for a
/// reader who is designing the experiment rather than calling the
/// constructor. **Adding a required argument there means adding a line
/// here** — `crates/core/tests/a_screen_states_what_its_result_must_carry.rs`
/// fails if the two drift on the fields it can see.
pub const SLOT2_RESULT_REQUIREMENTS: &[&str] = &[
    "a magnitude with its direction, not a rank, z-score, p-value or enrichment statistic (`D-033`)",
    "what it is a fold of: baseline and reference levels measured in the same system (`D-044`)",
    "the condition it was measured at: dose, timepoint and cell system (`D-048`)",
    "what was measured: transcript, protein or activity (`D-043`)",
];

/// What a passing Slot 4 on a shortlisted drug does and does not establish
/// (`D-075`, resolving `OQ-35`).
///
/// Printed wherever a reader is shown a drug whose Slot 4 passed — under a
/// shortlist when
/// [`AssembledShortlist::lists_a_drug_whose_safety_check_passed`] holds, and
/// under a benchmark run's screen totals, whose `unblocked` figure counts
/// exactly those drugs. One statement printed in both places rather than two
/// statements of one fact, which drift.
///
/// It says what the check asked and **not** what the label contains, because
/// those differ: a hazard match the label's own indication accounts for is
/// `SafetyFlagKind::DiscountedClinicalSetting`, which never blocks (`D-039`),
/// so a cleared label may warn about the very phenotype being treated —
/// dantrolene's shape. Since `D-076` the withheld record of each shortlisted
/// drug carries the tier and every flag, so the sentence can point there
/// instead of hedging.
///
/// What it does rule out is proportionality: `RiskTier` is set from hazard
/// matches rather than from what kind of drug it is. On the CDKL5 anchor the
/// two drugs this is about are a glioma-surgery photosensitiser and a
/// vinca-alkaloid chemotherapeutic, and both passed correctly by the rule
/// Slot 4 has.
pub const SLOT4_ON_A_SHORTLISTED_DRUG: &str = "a passing safety_direction means only that the phenotype-hazard check found nothing \
     blocking on the drug's label; a match the label's own indication accounts for does not \
     block and is listed on that drug's withheld record (`D-039`, `D-076`), and nothing asked \
     whether the drug's own risk is proportionate to a quality-of-life indication (`D-075`)";

/// The assay that would read a class's functional readout.
///
/// [`None`] for [`GeneClass::Unclassified`]: a readout we could not derive is
/// not an abundance readout, and must not quietly become one.
fn functional_assay(class: GeneClass) -> Option<&'static str> {
    Some(match class {
        GeneClass::TranscriptionFactorOrChromatin => {
            "the controlled gene program, by RNA-seq of the target genes"
        }
        GeneClass::KinaseOrPhosphatase => {
            "phospho-occupancy on a named substrate, by phospho-specific immunoassay or targeted \
             phosphoproteomics"
        }
        GeneClass::MetabolicEnzyme => "pathway flux or the metabolite pool, by targeted LC-MS",
        GeneClass::StructuralOrScaffold => {
            "complex stoichiometry at the correct location, by co-immunoprecipitation or imaging"
        }
        GeneClass::TransporterOrChannel => {
            "conductance or solute flux, by electrophysiology or a transport assay"
        }
        GeneClass::Receptor => "downstream pathway activation after a ligand challenge",
        GeneClass::Unclassified => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kinase_screen_names_the_assay_the_abundance_arm_cannot_replace() {
        // CDKL2, the project's own primary target.
        let r = ScreenReadouts::for_class(GeneClass::KinaseOrPhosphatase);
        assert_eq!(r.abundance_ceiling(), EvidenceCeiling::ExpressionProxy);
        assert!(r.abundance.fills_slot2(), "abundance still fills Slot 2");
        let f = r
            .functional
            .as_ref()
            .expect("a kinase has a functional arm");
        assert_eq!(f.measurand, Measurand::Activity);
        assert_eq!(f.ceiling(r.class), EvidenceCeiling::Functional);
        assert!(f.assay.contains("phospho-occupancy"));
        assert_eq!(r.reach, TranscriptReach::DoesNotReach);
        assert!(r.why_functional().unwrap().contains("second experiment"));
    }

    #[test]
    fn a_transcription_factor_reaches_its_functional_readout_on_the_same_platform() {
        // The case that makes the per-class derivation worth having: the same
        // assay list would have been printed for this gene and for a kinase.
        let r = ScreenReadouts::for_class(GeneClass::TranscriptionFactorOrChromatin);
        assert_eq!(r.reach, TranscriptReach::Reaches);
        assert!(
            r.why_functional()
                .unwrap()
                .contains("not an extra experiment")
        );
        // Abundance of the factor itself is still a proxy: the functional
        // readout is a different measurement on the same platform, not the
        // same measurement.
        assert_eq!(r.abundance_ceiling(), EvidenceCeiling::ExpressionProxy);
    }

    #[test]
    fn an_unclassified_gene_gets_no_functional_arm_and_no_invented_one() {
        let r = ScreenReadouts::for_class(GeneClass::Unclassified);
        assert!(r.functional.is_none());
        assert!(r.why_functional().is_none());
        // Not a quiet `Functional`, and not a quiet `ExpressionProxy` either.
        assert_eq!(r.abundance_ceiling(), EvidenceCeiling::Undetermined);
        assert_eq!(r.reach, TranscriptReach::Undetermined);
    }

    /// An approved drug with **its own** accession.
    ///
    /// One accession for every name would make this fixture assert that two
    /// drugs are one drug, which is what the shortlist's dedup now reads
    /// (`D-078`): identity is an accession, so a fixture that shares one is
    /// not a fixture about two drugs. A name is deliberately **not** enough
    /// to mint one — invariant 7 says no constructor makes an approved status
    /// out of a name — so a new drug here names its own value rather than
    /// deriving it.
    ///
    /// Each value is one this repository already holds for that compound,
    /// not one typed from memory: sirolimus and allopurinol in
    /// `crates/store/tests/fixtures/adss1.json` and
    /// `crates/layer3/tests/fixtures/openfda/allopurinol.json`, metformin in
    /// `crates/core/tests/a_screen_states_what_its_result_must_carry.rs`,
    /// clozapine in `crates/layer3/tests/fixtures/openfda/clozapine.json`, and
    /// vinorelbine as the CDKL5 anchor's own run resolved it. Nothing here
    /// asserts on a value; what the tests need is that two drugs do not share
    /// one.
    fn approved(name: &str) -> CompoundRef {
        use crate::compound::{ApprovalPathway, CompoundAccession, RegulatoryStatus};
        let unii = match name.to_ascii_uppercase().as_str() {
            "SIROLIMUS" => "W36ZG6FT64",
            "ALLOPURINOL" => "63CZ7GJN5I",
            "METFORMIN" => "786Z46389E",
            "CLOZAPINE" => "J60AR2IKIC",
            "VINORELBINE" => "253GQW851Q",
            other => panic!("name {other}'s own accession rather than borrowing another drug's"),
        };
        CompoundRef::new(
            name,
            RegulatoryStatus::Approved {
                pathway: ApprovalPathway::NewDrug,
                application_number: "NDA021083".into(),
                accession: CompoundAccession::unii(unii).unwrap(),
            },
        )
    }

    fn comparator(name: &str, node: &str) -> PathwayComparator {
        PathwayComparator::new(approved(name), node, format!("acts on {node}"))
    }

    #[test]
    fn comparators_are_a_separate_population_with_their_own_denominators() {
        // One drug through two nodes is one row, an unresolved compound is
        // counted and not listed, and the order is by name because there is
        // nothing to rank by: a comparator has no blocking slots (`D-079`).
        let c = ComparatorList::assemble([
            comparator("Sirolimus", "MTOR"),
            comparator("Allopurinol", "XDH"),
            comparator("Allopurinol", "XDH2"),
            PathwayComparator::new(CompoundRef::unresolved("Topiroxostat"), "XDH", "inhibitor"),
        ]);
        assert_eq!(c.considered, 4);
        assert_eq!(c.not_approved, 1);
        assert_eq!(c.not_approved_by_kind.get("unresolved"), Some(&1));
        assert_eq!(
            c.entries
                .iter()
                .map(|e| e.compound.name())
                .collect::<Vec<_>>(),
            vec!["Allopurinol", "Sirolimus"]
        );
        // Both nodes kept and sorted, so the line does not depend on the
        // order Open Targets answered in.
        assert_eq!(c.entries[0].pathway_nodes, vec!["XDH", "XDH2"]);
        assert_eq!(c.entries[0].mechanisms, vec!["acts on XDH", "acts on XDH2"]);
        assert!(!c.nothing_surfaced());
    }

    #[test]
    fn a_shortlists_own_counts_do_not_move_when_comparators_are_added() {
        // `D-019`'s rule as a test: `considered`, `not_approved` and
        // `unblocked_count` are about the drugs considered for this target,
        // and a comparator was considered for the disease gene's pathway.
        let considered = [(approved("Vinorelbine"), vec![Slot::CompoundToTarget])];
        let without =
            AssembledShortlist::assemble(considered.clone(), &[Slot::CompoundToTarget], []);
        let with = AssembledShortlist::assemble(
            considered,
            &[Slot::CompoundToTarget],
            [comparator("Allopurinol", "XDH")],
        );
        assert_eq!(with.considered, without.considered);
        assert_eq!(with.not_approved, without.not_approved);
        assert_eq!(with.entries, without.entries);
        assert_eq!(with.unblocked_count(), without.unblocked_count());
        assert!(without.comparators.nothing_surfaced());
        assert_eq!(with.comparators.entries.len(), 1);
    }

    #[test]
    fn the_shortlist_counts_what_is_not_a_drug_instead_of_listing_it() {
        // Measured on the CDKL5 anchor before this existed: of the five
        // compounds the screen listed as drugs to screen, two were Broad
        // screening-library ids, one was a tool compound and one was a
        // cytotoxic chemotherapeutic. `D-036` made a candidate a resolved,
        // approved drug and left this output a `Vec<String>`.
        let s = AssembledShortlist::assemble(
            [
                (
                    CompoundRef::unresolved("BRD-A47364545"),
                    vec![Slot::CompoundToTarget],
                ),
                (approved("Vinorelbine"), vec![Slot::CompoundToTarget]),
                (
                    CompoundRef::unresolved("oncrasin-1"),
                    vec![Slot::CompoundToTarget],
                ),
            ],
            &[Slot::CompoundToTarget],
            [],
        );
        assert_eq!((s.considered, s.not_approved, s.entries.len()), (3, 2, 1));
        assert_eq!(s.entries[0].compound.name(), "Vinorelbine");
        // And the two are reported by state, because "we could not resolve it"
        // and "it is not a drug" are different claims (`D-023`).
        assert_eq!(s.not_approved_by_kind.get("unresolved"), Some(&2));
        assert_eq!(s.not_approved_by_kind.get("ambiguous_combination"), None);
    }

    #[test]
    fn a_listed_drug_whose_safety_slot_is_not_blocking_is_one_the_system_cleared() {
        // The predicate behind `SLOT4_ON_A_SHORTLISTED_DRUG` (`D-075`). A slot
        // absent from `blocked_by` is filled and passed, so Vinorelbine here
        // carries a passing Slot 4 -- which is what happened on the CDKL5
        // anchor, correctly by the rule Slot 4 has.
        let cleared = AssembledShortlist::assemble(
            [(approved("Vinorelbine"), vec![Slot::CompoundToTarget])],
            &[Slot::CompoundToTarget],
            [],
        );
        assert!(cleared.lists_a_drug_whose_safety_check_passed());
        assert_eq!(cleared.unblocked_count(), 1);

        let not_cleared = AssembledShortlist::assemble(
            [(
                approved("Vinorelbine"),
                vec![Slot::CompoundToTarget, Slot::SafetyDirection],
            )],
            &[Slot::CompoundToTarget],
            [],
        );
        assert!(!not_cleared.lists_a_drug_whose_safety_check_passed());
        // And this screen does not unblock it, because Slot 4 still blocks.
        assert_eq!(not_cleared.unblocked_count(), 0);

        // An empty list clears nobody: there is no drug to qualify a note
        // about, which is not the same as having nothing to say (`D-023`).
        let empty = AssembledShortlist::assemble(
            [(CompoundRef::unresolved("BRD-A47364545"), vec![])],
            &[Slot::CompoundToTarget],
            [],
        );
        assert!(!empty.lists_a_drug_whose_safety_check_passed());
    }

    #[test]
    fn two_routes_to_one_drug_at_the_same_distance_do_not_depend_on_engine_order() {
        // One route is blocked by Slot 3 and the other by Slot 2. Both are one
        // slot from emission and only the second is a slot this screen fills,
        // so whether this drug reads as one screen away must not depend on
        // which engine was pushed first -- `unblocked_count()` is summed into
        // a published run total.
        let fills = [Slot::CompoundToTarget];
        let by_tissue = (approved("Vinorelbine"), vec![Slot::TissueContext]);
        let by_effect = (approved("Vinorelbine"), vec![Slot::CompoundToTarget]);
        for order in [
            vec![by_tissue.clone(), by_effect.clone()],
            vec![by_effect, by_tissue],
        ] {
            let s = AssembledShortlist::assemble(order, &fills, []);
            assert_eq!(s.entries.len(), 1, "one entry per drug");
            assert_eq!(s.entries[0].blocked_by, vec![Slot::CompoundToTarget]);
            assert_eq!(s.unblocked_count(), 1);
        }
    }

    #[test]
    fn a_drug_with_nothing_blocking_it_is_not_advertised_as_one_screen_away() {
        // An approved drug with all four slots filled is emitted, so one here
        // is a defect upstream. `all()` over an empty set is vacuously true,
        // which would mark a drug for which nothing is missing as needing only
        // this screen -- `D-035`'s shape inside `D-074`'s own output.
        let s = AssembledShortlist::assemble(
            [(approved("Sirolimus"), vec![])],
            &[Slot::CompoundToTarget],
            [],
        );
        assert_eq!(s.entries.len(), 1);
        assert!(!s.entries[0].unblocked_by_this_screen);
        assert_eq!(s.unblocked_count(), 0);
        // It is still a drug whose Slot 4 passed, so what that passage covers
        // still has to be said (`D-075`).
        assert!(s.lists_a_drug_whose_safety_check_passed());
    }

    #[test]
    fn one_entry_per_drug_and_the_order_is_the_stated_basis() {
        // The ADSS1 anchor's shortlist spent one of its five slots on a repeat
        // of another, because it was `hits.iter().take(5)`.
        let s = AssembledShortlist::assemble(
            [
                (
                    approved("Sirolimus"),
                    vec![Slot::CompoundToTarget, Slot::TissueContext],
                ),
                (approved("Sirolimus"), vec![Slot::CompoundToTarget]),
                (approved("Allopurinol"), vec![Slot::CompoundToTarget]),
            ],
            &[Slot::CompoundToTarget],
            [],
        );
        assert_eq!(s.entries.len(), 2, "one entry per drug");
        // Both are blocked by one slot now, so the tie breaks by name — and
        // Sirolimus kept the record closest to emittable, not the one the last
        // engine happened to write.
        assert_eq!(s.entries[0].compound.name(), "Allopurinol");
        assert_eq!(s.entries[1].blocked_by, vec![Slot::CompoundToTarget]);
        assert_eq!(s.unblocked_count(), 2);
    }

    #[test]
    fn a_drug_blocked_by_something_this_screen_does_not_measure_is_not_marked() {
        let s = AssembledShortlist::assemble(
            [
                (approved("Allopurinol"), vec![Slot::CompoundToTarget]),
                (approved("Clozapine"), vec![Slot::SafetyDirection]),
                (
                    approved("Metformin"),
                    vec![Slot::CompoundToTarget, Slot::SafetyDirection],
                ),
            ],
            &[Slot::CompoundToTarget, Slot::TissueContext],
            [],
        );
        assert_eq!(s.unblocked_count(), 1);
        let marked: Vec<&str> = s
            .entries
            .iter()
            .filter(|e| e.unblocked_by_this_screen)
            .map(|e| e.compound.name())
            .collect();
        assert_eq!(marked, vec!["Allopurinol"]);
        // A safety failure is not a measurement this screen can supply, so
        // running it would leave Clozapine exactly where it is.
        assert_eq!(s.entries[0].blocked_by.len(), 1);
    }

    #[test]
    fn a_kidney_case_is_not_recommended_cortical_neurons() {
        // `D-032`: the substring version of this table tested
        // `contains("cortex")`, and GTEx spells a kidney tissue
        // `Kidney_Cortex`.
        let m = CellModel::for_tissues(&["Kidney_Cortex".into()]);
        assert_eq!(m.resolved, vec![Tissue::Kidney]);
        assert_eq!(m.basis, None);
        assert!(!m.model.contains("neuron"), "{}", m.model);
        assert!(
            !m.can_satisfy_tissue_context(),
            "the table has no kidney model, so this screen cannot promise Slot 3"
        );
    }

    #[test]
    fn a_case_with_no_resolvable_tissue_cannot_promise_slot_3() {
        let m = CellModel::for_tissues(&[]);
        assert_eq!(m.basis, None);
        assert!(m.resolved.is_empty(), "short a tissue, not short a model");
        assert!(!m.can_satisfy_tissue_context());

        let brain = CellModel::for_tissues(&["central nervous system".into()]);
        assert_eq!(brain.basis, Some(Tissue::Brain));
        assert!(brain.can_satisfy_tissue_context());
        assert!(brain.model.contains("NGN2"));
    }
}
