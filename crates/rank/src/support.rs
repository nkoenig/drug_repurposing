//! Whether a labeled set can fit a weight vector at all.
//!
//! `ARCHITECTURE.md` §9 makes Phase 3's first item conditional — "trainable
//! weights **once the labeled set supports it**" — and nothing in this
//! repository had ever evaluated that condition. This module evaluates it, and
//! it does so by counting the population that can actually move a weight rather
//! than the population that is easy to count. That distinction is `D-019`, the
//! error this project has made more times than any other: "21,086 documents"
//! was 4,134 papers, "38,408 negatives" were rows with no drug name, and both
//! figures were quoted as if they were the usable set.
//!
//! For a weight vector the usable unit is not an entry and not a label. It is
//! an **informative ranking**: one disease gene, a named correct paralog, and
//! at least one rival to prefer it over. A labeled set entry contributes one
//! only if it clears all three, and [`LabelSupport`] reports every stage that
//! drops one so the gap is attributable.

use serde::{Deserialize, Serialize};

use crate::weights::DIMENSIONS;

/// What one labeled-set entry contributes to fitting a weight vector.
///
/// Six states and not an `Option`, for `D-023`'s reason: "no answer was ever
/// named for this disease" and "an answer was named and the ranking it was
/// supposed to appear in was never run" are different claims, and only the
/// first is about the labeled set. Collapsing them would report a labeled set
/// as unfittable when what is missing is a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "label", rename_all = "snake_case")]
pub enum RankingLabel {
    /// The entry names no correct paralog. Both labeled sets label *drugs*;
    /// a drug label says nothing about which paralog Layer 1 should have
    /// ranked first.
    NoAnswer { entry_id: String },
    /// An answer is named and no ranking was supplied to measure it against,
    /// so the field size is unknown. Never counted informative: `D-046`'s rule
    /// is that a number from a measurement never taken is indistinguishable
    /// from a number about the world.
    FieldNotMeasured { entry_id: String, answer: String },
    /// A ranking was supplied and the named answer is not in it. A recall
    /// failure of Layer 1's candidate retrieval, not a ranking label — no
    /// weight vector can order a candidate that was never a candidate.
    AnswerNotRetrieved {
        entry_id: String,
        answer: String,
        candidates: usize,
    },
    /// An answer is named, it is in the ranking, and the ranking has at least
    /// one other member.
    ///
    /// `candidates == 1` is the degenerate case and it is kept apart rather
    /// than counted: ADSS1 has exactly one human paralog in Ensembl, so ADSS2
    /// is first in a field of one. Every weight vector ranks it first. It
    /// constrains nothing and counting it would overstate support by 100%.
    Informative {
        entry_id: String,
        answer: String,
        candidates: usize,
    },
    /// An answer is named, it is in the ranking, and nothing else is.
    Degenerate { entry_id: String, answer: String },
    /// An earlier entry already claimed this disease gene, so the ranking
    /// measured here is the same Layer 1 run counted twice.
    ///
    /// A labeled set is deduplicated by `entry_id` and not by causal gene --
    /// `bench/labeled_set_matrix.yaml` carries IDUA three times and MECP2
    /// twice -- and reports are matched to entries by gene symbol. So one run
    /// of one gene satisfied three entries and arrived as three "informative
    /// rankings", i.e. three independent constraints toward the bar, which
    /// would make the bar reachable by duplicating a gene instead of curating
    /// an answer. That is `D-019`'s population error on the one population
    /// this module exists to count. Kept as its own state rather than dropped,
    /// because the entry and its answer are real and only the second count is
    /// not.
    SharesACausalGene {
        entry_id: String,
        answer: String,
        gene: String,
        first_entry_id: String,
    },
}

impl RankingLabel {
    /// Build the right state from one entry's answer and the ranking measured
    /// for it, so a caller cannot pick the flattering one.
    pub fn classify(
        entry_id: impl Into<String>,
        answer: Option<&str>,
        ranking: Option<&[String]>,
    ) -> Self {
        let entry_id = entry_id.into();
        let Some(answer) = answer else {
            return Self::NoAnswer { entry_id };
        };
        let answer = answer.to_string();
        let Some(ranking) = ranking else {
            return Self::FieldNotMeasured { entry_id, answer };
        };
        if !ranking.iter().any(|c| c.eq_ignore_ascii_case(&answer)) {
            return Self::AnswerNotRetrieved {
                entry_id,
                answer,
                candidates: ranking.len(),
            };
        }
        if ranking.len() < 2 {
            return Self::Degenerate { entry_id, answer };
        }
        Self::Informative {
            entry_id,
            answer,
            candidates: ranking.len(),
        }
    }

    pub fn is_informative(&self) -> bool {
        matches!(self, Self::Informative { .. })
    }

    pub fn entry_id(&self) -> &str {
        match self {
            Self::NoAnswer { entry_id }
            | Self::FieldNotMeasured { entry_id, .. }
            | Self::AnswerNotRetrieved { entry_id, .. }
            | Self::Informative { entry_id, .. }
            | Self::Degenerate { entry_id, .. }
            | Self::SharesACausalGene { entry_id, .. } => entry_id,
        }
    }
}

/// The counted population, one line per stage that drops an entry.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LabelSupport {
    /// Entries read.
    pub entries: usize,
    /// Entries naming no correct paralog.
    pub no_answer: usize,
    /// Answers whose ranking was not measured.
    pub field_not_measured: usize,
    /// Answers absent from the ranking that was measured.
    pub answer_not_retrieved: usize,
    /// Answers first in a field of one.
    pub degenerate: usize,
    /// Answers for a disease gene an earlier entry already claimed, whose
    /// ranking would be the same Layer 1 run counted again.
    pub shares_a_causal_gene: usize,
    /// Answers in a field of two or more. The only population that can move a
    /// weight.
    pub informative: usize,
    /// Total rival comparisons the informative rankings carry — the pairwise
    /// constraints a fit actually sees. Reported next to `informative` because
    /// one ranking over 26 candidates is 25 constraints, and a reader deciding
    /// whether a set is big enough should see both numbers and not infer one
    /// from the other.
    pub pairwise_constraints: usize,
}

impl LabelSupport {
    pub fn over<'a>(labels: impl IntoIterator<Item = &'a RankingLabel>) -> Self {
        let mut s = Self::default();
        for l in labels {
            s.entries += 1;
            match l {
                RankingLabel::NoAnswer { .. } => s.no_answer += 1,
                RankingLabel::FieldNotMeasured { .. } => s.field_not_measured += 1,
                RankingLabel::AnswerNotRetrieved { .. } => s.answer_not_retrieved += 1,
                RankingLabel::Degenerate { .. } => s.degenerate += 1,
                RankingLabel::SharesACausalGene { .. } => s.shares_a_causal_gene += 1,
                RankingLabel::Informative { candidates, .. } => {
                    s.informative += 1;
                    s.pairwise_constraints += candidates.saturating_sub(1);
                }
            }
        }
        s
    }

    pub fn sufficiency(&self) -> Sufficiency {
        Sufficiency {
            free_parameters: FREE_PARAMETERS,
            required: REQUIRED_INFORMATIVE_RANKINGS,
            have: self.informative,
        }
    }
}

/// Free parameters in a weight vector: seven weights minus the constraint that
/// they sum to 1.0.
pub const FREE_PARAMETERS: usize = DIMENSIONS - 1;

/// The bar a labeled set must clear before a fit is attempted.
///
/// One informative ranking per free parameter, and a held-out set of the same
/// size. The first half is the point below which the fit is underdetermined by
/// counting alone; the second is `ARCHITECTURE.md` §7's rule that a figure with
/// no held-out measurement is not a result, which this repository has otherwise
/// applied to every metric it reports.
///
/// **This is a floor and not a sufficiency guarantee.** Clearing it does not
/// make a fitted vector trustworthy — twelve rankings over seven weights is a
/// fit that will track whichever dimensions those twelve happened to have
/// measured. Failing it makes a fit arithmetically impossible, which is the
/// only claim this constant is used to make.
pub const REQUIRED_INFORMATIVE_RANKINGS: usize = 2 * FREE_PARAMETERS;

/// Whether a labeled set clears the bar, with both numbers so a reader can
/// check the comparison rather than take the verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sufficiency {
    pub free_parameters: usize,
    pub required: usize,
    pub have: usize,
}

impl Sufficiency {
    pub fn is_sufficient(&self) -> bool {
        self.have >= self.required
    }

    /// How many informative rankings are still missing.
    pub fn shortfall(&self) -> usize {
        self.required.saturating_sub(self.have)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn syms(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_drug_label_is_not_a_paralog_label() {
        let l = RankingLabel::classify("BM-M001", None, Some(&syms(&["UTRN", "DTNA"])));
        assert_eq!(
            l,
            RankingLabel::NoAnswer {
                entry_id: "BM-M001".into()
            }
        );
        assert!(!l.is_informative());
    }

    #[test]
    fn an_answer_with_no_ranking_is_not_counted_either_way() {
        let l = RankingLabel::classify("BM-001", Some("ADSS2"), None);
        assert!(matches!(l, RankingLabel::FieldNotMeasured { .. }));
        assert!(!l.is_informative());
    }

    #[test]
    fn a_field_of_one_is_kept_apart_from_an_informative_ranking() {
        let one = RankingLabel::classify("BM-001", Some("ADSS2"), Some(&syms(&["ADSS2"])));
        assert!(matches!(one, RankingLabel::Degenerate { .. }));
        assert!(!one.is_informative());

        let many = RankingLabel::classify(
            "BM-002",
            Some("CDKL2"),
            Some(&syms(&["CDKL2", "CDKL1", "CDK5"])),
        );
        assert!(many.is_informative());
    }

    #[test]
    fn an_answer_the_ranking_never_held_is_a_retrieval_failure() {
        let l = RankingLabel::classify("X", Some("CDKL2"), Some(&syms(&["CDKL1", "CDK5"])));
        assert_eq!(
            l,
            RankingLabel::AnswerNotRetrieved {
                entry_id: "X".into(),
                answer: "CDKL2".into(),
                candidates: 2,
            }
        );
    }

    #[test]
    fn support_counts_rankings_and_constraints_separately() {
        let labels = vec![
            RankingLabel::classify("a", Some("CDKL2"), Some(&syms(&["CDKL2", "CDKL1", "X"]))),
            RankingLabel::classify("b", Some("ADSS2"), Some(&syms(&["ADSS2"]))),
            RankingLabel::classify("c", None, None),
        ];
        let s = LabelSupport::over(&labels);
        assert_eq!(s.entries, 3);
        assert_eq!(s.informative, 1);
        assert_eq!(s.degenerate, 1);
        assert_eq!(s.no_answer, 1);
        assert_eq!(s.pairwise_constraints, 2);

        let suf = s.sufficiency();
        assert_eq!(suf.free_parameters, 6);
        assert_eq!(suf.required, 12);
        assert!(!suf.is_sufficient());
        assert_eq!(suf.shortfall(), 11);
    }
}
