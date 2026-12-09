//! The disease-model route (`D-084`): a drug a paper reports improving a
//! model of the case's own disease.
//!
//! The paralog route's [`crate::Candidate`] says "this drug raises this
//! target gene by this much". A result here names no target: it says a drug
//! was tested in cells or animals carrying the disease and something got
//! better. The two are different claims, so this is a separate type with its
//! own four slots, reported apart from the paralog route and never counted
//! with it.
//!
//! Every result is a model's reading of a paper. It may fill a slot only
//! when [`SurveyTrust`] has been measured on a hand-read gold set and clears
//! the bar, and only when the team has set a [`Replication`] rule. Neither
//! has a default (`D-028`). Until both hold, a result is a
//! [`DiseaseModelLead`] that says which slot is short and why.

use crate::candidate::{RiskTier, SafetyFlag, SafetyVerdict, WithheldSafety};
use crate::compound::CompoundRef;
use crate::tissue::{self, Tissue};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;

/// What an intervention did to the readout, in the model's reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Improved,
    Worsened,
    NoEffect,
    /// Changed, with no statement of whether that is better.
    Changed,
    NotStated,
}

impl Effect {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Improved => "improved",
            Self::Worsened => "worsened",
            Self::NoEffect => "no effect",
            Self::Changed => "changed",
            Self::NotStated => "not stated",
        }
    }
}

/// One result a paper reports for a compound, as a model read it and the
/// program checked it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelResult {
    /// The paper, as the survey keys it: `PMID:33888873`.
    pub paper: String,
    pub pmid: Option<u64>,
    pub pmcid: Option<String>,
    /// Whether the paper's title or abstract names the case's gene or
    /// disease. Read from the search record, not from the model.
    pub paper_names_the_disease: bool,
    /// The piece of the paper it was read in: `Fig. 5`, `Results text`.
    pub piece: String,
    pub system: String,
    pub readout: String,
    pub effect: Effect,
    pub value: String,
    /// What the program checked the reading against, in words.
    pub checked: String,
    /// Read off an image with nothing in the legend to check it against.
    /// Such a result is shown and supports nothing.
    pub image_only: bool,
    /// The model's word that the system carries the disease: a patient's
    /// cells, or cells or animals lacking the gene.
    pub in_a_disease_model: bool,
    /// The tissue the system is, in the model's word, as one of the
    /// project's categories.
    pub tissue: Option<Tissue>,
    /// The model that read it.
    pub reader: String,
    pub fetched_on: NaiveDate,
}

/// A survey reader's measured precision on the hand-read gold set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurveyTrustScore {
    /// The reader scored, as a reading names it: `claude-code:<model>`.
    pub reader: String,
    /// The gold file's contents, so a score over an edited copy is visible.
    pub gold_sha256: String,
    /// Gold pieces the reader had read.
    pub pieces: usize,
    /// Findings the reader's checked readings held on those pieces.
    pub proposed: usize,
    /// Of those, the ones a person's reading of the piece also holds.
    pub correct: usize,
    pub scored_on: NaiveDate,
}

impl SurveyTrustScore {
    pub fn precision(&self) -> Option<f64> {
        (self.proposed > 0).then(|| self.correct as f64 / self.proposed as f64)
    }
}

/// The bar a score must clear. The team's to set; there is no default.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SurveyBar {
    pub min_precision: f64,
    pub min_proposed: usize,
}

/// Whether a survey reader's readings may fill a slot. A state and not an
/// `Option`, so it cannot be defaulted away (`D-028`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SurveyTrust {
    /// No gold set has been scored. Readings are shown and fill nothing.
    #[default]
    Unmeasured,
    Measured {
        score: SurveyTrustScore,
        bar: SurveyBar,
    },
}

impl SurveyTrust {
    /// Why `reader`'s readings may not fill a slot, or `None` when they may.
    pub fn refusal(&self, reader: &str) -> Option<String> {
        match self {
            Self::Unmeasured => Some(
                "no reader has been scored on a hand-read gold set, so readings fill nothing"
                    .into(),
            ),
            Self::Measured { score, .. } if score.reader != reader => Some(format!(
                "read by {reader}, and the score is for {}",
                score.reader
            )),
            Self::Measured { score, bar } => {
                if score.proposed < bar.min_proposed {
                    return Some(format!(
                        "the reader was scored on {} finding(s), under the {} required",
                        score.proposed, bar.min_proposed
                    ));
                }
                match score.precision() {
                    Some(p) if p >= bar.min_precision => None,
                    Some(p) => Some(format!(
                        "the reader's precision is {:.1}%, under the {:.1}% bar",
                        p * 100.0,
                        bar.min_precision * 100.0
                    )),
                    // Unreachable past the count check unless the bar asks
                    // for zero findings; still not a pass.
                    None => Some("the reader was scored on no finding".into()),
                }
            }
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Unmeasured => "unmeasured: no gold set has been scored".into(),
            Self::Measured { score, bar } => format!(
                "{} scored {} of {} on {} gold piece(s) on {}; bar {:.1}% over at least {}",
                score.reader,
                score.correct,
                score.proposed,
                score.pieces,
                score.scored_on,
                bar.min_precision * 100.0,
                bar.min_proposed
            ),
        }
    }
}

/// How many independent papers must report the improvement. The team's to
/// set; there is no default, and with none set nothing is emitted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum Replication {
    #[default]
    NotSet,
    AtLeast {
        papers: usize,
    },
}

impl Replication {
    /// `papers` independent papers, refused below one.
    pub fn at_least(papers: usize) -> Option<Self> {
        (papers >= 1).then_some(Self::AtLeast { papers })
    }

    pub fn describe(&self) -> String {
        match self {
            Self::NotSet => "not set: nothing is emitted on this route".into(),
            Self::AtLeast { papers } => format!("at least {papers} independent paper(s)"),
        }
    }
}

/// The four things a disease-model candidate must document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelSlot {
    /// The result is from a model of this case's disease.
    DiseaseModel,
    /// The improvement is reported, by a trusted reading, as often as the
    /// replication rule asks, and not outweighed by reports of harm.
    MeasuredImprovement,
    /// The model is of a tissue the case names.
    TissueContext,
    /// The drug's label does not warn of the phenotype being treated.
    SafetyDirection,
}

impl ModelSlot {
    pub const ALL: [Self; 4] = [
        Self::DiseaseModel,
        Self::MeasuredImprovement,
        Self::TissueContext,
        Self::SafetyDirection,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::DiseaseModel => "disease model",
            Self::MeasuredImprovement => "measured improvement",
            Self::TissueContext => "tissue context",
            Self::SafetyDirection => "safety direction",
        }
    }
}

impl fmt::Display for ModelSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// A slot's state, with the reason whenever it is not filled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ModelSlotState {
    /// Nothing documents it.
    Unfilled {
        why: String,
    },
    Filled,
    /// It was assessed and the answer was no.
    Failed {
        why: String,
    },
}

impl ModelSlotState {
    pub fn is_filled(&self) -> bool {
        matches!(self, Self::Filled)
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Filled => "filled".into(),
            Self::Unfilled { why } => format!("unfilled: {why}"),
            Self::Failed { why } => format!("failed: {why}"),
        }
    }
}

/// A drug this route may emit: all four slots filled and the compound an
/// approved drug. Built only by [`DiseaseModelBuilder::assess`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiseaseModelCandidate {
    compound: CompoundRef,
    /// The results the slots rest on.
    supporting: Vec<ModelResult>,
    /// Checked results that report harm or no effect, shown beside them.
    other: Vec<ModelResult>,
    tissue: Tissue,
    safety: SafetyVerdict,
    trust: SurveyTrust,
    replication: Replication,
}

impl DiseaseModelCandidate {
    pub fn compound(&self) -> &CompoundRef {
        &self.compound
    }
    pub fn supporting(&self) -> &[ModelResult] {
        &self.supporting
    }
    pub fn other(&self) -> &[ModelResult] {
        &self.other
    }
    pub fn tissue(&self) -> Tissue {
        self.tissue
    }
    pub fn safety(&self) -> &SafetyVerdict {
        &self.safety
    }
    pub fn trust(&self) -> &SurveyTrust {
        &self.trust
    }
    pub fn replication(&self) -> &Replication {
        &self.replication
    }
    /// The papers the improvement rests on.
    pub fn papers(&self) -> Vec<&str> {
        papers(&self.supporting).into_iter().collect()
    }
}

/// A drug or compound a paper reports on that this route does not emit, with
/// each slot's state and reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiseaseModelLead {
    pub compound: CompoundRef,
    /// Checked results reporting an improvement in a model of the disease.
    pub supporting: Vec<ModelResult>,
    /// Every other result for the compound.
    pub other: Vec<ModelResult>,
    pub slots: Vec<(ModelSlot, ModelSlotState)>,
    /// Not an approved drug. Not a slot: the evidence could be complete and
    /// the compound still not be one (invariant 7).
    pub not_an_approved_drug: bool,
    pub safety: WithheldSafety,
}

impl DiseaseModelLead {
    pub fn state(&self, slot: ModelSlot) -> Option<&ModelSlotState> {
        self.slots.iter().find(|(s, _)| *s == slot).map(|(_, s)| s)
    }

    /// The slots that are not filled.
    pub fn blocked(&self) -> Vec<(ModelSlot, &ModelSlotState)> {
        self.slots
            .iter()
            .filter(|(_, s)| !s.is_filled())
            .map(|(slot, s)| (*slot, s))
            .collect()
    }

    /// The papers reporting an improvement.
    pub fn papers(&self) -> Vec<&str> {
        papers(&self.supporting).into_iter().collect()
    }
}

fn papers(results: &[ModelResult]) -> BTreeSet<&str> {
    results.iter().map(|r| r.paper.as_str()).collect()
}

/// Assesses one compound's results against the four slots.
#[derive(Debug)]
pub struct DiseaseModelBuilder<'a> {
    compound: CompoundRef,
    results: Vec<ModelResult>,
    target_tissues: &'a [String],
    safety: Option<SafetyVerdict>,
    trust: &'a SurveyTrust,
    replication: Replication,
}

impl<'a> DiseaseModelBuilder<'a> {
    /// Every argument is required: a run that has no trust score or no
    /// replication rule says so with the state, never by omission.
    pub fn new(
        compound: CompoundRef,
        results: Vec<ModelResult>,
        target_tissues: &'a [String],
        trust: &'a SurveyTrust,
        replication: Replication,
    ) -> Self {
        Self {
            compound,
            results,
            target_tissues,
            safety: None,
            trust,
            replication,
        }
    }

    pub fn safety(mut self, verdict: SafetyVerdict) -> Self {
        self.safety = Some(verdict);
        self
    }

    /// A candidate when every slot is filled and the compound is an approved
    /// drug; otherwise a lead saying what is short.
    pub fn assess(self) -> Result<DiseaseModelCandidate, Box<DiseaseModelLead>> {
        let (supporting, other): (Vec<ModelResult>, Vec<ModelResult>) = self
            .results
            .into_iter()
            .partition(|r| r.effect == Effect::Improved && r.in_a_disease_model && !r.image_only);
        let for_papers = papers(&supporting).len();
        let against_papers = papers(
            &other
                .iter()
                .filter(|r| r.effect == Effect::Worsened && r.in_a_disease_model && !r.image_only)
                .cloned()
                .collect::<Vec<_>>(),
        )
        .len();

        // Only readings the trust admits count toward the rule.
        let trusted: Vec<&ModelResult> = supporting
            .iter()
            .filter(|r| self.trust.refusal(&r.reader).is_none())
            .collect();
        let trusted_papers = trusted
            .iter()
            .map(|r| r.paper.as_str())
            .collect::<BTreeSet<_>>()
            .len();
        // Once any reading is trusted, every slot rests on trusted readings
        // alone, so an unscored reader's word cannot fill one slot beside a
        // scored reader's in another. With none trusted nothing is emitted,
        // and the slots say what the untrusted readings would show.
        let basis: Vec<&ModelResult> = if trusted.is_empty() {
            supporting.iter().collect()
        } else {
            trusted.clone()
        };
        let disease_model = if supporting.is_empty() {
            ModelSlotState::Unfilled {
                why: "no checked result reports an improvement in a model of the disease".into(),
            }
        } else if basis.iter().any(|r| r.paper_names_the_disease) {
            ModelSlotState::Filled
        } else {
            ModelSlotState::Unfilled {
                why: "no paper reporting it names the gene or disease in its title or abstract"
                    .into(),
            }
        };

        let improvement = if supporting.is_empty() {
            ModelSlotState::Unfilled {
                why: "no checked result reports an improvement".into(),
            }
        } else if trusted.is_empty() {
            let reader = &supporting[0].reader;
            ModelSlotState::Unfilled {
                why: self
                    .trust
                    .refusal(reader)
                    .unwrap_or_else(|| "no trusted reading".into()),
            }
        } else if against_papers > for_papers {
            ModelSlotState::Failed {
                why: format!(
                    "{against_papers} paper(s) report it worsening the model, against \
                     {for_papers} reporting an improvement"
                ),
            }
        } else {
            match self.replication {
                Replication::NotSet => ModelSlotState::Unfilled {
                    why: "the team has set no replication rule for this route".into(),
                },
                Replication::AtLeast { papers } if trusted_papers < papers => {
                    ModelSlotState::Unfilled {
                        why: format!(
                            "reported by {trusted_papers} paper(s), and the rule asks for {papers}"
                        ),
                    }
                }
                Replication::AtLeast { .. } => ModelSlotState::Filled,
            }
        };

        let wanted = tissue::resolve_all(self.target_tissues);
        let tested: BTreeSet<Tissue> = basis.iter().filter_map(|r| r.tissue).collect();
        let matched = tested.iter().copied().find(|t| wanted.contains(t));
        let tissue_context = if wanted.is_empty() {
            // Never credited to a case that names no tissue (`D-032`).
            ModelSlotState::Unfilled {
                why: "the case names no tissue this program recognises".into(),
            }
        } else if matched.is_some() {
            ModelSlotState::Filled
        } else if tested.is_empty() {
            ModelSlotState::Unfilled {
                why: "no result states the tissue it was tested in".into(),
            }
        } else {
            ModelSlotState::Unfilled {
                why: format!(
                    "tested in {}, and the case is about {}",
                    labels(tested.iter()),
                    labels(wanted.iter())
                ),
            }
        };

        let safety_direction = match &self.safety {
            None => ModelSlotState::Unfilled {
                why: "the safety check was not run".into(),
            },
            Some(v) if v.direction_check_passed => ModelSlotState::Filled,
            Some(v) => ModelSlotState::Failed {
                why: v.failure_reason().unwrap_or_default(),
            },
        };

        let slots = vec![
            (ModelSlot::DiseaseModel, disease_model),
            (ModelSlot::MeasuredImprovement, improvement),
            (ModelSlot::TissueContext, tissue_context),
            (ModelSlot::SafetyDirection, safety_direction),
        ];
        let emittable = self.compound.is_emittable();
        match (matched, self.safety) {
            (Some(tissue), Some(safety))
                if emittable && slots.iter().all(|(_, s)| s.is_filled()) =>
            {
                Ok(DiseaseModelCandidate {
                    compound: self.compound,
                    supporting,
                    other,
                    tissue,
                    safety,
                    trust: self.trust.clone(),
                    replication: self.replication,
                })
            }
            (_, safety) => Err(Box::new(DiseaseModelLead {
                compound: self.compound,
                supporting,
                other,
                slots,
                not_an_approved_drug: !emittable,
                safety: match safety {
                    Some(v) => WithheldSafety::Evaluated {
                        risk: v.risk,
                        flags: v.flags,
                    },
                    None => WithheldSafety::NotRecorded,
                },
            })),
        }
    }
}

fn labels<'t>(tissues: impl Iterator<Item = &'t Tissue>) -> String {
    tissues.map(Tissue::label).collect::<Vec<_>>().join(", ")
}

/// What the Slot 4 check on this route covers, for any report that lists a
/// drug whose check passed (`D-075`).
pub const WHAT_THE_SAFETY_CHECK_COVERS: &str = "The safety check asks one thing: whether the \
     drug's label warns of the phenotype being treated, in a section that prohibits. It does \
     not weigh the drug's own risks against the benefit. That judgement is the clinician's.";

/// What a result on this route is, for any report that shows one.
pub const WHAT_A_RESULT_IS: &str = "Each result is a model's reading of one paper, checked \
     against the paper's own words or table. It is usually one experiment in one laboratory \
     model, and an improvement in a model is not an improvement in a patient.";

/// What the run's literature survey contributed to its report.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LiteratureEvidence {
    /// The run did not survey the literature. Also what a report written
    /// before this field reads back as, which is true of it.
    #[default]
    NotRun,
    Ran(Box<LiteratureReport>),
    /// The survey was asked for and could not be made.
    Failed {
        why: String,
    },
}

/// A paper that names a drug the paralog route considered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompoundMention {
    pub compound: String,
    pub papers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiteratureReport {
    /// The survey's name in the survey store.
    pub survey: String,
    pub query: String,
    pub searched_on: NaiveDate,
    /// Papers matching, and of those how many were listed, fetched and read
    /// by a model in whole or part.
    pub papers_matching: u64,
    pub papers_listed: usize,
    pub papers_fetched: usize,
    pub papers_read: usize,
    pub trust: SurveyTrust,
    pub replication: Replication,
    pub emitted: Vec<DiseaseModelCandidate>,
    pub leads: Vec<DiseaseModelLead>,
    /// Interventions the readings name that are not compounds (a gene
    /// therapy, a diet), counted and not listed.
    pub not_compounds: usize,
    /// Drugs the paralog route emitted or withheld that a surveyed paper's
    /// findings also name.
    pub also_named: Vec<CompoundMention>,
}

impl LiteratureReport {
    /// Leads that are approved drugs, the ones a person would look at first.
    pub fn drug_leads(&self) -> impl Iterator<Item = &DiseaseModelLead> {
        self.leads.iter().filter(|l| !l.not_an_approved_drug)
    }
}

/// The risk tier and flags of a verdict, for a renderer that shows both
/// routes the same way.
pub fn safety_parts(lead: &DiseaseModelLead) -> Option<(RiskTier, &[SafetyFlag])> {
    match &lead.safety {
        WithheldSafety::Evaluated { risk, flags } => Some((*risk, flags)),
        WithheldSafety::NotRecorded => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compound::{ApprovalPathway, CompoundAccession, RegulatoryStatus};

    fn approved(name: &str) -> CompoundRef {
        CompoundRef::new(
            name,
            RegulatoryStatus::Approved {
                accession: CompoundAccession::unii("63CZ7GJN5I").unwrap(),
                pathway: ApprovalPathway::NewDrug,
                application_number: "NDA000000".into(),
            },
        )
    }

    fn result(paper: &str, effect: Effect) -> ModelResult {
        ModelResult {
            paper: paper.into(),
            pmid: None,
            pmcid: None,
            paper_names_the_disease: true,
            piece: "Results text".into(),
            system: "example neurons".into(),
            readout: "example readout".into(),
            effect,
            value: String::new(),
            checked: "quoted".into(),
            image_only: false,
            in_a_disease_model: true,
            tissue: Some(Tissue::Brain),
            reader: "claude-code:example".into(),
            fetched_on: NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
        }
    }

    fn trusted() -> SurveyTrust {
        SurveyTrust::Measured {
            score: SurveyTrustScore {
                reader: "claude-code:example".into(),
                gold_sha256: "0".repeat(64),
                pieces: 5,
                proposed: 20,
                correct: 18,
                scored_on: NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
            },
            bar: SurveyBar {
                min_precision: 0.8,
                min_proposed: 10,
            },
        }
    }

    fn passed() -> SafetyVerdict {
        SafetyVerdict {
            risk: RiskTier::Low,
            flags: vec![],
            direction_check_passed: true,
            supporting: vec![],
        }
    }

    fn brain() -> Vec<String> {
        vec!["Brain_Cortex".to_string()]
    }

    fn assess(
        results: Vec<ModelResult>,
        trust: &SurveyTrust,
        replication: Replication,
        tissues: &[String],
        safety: Option<SafetyVerdict>,
        compound: CompoundRef,
    ) -> Result<DiseaseModelCandidate, Box<DiseaseModelLead>> {
        let b = DiseaseModelBuilder::new(compound, results, tissues, trust, replication);
        match safety {
            Some(v) => b.safety(v).assess(),
            None => b.assess(),
        }
    }

    fn why(lead: &DiseaseModelLead, slot: ModelSlot) -> String {
        lead.state(slot).unwrap().describe()
    }

    #[test]
    fn all_four_slots_and_an_approved_drug_make_a_candidate() {
        let two = Replication::at_least(2).unwrap();
        let c = assess(
            vec![
                result("PMID:1", Effect::Improved),
                result("PMID:2", Effect::Improved),
                result("PMID:2", Effect::NoEffect),
            ],
            &trusted(),
            two,
            &brain(),
            Some(passed()),
            approved("Examplamine"),
        )
        .expect("a candidate");
        assert_eq!(c.papers(), ["PMID:1", "PMID:2"]);
        assert_eq!((c.supporting().len(), c.other().len()), (2, 1));
        assert_eq!(c.tissue(), Tissue::Brain);
        assert_eq!(c.compound().name(), "Examplamine");
        assert!(c.safety().direction_check_passed);
        assert_eq!(c.replication(), &two);
        assert!(c.trust().describe().contains("18 of 20"));
    }

    #[test]
    fn with_no_score_or_no_rule_nothing_is_emitted_and_the_lead_says_which() {
        let one = Replication::at_least(1).unwrap();
        let results = || vec![result("PMID:1", Effect::Improved)];
        let lead = assess(
            results(),
            &SurveyTrust::Unmeasured,
            one,
            &brain(),
            Some(passed()),
            approved("Examplamine"),
        )
        .unwrap_err();
        assert!(why(&lead, ModelSlot::MeasuredImprovement).contains("no reader has been scored"));
        assert_eq!(lead.blocked().len(), 1);
        assert!(!lead.not_an_approved_drug);
        assert_eq!(lead.papers(), ["PMID:1"]);

        let lead = assess(
            results(),
            &trusted(),
            Replication::NotSet,
            &brain(),
            Some(passed()),
            approved("Examplamine"),
        )
        .unwrap_err();
        assert!(why(&lead, ModelSlot::MeasuredImprovement).contains("no replication rule"));

        let lead = assess(
            results(),
            &trusted(),
            Replication::at_least(2).unwrap(),
            &brain(),
            Some(passed()),
            approved("Examplamine"),
        )
        .unwrap_err();
        assert!(
            why(&lead, ModelSlot::MeasuredImprovement)
                .contains("1 paper(s), and the rule asks for 2")
        );
        assert_eq!(Replication::at_least(0), None);
        assert!(
            Replication::NotSet
                .describe()
                .contains("nothing is emitted")
        );
        assert!(one.describe().contains("at least 1"));
    }

    #[test]
    fn a_score_admits_only_its_own_reader_above_the_bar() {
        let t = trusted();
        assert_eq!(t.refusal("claude-code:example"), None);
        assert!(
            t.refusal("codex:other")
                .unwrap()
                .contains("the score is for")
        );
        let SurveyTrust::Measured { score, bar } = t else {
            unreachable!()
        };
        let low = SurveyTrust::Measured {
            score: SurveyTrustScore {
                correct: 10,
                ..score.clone()
            },
            bar,
        };
        assert!(
            low.refusal(&score.reader)
                .unwrap()
                .contains("50.0%, under the 80.0% bar")
        );
        let few = SurveyTrust::Measured {
            score: SurveyTrustScore {
                proposed: 4,
                correct: 4,
                ..score.clone()
            },
            bar,
        };
        assert!(
            few.refusal(&score.reader)
                .unwrap()
                .contains("4 finding(s), under the 10")
        );
        let none = SurveyTrust::Measured {
            score: SurveyTrustScore {
                proposed: 0,
                correct: 0,
                ..score.clone()
            },
            bar: SurveyBar {
                min_precision: 0.8,
                min_proposed: 0,
            },
        };
        assert!(none.refusal(&score.reader).unwrap().contains("no finding"));
        assert!(SurveyTrust::Unmeasured.describe().starts_with("unmeasured"));

        // A reading by another reader supports nothing.
        let mut other = result("PMID:1", Effect::Improved);
        other.reader = "codex:other".into();
        let lead = assess(
            vec![other],
            &trusted(),
            Replication::at_least(1).unwrap(),
            &brain(),
            Some(passed()),
            approved("Examplamine"),
        )
        .unwrap_err();
        assert!(why(&lead, ModelSlot::MeasuredImprovement).contains("the score is for"));
    }

    #[test]
    fn each_slot_says_why_it_is_short() {
        let one = Replication::at_least(1).unwrap();
        // Nothing improved in a disease model, checked.
        let mut image = result("PMID:1", Effect::Improved);
        image.image_only = true;
        let mut healthy = result("PMID:2", Effect::Improved);
        healthy.in_a_disease_model = false;
        let lead = assess(
            vec![image, healthy, result("PMID:3", Effect::Changed)],
            &trusted(),
            one,
            &brain(),
            None,
            approved("Examplamine"),
        )
        .unwrap_err();
        assert!(lead.supporting.is_empty());
        assert_eq!(lead.other.len(), 3);
        assert_eq!(lead.blocked().len(), 4);
        assert!(why(&lead, ModelSlot::DiseaseModel).contains("no checked result"));
        assert!(why(&lead, ModelSlot::TissueContext).contains("no result states the tissue"));
        assert!(why(&lead, ModelSlot::SafetyDirection).contains("was not run"));
        assert_eq!(lead.safety, WithheldSafety::NotRecorded);
        assert!(safety_parts(&lead).is_none());

        // A paper that never names the disease; the wrong tissue; a failed check.
        let mut elsewhere = result("PMID:1", Effect::Improved);
        elsewhere.paper_names_the_disease = false;
        elsewhere.tissue = Some(Tissue::Liver);
        let failed = SafetyVerdict {
            risk: RiskTier::High,
            flags: vec![SafetyFlag::hazard("boxed warning: seizure")],
            direction_check_passed: false,
            supporting: vec![],
        };
        let lead = assess(
            vec![elsewhere.clone()],
            &trusted(),
            one,
            &brain(),
            Some(failed),
            approved("Examplamine"),
        )
        .unwrap_err();
        assert!(why(&lead, ModelSlot::DiseaseModel).contains("names the gene or disease"));
        assert!(
            why(&lead, ModelSlot::TissueContext)
                .contains("tested in liver, and the case is about brain")
        );
        assert!(why(&lead, ModelSlot::SafetyDirection).contains("failed: boxed warning: seizure"));
        assert_eq!(why(&lead, ModelSlot::MeasuredImprovement), "filled");
        assert_eq!(safety_parts(&lead).unwrap().0, RiskTier::High);

        // A case naming no tissue is never credited one.
        let lead = assess(
            vec![result("PMID:1", Effect::Improved)],
            &trusted(),
            one,
            &[],
            Some(passed()),
            approved("Examplamine"),
        )
        .unwrap_err();
        assert!(why(&lead, ModelSlot::TissueContext).contains("names no tissue"));
    }

    #[test]
    fn more_papers_reporting_harm_than_help_fail_the_slot() {
        let lead = assess(
            vec![
                result("PMID:1", Effect::Improved),
                result("PMID:2", Effect::Worsened),
                result("PMID:3", Effect::Worsened),
            ],
            &trusted(),
            Replication::at_least(1).unwrap(),
            &brain(),
            Some(passed()),
            approved("Examplamine"),
        )
        .unwrap_err();
        assert!(
            why(&lead, ModelSlot::MeasuredImprovement)
                .contains("failed: 2 paper(s) report it worsening")
        );
    }

    #[test]
    fn a_compound_that_is_not_an_approved_drug_is_a_lead_however_complete() {
        let lead = assess(
            vec![result("PMID:1", Effect::Improved)],
            &trusted(),
            Replication::at_least(1).unwrap(),
            &brain(),
            Some(passed()),
            CompoundRef::unresolved("AZD-example"),
        )
        .unwrap_err();
        assert!(lead.not_an_approved_drug);
        assert!(lead.blocked().is_empty(), "every slot is filled");
    }

    #[test]
    fn the_report_reads_back_and_an_older_report_reads_as_not_run() {
        let lead = assess(
            vec![result("PMID:1", Effect::Improved)],
            &SurveyTrust::Unmeasured,
            Replication::NotSet,
            &brain(),
            Some(passed()),
            approved("Examplamine"),
        )
        .unwrap_err();
        let report = LiteratureReport {
            survey: "gene1".into(),
            query: "q".into(),
            searched_on: NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
            papers_matching: 2,
            papers_listed: 2,
            papers_fetched: 1,
            papers_read: 1,
            trust: SurveyTrust::Unmeasured,
            replication: Replication::NotSet,
            emitted: vec![],
            leads: vec![*lead, {
                let mut l = *assess(
                    vec![],
                    &SurveyTrust::Unmeasured,
                    Replication::NotSet,
                    &brain(),
                    None,
                    CompoundRef::unresolved("x"),
                )
                .unwrap_err();
                l.not_an_approved_drug = true;
                l
            }],
            not_compounds: 0,
            also_named: vec![],
        };
        assert_eq!(report.drug_leads().count(), 1);
        let ran = LiteratureEvidence::Ran(Box::new(report));
        let json = serde_json::to_string(&ran).unwrap();
        assert_eq!(
            serde_json::from_str::<LiteratureEvidence>(&json).unwrap(),
            ran
        );
        assert_eq!(LiteratureEvidence::default(), LiteratureEvidence::NotRun);
        for slot in ModelSlot::ALL {
            assert!(!slot.to_string().is_empty());
        }
        for e in [
            Effect::Improved,
            Effect::Worsened,
            Effect::NoEffect,
            Effect::Changed,
            Effect::NotStated,
        ] {
            assert!(!e.label().is_empty());
        }
    }
}
