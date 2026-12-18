//! Foldseek structural alignment — paralog-scoring dimension 2.
//!
//! Foldseek is an external binary and stays one (`CLAUDE.md`, language rules;
//! `ARCHITECTURE.md` §8). This module shells out to it, parses one number back,
//! and refuses to invent that number when the binary is not there.
//!
//! # The absent-binary case is the one that matters
//!
//! `ARCHITECTURE.md` §3.1b records what went wrong in v0.1: BLASTP was never
//! executed, Foldseek was never run, and GTEx was substituted with categorical
//! labels — yet the dimensions reported as scored. **A dimension scored by
//! proxy must report as unscored, not as moderate confidence.** So a missing
//! binary here produces [`FoldseekError::NotInstalled`], which Layer 1 renders
//! as `Unscored` with the reason, and never a default, a neutral 0.5, or a
//! sequence-identity stand-in.
//!
//! # Which number
//!
//! `alntmscore` is TM-score normalised by alignment length. TM-score is the
//! right measure for "same fold" — it is length-normalised and roughly
//! threshold-interpretable, where raw RMSD is neither. Foldseek computes it
//! only under `--alignment-type 1` (TM-align mode); the default 3Di+AA mode
//! does not populate the column, and a caller that forgets gets zeros that
//! look like real dissimilarity. That flag is therefore not optional here.

use dr_core::provenance::{DbSource, Provenance};
use std::path::Path;
use std::process::Command;

/// Conventional TM-score reading. Above ~0.5 the two chains almost always
/// share a fold; below ~0.3 they almost never do. Kept as named constants
/// because a bare 0.5 in a scoring branch is unreadable.
pub const TM_SAME_FOLD: f64 = 0.5;
pub const TM_UNRELATED: f64 = 0.3;

#[derive(Debug, thiserror::Error)]
pub enum FoldseekError {
    /// The binary is not on PATH. Deliberately its own variant: this is a
    /// setup gap to be reported, not a structural finding about the proteins.
    #[error(
        "foldseek is not installed or not on PATH. Dimension 2 reports Unscored rather \
         than guessing. Install from https://github.com/steineggerlab/foldseek and re-run."
    )]
    NotInstalled,
    #[error("foldseek exited with status {status}: {stderr}")]
    Failed { status: String, stderr: String },
    #[error("foldseek produced no alignment between {query} and {target} — no comparable fold")]
    NoAlignment { query: String, target: String },
    #[error("could not parse foldseek output: {0}")]
    Unparseable(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// The built-in comparison could not read one of the two models.
    #[error("could not compare the structures: {0}")]
    Structure(String),
}

/// A TM-score with how much of each chain it was taken over.
///
/// The score is normalised by the **aligned** span (Foldseek's `alntmscore`,
/// which dimension 2 was fitted to), so it says how well the part that lines
/// up lines up and nothing about how much of each protein that part is: a
/// 120-residue chain against one whose first 60 residues are the same helix
/// scores **1.000**, the top of the dimension. The lengths travel with the
/// number so a reader is never shown the score alone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TmReading {
    pub tm: f64,
    pub aligned: usize,
    pub query_len: usize,
    pub target_len: usize,
}

impl TmReading {
    /// The aligned span as a fraction of the longer chain: the conservative
    /// reading of how much of the two proteins the score is about.
    pub fn coverage(&self) -> f64 {
        let longer = self.query_len.max(self.target_len);
        if longer == 0 {
            return 0.0;
        }
        self.aligned as f64 / longer as f64
    }
}

/// Below this fraction of the longer chain, the summary says the score is
/// over the aligned part only. `D-027` is why: a whole-protein score between
/// two multi-domain proteins largely reports what fraction of each is the
/// shared domain.
pub const COVERAGE_WORTH_SAYING: f64 = 0.8;

/// The TM-score of two staged models, computed by the program itself
/// ([`crate::tm_align`], `D-090`). The pipeline calls this; [`tm_score`] runs
/// the Foldseek binary and is kept as the cross-check.
pub fn built_in_tm_score(
    query_path: &Path,
    target_path: &Path,
    _work_dir: &Path,
) -> Result<TmReading, FoldseekError> {
    use crate::tm_align::TmAlignError;
    match crate::tm_align::align_files(query_path, target_path) {
        Ok(a) => Ok(TmReading {
            tm: a.tm_aligned,
            aligned: a.aligned,
            query_len: a.query_len,
            target_len: a.target_len,
        }),
        Err(TmAlignError::NoAlignment { query, target }) => {
            Err(FoldseekError::NoAlignment { query, target })
        }
        Err(e) => Err(FoldseekError::Structure(e.to_string())),
    }
}

/// The binary, looked up on `PATH`.
const BINARY: &str = "foldseek";

/// Is the binary available? Checked before use so the error says "not
/// installed" rather than a generic `NotFound` from the first spawn.
pub fn is_available() -> bool {
    is_available_at(Path::new(BINARY))
}

fn is_available_at(binary: &Path) -> bool {
    Command::new(binary)
        .arg("version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Parse `alntmscore` out of a `--format-output "query,target,alntmscore"` run.
///
/// Foldseek writes one line per alignment and may emit several for one pair.
/// The best (highest) is taken: a lower-scoring secondary alignment of the same
/// two chains is not evidence that the fold differs.
pub fn parse_tm_score(stdout: &str) -> Result<f64, FoldseekError> {
    let mut best: Option<f64> = None;
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(last) = line.split('\t').next_back() else {
            continue;
        };
        let Ok(v) = last.trim().parse::<f64>() else {
            continue;
        };
        if !(0.0..=1.0).contains(&v) {
            return Err(FoldseekError::Unparseable(format!(
                "TM-score {v} outside [0,1] in line {line:?}"
            )));
        }
        best = Some(best.map_or(v, |b: f64| b.max(v)));
    }
    best.ok_or_else(|| FoldseekError::Unparseable(format!("no numeric TM-score in {stdout:?}")))
}

/// Structural alignment of two local structure files, returning TM-score.
///
/// `work_dir` must exist; the result table and Foldseek's scratch both go
/// there.
///
/// **The result goes to a file, not stdout.** `easy-search` treats its third
/// positional argument as an output *path*, so passing the literal string
/// "stdout" creates a file called `stdout` in the current working directory
/// and prints only progress chatter to the terminal — which reads exactly like
/// "no alignment found". Verified against foldseek `463739e` on 2026-10-23.
pub fn tm_score(
    query_path: &Path,
    target_path: &Path,
    work_dir: &Path,
) -> Result<f64, FoldseekError> {
    tm_score_with(Path::new(BINARY), query_path, target_path, work_dir)
}

/// [`tm_score`] run with `binary` in place of `foldseek` on `PATH`.
fn tm_score_with(
    binary: &Path,
    query_path: &Path,
    target_path: &Path,
    work_dir: &Path,
) -> Result<f64, FoldseekError> {
    if !is_available_at(binary) {
        return Err(FoldseekError::NotInstalled);
    }
    let result_path = work_dir.join("foldseek_result.tsv");
    // A stale table from a previous pair would be read as this pair's answer.
    let _ = std::fs::remove_file(&result_path);

    let out = Command::new(binary)
        .arg("easy-search")
        .arg(query_path)
        .arg(target_path)
        .arg(&result_path)
        .arg(work_dir)
        // TM-align mode. Without it `alntmscore` is not computed and the
        // column comes back as zeros that read as real dissimilarity.
        .args(["--alignment-type", "1"])
        .args(["--format-output", "query,target,alntmscore"])
        // A targeted pairwise comparison, not a database search: we want these
        // two proteins' structural similarity whether or not it would be
        // significant against a background. Without this a distant pair can be
        // filtered out and look like "no shared fold".
        .args(["-e", "inf"])
        .args(["-v", "1"])
        .output()?;

    if !out.status.success() {
        return Err(FoldseekError::Failed {
            status: out.status.to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    let table = std::fs::read_to_string(&result_path).unwrap_or_default();
    if table.trim().is_empty() {
        return Err(FoldseekError::NoAlignment {
            query: query_path.display().to_string(),
            target: target_path.display().to_string(),
        });
    }
    parse_tm_score(&table)
}

/// Which residues a TM-score was computed over.
///
/// Recorded and reported, because whole-protein and domain-restricted scores
/// are **not comparable** and conflating them is what produced `D-026`'s wrong
/// conclusion. Whole-protein `alntmscore` between two multi-domain paralogs
/// largely reports how much of each protein is the shared domain.
#[derive(Debug, Clone, PartialEq)]
pub enum ComparisonBasis {
    /// Both proteins restricted to an annotated shared domain.
    Domain {
        description: String,
        query_range: (u32, u32),
        target_range: (u32, u32),
    },
    /// No domain annotation for one or both; the full models were compared.
    WholeProtein,
}

impl ComparisonBasis {
    pub fn label(&self) -> String {
        match self {
            Self::Domain {
                description,
                query_range,
                target_range,
            } => format!(
                "{description} domain only, {}-{} vs {}-{}",
                query_range.0, query_range.1, target_range.0, target_range.1
            ),
            Self::WholeProtein => "whole protein (no domain annotation)".into(),
        }
    }
}

/// Write a PDB containing only residues in `[lo, hi]`.
///
/// PDB is fixed-column: the residue sequence number is columns 23–26 (0-based
/// 22..26). Chosen over mmCIF deliberately — filtering a fixed-width format is
/// unambiguous, where an mmCIF `_atom_site` loop would need real parsing to
/// find the right column.
///
/// Returns the number of atom records kept, so a caller can tell an empty
/// carve (wrong numbering, wrong chain) from a successful one.
pub fn carve_domain(src: &Path, dst: &Path, lo: u32, hi: u32) -> Result<usize, FoldseekError> {
    let text = std::fs::read_to_string(src)?;
    let mut out = String::with_capacity(text.len() / 2);
    let mut kept = 0usize;
    for line in text.lines() {
        if line.starts_with("ATOM") || line.starts_with("HETATM") {
            if line.len() < 26 {
                continue;
            }
            let Ok(resi) = line[22..26].trim().parse::<u32>() else {
                continue;
            };
            if resi >= lo && resi <= hi {
                out.push_str(line);
                out.push('\n');
                kept += 1;
            }
        } else if line.starts_with("TER") {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str("END\n");
    std::fs::write(dst, out)?;
    if kept == 0 {
        return Err(FoldseekError::NoAlignment {
            query: format!("{} residues {lo}-{hi}", src.display()),
            target: "carve produced no atoms — check residue numbering".into(),
        });
    }
    Ok(kept)
}

/// Provenance for a TM-score: two AlphaFold models, compared by us.
///
/// Neither `Primary` (nobody published this number) nor `Inferred` (it is a
/// computation over stated inputs, not a chain of reasoning). It is a database
/// -derived measurement, and the accession names both structures so the
/// comparison is reproducible.
pub fn provenance(
    query_model: &str,
    target_model: &str,
    queried: chrono::DateTime<chrono::Utc>,
) -> Provenance {
    Provenance::database(
        DbSource::Other("AlphaFold+TM-align".into()),
        format!("built-in TM-align {query_model} vs {target_model}"),
        queried,
    )
}

/// Render a TM-score as the summary line dimension 2 shows.
///
/// The basis is always named. A reader comparing two of these lines has to be
/// able to see whether they were computed over the same thing.
pub fn summarize(
    reading: TmReading,
    query_model: &str,
    target_model: &str,
    basis: &ComparisonBasis,
) -> String {
    let tm = reading.tm;
    let fold = if tm >= TM_SAME_FOLD {
        "same fold"
    } else if tm >= TM_UNRELATED {
        "partial structural similarity"
    } else {
        "no shared fold"
    };
    // What the score is a score of. Without it a half-shared pair reads the
    // same as two proteins that line up end to end.
    let over = format!(
        ", over {} of {} and {} residues",
        reading.aligned, reading.query_len, reading.target_len
    );
    let partial = if reading.coverage() < COVERAGE_WORTH_SAYING {
        " -- the aligned part only"
    } else {
        ""
    };
    format!(
        "TM-align {query_model} vs {target_model} [{}]: TM-score {tm:.3} ({fold}{over}{partial})",
        basis.label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_comparison_reports_an_unreadable_model_as_its_own_error() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("absent.pdb");
        let e = built_in_tm_score(&missing, &missing, dir.path()).unwrap_err();
        assert!(matches!(e, FoldseekError::Structure(_)), "{e}");
    }

    #[test]
    fn parses_the_real_output_format_including_scientific_notation() {
        // Verbatim from foldseek 463739e on 2026-10-23, CDKL5 vs CDKL2. The
        // column is written in scientific notation; anything cleverer than a
        // plain parse() would have to handle it explicitly.
        let out = "O76039\tQ92772\t6.320E-01\n";
        let tm = parse_tm_score(out).unwrap();
        assert!((tm - 0.632).abs() < 1e-6, "parsed {tm}");
    }

    #[test]
    fn several_alignments_of_one_pair_take_the_best() {
        // A weaker secondary alignment is not evidence the fold differs.
        let out = "q\tt\t0.2100\nq\tt\t0.7340\nq\tt\t0.5500\n";
        assert!((parse_tm_score(out).unwrap() - 0.7340).abs() < 1e-9);
    }

    #[test]
    fn an_out_of_range_score_is_a_parse_failure_not_a_clamp() {
        // Silently clamping 8.4 to 1.0 would turn a format change into a
        // perfect structural match.
        let err = parse_tm_score("q\tt\t8.4\n").unwrap_err();
        assert!(matches!(err, FoldseekError::Unparseable(_)), "{err}");
    }

    #[test]
    fn empty_output_does_not_become_zero() {
        // Zero is a real TM-score meaning "no shared fold". Absence of output
        // is not that; it must fail.
        assert!(parse_tm_score("").is_err());
        assert!(parse_tm_score("\n  \n").is_err());
    }

    /// A score over every residue of both chains.
    fn whole(tm: f64) -> TmReading {
        TmReading {
            tm,
            aligned: 300,
            query_len: 300,
            target_len: 300,
        }
    }

    #[test]
    fn the_summary_reads_the_conventional_thresholds_and_names_its_basis() {
        let w = ComparisonBasis::WholeProtein;
        assert!(summarize(whole(0.82), "a", "b", &w).contains("same fold"));
        assert!(summarize(whole(0.41), "a", "b", &w).contains("partial structural similarity"));
        assert!(summarize(whole(0.11), "a", "b", &w).contains("no shared fold"));
        // The basis must be visible: 0.632 whole-protein and 0.959
        // domain-only are both real numbers for CDKL5 vs CDKL2 and mean
        // different things (`D-027`).
        assert!(summarize(whole(0.82), "a", "b", &w).contains("whole protein"));
        let dom = ComparisonBasis::Domain {
            description: "Protein kinase".into(),
            query_range: (13, 297),
            target_range: (4, 287),
        };
        let line = summarize(whole(0.959), "a", "b", &dom);
        assert!(line.contains("Protein kinase domain only"), "{line}");
        assert!(line.contains("13-297"), "{line}");
    }

    /// The score is normalised by the aligned span, so a half-shared pair
    /// reads 1.000. What stops that being read as "the same protein" is the
    /// summary saying what it was taken over.
    #[test]
    fn a_score_over_part_of_each_chain_says_so() {
        let half = TmReading {
            tm: 1.0,
            aligned: 60,
            query_len: 120,
            target_len: 120,
        };
        assert!((half.coverage() - 0.5).abs() < 1e-9);
        let line = summarize(half, "a", "b", &ComparisonBasis::WholeProtein);
        assert!(line.contains("over 60 of 120 and 120 residues"), "{line}");
        assert!(line.contains("the aligned part only"), "{line}");
        // A pair that lines up end to end is not qualified.
        let full = summarize(whole(0.82), "a", "b", &ComparisonBasis::WholeProtein);
        assert!(!full.contains("the aligned part only"), "{full}");
    }

    #[test]
    fn carving_keeps_only_residues_in_range() {
        let (_tmp, dir) = workdir("carve");
        let src = dir.join("in.pdb");
        let dst = dir.join("out.pdb");
        // Columns matter: residue number is 23-26 (1-based).
        let pdb = "\
ATOM      1  N   MET A   1      0.000   0.000   0.000  1.00  0.00           N
ATOM      2  CA  MET A   5      0.000   0.000   0.000  1.00  0.00           C
ATOM      3  CA  GLY A  10      0.000   0.000   0.000  1.00  0.00           C
ATOM      4  CA  GLY A  99      0.000   0.000   0.000  1.00  0.00           C
";
        std::fs::write(&src, pdb).unwrap();
        let kept = carve_domain(&src, &dst, 5, 10).unwrap();
        assert_eq!(kept, 2, "only residues 5 and 10 are in range");
        let out = std::fs::read_to_string(&dst).unwrap();
        assert!(out.contains("A   5"));
        assert!(out.contains("A  10"));
        assert!(!out.contains("A   1"));
        assert!(!out.contains("A  99"));
    }

    #[test]
    fn an_empty_carve_is_an_error_not_an_empty_structure() {
        // Wrong residue numbering would otherwise hand Foldseek an empty file
        // and produce "no shared fold" for two identical proteins.
        let (_tmp, dir) = workdir("carve-empty");
        let src = dir.join("in.pdb");
        std::fs::write(
            &src,
            "ATOM      1  N   MET A   1      0.000   0.000   0.000  1.00  0.00           N\n",
        )
        .unwrap();
        assert!(carve_domain(&src, &dir.join("out.pdb"), 500, 600).is_err());
    }

    #[test]
    fn a_missing_binary_is_its_own_error_not_a_score() {
        // The v0.1 failure this dimension exists to avoid: a tool that was
        // never run reporting as though it had been.
        let err = FoldseekError::NotInstalled;
        let msg = err.to_string();
        assert!(msg.contains("not installed"), "{msg}");
        assert!(
            msg.contains("Unscored"),
            "must say what happens instead: {msg}"
        );
    }

    /// `tests/fixtures/bin/fake-foldseek`: answers `version`, refuses an
    /// `easy-search` without the TM-align flags, and otherwise acts on the
    /// query file's name. CI does not install foldseek, so this is what
    /// exercises the process handling there.
    fn fake() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/bin/fake-foldseek")
    }

    fn workdir(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let (tmp, d) = crate::test_support::scratch(name);
        std::fs::create_dir_all(&d).unwrap();
        (tmp, d)
    }

    #[test]
    fn a_completed_alignment_is_read_from_the_result_file() {
        let (_tmp, dir) = workdir("foldseek-ok");
        let tm = tm_score_with(
            &fake(),
            &dir.join("O76039.pdb"),
            &dir.join("Q92772.pdb"),
            &dir,
        )
        .unwrap();
        assert!((tm - 0.632).abs() < 1e-9, "{tm}");
    }

    #[test]
    fn a_stale_result_from_the_last_pair_is_never_read_as_this_ones() {
        let (_tmp, dir) = workdir("foldseek-stale");
        std::fs::write(dir.join("foldseek_result.tsv"), "a\tb\t9.900E-01\n").unwrap();
        let err = tm_score_with(
            &fake(),
            &dir.join("noalign.pdb"),
            &dir.join("Q92772.pdb"),
            &dir,
        )
        .unwrap_err();
        match err {
            FoldseekError::NoAlignment { query, target } => {
                assert!(query.ends_with("noalign.pdb"), "{query}");
                assert!(target.ends_with("Q92772.pdb"), "{target}");
            }
            other => panic!("expected NoAlignment, got {other}"),
        }
    }

    #[test]
    fn a_failed_run_reports_its_status_and_stderr_not_a_score() {
        let (_tmp, dir) = workdir("foldseek-fails");
        let err = tm_score_with(
            &fake(),
            &dir.join("fails.pdb"),
            &dir.join("Q92772.pdb"),
            &dir,
        )
        .unwrap_err();
        match &err {
            FoldseekError::Failed { status, stderr } => {
                assert!(status.contains('1'), "{status}");
                assert_eq!(stderr, "Error: could not read structure");
            }
            other => panic!("expected Failed, got {other}"),
        }
        assert!(err.to_string().starts_with("foldseek exited with status"));
    }

    #[test]
    fn a_binary_that_is_not_there_is_not_installed() {
        let (_tmp, dir) = workdir("foldseek-absent");
        let absent = dir.join("no-such-foldseek");
        assert!(!is_available_at(&absent));
        assert!(is_available_at(&fake()));
        assert!(matches!(
            tm_score_with(&absent, &dir.join("a.pdb"), &dir.join("b.pdb"), &dir),
            Err(FoldseekError::NotInstalled)
        ));
    }

    #[test]
    fn the_path_binary_never_scores_files_that_do_not_exist() {
        // Whether or not foldseek is on this machine's PATH, two missing
        // structures must not produce a number; without it, the error says so.
        let (_tmp, dir) = workdir("foldseek-path");
        let got = tm_score(&dir.join("a.pdb"), &dir.join("b.pdb"), &dir);
        assert!(got.is_err(), "{got:?}");
        if !is_available() {
            assert!(matches!(got, Err(FoldseekError::NotInstalled)));
        }
    }

    #[test]
    fn carving_a_real_model_keeps_chain_breaks_and_skips_unreadable_records() {
        // The head of AlphaFold's CDKL2 v6 model, plus the three record shapes
        // the carve must step over: a chain terminator, a truncated record and
        // one with no residue number.
        let (_tmp, dir) = workdir("carve-real");
        let src = dir.join("in.pdb");
        let dst = dir.join("out.pdb");
        let mut pdb = crate::test_support::fixture("alphafold_AF-Q92772-F1-model_v6_head.pdb");
        pdb.push_str("ATOM      1  N\n");
        pdb.push_str("ATOM     99  CA  GLY A ABCD      0.000   0.000   0.000  1.00  0.00\n");
        pdb.push_str("TER      41      GLU A   5\n");
        std::fs::write(&src, pdb).unwrap();

        let kept = carve_domain(&src, &dst, 4, 5).unwrap();
        assert_eq!(kept, 14, "12 atoms of residue 4 and 2 of residue 5");
        let out = std::fs::read_to_string(&dst).unwrap();
        assert!(out.lines().any(|l| l.starts_with("TER")), "{out}");
        assert!(out.ends_with("END\n"));
        assert!(!out.contains("MET A   1"));
        assert!(!out.contains("HEADER"), "only coordinates are carried");
    }

    #[test]
    fn a_missing_source_model_is_an_io_error() {
        let (_tmp, dir) = workdir("carve-missing");
        let err = carve_domain(&dir.join("absent.pdb"), &dir.join("out.pdb"), 1, 2).unwrap_err();
        assert!(matches!(err, FoldseekError::Io(_)), "{err}");
    }

    #[test]
    fn a_tm_score_is_a_database_derived_measurement_naming_both_models() {
        let p = provenance("AF-O76039-F1", "AF-Q92772-F1", chrono::Utc::now());
        assert_eq!(p.tier(), dr_core::EvidenceTier::Database);
        let c = p.citation();
        assert!(c.contains("AF-O76039-F1 vs AF-Q92772-F1"), "{c}");
        assert!(c.contains("TM-align"), "{c}");
    }
}
