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

use dr_layer1::paralog::{DimensionStatus, ParalogDimensions};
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
    /// How many Layer 1 reports were supplied, and how many were matched to an
    /// entry.
    ///
    /// `reports_matched` counts **reports**, not entries that found one. It
    /// counted entries, so a labeled set with one gene repeated three times
    /// reported "1 supplied, 3 matched" -- incoherent on its own terms.
    pub reports_supplied: usize,
    pub reports_matched: usize,
    /// Disease genes of supplied reports that no entry asked for. Reported
    /// rather than discarded: a report that matched nothing usually means the
    /// wrong labeled set or a stale run, and silence looks like agreement.
    pub reports_unmatched: Vec<String>,
    /// One per labeled-set entry, in file order.
    pub labels: Vec<RankingLabel>,
    pub support: LabelSupport,
    pub sufficiency: Sufficiency,
    /// Entries whose answer is cited to a source that also feeds one of the
    /// answer candidate's seven dimensions, so a fit on them is partly
    /// circular -- **measured against the report**, naming the dimensions.
    ///
    /// This was a boolean in the labeled-set YAML, read straight through and
    /// printed as if it were a measurement. Nothing checked it, which is why it
    /// was wrong on one of the two answers in the file: `bench/labeled_set.yaml`
    /// declared ADSS1 -> ADSS2 circular on PMID 36058289, and that PMID feeds
    /// `CURATED_LITERATURE_MEASUREMENTS` -- Layer 2's Slot 2 -- while ADSS2's
    /// `published_compensation` cites a different paper entirely. The one claim
    /// a decision record called "not a formality" was the only claim in it that
    /// nothing verified.
    pub answers_sharing_a_source: Vec<CircularAnswer>,
    /// Entries whose answer citation was checked against the report and found
    /// in none of the answer candidate's dimensions. A measured negative, kept
    /// apart from "we did not check" (`D-023`): an entry with no matching
    /// report appears in neither list.
    pub answers_with_an_independent_source: Vec<String>,
    /// Candidates dropped from a ranking that was actually formed, counted
    /// rather than silently skipped.
    ///
    /// Two causes, both of which mean the candidate carries no information
    /// about a dimension weight: it is not a paralog (the residual-allele and
    /// direct-inhibition routes score no dimensions), or it is a paralog whose
    /// dimensions are absent, which should not happen and would otherwise
    /// leave a ranking one member short with nothing saying so.
    ///
    /// Only entries that contributed a ranking. The counter used to run over
    /// every examined report, so candidates "dropped from a ranking" were
    /// counted for entries that formed no ranking at all, and counted once per
    /// duplicate entry on the same gene.
    pub candidates_excluded: usize,
    /// The rankings a fit would be offered. Not serialized: each one carries
    /// every candidate's seven scores, which is not what a support report is
    /// for. Reach it through [`RankSupport::rankings`].
    #[serde(skip)]
    rankings: Vec<LabeledRanking>,
}

/// One answer whose citation also appears inside the thing being ranked.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CircularAnswer {
    pub entry_id: String,
    /// The answer's own citation, as the labeled set states it.
    pub answer_source: String,
    /// Which of the answer candidate's dimensions cite the same source. More
    /// than one means more of the scale is circular than a single dimension's
    /// weight: `D-047` records CDKL2 as having two cited dimensions, and both
    /// are this paper.
    pub dimensions: Vec<String>,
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
    let mut independent = Vec::new();
    let mut excluded = 0usize;
    // Gene symbol (upper-cased) -> the first entry that claimed it. One Layer 1
    // run answers one disease gene, so a second entry on the same gene is the
    // same measurement and not a second constraint.
    let mut claimed: Vec<(String, String)> = Vec::new();
    // Which supplied reports were used, by index, so `reports_matched` counts
    // reports and the leftovers can be named.
    let mut used = vec![false; reports.len()];

    for entry in &set.entries {
        let answer = entry.paralog_answer.as_ref();
        let gene_key = entry.causal_gene_symbol.to_ascii_uppercase();
        let first_claim = claimed
            .iter()
            .find(|(g, _)| *g == gene_key)
            .map(|(_, e)| e.clone());
        claimed.push((gene_key, entry.entry_id.clone()));

        let found = reports.iter().position(|r| {
            r.case
                .gene_symbol
                .eq_ignore_ascii_case(&entry.causal_gene_symbol)
        });
        if let Some(i) = found {
            used[i] = true;
        }
        let report = found.map(|i| &reports[i]);

        let field: Option<Vec<(String, DimensionScores, Option<ParalogDimensions>)>> =
            report.map(|r| {
                let Layer1Verdict::Targets { candidates, .. } = &r.verdict else {
                    return Vec::new();
                };
                candidates
                    .iter()
                    .filter_map(|c| match (c.role, c.dimensions.as_ref()) {
                        (TargetRole::CompensatingParalog, Some(d)) => {
                            Some((c.target.symbol().to_string(), d.scores(), Some(d.clone())))
                        }
                        _ => None,
                    })
                    .collect()
            });

        let symbols: Option<Vec<String>> = field
            .as_ref()
            .map(|f| f.iter().map(|(s, _, _)| s.clone()).collect());
        let mut label = RankingLabel::classify(
            entry.entry_id.clone(),
            answer.map(|a| a.symbol.as_str()),
            symbols.as_deref(),
        );

        // A repeat of a gene an earlier entry already claimed cannot be a
        // second informative ranking, whatever its field size.
        if let (Some(first), Some(a), true) = (&first_claim, answer, label.is_informative()) {
            label = RankingLabel::SharesACausalGene {
                entry_id: entry.entry_id.clone(),
                answer: a.symbol.clone(),
                gene: entry.causal_gene_symbol.clone(),
                first_entry_id: first.clone(),
            };
        }

        if label.is_informative()
            && let (Some(a), Some(f)) = (answer, field.as_ref())
            && let Some(idx) = f
                .iter()
                .position(|(s, _, _)| s.eq_ignore_ascii_case(&a.symbol))
        {
            // Only now are these candidates "dropped from a ranking".
            if let Some(r) = report
                && let Layer1Verdict::Targets { candidates, .. } = &r.verdict
            {
                excluded += candidates.len() - f.len();
            }

            // Circularity, measured: does the answer's own citation appear in
            // any of the answer candidate's scored dimensions?
            if let Some(source) = primary_pmid(&a.provenance) {
                let shared = f[idx]
                    .2
                    .as_ref()
                    .map(|d| dimensions_citing(d, source))
                    .unwrap_or_default();
                if shared.is_empty() {
                    independent.push(entry.entry_id.clone());
                } else {
                    circular.push(CircularAnswer {
                        entry_id: entry.entry_id.clone(),
                        answer_source: format!("PMID:{source}"),
                        dimensions: shared,
                    });
                }
            }

            rankings.push(LabeledRanking {
                entry_id: entry.entry_id.clone(),
                labeled_set: labeled_set_path.to_string(),
                arm,
                answer: idx,
                candidates: f.iter().map(|(_, d, _)| *d).collect(),
            });
        }
        labels.push(label);
    }

    let support = LabelSupport::over(&labels);
    let sufficiency = support.sufficiency();
    let unmatched = reports
        .iter()
        .zip(used.iter())
        .filter(|(_, u)| !**u)
        .map(|(r, _)| r.case.gene_symbol.clone())
        .collect();
    RankSupport {
        labeled_set: labeled_set_path.to_string(),
        arm,
        reports_supplied: reports.len(),
        reports_matched: used.iter().filter(|u| **u).count(),
        reports_unmatched: unmatched,
        labels,
        support,
        sufficiency,
        answers_sharing_a_source: circular,
        answers_with_an_independent_source: independent,
        candidates_excluded: excluded,
        rankings: Vec::new(),
    }
    .with_rankings(rankings)
}

/// The PMID a claim is cited to, when it is cited to a paper at all.
fn primary_pmid(p: &dr_core::Provenance) -> Option<u32> {
    match p {
        dr_core::Provenance::Primary { pmid, .. } => Some(pmid.get()),
        _ => None,
    }
}

/// Which of the seven dimensions are scored and cited to `pmid`.
fn dimensions_citing(d: &ParalogDimensions, pmid: u32) -> Vec<String> {
    d.as_array()
        .iter()
        .filter_map(|(name, status)| match status {
            DimensionStatus::Scored { provenance, .. }
                if primary_pmid(provenance) == Some(pmid) =>
            {
                Some((*name).to_string())
            }
            _ => None,
        })
        .collect()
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
        // Nothing was checked, because no report was supplied: the answer is
        // in neither the circular nor the independent list (`D-023`).
        assert!(s.answers_sharing_a_source.is_empty());
        assert!(s.answers_with_an_independent_source.is_empty());
        assert!(!s.sufficiency.is_sufficient());
        assert_eq!(s.sufficiency.required, 12);
        assert!(s.rankings().is_empty());
    }
}
