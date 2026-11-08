//! Whether a drug's L1000 effect on a gene in the target tissue replicates
//! (`D-062`, deciding `OQ-27`).
//!
//! A single tissue-matched signature is not evidence. `enrich/rank`'s
//! single-gene z-score is the gene's rank within one signature rescaled to
//! `±√3`, so its p-value cannot fall below about 0.083 and its FDR, which is
//! never below the p-value, cannot reach 0.05; and among thousands of neuron
//! signatures, hundreds put a given gene at an extreme by chance. The
//! question that can be answered is whether **this drug** puts the gene in the
//! tail of its own repeat signatures (doses, time points, cell lines) more
//! often than chance, with the correction a screen over every drug profiled in
//! that tissue requires.
//!
//! - The tail is defined by **the gene's own ranks** across every signature
//!   in those cell lines: a signature is *in the tail* when it ranks the gene
//!   among that gene's most extreme [`TAIL_FRACTION`] in the route's
//!   direction. A cutoff at the top 5% of each signature's genes would be
//!   the same for every gene, and genes are not equally variable: on the
//!   2026-11-07 neuron data AGT sits in that fixed tail in 19.6% of
//!   signatures, so seven drugs "replicated" on it by chance, while CDKL2
//!   never reaches it, so no drug could.
//! - A drug with `k` signatures, `m` of them in the tail, gets the exact
//!   binomial tail `P(X ≥ m)`, `X ~ Binomial(k, f)`, where `f` is the share
//!   of all signatures in the table that are in the tail (`TAIL_FRACTION`
//!   up to ties).
//! - Benjamini–Hochberg gives `q`, and the drug replicates when `q ≤`
//!   [`MAX_Q`]. A case's correction is one family over every drug, in every
//!   target tissue, for every target the case tests ([`correct_across`],
//!   `D-065`); a table built alone corrects over its own drugs.
//!
//! Treating repeat signatures as independent is an approximation: they share
//! a drug and often a plate. It is the standard one, and it is named on every
//! test this module reports.

use dr_core::evidence::Direction;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The share of a gene's own ranks across a tissue's signatures, at the
/// route's end, that counts as the tail. A policy choice (`D-062`), not a
/// measurement.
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
    /// Every signature in these cell lines, over which the tail is defined.
    pub table_signatures: usize,
    /// The rank at the tail's edge: the tail is at or above it for an
    /// upregulation route, at or below it for a downregulation route.
    pub tail_cutoff_rank: u32,
    /// The share of `table_signatures` in the tail: the chance rate the
    /// binomial uses.
    pub null_rate: f64,
    /// Exact binomial tail probability of `in_tail` or more.
    pub p_value: f64,
    /// Benjamini–Hochberg adjusted over `tests_corrected`.
    pub q_value: f64,
    /// Every drug profiled in these cell lines.
    pub compounds_tested: usize,
    /// The tests in this one's correction family: every drug in every target
    /// tissue, for every target the case tests (`D-065`).
    pub tests_corrected: usize,
}

impl ReplicationTest {
    /// Against [`MAX_Q`], never a threshold carried in the data: a test read
    /// back from a report cannot bring its own bar.
    pub fn passes(&self) -> bool {
        self.q_value <= MAX_Q
    }

    pub fn describe(&self) -> String {
        format!(
            "gene in its own most extreme {:.0}% (rank cutoff {}, {:.1}% of {} signatures in {}) in {} of this drug's {} signature(s) (binomial p={:.3}, BH q={:.3} over {} tests across the case's targets and tissues, threshold {}; repeat signatures treated as independent)",
            TAIL_FRACTION * 100.0,
            self.tail_cutoff_rank,
            self.null_rate * 100.0,
            self.table_signatures,
            self.cell_lines.join("+"),
            self.in_tail,
            self.signatures,
            self.p_value,
            self.q_value,
            self.tests_corrected,
            MAX_Q,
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
    pub direction: Direction,
    /// Keyed by upper-cased compound name.
    tests: BTreeMap<String, ReplicationTest>,
    /// Each drug's most extreme signature in the route's direction.
    best: BTreeMap<String, (String, u32)>,
    /// The name each drug was observed under, for reporting.
    names: BTreeMap<String, String>,
}

/// The rank at the edge of a gene's own tail in the route's direction, from
/// every rank the gene has across a tissue's signatures. Ties at the edge are
/// included, so the tail can hold slightly more than [`TAIL_FRACTION`]; the
/// caller uses the share actually in it. `None` when there are no ranks.
pub fn tail_cutoff(ranks: &[u32], direction: Direction) -> Option<u32> {
    if ranks.is_empty() {
        return None;
    }
    let mut sorted = ranks.to_vec();
    sorted.sort_unstable();
    let n = sorted.len();
    let index = match direction {
        // The top ceil(f·n) ranks.
        Direction::Up => n - ((TAIL_FRACTION * n as f64).ceil() as usize).clamp(1, n),
        // The bottom ceil(f·n) ranks.
        Direction::Down => ((TAIL_FRACTION * n as f64).ceil() as usize).clamp(1, n) - 1,
    };
    Some(sorted[index])
}

/// Whether `rank` lies in the tail that `cutoff` bounds.
pub fn in_tail(rank: u32, cutoff: u32, direction: Direction) -> bool {
    match direction {
        Direction::Up => rank >= cutoff,
        Direction::Down => rank <= cutoff,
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
    if f >= 1.0 {
        return 1.0;
    }
    if f <= 0.0 {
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
        let all: Vec<u32> = observations.iter().map(|o| o.rank).collect();
        let cutoff = tail_cutoff(&all, direction).unwrap_or(match direction {
            Direction::Up => maxrank,
            Direction::Down => 0,
        });
        let in_table_tail = all
            .iter()
            .filter(|r| in_tail(**r, cutoff, direction))
            .count();
        let null_rate = if all.is_empty() {
            0.0
        } else {
            in_table_tail as f64 / all.len() as f64
        };
        let keys: Vec<&String> = ranks.keys().collect();
        let counts: Vec<(usize, usize)> = ranks
            .values()
            .map(|rs| {
                let m = rs
                    .iter()
                    .filter(|(_, r)| in_tail(*r, cutoff, direction))
                    .count();
                (rs.len(), m)
            })
            .collect();
        let p: Vec<f64> = counts
            .iter()
            .map(|&(k, m)| binomial_tail(k, m, null_rate))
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
                    table_signatures: all.len(),
                    tail_cutoff_rank: cutoff,
                    null_rate,
                    p_value: p[i],
                    q_value: q[i],
                    compounds_tested: n,
                    tests_corrected: n,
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
            direction,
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
    /// "Strongest" is the lowest p, then the most signatures in the tail,
    /// then the most extreme single signature. A drug with no signature in
    /// the tail is never nominated. Each comes with its most extreme
    /// signature and that signature's rank.
    pub fn nominate(&self, near: usize) -> Vec<Nomination> {
        let toward = |key: &String| {
            let rank = self.best[key].1;
            match self.direction {
                Direction::Up => rank,
                Direction::Down => self.maxrank.saturating_sub(rank),
            }
        };
        let mut ranked: Vec<(&String, &ReplicationTest)> =
            self.tests.iter().filter(|(_, t)| t.in_tail > 0).collect();
        ranked.sort_by(|a, b| {
            a.1.p_value
                .total_cmp(&b.1.p_value)
                .then(b.1.in_tail.cmp(&a.1.in_tail))
                .then(toward(b.0).cmp(&toward(a.0)))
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

/// Benjamini–Hochberg over every test in `tables` as one family, replacing
/// each table's own correction (`D-065`). A case passes every target's tables
/// for every target tissue, so a drug is corrected for all the drugs, tissues
/// and targets the case looked at, not only those in its own table.
pub fn correct_across(tables: &mut [&mut ReplicationTable]) {
    let mut index = Vec::new();
    let mut p = Vec::new();
    for (i, table) in tables.iter().enumerate() {
        for (key, test) in &table.tests {
            index.push((i, key.clone()));
            p.push(test.p_value);
        }
    }
    let q = benjamini_hochberg(&p);
    let family = p.len();
    for ((i, key), q) in index.into_iter().zip(q) {
        let test = tables[i]
            .tests
            .get_mut(&key)
            .expect("the key was read from this table");
        test.q_value = q;
        test.tests_corrected = family;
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
    fn the_tail_is_the_genes_own_most_extreme_five_percent() {
        // 100 signatures ranking the gene 0..=99: the top five are 95..=99,
        // the bottom five 0..=4. Rank 0 is the most decreased gene.
        let ranks: Vec<u32> = (0..100).collect();
        assert_eq!(tail_cutoff(&ranks, Direction::Up), Some(95));
        assert_eq!(tail_cutoff(&ranks, Direction::Down), Some(4));
        assert!(in_tail(95, 95, Direction::Up));
        assert!(!in_tail(94, 95, Direction::Up));
        assert!(in_tail(4, 4, Direction::Down));
        assert!(!in_tail(5, 4, Direction::Down));
        // 101 signatures: ceil(5.05) = 6 in each tail.
        let ranks: Vec<u32> = (0..101).collect();
        assert_eq!(tail_cutoff(&ranks, Direction::Up), Some(95));
        assert_eq!(tail_cutoff(&ranks, Direction::Down), Some(5));
        assert_eq!(tail_cutoff(&[], Direction::Up), None);
        assert_eq!(tail_cutoff(&[7], Direction::Down), Some(7));
    }

    #[test]
    fn the_binomial_is_defined_at_the_ends_of_the_rate() {
        assert_eq!(binomial_tail(4, 2, 1.0), 1.0);
        assert_eq!(binomial_tail(4, 2, 0.0), 0.0);
        assert_eq!(binomial_tail(4, 0, 0.0), 1.0);
    }

    /// A gene that sits at its signatures' extremes for every drug must not
    /// make every drug look like it replicates; a fixed tail would.
    #[test]
    fn a_gene_that_is_always_extreme_does_not_replicate_by_chance() {
        let mut o = Vec::new();
        for i in 0..400 {
            // Every drug's signature puts the gene in the top 5% of genes.
            o.push(obs(
                &format!("bg{i}"),
                &format!("Background{i}"),
                11_800 + (i % 500),
            ));
        }
        for (j, r) in [12_000, 12_100, 11_900].into_iter().enumerate() {
            o.push(obs(&format!("v{j}"), "Variable", r));
        }
        let t = ReplicationTable::build(Direction::Up, &["NEU"], 12327, &o);
        let v = t.test_for("Variable").unwrap();
        assert!(!v.passes(), "{}", v.describe());
        assert!(t.nominate(0).is_empty());
    }

    /// The tail and the test follow the route's direction.
    #[test]
    fn a_downregulation_route_counts_the_bottom_of_the_genes_ranks() {
        let mut o = vec![
            obs("d1", "Lowers", 10),
            obs("d2", "Lowers", 20),
            obs("d3", "Lowers", 30),
            obs("d4", "Lowers", 40),
            obs("d5", "Lowers", 50),
            obs("u1", "Raises", 12_300),
            obs("u2", "Raises", 12_310),
            obs("u3", "Raises", 12_320),
            obs("u4", "Raises", 12_326),
            obs("u5", "Raises", 12_290),
        ];
        for i in 0..400 {
            o.push(obs(&format!("bg{i}"), &format!("Background{i}"), 5000 + i));
        }
        let t = ReplicationTable::build(Direction::Down, &["NEU"], 12327, &o);
        let lowers = t.test_for("lowers").unwrap();
        assert_eq!(lowers.in_tail, 5);
        assert!(lowers.passes(), "{}", lowers.describe());
        assert_eq!(t.test_for("raises").unwrap().in_tail, 0);
        let nominated = t.nominate(0);
        assert_eq!(nominated.len(), 1);
        assert_eq!(
            (nominated[0].signature_id.as_str(), nominated[0].rank),
            ("d1", 10)
        );
    }

    #[test]
    fn a_test_passes_against_the_constant_and_not_its_own_data() {
        let t = ReplicationTest {
            cell_lines: vec!["NEU".into()],
            signatures: 3,
            in_tail: 1,
            table_signatures: 100,
            tail_cutoff_rank: 95,
            null_rate: 0.05,
            p_value: 0.14,
            q_value: MAX_Q,
            compounds_tested: 50,
            tests_corrected: 50,
        };
        assert!(t.passes(), "q equal to the bar passes");
        let above = ReplicationTest {
            q_value: MAX_Q + 1e-9,
            ..t
        };
        assert!(!above.passes());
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
            o.push(obs(&format!("bg{i}"), &format!("Background{i}"), 5000 + i));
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
            o.push(obs(&format!("bg{i}"), &format!("Background{i}"), 6000 + i));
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
        assert!(tested.describe().contains("in NEU+NPC"));
        assert!(
            tested
                .describe()
                .contains("in 6 of this drug's 6 signature(s)")
        );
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

    /// `D-065`: a case corrects over every target's tables together, so a
    /// drug that clears the bar in its own table can fail once the case's
    /// other targets are counted, and every test names the family it was in.
    #[test]
    fn a_case_corrects_over_every_targets_tables_together() {
        let table = |drugs: usize, steady_name: &str| {
            let mut o: Vec<GeneRankObservation> = (0..4)
                .map(|j| obs(&format!("{steady_name}{j}"), steady_name, 12_300 + j))
                .collect();
            for i in 0..drugs {
                o.push(obs(
                    &format!("bg{i}"),
                    &format!("Background{i}"),
                    5000 + i as u32,
                ));
            }
            ReplicationTable::build(Direction::Up, &["NEU"], 12327, &o)
        };
        let mut a = table(40, "Steady");
        let mut b = table(4000, "Other");
        let alone = a.test_for("Steady").unwrap().clone();
        assert!(alone.passes(), "{}", alone.describe());
        assert_eq!(alone.tests_corrected, 41);

        correct_across(&mut [&mut a, &mut b]);
        let together = a.test_for("Steady").unwrap();
        assert_eq!(together.tests_corrected, 41 + 4001);
        assert!(together.q_value >= alone.q_value);
        assert_eq!(together.p_value, alone.p_value, "p is the drug's own");
        assert_eq!(
            b.test_for("Other").unwrap().tests_corrected,
            together.tests_corrected
        );
        assert!(
            together
                .describe()
                .contains("over 4042 tests across the case")
        );
    }

    #[test]
    fn an_untested_hit_does_not_count_as_replicated() {
        assert!(!TissueReplication::NotTested.replicated());
        assert!(!TissueReplication::NotApplicable.replicated());
        assert_eq!(TissueReplication::default(), TissueReplication::NotTested);
    }
}
