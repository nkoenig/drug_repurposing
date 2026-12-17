//! Functional-redundancy evidence for paralog pairs — `ARCHITECTURE.md` §3.1b
//! dimension 7, and the only *experimental* measure of whether two paralogs
//! actually buffer each other. Sequence identity is a weak proxy for functional
//! substitution; a CRISPR double-knockout is not.
//!
//! # What a screen measures, and why the sign matters
//!
//! A combinatorial screen knocks out both paralogs together and compares the
//! observed fitness cost against the cost expected from the two single
//! knockouts. Dede et al. report this as **zdLFC**, a z-scored delta log fold
//! change, per cell line:
//!
//! - **Strongly negative** — the double knockout is far worse than expected.
//!   The cell tolerated losing either gene alone because the other was covering
//!   for it. That is buffering, measured directly, and it is the signal this
//!   dimension exists to capture.
//! - **Near zero** — losing both is no worse than expected. The pair was
//!   screened and does **not** buffer.
//! - **Positive** — the double knockout is *better* than expected. Not
//!   buffering, and not scored as if it were.
//!
//! # Screened-and-negative is not the same as unscreened
//!
//! `D-016` fixed this rule and it is the easiest thing here to get wrong. A
//! pair the screen covered and found not to buffer is **`Scored` with a low
//! value** — that is a measurement. A pair the screen never contained is
//! **`Unscored`** — that is an absence of measurement. Collapsing the two would
//! let a gap in a 403-pair library masquerade as a negative finding about the
//! biology.
//!
//! # Coverage is the limiting factor, not the scoring
//!
//! The library loaded here covers 403 pairs. **Neither anchor pair is among
//! them** — not CDKL5/CDKL2, not ADSS1/ADSS2 — because Dede et al. screened
//! candidate pairs selected for cancer-cell-line essentiality, which is a
//! different selection criterion than "causes a rare monogenic disease". So
//! this module makes dimension 7 computable in general while leaving it
//! `Unscored` for both anchors, and the honest reading of that is that the
//! published experimental screens do not yet cover the pairs this project cares
//! about. See `D-022`.
//!
//! The loader is deliberately dataset-agnostic: [`ParalogRedundancyLibrary`]
//! holds records from any number of sources, each carrying its own provenance
//! and [`RedundancyTier`], so a wider screen drops in without touching Layer 1.

use crate::hgnc::HgncDoc;
use chrono::{DateTime, Utc};
use dr_core::ids::Pmid;
use dr_core::provenance::{DbSource, Provenance};
use std::collections::BTreeMap;
use std::path::Path;

/// How a redundancy record was produced. This travels with the claim, because a
/// measured double-knockout and a statistical inference over single-knockout
/// screens are not the same kind of evidence and must not average together
/// silently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RedundancyTier {
    /// A combinatorial CRISPR screen knocked out both genes together.
    MeasuredDoubleKnockout,
    /// Inferred from single-knockout screens plus mutation status — real
    /// evidence, but not a double knockout. Never promoted to the tier above
    /// (invariant 2: inferred never becomes stated).
    InferredFromSingleKnockouts,
}

/// One cell line's measurement of a pair, with the expression that decides
/// whether the measurement means anything.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextScore {
    /// Cell line the screen was run in.
    pub context: String,
    /// Negative means the double knockout is worse than expected from the
    /// singles, i.e. the paralogs were buffering each other.
    pub score: f64,
    /// Expression of each gene in this line, when the dataset reports it.
    pub expr_a: Option<f64>,
    pub expr_b: Option<f64>,
}

impl ContextScore {
    /// Could this context have detected buffering at all? Knocking out two
    /// genes that are not transcribed cannot reveal that one covers for the
    /// other, so a null result from such a context is an absence of
    /// information, not evidence of independence.
    pub fn is_informative(&self, floor: f64) -> bool {
        match (self.expr_a, self.expr_b) {
            // A dataset that reports no expression is taken at face value;
            // the gate can only apply where the data exists to apply it.
            (None, _) | (_, None) => true,
            (Some(a), Some(b)) => a >= floor && b >= floor,
        }
    }
}

/// Expression floor for [`ContextScore::is_informative`].
///
/// These tables report expression on a log2 scale, so 1.0 is roughly 1 TPM —
/// the conventional "is this gene on at all" line. It is a judgement call, and
/// the evidence that it is the right neighbourhood is the anchors themselves:
/// in NCI-H1299, CDKL5 is 0.33 and CDKL2 0.68 (neither on), while ADSS1 is 4.25
/// and ADSS2 5.13 (both clearly on). Any floor between about 1 and 3 separates
/// those two cases identically.
pub const EXPRESSION_FLOOR: f64 = 1.0;

/// One paralog pair's redundancy evidence from one dataset.
#[derive(Debug, Clone, PartialEq)]
pub struct RedundancyRecord {
    pub gene_a: String,
    pub gene_b: String,
    /// Raw per-cell-line scores, kept so the summary can cite them rather than
    /// asserting a single number with no spread.
    pub per_context: Vec<ContextScore>,
    pub tier: RedundancyTier,
    pub provenance: Provenance,
    /// Dataset label for the summary string, e.g. "Dede 2020 enCas12a".
    pub dataset: String,
}

impl RedundancyRecord {
    /// The strongest (most negative) zdLFC across contexts. Buffering that
    /// appears in one cell line and not others is still buffering somewhere;
    /// the summary reports how many contexts showed it.
    pub fn strongest(&self) -> Option<f64> {
        self.informative(EXPRESSION_FLOOR)
            .into_iter()
            .map(|c| c.score)
            .fold(None, |acc: Option<f64>, v| {
                Some(match acc {
                    Some(a) if a <= v => a,
                    _ => v,
                })
            })
    }

    /// Contexts where both genes were expressed enough for the assay to say
    /// anything.
    pub fn informative(&self, floor: f64) -> Vec<&ContextScore> {
        self.per_context
            .iter()
            .filter(|c| c.is_informative(floor))
            .collect()
    }

    /// Informative contexts at or below the dataset's synthetic-lethal
    /// threshold.
    pub fn contexts_below(&self, threshold: f64) -> Vec<&str> {
        self.informative(EXPRESSION_FLOOR)
            .into_iter()
            .filter(|c| c.score <= threshold)
            .map(|c| c.context.as_str())
            .collect()
    }
}

/// Dede et al. 2020 call a pair synthetic lethal at zdLFC < -3.
pub const SYNTHETIC_LETHAL_ZDLFC: f64 = -3.0;

/// `PMID:33059726` — Dede M, McLaughlin M, Kim E, Hart T. "Multiplex enCas12a
/// screens detect functional buffering among paralogs otherwise masked in
/// monogenic Cas9 knockout screens." Genome Biology 21:262 (2020).
pub const DEDE_2020_PMID: u32 = 33059726;

#[derive(Debug, thiserror::Error)]
pub enum RedundancyError {
    #[error("reading {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} line {line}: {reason}")]
    Malformed {
        path: String,
        line: usize,
        reason: String,
    },
    #[error("{path} has no usable records; is this the right table?")]
    Empty { path: String },
}

/// Pair key, order-insensitive: a screen reports `A_B`, and a caller may ask
/// about `B_A`. Normalising at both ends is what keeps that from being a silent
/// lookup miss that reads as "not screened".
fn pair_key(a: &str, b: &str) -> (String, String) {
    let (a, b) = (a.to_ascii_uppercase(), b.to_ascii_uppercase());
    if a <= b { (a, b) } else { (b, a) }
}

const BUILT_IN_FLISTER_2024: &[u8] =
    include_bytes!("../builtin/flister2024_h1299_paralog_gi.tsv.gz");

/// Redundancy records keyed by normalised symbol pair.
#[derive(Debug, Clone, Default)]
pub struct ParalogRedundancyLibrary {
    records: BTreeMap<(String, String), Vec<RedundancyRecord>>,
}

impl ParalogRedundancyLibrary {
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Human-readable name of what is loaded, for the "consulted, not covered"
    /// message. Joins every dataset present so a merged library is attributable.
    pub fn dataset_label(&self) -> String {
        let mut names: Vec<&str> = self
            .records
            .values()
            .flatten()
            .map(|r| r.dataset.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            "an empty redundancy library".into()
        } else {
            names.join(" + ")
        }
    }

    /// Parse Dede et al. 2020 Additional file 3 (Table S2): a TSV whose header
    /// row names the cell lines and whose first column is `GENEA_GENEB`.
    ///
    /// ```text
    ///         A549    HT29    OVCAR8
    /// ABHD4_ABHD5     -0.609  -0.036  -0.046
    /// ```
    pub fn load_dede_2020_zdlfc(
        path: impl AsRef<Path>,
        queried: DateTime<Utc>,
    ) -> Result<Self, RedundancyError> {
        let path = path.as_ref();
        let display = path.display().to_string();
        let text = std::fs::read_to_string(path).map_err(|source| RedundancyError::Io {
            path: display.clone(),
            source,
        })?;
        let _ = queried; // the citation is the PMID; kept for signature symmetry

        // Skip leading `#` comment lines so a local copy can carry its own
        // attribution header without becoming unparseable. The published file
        // has none; our committed excerpt does.
        let mut lines = text
            .lines()
            .enumerate()
            .skip_while(|(_, l)| l.starts_with('#') || l.trim().is_empty());
        let (_, header) = lines.next().ok_or_else(|| RedundancyError::Empty {
            path: display.clone(),
        })?;
        // Leading empty cell before the cell-line names.
        let contexts: Vec<String> = header
            .split('\t')
            .skip(1)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if contexts.is_empty() {
            return Err(RedundancyError::Malformed {
                path: display,
                line: 1,
                reason: "header names no cell lines".into(),
            });
        }

        let mut records: BTreeMap<(String, String), Vec<RedundancyRecord>> = BTreeMap::new();
        for (idx, line) in lines {
            if line.trim().is_empty() {
                continue;
            }
            let mut fields = line.split('\t');
            let pair = fields.next().unwrap_or_default().trim();
            // `GENEA_GENEB`. Symbols themselves may contain no underscore in
            // this table; if that ever changes, splitting on the last one would
            // be wrong in a different way, so fail loudly instead of guessing.
            let parts: Vec<&str> = pair.split('_').collect();
            if parts.len() != 2 || parts.iter().any(|p| p.is_empty()) {
                return Err(RedundancyError::Malformed {
                    path: display,
                    line: idx + 1,
                    reason: format!("cannot split {pair:?} into exactly two gene symbols"),
                });
            }
            let mut per_context = Vec::new();
            for (i, raw) in fields.enumerate() {
                let raw = raw.trim();
                if raw.is_empty() {
                    continue;
                }
                let value: f64 = raw.parse().map_err(|_| RedundancyError::Malformed {
                    path: display.clone(),
                    line: idx + 1,
                    reason: format!("zdLFC {raw:?} is not a number"),
                })?;
                if let Some(ctx) = contexts.get(i) {
                    // Dede 2020 Table S2 reports no expression, so the gate
                    // cannot apply and these contexts count as informative.
                    per_context.push(ContextScore {
                        context: ctx.clone(),
                        score: value,
                        expr_a: None,
                        expr_b: None,
                    });
                }
            }
            if per_context.is_empty() {
                continue;
            }
            let rec = RedundancyRecord {
                gene_a: parts[0].to_ascii_uppercase(),
                gene_b: parts[1].to_ascii_uppercase(),
                per_context,
                tier: RedundancyTier::MeasuredDoubleKnockout,
                provenance: Provenance::primary(
                    Pmid::new(DEDE_2020_PMID).expect("literal PMID is valid"),
                    Some("Additional file 3 (Table S2), enCas12a zdLFC".into()),
                ),
                dataset: "Dede 2020 enCas12a double-knockout screen".into(),
            };
            records
                .entry(pair_key(&rec.gene_a, &rec.gene_b))
                .or_default()
                .push(rec);
        }

        if records.is_empty() {
            return Err(RedundancyError::Empty { path: display });
        }
        Ok(Self { records })
    }

    /// Parse the AbbVie 36K paralog enCas12a screen, as emitted by
    /// `bench/extract/paralog_redundancy_flister2024.py`.
    ///
    /// Flister et al., bioRxiv `10.1101/2024.07.16.603642` (2024), Supplemental
    /// Table S2. This is the screen `ARCHITECTURE.md` §3.1b names, and unlike
    /// Dede 2020 it **does** contain both anchor pairs (`D-023`).
    ///
    /// Columns: `pair gene_a gene_b context diff_z expr_a expr_b`, `#` comments
    /// skipped. `expr_*` may be empty when the source had `#N/A`.
    pub fn load_flister_2024_gi(path: impl AsRef<Path>) -> Result<Self, RedundancyError> {
        let path = path.as_ref();
        let display = path.display().to_string();
        let text = std::fs::read_to_string(path).map_err(|source| RedundancyError::Io {
            path: display.clone(),
            source,
        })?;
        Self::from_flister_2024_tsv(&text, display)
    }

    /// Table S2 as extracted on 2026-10-22 (NCI-H1299, 35,108 pairs), carried
    /// in the program (`D-089`).
    pub fn built_in() -> Self {
        use std::io::Read;
        let mut text = String::new();
        flate2::read::GzDecoder::new(BUILT_IN_FLISTER_2024)
            .read_to_string(&mut text)
            .expect("the built-in paralog screen decompresses");
        Self::from_flister_2024_tsv(&text, "the program's own copy".into())
            .expect("the built-in paralog screen parses")
    }

    fn from_flister_2024_tsv(text: &str, display: String) -> Result<Self, RedundancyError> {
        let mut records: BTreeMap<(String, String), Vec<RedundancyRecord>> = BTreeMap::new();
        let mut header_seen = false;
        for (idx, line) in text.lines().enumerate() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            if !header_seen {
                header_seen = true;
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 5 {
                return Err(RedundancyError::Malformed {
                    path: display,
                    line: idx + 1,
                    reason: format!("expected at least 5 columns, found {}", f.len()),
                });
            }
            let parse_opt = |s: &str| -> Option<f64> { s.trim().parse().ok() };
            let score: f64 = f[4]
                .trim()
                .parse()
                .map_err(|_| RedundancyError::Malformed {
                    path: display.clone(),
                    line: idx + 1,
                    reason: format!("diff_z {:?} is not a number", f[4]),
                })?;
            let rec = RedundancyRecord {
                gene_a: f[1].trim().to_ascii_uppercase(),
                gene_b: f[2].trim().to_ascii_uppercase(),
                per_context: vec![ContextScore {
                    context: f[3].trim().to_string(),
                    score,
                    expr_a: f.get(5).and_then(|s| parse_opt(s)),
                    expr_b: f.get(6).and_then(|s| parse_opt(s)),
                }],
                tier: RedundancyTier::MeasuredDoubleKnockout,
                // A preprint has no PMID. Citing the DOI as a database
                // accession is honest; inventing a PMID would not be.
                provenance: Provenance::database(
                    DbSource::Other("bioRxiv".into()),
                    "10.1101/2024.07.16.603642 Table S2",
                    Utc::now(),
                ),
                dataset: "AbbVie 36K paralog enCas12a screen (Flister 2024)".into(),
            };
            records
                .entry(pair_key(&rec.gene_a, &rec.gene_b))
                .or_default()
                .push(rec);
        }
        if records.is_empty() {
            return Err(RedundancyError::Empty { path: display });
        }
        Ok(Self { records })
    }

    /// Merge another dataset in. Records accumulate per pair rather than
    /// overwriting, so a pair covered by two screens keeps both and the caller
    /// can see that they agree (or do not).
    pub fn merge(&mut self, other: Self) {
        for (k, mut v) in other.records {
            self.records.entry(k).or_default().append(&mut v);
        }
    }

    /// Look up a pair by exact symbols.
    pub fn lookup(&self, a: &str, b: &str) -> Option<&[RedundancyRecord]> {
        self.records.get(&pair_key(a, b)).map(|v| v.as_slice())
    }

    /// Look up a pair across every symbol either gene is known by.
    ///
    /// Invariant 3 says genes are accessions, not strings — but these screens
    /// publish symbols, so the accession has to be projected back onto every
    /// symbol it has ever had. `D-014` records the same failure in PubTator:
    /// HGNC renamed `ADSS`→`ADSS2` and `ADSSL1`→`ADSS1`, and a dataset
    /// published before the rename is indexed under the old spelling. Querying
    /// the current symbol alone returns nothing, and **the miss looks exactly
    /// like "this pair was never screened"** — an absence of evidence
    /// manufactured by a naming change.
    pub fn lookup_with_aliases(
        &self,
        a_symbols: &[&str],
        b_symbols: &[&str],
    ) -> Option<&[RedundancyRecord]> {
        for a in a_symbols {
            for b in b_symbols {
                if let Some(found) = self.lookup(a, b) {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Every symbol an [`HgncDoc`] is known by, for [`Self::lookup_with_aliases`].
    pub fn symbols_for(doc: &HgncDoc) -> Vec<&str> {
        let mut v = vec![doc.symbol.as_str()];
        v.extend(doc.prev_symbol.iter().map(String::as_str));
        v.extend(doc.alias_symbol.iter().map(String::as_str));
        v
    }
}

/// What a screen says about a pair, once expression has been taken into account.
#[derive(Debug, Clone, PartialEq)]
pub enum RedundancyReading {
    /// The screen measured this pair in at least one context where both genes
    /// were expressed.
    Measured {
        score: f64,
        summary: String,
        provenance: Provenance,
    },
    /// The screen measured this pair in an informative context and found no
    /// interaction. Whether that is *evidence of independence* depends on the
    /// case, which this crate cannot see: every one of these screens reads out
    /// proliferation in a cancer line, so a null means "these paralogs do not
    /// buffer each other for cancer-cell fitness". For a gene whose relevant
    /// function is not fitness in that lineage, it means nothing. Layer 1
    /// decides, because Layer 1 holds the target tissue.
    NullResult {
        score: f64,
        summary: String,
        provenance: Provenance,
    },
    /// The pair is in the library, but in every context one or both genes were
    /// below the expression floor. The assay could not have detected buffering,
    /// so it reports nothing — **not** that the paralogs are independent.
    NotInformative { reason: String },
}

/// Map a pair's screen result onto the `[0,1]` confidence dimension 7 consumes,
/// with the sentence that will appear in the report.
///
/// The mapping is deliberately coarse and monotone in the measured quantity.
/// Anything finer would be inventing precision the screen does not have: these
/// are z-scores against each screen's own control distribution, so treating -6
/// as "twice as buffered" as -3 would not be meaningful.
///
/// **Expression gates everything.** A context where neither gene is
/// transcribed cannot show that one covers for the other, and its near-zero
/// score is exactly what an unexpressed pair produces. Scoring that as "no
/// buffering" would have retired this project's central hypothesis on the
/// strength of an experiment incapable of testing it — CDKL5 sits at 0.33 and
/// CDKL2 at 0.68 in NCI-H1299 (`D-023`).
pub fn score_from_records(records: &[RedundancyRecord]) -> Option<RedundancyReading> {
    if records.is_empty() {
        return None;
    }
    // Prefer a record with something informative to say.
    let informative: Vec<&RedundancyRecord> = records
        .iter()
        .filter(|r| !r.informative(EXPRESSION_FLOOR).is_empty())
        .collect();

    if informative.is_empty() {
        let r = &records[0];
        let detail = r
            .per_context
            .iter()
            .map(|c| {
                format!(
                    "{}: {}={} {}={}",
                    c.context,
                    r.gene_a,
                    c.expr_a.map(|v| format!("{v:.2}")).unwrap_or("?".into()),
                    r.gene_b,
                    c.expr_b.map(|v| format!("{v:.2}")).unwrap_or("?".into()),
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        return Some(RedundancyReading::NotInformative {
            reason: format!(
                "{} screened this pair, but in every context at least one gene falls \
                 below the expression floor ({EXPRESSION_FLOOR:.1}), so the assay could \
                 not have detected buffering — this is no information, not a negative \
                 result [{detail}]",
                r.dataset
            ),
        });
    }

    let rec = informative
        .into_iter()
        .min_by(|x, y| match (x.strongest(), y.strongest()) {
            (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal),
            _ => std::cmp::Ordering::Equal,
        })?;
    let strongest = rec.strongest()?;
    let sl_contexts = rec.contexts_below(SYNTHETIC_LETHAL_ZDLFC);
    let total = rec.informative(EXPRESSION_FLOOR).len();

    let (score, verdict) = if !sl_contexts.is_empty() {
        (
            0.95,
            format!(
                "synthetic lethal in {}/{} informative context(s) ({})",
                sl_contexts.len(),
                total,
                sl_contexts.join(", ")
            ),
        )
    } else if strongest <= -1.5 {
        (
            0.60,
            format!("sub-threshold buffering in {total} informative context(s)"),
        )
    } else if strongest <= -0.5 {
        (
            0.35,
            format!("weak buffering in {total} informative context(s)"),
        )
    } else {
        // Screened, both genes expressed, and no interaction. Returned as
        // `NullResult` rather than a low score: see that variant's docs.
        return Some(RedundancyReading::NullResult {
            score: 0.05,
            summary: format!(
                "{} ({}): screened in {} informative context(s), no interaction detected; \
                 strongest = {:.3} [{}]",
                rec.dataset,
                "measured double knockout",
                total,
                strongest,
                rec.informative(EXPRESSION_FLOOR)
                    .iter()
                    .map(|c| format!("{}={:.3}", c.context, c.score))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            provenance: rec.provenance.clone(),
        });
    };

    Some(RedundancyReading::Measured {
        score,
        summary: format!(
            "{} ({}): {}; strongest = {:.3} [{}]",
            rec.dataset,
            match rec.tier {
                RedundancyTier::MeasuredDoubleKnockout => "measured double knockout",
                RedundancyTier::InferredFromSingleKnockouts => "inferred from single knockouts",
            },
            verdict,
            strongest,
            rec.informative(EXPRESSION_FLOOR)
                .iter()
                .map(|c| format!("{}={:.3}", c.context, c.score))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        provenance: rec.provenance.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Write `body` to a table in a fresh directory of its own, so tests
    /// running in parallel never share a fixture. The directory is removed
    /// when the returned guard drops.
    fn write_fixture(name: &str, body: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::Builder::new()
            .prefix(&format!("dr-redundancy-{name}-"))
            .tempdir()
            .unwrap();
        let path = dir.path().join("zdlfc.txt");
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(body.as_bytes()).unwrap();
        (dir, path)
    }

    /// Unwrap a `Measured` reading, failing loudly on anything else.
    fn measured(records: &[RedundancyRecord]) -> (f64, String) {
        match score_from_records(records).expect("a record exists") {
            RedundancyReading::Measured { score, summary, .. } => (score, summary),
            other => panic!("expected a measurement, got {other:?}"),
        }
    }

    const FIXTURE: &str = "\tA549\tHT29\tOVCAR8\n\
        ABHD4_ABHD5\t-0.609\t-0.036\t-0.046\n\
        RPP25_RPP25L\t-5.120\t-4.880\t-3.900\n\
        ABL1_ABL2\t0.088\t0.887\t0.080\n";

    #[test]
    fn parses_the_published_shape_and_keys_pairs_both_ways_round() {
        let (_dir, path) = write_fixture("shape", FIXTURE);
        let lib = ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now()).unwrap();
        assert_eq!(lib.len(), 3);
        // Order-insensitive: a caller holding (paralog, disease gene) must not
        // get a false "never screened".
        assert!(lib.lookup("RPP25", "RPP25L").is_some());
        assert!(lib.lookup("RPP25L", "RPP25").is_some());
        assert!(lib.lookup("rpp25l", "rpp25").is_some());
    }

    #[test]
    fn a_screened_pair_that_does_not_buffer_is_a_null_result_not_a_gap() {
        // `D-016`'s distinction: ABL1/ABL2 was measured and showed nothing,
        // which is a finding and not an absence. `D-024` adds that whether the
        // finding *counts* depends on the case's tissue, so it comes back as
        // `NullResult` for Layer 1 to decide rather than as a score.
        let (_dir, path) = write_fixture("screened", FIXTURE);
        let lib = ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now()).unwrap();

        match score_from_records(lib.lookup("ABL1", "ABL2").unwrap()).unwrap() {
            RedundancyReading::NullResult { score, summary, .. } => {
                assert!(score < 0.1, "null scored {score}");
                assert!(summary.contains("no interaction detected"), "{summary}");
            }
            other => panic!("expected a null result, got {other:?}"),
        }

        let (score, summary) = measured(lib.lookup("RPP25", "RPP25L").unwrap());
        assert!(score > 0.9, "synthetic lethal pair scored {score}");
        assert!(summary.contains("synthetic lethal in 3/3"), "{summary}");

        // Absent entirely: no record at all, which the caller renders Unscored.
        assert!(lib.lookup("CDKL5", "CDKL2").is_none());
    }

    #[test]
    fn the_strongest_context_drives_the_score_not_the_average() {
        // Buffering in one tissue context and not another is still buffering.
        // Averaging would let two null contexts erase a real hit.
        let (_dir, path) = write_fixture(
            "strongest",
            "\tA549\tHT29\tOVCAR8\nONE_HIT\t-4.500\t0.100\t0.050\n",
        );
        let lib = ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now()).unwrap();
        let (score, summary) = measured(lib.lookup("ONE", "HIT").unwrap());
        assert!(score > 0.9);
        assert!(summary.contains("1/3"), "{summary}");
    }

    #[test]
    fn a_malformed_pair_label_fails_loudly_instead_of_guessing() {
        let (_dir, path) = write_fixture("malformed", "\tA549\nNOT_A_VALID_TRIPLE\t-1.0\n");
        let err = ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now()).unwrap_err();
        assert!(
            matches!(err, RedundancyError::Malformed { .. }),
            "expected a loud parse failure, got {err}"
        );
    }

    #[test]
    fn provenance_cites_the_paper_not_the_file_path() {
        // A file path is not a citation. The claim has to travel with its PMID.
        let (_dir, path) = write_fixture("provenance", FIXTURE);
        let lib = ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now()).unwrap();
        let reading = score_from_records(lib.lookup("RPP25", "RPP25L").unwrap()).unwrap();
        assert!(
            format!("{reading:?}").contains("33059726"),
            "provenance must carry the Dede 2020 PMID: {reading:?}"
        );
    }

    /// Real rows: the two committed excerpts, each a verbatim slice of its
    /// published table.
    const DEDE_EXCERPT: &str = include_str!("../tests/fixtures/dede2020_zdlfc_excerpt.tsv");
    const FLISTER_EXCERPT: &str = include_str!("../tests/fixtures/flister2024_h1299_excerpt.tsv");

    fn record(dataset: &str, tier: RedundancyTier, scores: &[(&str, f64)]) -> RedundancyRecord {
        RedundancyRecord {
            gene_a: "AAA1".into(),
            gene_b: "AAA2".into(),
            per_context: scores
                .iter()
                .map(|(c, s)| ContextScore {
                    context: (*c).into(),
                    score: *s,
                    expr_a: Some(5.0),
                    expr_b: Some(5.0),
                })
                .collect(),
            tier,
            provenance: Provenance::database(DbSource::Other("test".into()), "q", Utc::now()),
            dataset: dataset.into(),
        }
    }

    #[test]
    fn a_missing_table_is_an_io_error_naming_the_path() {
        let gone =
            std::env::temp_dir().join(format!("dr-redundancy-absent-{}", std::process::id()));
        for err in [
            ParalogRedundancyLibrary::load_dede_2020_zdlfc(&gone, Utc::now()).unwrap_err(),
            ParalogRedundancyLibrary::load_flister_2024_gi(&gone).unwrap_err(),
        ] {
            assert!(matches!(err, RedundancyError::Io { .. }), "{err}");
            assert!(err.to_string().contains("dr-redundancy-absent"), "{err}");
        }
    }

    #[test]
    fn a_dede_table_with_no_rows_is_empty_not_an_empty_library() {
        // Comments only: the attribution header of the committed excerpt with
        // its rows removed. An empty library would read as "every pair
        // unscreened".
        let header_only: String = DEDE_EXCERPT
            .lines()
            .filter(|l| l.starts_with('#'))
            .map(|l| format!("{l}\n"))
            .collect();
        let (_dir, path) = write_fixture("dede-comments-only", &header_only);
        let err = ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now()).unwrap_err();
        assert!(matches!(err, RedundancyError::Empty { .. }), "{err}");
        assert!(err.to_string().contains("no usable records"), "{err}");

        // A header and rows whose every cell is blank: nothing was measured.
        let (_dir2, path) = write_fixture("dede-blank-cells", "\tA549\tHT29\nABL1_ABL2\t\t \n\n");
        let err = ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now()).unwrap_err();
        assert!(matches!(err, RedundancyError::Empty { .. }), "{err}");
    }

    #[test]
    fn a_dede_header_naming_no_cell_line_is_malformed() {
        let (_dir, path) = write_fixture("dede-no-contexts", "pair\t \t\nABL1_ABL2\t0.088\n");
        let err = ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now()).unwrap_err();
        match err {
            RedundancyError::Malformed { line, reason, .. } => {
                assert_eq!(line, 1);
                assert!(reason.contains("names no cell lines"), "{reason}");
            }
            other => panic!("expected Malformed, got {other}"),
        }
    }

    #[test]
    fn a_dede_score_that_is_not_a_number_is_malformed_not_skipped() {
        // Skipping it would drop a context and change the "n/3" a summary
        // reports, without saying so.
        let body = DEDE_EXCERPT.replace("-5.194", "n/a");
        let (_dir, path) = write_fixture("dede-nan", &body);
        let err = ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now()).unwrap_err();
        match err {
            RedundancyError::Malformed { reason, .. } => {
                assert!(reason.contains("\"n/a\" is not a number"), "{reason}")
            }
            other => panic!("expected Malformed, got {other}"),
        }
    }

    #[test]
    fn a_blank_cell_drops_only_that_context() {
        let (_dir, path) = write_fixture(
            "dede-one-blank",
            "\tA549\tHT29\tOVCAR8\nCNOT7_CNOT8\t-5.194\t\t-7.569\n",
        );
        let lib = ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now()).unwrap();
        let recs = lib.lookup("CNOT8", "CNOT7").unwrap();
        let contexts: Vec<&str> = recs[0]
            .per_context
            .iter()
            .map(|c| c.context.as_str())
            .collect();
        assert_eq!(contexts, ["A549", "OVCAR8"], "HT29 was not measured");
    }

    #[test]
    fn a_flister_row_short_of_columns_is_malformed() {
        // The ADSS anchor row cut to its first four cells: no diff_z.
        let row = FLISTER_EXCERPT
            .lines()
            .find(|l| l.starts_with("ADSS1_ADSS2"))
            .expect("the ADSS anchor row is in the excerpt");
        let cut: Vec<&str> = row.split('\t').take(4).collect();
        let body = FLISTER_EXCERPT.replace(row, &cut.join("\t"));
        let (_dir, path) = write_fixture("flister-short", &body);
        let err = ParalogRedundancyLibrary::load_flister_2024_gi(&path).unwrap_err();
        match err {
            RedundancyError::Malformed { reason, .. } => {
                assert!(reason.contains("expected at least 5 columns"), "{reason}")
            }
            other => panic!("expected Malformed, got {other}"),
        }
    }

    #[test]
    fn a_flister_score_that_is_not_a_number_is_malformed() {
        let row = FLISTER_EXCERPT
            .lines()
            .find(|l| l.starts_with("ADSS1_ADSS2"))
            .expect("the ADSS anchor row is in the excerpt");
        let mut cells: Vec<&str> = row.split('\t').collect();
        cells[4] = "#N/A";
        let body = FLISTER_EXCERPT.replace(row, &cells.join("\t"));
        let (_dir, path) = write_fixture("flister-nan", &body);
        let err = ParalogRedundancyLibrary::load_flister_2024_gi(&path).unwrap_err();
        match err {
            RedundancyError::Malformed { reason, .. } => {
                assert!(reason.contains("diff_z \"#N/A\""), "{reason}")
            }
            other => panic!("expected Malformed, got {other}"),
        }
    }

    #[test]
    fn a_flister_table_with_only_a_header_is_empty() {
        let header: String = FLISTER_EXCERPT
            .lines()
            .take_while(|l| !l.starts_with("pair\t"))
            .chain(FLISTER_EXCERPT.lines().find(|l| l.starts_with("pair\t")))
            .map(|l| format!("{l}\n"))
            .collect();
        let (_dir, path) = write_fixture("flister-header-only", &header);
        let err = ParalogRedundancyLibrary::load_flister_2024_gi(&path).unwrap_err();
        assert!(matches!(err, RedundancyError::Empty { .. }), "{err}");
    }

    #[test]
    fn merging_two_screens_keeps_both_and_names_both() {
        let (_d1, p1) = write_fixture("merge-dede", DEDE_EXCERPT);
        let (_d2, p2) = write_fixture("merge-flister", FLISTER_EXCERPT);
        let mut lib = ParalogRedundancyLibrary::default();
        assert!(lib.is_empty());
        assert_eq!(lib.dataset_label(), "an empty redundancy library");

        lib.merge(ParalogRedundancyLibrary::load_dede_2020_zdlfc(&p1, Utc::now()).unwrap());
        let dede_pairs = lib.len();
        lib.merge(ParalogRedundancyLibrary::load_flister_2024_gi(&p2).unwrap());
        assert!(!lib.is_empty());
        assert!(lib.len() > dede_pairs);
        let label = lib.dataset_label();
        assert!(
            label.contains("Dede 2020") && label.contains("Flister 2024"),
            "{label}"
        );
        assert!(label.contains(" + "), "{label}");

        // A second copy of the same screen accumulates rather than overwrites.
        lib.merge(ParalogRedundancyLibrary::load_flister_2024_gi(&p2).unwrap());
        assert_eq!(lib.lookup("ADSS2", "ADSS1").unwrap().len(), 2);
    }

    #[test]
    fn a_renamed_gene_is_found_under_its_old_symbol_and_a_miss_stays_a_miss() {
        // `D-014`: a screen indexed before HGNC renamed a gene knows it only
        // by the old symbol. The symbols come from UTRN's real HGNC record.
        let utrn = crate::hgnc::parse_fetch(include_str!("../tests/fixtures/hgnc_fetch_utrn.json"))
            .unwrap()
            .remove(0);
        let symbols = ParalogRedundancyLibrary::symbols_for(&utrn);
        assert_eq!(symbols[0], "UTRN");
        assert!(
            symbols.len() > 1,
            "previous and alias symbols follow: {symbols:?}"
        );
        let old = symbols[1];

        let (_dir, path) = write_fixture("aliases", &format!("\tA549\n{old}_DMD\t-4.0\n"));
        let lib = ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now()).unwrap();
        assert!(
            lib.lookup("UTRN", "DMD").is_none(),
            "current symbol alone misses"
        );
        assert!(lib.lookup_with_aliases(&symbols, &["DMD"]).is_some());
        assert!(lib.lookup_with_aliases(&symbols, &["CDKL5"]).is_none());
    }

    #[test]
    fn no_records_is_no_reading() {
        assert_eq!(score_from_records(&[]), None);
    }

    #[test]
    fn sub_threshold_buffering_scores_between_weak_and_lethal() {
        let r = record(
            "screen",
            RedundancyTier::MeasuredDoubleKnockout,
            &[("A549", -2.0)],
        );
        let (score, summary) = measured(&[r]);
        assert_eq!(score, 0.60);
        assert!(
            summary.contains("sub-threshold buffering in 1"),
            "{summary}"
        );
    }

    #[test]
    fn the_strongest_of_several_informative_records_is_the_one_reported() {
        let weak = record(
            "weak screen",
            RedundancyTier::MeasuredDoubleKnockout,
            &[("A549", -0.8)],
        );
        let strong = record(
            "strong screen",
            RedundancyTier::MeasuredDoubleKnockout,
            &[("HT29", -4.0)],
        );
        let (score, summary) = measured(&[weak, strong]);
        assert_eq!(score, 0.95);
        assert!(summary.starts_with("strong screen"), "{summary}");
    }

    #[test]
    fn an_inferred_record_says_it_is_inferred() {
        // Invariant 2: the tier travels into the sentence a reader sees.
        let r = record(
            "inference",
            RedundancyTier::InferredFromSingleKnockouts,
            &[("A549", -0.8)],
        );
        let (score, summary) = measured(&[r]);
        assert_eq!(score, 0.35);
        assert!(
            summary.contains("inferred from single knockouts"),
            "{summary}"
        );
        assert!(!summary.contains("measured double knockout"), "{summary}");
    }
}
