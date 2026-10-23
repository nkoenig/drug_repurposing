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
}

/// Is the binary available? Checked before use so the error says "not
/// installed" rather than a generic `NotFound` from the first spawn.
pub fn is_available() -> bool {
    Command::new("foldseek")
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
    if !is_available() {
        return Err(FoldseekError::NotInstalled);
    }
    let result_path = work_dir.join("foldseek_result.tsv");
    // A stale table from a previous pair would be read as this pair's answer.
    let _ = std::fs::remove_file(&result_path);

    let out = Command::new("foldseek")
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
        DbSource::Other("AlphaFold+Foldseek".into()),
        format!("foldseek easy-search {query_model} vs {target_model} (TM-align)"),
        queried,
    )
}

/// Render a TM-score as the summary line dimension 2 shows.
///
/// The basis is always named. A reader comparing two of these lines has to be
/// able to see whether they were computed over the same thing.
pub fn summarize(
    tm: f64,
    query_model: &str,
    target_model: &str,
    basis: &ComparisonBasis,
) -> String {
    let reading = if tm >= TM_SAME_FOLD {
        "same fold"
    } else if tm >= TM_UNRELATED {
        "partial structural similarity"
    } else {
        "no shared fold"
    };
    format!(
        "Foldseek TM-align {query_model} vs {target_model} [{}]: TM-score {tm:.3} ({reading})",
        basis.label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn the_summary_reads_the_conventional_thresholds_and_names_its_basis() {
        let whole = ComparisonBasis::WholeProtein;
        assert!(summarize(0.82, "a", "b", &whole).contains("same fold"));
        assert!(summarize(0.41, "a", "b", &whole).contains("partial structural similarity"));
        assert!(summarize(0.11, "a", "b", &whole).contains("no shared fold"));
        // The basis must be visible: 0.632 whole-protein and 0.959
        // domain-only are both real numbers for CDKL5 vs CDKL2 and mean
        // different things (`D-027`).
        assert!(summarize(0.82, "a", "b", &whole).contains("whole protein"));
        let dom = ComparisonBasis::Domain {
            description: "Protein kinase".into(),
            query_range: (13, 297),
            target_range: (4, 287),
        };
        let line = summarize(0.959, "a", "b", &dom);
        assert!(line.contains("Protein kinase domain only"), "{line}");
        assert!(line.contains("13-297"), "{line}");
    }

    #[test]
    fn carving_keeps_only_residues_in_range() {
        let dir = std::env::temp_dir().join(format!("dr-carve-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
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
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_empty_carve_is_an_error_not_an_empty_structure() {
        // Wrong residue numbering would otherwise hand Foldseek an empty file
        // and produce "no shared fold" for two identical proteins.
        let dir = std::env::temp_dir().join(format!("dr-carve-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("in.pdb");
        std::fs::write(
            &src,
            "ATOM      1  N   MET A   1      0.000   0.000   0.000  1.00  0.00           N\n",
        )
        .unwrap();
        assert!(carve_domain(&src, &dir.join("out.pdb"), 500, 600).is_err());
        let _ = std::fs::remove_dir_all(dir);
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
}
