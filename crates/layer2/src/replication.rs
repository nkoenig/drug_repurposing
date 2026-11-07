//! Whether a drug's L1000 effect on a gene in the target tissue replicates
//! (`D-062`, deciding `OQ-27`).
//!
//! A single tissue-matched signature is not evidence. `enrich/rank`'s
//! single-gene z-score is the gene's rank within one signature rescaled to
//! `±√3`, so its FDR cannot fall below about 0.5 and says nothing; and among
//! 4,452 neuron signatures about 220 put any gene in its top 5% by chance. The
//! question that can be answered is whether **this drug** puts the gene in the
//! tail of its own repeat signatures (doses, time points, cell lines) more
//! often than chance, with the correction a screen over every drug profiled in
//! that tissue requires.
//!
//! - A signature is *in the tail* when the gene ranks in the top
//!   [`TAIL_FRACTION`] in the route's direction.
//! - A drug with `k` signatures, `m` of them in the tail, gets the exact
//!   binomial tail `P(X ≥ m)`, `X ~ Binomial(k, TAIL_FRACTION)`.
//! - Benjamini–Hochberg over every drug profiled in those cell lines gives
//!   `q`; the drug replicates when `q ≤` [`MAX_Q`].
//!
//! Treating repeat signatures as independent is an approximation: they share
//! a drug and often a plate. It is the standard one, and it is named on every
//! test this module reports.

use dr_core::evidence::Direction;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The share of a signature's genes, at the route's end, that counts as the
/// tail. A policy choice (`D-062`), not a measurement.
pub const TAIL_FRACTION: f64 = 0.05;

/// The Benjamini–Hochberg level a drug must clear. A policy choice (`D-062`).
pub const MAX_Q: f64 = 0.05;

/// One drug's replication test in one tissue's cell lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplicationTest {
    /// The L1000 cell lines the test pooled, e.g. `["SKB", "SKL"]`.
    pub cell_lines: Vec<String>,
    /// The drug's signatures in those cell lines.
    pub signatures: usize,
    /// Of `signatures`, those placing the gene in the tail.
    pub in_tail: usize,
    pub tail_fraction: f64,
    /// Exact binomial tail probability of `in_tail` or more.
    pub p_value: f64,
    /// Benjamini–Hochberg adjusted over `compounds_tested`.
    pub q_value: f64,
    /// Every drug profiled in these cell lines: the screen this test is one
    /// row of.
    pub compounds_tested: usize,
    pub max_q: f64,
}

impl ReplicationTest {
    pub fn passes(&self) -> bool {
        self.q_value <= self.max_q
    }

    pub fn describe(&self) -> String {
        format!(
            "gene in the top {:.0}% of {} of {} signature(s) in {} (binomial p={:.3}, BH q={:.3} over {} compounds, threshold {}; repeat signatures treated as independent)",
            self.tail_fraction * 100.0,
            self.in_tail,
            self.signatures,
            self.cell_lines.join("+"),
            self.p_value,
            self.q_value,
            self.compounds_tested,
            self.max_q,
        )
    }
}

/// What the replication rule says about one signature hit.
///
/// Three states because "the rule does not apply" and "the rule was never
/// run" are different claims, and only a run test can let an L1000 hit fill
/// Slot 3 (`D-020`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum TissueReplication {
    /// Not a tissue-matched L1000 hit: a direct screen, a literature hit, or
    /// a cancer-line signature, which never fills Slot 3 anyway.
    NotApplicable,
    /// A tissue-matched L1000 hit whose drug was not tested. Cannot fill
    /// Slot 3. The `Default` exists so a report written before `D-062`
    /// deserializes as untested rather than as passed.
    #[default]
    NotTested,
    Tested(ReplicationTest),
}

impl TissueReplication {
    /// Whether this state lets a tissue-matched L1000 hit fill Slot 3.
    pub fn replicated(&self) -> bool {
        matches!(self, Self::Tested(t) if t.passes())
    }

    pub fn describe(&self) -> String {
        match self {
            Self::NotApplicable => "replication rule does not apply".into(),
            Self::NotTested => "replication not tested".into(),
            Self::Tested(t) => t.describe(),
        }
    }
}

/// A gene's rank in one signature, with the drug that signature measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneRankObservation {
    pub signature_id: String,
    pub compound: String,
    pub rank: u32,
}

/// The replication test for every drug profiled in one tissue's cell lines.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplicationTable {
    pub cell_lines: Vec<String>,
    pub maxrank: u32,
    /// Keyed by upper-cased compound name.
    tests: BTreeMap<String, ReplicationTest>,
    /// Each drug's most extreme signature in the route's direction.
    best: BTreeMap<String, (String, u32)>,
    /// The name each drug was observed under, for reporting.
    names: BTreeMap<String, String>,
}

/// Whether `rank` of `maxrank` lies in the tail at the route's end.
pub fn in_tail(rank: u32, maxrank: u32, direction: Direction) -> bool {
    let top = maxrank.saturating_sub(1).max(1) as f64;
    let position = rank as f64 / top;
    match direction {
        Direction::Up => position >= 1.0 - TAIL_FRACTION,
        Direction::Down => position <= TAIL_FRACTION,
    }
}

/// `P(X ≥ m)` for `X ~ Binomial(k, f)`, exactly.
pub fn binomial_tail(k: usize, m: usize, f: f64) -> f64 {
    if m == 0 {
        return 1.0;
    }
    if m > k {
        return 0.0;
    }
    // pmf(i+1) = pmf(i) * (k-i)/(i+1) * f/(1-f), from pmf(0) = (1-f)^k.
    let mut pmf = (1.0 - f).powi(k as i32);
    let mut tail = 0.0;
    for i in 0..=k {
        if i >= m {
            tail += pmf;
        }
        pmf *= (k - i) as f64 / (i + 1) as f64 * f / (1.0 - f);
    }
    tail.min(1.0)
}

/// Benjamini–Hochberg adjusted values, in input order.
pub fn benjamini_hochberg(p: &[f64]) -> Vec<f64> {
    let n = p.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| p[a].total_cmp(&p[b]));
    let mut q = vec![1.0; n];
    let mut running = 1.0f64;
    for (pos, &i) in order.iter().enumerate().rev() {
        running = running.min(p[i] * n as f64 / (pos + 1) as f64);
        q[i] = running.min(1.0);
    }
    q
}

impl ReplicationTable {
    /// Test every drug in `observations`, which must cover every signature in
    /// `cell_lines`: the correction is over the whole screen, and a partial
    /// list would understate it.
    pub fn build(
        direction: Direction,
        cell_lines: &[&str],
        maxrank: u32,
        observations: &[GeneRankObservation],
    ) -> Self {
        let mut ranks: BTreeMap<String, Vec<(&str, u32)>> = BTreeMap::new();
        let mut names = BTreeMap::new();
        for o in observations {
            let key = o.compound.trim().to_ascii_uppercase();
            names
                .entry(key.clone())
                .or_insert_with(|| o.compound.trim().to_string());
            ranks
                .entry(key)
                .or_default()
                .push((o.signature_id.as_str(), o.rank));
        }
        let keys: Vec<&String> = ranks.keys().collect();
        let counts: Vec<(usize, usize)> = ranks
            .values()
            .map(|rs| {
                let m = rs
                    .iter()
                    .filter(|(_, r)| in_tail(*r, maxrank, direction))
                    .count();
                (rs.len(), m)
            })
            .collect();
        let p: Vec<f64> = counts
            .iter()
            .map(|&(k, m)| binomial_tail(k, m, TAIL_FRACTION))
            .collect();
        let q = benjamini_hochberg(&p);
        let cells: Vec<String> = cell_lines.iter().map(|c| c.to_string()).collect();
        let n = keys.len();

        let mut tests = BTreeMap::new();
        let mut best = BTreeMap::new();
        for (i, key) in keys.into_iter().enumerate() {
            let (k, m) = counts[i];
            tests.insert(
                key.clone(),
                ReplicationTest {
                    cell_lines: cells.clone(),
                    signatures: k,
                    in_tail: m,
                    tail_fraction: TAIL_FRACTION,
                    p_value: p[i],
                    q_value: q[i],
                    compounds_tested: n,
                    max_q: MAX_Q,
                },
            );
            let extreme = ranks[key]
                .iter()
                .max_by_key(|(id, r)| {
                    let toward = match direction {
                        Direction::Up => *r,
                        Direction::Down => maxrank.saturating_sub(*r),
                    };
                    (toward, std::cmp::Reverse(*id))
                })
                .map(|(id, r)| (id.to_string(), *r))
                .expect("every key has at least one observation");
            best.insert(key.clone(), extreme);
        }
        Self {
            cell_lines: cells,
            maxrank,
            tests,
            best,
            names,
        }
    }

    pub fn test_for(&self, compound: &str) -> Option<&ReplicationTest> {
        self.tests.get(&compound.trim().to_ascii_uppercase())
    }

    pub fn covers_cell_line(&self, cell_line: &str) -> bool {
        self.cell_lines.iter().any(|c| c == cell_line)
    }

    pub fn compounds_tested(&self) -> usize {
        self.tests.len()
    }

    /// Drugs worth reporting: every one that replicates, plus the `near`
    /// strongest that do not, so a reader sees what nearly cleared the bar.
    /// A drug with no signature in the tail is never nominated. Each comes
    /// with its most extreme signature and that signature's rank.
    pub fn nominate(&self, near: usize) -> Vec<Nomination> {
        let mut ranked: Vec<(&String, &ReplicationTest)> =
            self.tests.iter().filter(|(_, t)| t.in_tail > 0).collect();
        ranked.sort_by(|a, b| {
            a.1.p_value
                .total_cmp(&b.1.p_value)
                .then(b.1.in_tail.cmp(&a.1.in_tail))
                .then(a.0.cmp(b.0))
        });
        let mut out = Vec::new();
        let mut near_taken = 0;
        for (key, test) in ranked {
            if !test.passes() {
                if near_taken >= near {
                    continue;
                }
                near_taken += 1;
            }
            let (signature_id, rank) = self.best[key].clone();
            out.push(Nomination {
                compound: self.names[key].clone(),
                signature_id,
                rank,
                test: test.clone(),
            });
        }
        out
    }
}

/// A drug the tissue route reports, with the signature that represents it.
#[derive(Debug, Clone, PartialEq)]
pub struct Nomination {
    pub compound: String,
    pub signature_id: String,
    pub rank: u32,
    pub test: ReplicationTest,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(sig: &str, compound: &str, rank: u32) -> GeneRankObservation {
        GeneRankObservation {
            signature_id: sig.into(),
            compound: compound.into(),
            rank,
        }
    }

    #[test]
    fn the_binomial_tail_is_exact() {
        assert_eq!(binomial_tail(5, 0, 0.05), 1.0);
        assert!((binomial_tail(1, 1, 0.05) - 0.05).abs() < 1e-12);
        // P(X >= 1 | 23, 0.05) = 1 - 0.95^23
        assert!((binomial_tail(23, 1, 0.05) - (1.0 - 0.95f64.powi(23))).abs() < 1e-12);
        // P(X >= 2 | 6, 0.05) = 1 - 0.95^6 - 6*0.05*0.95^5
        let want = 1.0 - 0.95f64.powi(6) - 6.0 * 0.05 * 0.95f64.powi(5);
        assert!((binomial_tail(6, 2, 0.05) - want).abs() < 1e-12);
        assert_eq!(binomial_tail(2, 3, 0.05), 0.0);
    }

    #[test]
    fn benjamini_hochberg_matches_a_hand_computation() {
        let q = benjamini_hochberg(&[0.01, 0.04, 0.03, 0.5]);
        // sorted 0.01, 0.03, 0.04, 0.5 -> 0.04, 0.0533, 0.0533, 0.5
        assert!((q[0] - 0.04).abs() < 1e-12);
        assert!((q[2] - 0.04 * 4.0 / 3.0).abs() < 1e-12);
        assert!((q[1] - 0.04 * 4.0 / 3.0).abs() < 1e-12);
        assert!((q[3] - 0.5).abs() < 1e-12);
    }

    #[test]
    fn the_tail_is_at_the_routes_end() {
        // Rank 0 is the most decreased gene, 12326 the most increased.
        assert!(in_tail(12326, 12327, Direction::Up));
        assert!(!in_tail(12326, 12327, Direction::Down));
        assert!(in_tail(5, 12327, Direction::Down));
        assert!(!in_tail(6000, 12327, Direction::Up));
    }

    /// One extreme signature cannot replicate: among hundreds of drugs it is
    /// what chance produces. Consistent extremes across repeats can.
    #[test]
    fn one_extreme_signature_does_not_replicate_and_consistent_repeats_do() {
        let mut o = vec![
            obs("lucky", "OneShot", 12326),
            obs("r1", "Steady", 12320),
            obs("r2", "Steady", 12310),
            obs("r3", "Steady", 12300),
            obs("r4", "Steady", 12290),
            obs("r5", "Steady", 12280),
            obs("r6", "Steady", 12270),
        ];
        for i in 0..400 {
            o.push(obs(&format!("bg{i}"), &format!("Background{i}"), 6000));
        }
        let t = ReplicationTable::build(Direction::Up, &["NEU"], 12327, &o);
        let one = t.test_for("oneshot").unwrap();
        assert_eq!((one.signatures, one.in_tail), (1, 1));
        assert!(!one.passes(), "{}", one.describe());
        let steady = t.test_for("STEADY").unwrap();
        assert_eq!((steady.signatures, steady.in_tail), (6, 6));
        assert!(steady.passes(), "{}", steady.describe());
        assert_eq!(steady.compounds_tested, 402);

        let nominated = t.nominate(1);
        let names: Vec<&str> = nominated.iter().map(|n| n.compound.as_str()).collect();
        assert_eq!(names, vec!["Steady", "OneShot"]);
        assert_eq!(nominated[0].signature_id, "r1");
    }

    #[test]
    fn a_downregulation_route_reads_the_bottom_of_the_ranking() {
        let mut o = vec![
            obs("d1", "Lowers", 3),
            obs("d2", "Lowers", 10),
            obs("d3", "Lowers", 1),
            obs("d4", "Lowers", 20),
            obs("d5", "Lowers", 30),
            obs("d6", "Lowers", 40),
            obs("one", "Near", 2),
        ];
        for i in 0..200 {
            o.push(obs(&format!("bg{i}"), &format!("Background{i}"), 6000));
        }
        let t = ReplicationTable::build(Direction::Down, &["NEU", "NPC"], 12327, &o);
        assert!(t.covers_cell_line("NPC"));
        assert!(!t.covers_cell_line("PC3"));
        assert_eq!(t.compounds_tested(), 202);

        // With no room for near misses only the drug that replicates is
        // nominated, represented by its most decreased signature.
        let nominated = t.nominate(0);
        assert_eq!(nominated.len(), 1);
        assert_eq!(nominated[0].compound, "Lowers");
        assert_eq!(
            (nominated[0].signature_id.as_str(), nominated[0].rank),
            ("d3", 1)
        );

        let tested = TissueReplication::Tested(nominated[0].test.clone());
        assert!(tested.replicated());
        assert!(tested.describe().contains("6 of 6 signature(s) in NEU+NPC"));
        assert!(tested.describe().contains("treated as independent"));
        assert_eq!(
            TissueReplication::NotApplicable.describe(),
            "replication rule does not apply"
        );
        assert_eq!(
            TissueReplication::NotTested.describe(),
            "replication not tested"
        );
    }

    #[test]
    fn an_untested_hit_does_not_count_as_replicated() {
        assert!(!TissueReplication::NotTested.replicated());
        assert!(!TissueReplication::NotApplicable.replicated());
        assert_eq!(TissueReplication::default(), TissueReplication::NotTested);
    }
}
