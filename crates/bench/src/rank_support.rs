//! Does a labeled set carry enough to fit the seven dimension weights?
//!
//! `ARCHITECTURE.md` §9 makes Phase 3's first item conditional — "trainable
//! weights **once the labeled set supports it**" — and this is the measurement
//! of that condition. It is offline and deterministic: a labeled set, plus
//! whatever Layer 1 reports have been run, in; a counted population out.
//!
//! The population is counted the way `D-019` says to count one. The unit is
//! not an entry and not a label: it is a ranking in which a named correct
//! paralog competes against at least one rival. An entry with drug labels and
//! no paralog answer contributes nothing, and a disease gene whose only human
//! paralog *is* the answer contributes nothing either, because every weight
//! vector ranks a field of one the same way.
//!
//! Nothing here fetches. A Layer 1 report is read from the JSON
//! `dr layer1 run --format json` writes, so the measurement is reproducible
//! from a recorded run rather than from today's retrieval (`D-032`).

use dr_layer1::{Layer1Report, Layer1Verdict, TargetRole};
use dr_rank::{Arm, DimensionScores, LabelSupport, LabeledRanking, RankingLabel, Sufficiency};
use serde::Serialize;

use crate::labels::LabeledSet;

/// What one labeled set, read against whatever rankings exist, supports.
#[derive(Debug, Clone, Serialize)]
pub struct RankSupport {
    /// The labeled set's path, carried because a fit may only ever draw from
    /// one (`D-019`).
    pub labeled_set: String,
    /// Which arm the supplied Layer 1 reports were run in.
    pub arm: Arm,
    /// How many Layer 1 reports were supplied, and how many matched an entry.
    pub reports_supplied: usize,
    pub reports_matched: usize,
    /// One per labeled-set entry, in file order.
    pub labels: Vec<RankingLabel>,
    pub support: LabelSupport,
    pub sufficiency: Sufficiency,
    /// Entries whose answer comes from a source that also feeds one of the
    /// seven dimensions, so a fit on them is partly circular.
    pub answers_sharing_a_source: Vec<String>,
    /// Candidates dropped from a ranking, counted rather than silently
    /// skipped.
    ///
    /// Two causes, both of which mean the candidate carries no information
    /// about a dimension weight: it is not a paralog (the residual-allele and
    /// direct-inhibition routes score no dimensions), or it is a paralog whose
    /// dimensions are absent, which should not happen and would otherwise
    /// leave a ranking one member short with nothing saying so.
    pub candidates_excluded: usize,
    /// The rankings a fit would be offered. Not serialized: each one carries
    /// every candidate's seven scores, which is not what a support report is
    /// for. Reach it through [`RankSupport::rankings`].
    #[serde(skip)]
    rankings: Vec<LabeledRanking>,
}

impl RankSupport {
    /// The rankings a fit would be offered, in entry order.
    ///
    /// Returned separately from [`Self::support`] so a caller cannot report a
    /// count that came from one population and a fit that ran over another.
    pub fn rankings(&self) -> &[LabeledRanking] {
        &self.rankings
    }
}

impl RankSupport {
    fn with_rankings(mut self, rankings: Vec<LabeledRanking>) -> Self {
        self.rankings = rankings;
        self
    }
}

/// Measure a labeled set's support for fitting a weight vector.
///
/// `reports` are Layer 1 reports matched to entries by disease gene symbol.
/// An entry with no matching report is counted `FieldNotMeasured` rather than
/// as a failure: the answer may be fine and the run simply not done, and
/// `D-046`'s rule is that those two are not the same claim.
pub fn measure(
    set: &LabeledSet,
    labeled_set_path: &str,
    arm: Arm,
    reports: &[Layer1Report],
) -> RankSupport {
    let mut labels = Vec::new();
    let mut rankings = Vec::new();
    let mut circular = Vec::new();
    let mut matched = 0usize;
    let mut excluded = 0usize;

    for entry in &set.entries {
        let answer = entry.paralog_answer.as_ref();
        if let Some(a) = answer
            && a.shares_a_source_with_a_dimension
        {
            circular.push(entry.entry_id.clone());
        }

        let report = reports.iter().find(|r| {
            r.case
                .gene_symbol
                .eq_ignore_ascii_case(&entry.causal_gene_symbol)
        });
        if report.is_some() {
            matched += 1;
        }

        let field: Option<Vec<(String, DimensionScores)>> = report.map(|r| {
            let Layer1Verdict::Targets { candidates, .. } = &r.verdict else {
                return Vec::new();
            };
            candidates
                .iter()
                .filter_map(|c| {
                    let dims = c.dimensions.as_ref();
                    match (c.role, dims) {
                        (TargetRole::CompensatingParalog, Some(d)) => {
                            Some((c.target.symbol().to_string(), d.scores()))
                        }
                        _ => {
                            excluded += 1;
                            None
                        }
                    }
                })
                .collect()
        });

        let symbols: Option<Vec<String>> = field
            .as_ref()
            .map(|f| f.iter().map(|(s, _)| s.clone()).collect());
        let label = RankingLabel::classify(
            entry.entry_id.clone(),
            answer.map(|a| a.symbol.as_str()),
            symbols.as_deref(),
        );

        if label.is_informative()
            && let (Some(a), Some(f)) = (answer, field.as_ref())
            && let Some(idx) = f
                .iter()
                .position(|(s, _)| s.eq_ignore_ascii_case(&a.symbol))
        {
            rankings.push(LabeledRanking {
                entry_id: entry.entry_id.clone(),
                labeled_set: labeled_set_path.to_string(),
                arm,
                answer: idx,
                candidates: f.iter().map(|(_, d)| *d).collect(),
            });
        }
        labels.push(label);
    }

    let support = LabelSupport::over(&labels);
    let sufficiency = support.sufficiency();
    RankSupport {
        labeled_set: labeled_set_path.to_string(),
        arm,
        reports_supplied: reports.len(),
        reports_matched: matched,
        labels,
        support,
        sufficiency,
        answers_sharing_a_source: circular,
        candidates_excluded: excluded,
        rankings: Vec::new(),
    }
    .with_rankings(rankings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::LabeledSet;

    const SET: &str = r#"
description: fixture
entries:
  - entry_id: BM-A
    disease: { mondo_id: "MONDO:1", name: A }
    causal_gene_symbol: CDKL5
    case: { case: unavailable, reason: fixture }
    labels: []
    unscorable_reason: fixture
    paralog_answer:
      symbol: CDKL2
      basis: fixture
      shares_a_source_with_a_dimension: true
      provenance:
        kind: database
        source: hgnc
        accession: "HGNC:1"
        queried: "2026-11-16T00:00:00Z"
  - entry_id: BM-B
    disease: { mondo_id: "MONDO:2", name: B }
    causal_gene_symbol: DMD
    case: { case: unavailable, reason: fixture }
    labels: []
    unscorable_reason: fixture
"#;

    #[test]
    fn an_entry_with_no_answer_and_an_answer_with_no_run_are_counted_apart() {
        let set = LabeledSet::from_yaml_str(SET).unwrap();
        let s = measure(&set, "fixture.yaml", Arm::Blinded, &[]);
        assert_eq!(s.support.entries, 2);
        assert_eq!(s.support.no_answer, 1);
        assert_eq!(s.support.field_not_measured, 1);
        assert_eq!(s.support.informative, 0);
        assert_eq!(s.answers_sharing_a_source, vec!["BM-A".to_string()]);
        assert!(!s.sufficiency.is_sufficient());
        assert_eq!(s.sufficiency.required, 12);
        assert!(s.rankings().is_empty());
    }
}
