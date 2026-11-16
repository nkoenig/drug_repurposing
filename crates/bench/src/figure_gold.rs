//! Scoring the figure reader against a hand-read figure gold set (`D-068`).
//!
//! `D-058` lets numbers read off figures count only once the figure reader's
//! trust is measured. This is that measurement: each gold row is one figure
//! panel a human read, with the range they read the magnitude as, and the
//! scorer runs the production reader ([`dr_layer2::figure::read_one_figure`])
//! on the same figure and compares.
//!
//! **The gold set is a human's work and this file never supplies it.** The
//! shipped `bench/extract/figure_gold.yaml` has no rows; a row needs a person
//! who read the figure, named in `read_by`, on `read_on`. Until rows exist the
//! trust stays [`dr_layer2::figure::FigureTrust::Unmeasured`].
//!
//! A row's magnitude is a **range**, not a number: reading a bar against an
//! axis is approximate for a human too, so the human records the band they
//! would accept, and a reading inside it agrees. That keeps the tolerance a
//! hand-read fact about each figure rather than a constant chosen here.

use chrono::NaiveDate;
use dr_core::evidence::{Direction, Measurand};
use dr_core::provenance::DbSource;
use dr_layer2::figure::{
    FigureAttempt, FigureOutcome, FigureReader, FigureTrustScore, VerifiedFigureReading,
    read_one_figure,
};
use dr_sources::bioc::{GeneVocabulary, parse_biocjson};
use dr_sources::cache::CacheKey;
use dr_sources::free_copy::ChemicalNames;
use dr_sources::http::Fetcher;
use dr_sources::pubtator;
use serde::{Deserialize, Serialize};

/// A figure gold set as the YAML file holds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FigureGoldSet {
    pub version: u32,
    #[serde(default)]
    pub rows: Vec<FigureGoldRow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FigureVerdict {
    /// The panel shows this compound changing this gene's product, and the
    /// human read the magnitude.
    Usable,
    /// The figure supports no effect size for this pair; a reading is a false
    /// positive.
    NotUsable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoldDirection {
    Increase,
    Decrease,
}

impl GoldDirection {
    pub const fn direction(self) -> Direction {
        match self {
            Self::Increase => Direction::Up,
            Self::Decrease => Direction::Down,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoldMeasurand {
    Transcript,
    Protein,
    TranscriptAndProtein,
    Activity,
}

impl GoldMeasurand {
    pub fn matches(self, m: &Measurand) -> bool {
        matches!(
            (self, m),
            (Self::Transcript, Measurand::Transcript)
                | (Self::Protein, Measurand::Protein)
                | (Self::TranscriptAndProtein, Measurand::TranscriptAndProtein)
                | (Self::Activity, Measurand::Activity)
        )
    }
}

/// One hand-read figure panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FigureGoldRow {
    pub id: u32,
    pub pmid: u32,
    /// BioC's `id` infon on the caption passage, e.g. `fig2`.
    pub figure_id: String,
    /// The compound as the legend writes it, and the MeSH id the legend's
    /// chemical annotation carries.
    pub chemical: String,
    pub chemical_mesh: String,
    pub gene: String,
    pub ncbi_gene: u32,
    /// Further names the legend may use for the gene.
    #[serde(default)]
    pub gene_names: Vec<String>,
    pub verdict: FigureVerdict,
    /// For `usable`: the panel, the band the human read the fold change in
    /// (both at least 1.0; the direction carries the sign), the direction and
    /// the measurand. Empty for `not_usable`.
    #[serde(default)]
    pub panel: Option<String>,
    #[serde(default)]
    pub fold_low: Option<f64>,
    #[serde(default)]
    pub fold_high: Option<f64>,
    #[serde(default)]
    pub direction: Option<GoldDirection>,
    #[serde(default)]
    pub measurand: Option<GoldMeasurand>,
    /// Who read the figure, and when. Required: a row nobody read is not gold.
    pub read_by: String,
    pub read_on: NaiveDate,
    #[serde(default)]
    pub notes: String,
}

impl FigureGoldRow {
    fn validate(&self) -> Result<(), String> {
        let id = self.id;
        if self.read_by.trim().is_empty() {
            return Err(format!(
                "row {id}: read_by is empty; a row must name who read it"
            ));
        }
        if self.figure_id.trim().is_empty() || self.chemical_mesh.trim().is_empty() {
            return Err(format!(
                "row {id}: figure_id and chemical_mesh are required"
            ));
        }
        match self.verdict {
            FigureVerdict::Usable => {
                let (Some(lo), Some(hi)) = (self.fold_low, self.fold_high) else {
                    return Err(format!(
                        "row {id}: a usable row needs fold_low and fold_high"
                    ));
                };
                if !(lo >= 1.0 && lo <= hi && hi.is_finite()) {
                    return Err(format!(
                        "row {id}: the fold band must satisfy 1.0 <= fold_low <= fold_high"
                    ));
                }
                if self.panel.is_none() || self.direction.is_none() || self.measurand.is_none() {
                    return Err(format!(
                        "row {id}: a usable row needs panel, direction and measurand"
                    ));
                }
            }
            FigureVerdict::NotUsable => {
                if self.fold_low.is_some() || self.fold_high.is_some() {
                    return Err(format!("row {id}: a not_usable row carries no magnitude"));
                }
            }
        }
        Ok(())
    }
}

impl FigureGoldSet {
    pub fn from_yaml_str(yaml: &str) -> Result<Self, String> {
        let set: Self = serde_yml::from_str(yaml).map_err(|e| e.to_string())?;
        if set.version != 1 {
            return Err(format!("figure gold set version {} is not 1", set.version));
        }
        let mut ids = std::collections::BTreeSet::new();
        for r in &set.rows {
            r.validate()?;
            if !ids.insert(r.id) {
                return Err(format!("row id {} appears twice", r.id));
            }
        }
        Ok(set)
    }
}

/// What one row came to.
#[derive(Debug, Clone, PartialEq)]
pub enum FigureRowScore {
    /// A verified reading inside the human's band, on the same panel,
    /// direction and measurand.
    Agreed,
    /// A verified reading on a usable row that disagrees, with what.
    Disagreed { on: String },
    /// A verified reading on a row the human marked not usable.
    FalsePositive,
    /// No verified reading on a usable row.
    Missed { why: String },
    /// No verified reading on a not-usable row.
    CorrectlyDeclined,
    /// The figure was never put to the model: no image, no credential, or a
    /// failed request. Excluded from every rate.
    NotAttempted { why: String },
}

impl FigureRowScore {
    pub const fn is_proposed(&self) -> bool {
        matches!(
            self,
            Self::Agreed | Self::Disagreed { .. } | Self::FalsePositive
        )
    }
}

/// Compare a verified reading with the hand-read row.
pub fn compare(row: &FigureGoldRow, reading: &VerifiedFigureReading) -> FigureRowScore {
    if row.verdict == FigureVerdict::NotUsable {
        return FigureRowScore::FalsePositive;
    }
    let mut off = Vec::new();
    let panel = row.panel.as_deref().unwrap_or("").trim();
    if !panel.eq_ignore_ascii_case(reading.locus.panel.trim()) {
        off.push(format!("panel {} vs {}", reading.locus.panel, panel));
    }
    if row.direction.map(GoldDirection::direction) != Some(reading.direction) {
        off.push("direction".to_string());
    }
    if !row.measurand.is_some_and(|m| m.matches(&reading.measurand)) {
        off.push(format!("measurand {}", reading.measurand.label()));
    }
    let (lo, hi) = (
        row.fold_low.unwrap_or(f64::NAN),
        row.fold_high.unwrap_or(f64::NAN),
    );
    if !(reading.fold_change >= lo && reading.fold_change <= hi) {
        off.push(format!("fold {:.3} outside {lo}-{hi}", reading.fold_change));
    }
    if off.is_empty() {
        FigureRowScore::Agreed
    } else {
        FigureRowScore::Disagreed { on: off.join(", ") }
    }
}

/// Score a row from what the reader did with it.
pub fn score_attempt(row: &FigureGoldRow, attempt: &FigureAttempt) -> FigureRowScore {
    match attempt {
        FigureAttempt::ImageUnavailable { reason } => FigureRowScore::NotAttempted {
            why: format!("no image: {reason}"),
        },
        FigureAttempt::Unread { reason } => FigureRowScore::NotAttempted {
            why: format!("unread: {reason}"),
        },
        FigureAttempt::Read(FigureOutcome::Verified(r)) => compare(row, r),
        FigureAttempt::Read(other) => {
            let why = match other {
                FigureOutcome::NoEffectSize { reason } => format!("no effect size: {reason}"),
                FigureOutcome::Rejected { rejection } => format!("rejected: {}", rejection.label()),
                FigureOutcome::Verified(_) => unreachable!("handled above"),
            };
            match row.verdict {
                FigureVerdict::Usable => FigureRowScore::Missed { why },
                FigureVerdict::NotUsable => FigureRowScore::CorrectlyDeclined,
            }
        }
    }
}

/// The whole run.
#[derive(Debug, Clone, PartialEq)]
pub struct FigureScorecard {
    pub rows: Vec<(u32, FigureRowScore)>,
}

impl FigureScorecard {
    pub fn count(&self, f: impl Fn(&FigureRowScore) -> bool) -> usize {
        self.rows.iter().filter(|(_, s)| f(s)).count()
    }

    pub fn proposed(&self) -> usize {
        self.count(FigureRowScore::is_proposed)
    }

    pub fn agreed(&self) -> usize {
        self.count(|s| *s == FigureRowScore::Agreed)
    }

    pub fn not_attempted(&self) -> usize {
        self.count(|s| matches!(s, FigureRowScore::NotAttempted { .. }))
    }

    /// `agreed / proposed`, or `None` when nothing was proposed.
    pub fn precision(&self) -> Option<f64> {
        let p = self.proposed();
        (p > 0).then(|| self.agreed() as f64 / p as f64)
    }

    /// The trust score this run measured, for `--figure-trust`. Refused when
    /// any row was not attempted, or the set is empty: a partial run is not
    /// the gold set's precision.
    pub fn trust_score(
        &self,
        gold_sha256: &str,
        scored_on: NaiveDate,
    ) -> Result<FigureTrustScore, String> {
        if self.rows.is_empty() {
            return Err("the figure gold set has no rows; nothing was measured".into());
        }
        if self.not_attempted() > 0 {
            return Err(format!(
                "{} of {} rows were not attempted; a trust score needs every row read",
                self.not_attempted(),
                self.rows.len()
            ));
        }
        Ok(FigureTrustScore {
            reader: dr_sources::figures::reader_fingerprint(),
            model: dr_sources::anthropic::MODEL.to_string(),
            gold_sha256: gold_sha256.to_string(),
            gold_rows: self.rows.len(),
            proposed: self.proposed(),
            correct: self.agreed(),
            scored_on,
        })
    }
}

/// Read one gold row's figure through the production reader.
pub async fn read_row(
    retrieval: &Fetcher,
    model: &Fetcher,
    api_key: Option<&str>,
    as_of: Option<NaiveDate>,
    reader: &FigureReader,
    row: &FigureGoldRow,
) -> FigureAttempt {
    let Ok(pmid) = dr_core::Pmid::new(row.pmid) else {
        return FigureAttempt::ImageUnavailable {
            reason: format!("{} is not a PMID", row.pmid),
        };
    };
    let url = pubtator::urls::export_biocjson(&[pmid], true);
    let doc = match retrieval
        .get(&CacheKey::today(DbSource::PubTator, &url))
        .await
    {
        Ok(resp) => parse_biocjson(&resp.body)
            .ok()
            .and_then(|d| d.into_iter().find(|d| d.pmid == pmid)),
        Err(_) => None,
    };
    let Some(doc) = doc else {
        return FigureAttempt::ImageUnavailable {
            reason: "PubTator's export did not return the paper".into(),
        };
    };
    let Some(legend) = doc.passages.iter().find(|p| {
        p.figure
            .as_ref()
            .and_then(|f| f.id.as_deref())
            .is_some_and(|id| id == row.figure_id)
    }) else {
        return FigureAttempt::ImageUnavailable {
            reason: format!("no caption with figure id {}", row.figure_id),
        };
    };
    let chemical = ChemicalNames::new(row.chemical_mesh.clone(), [row.chemical.clone()]);
    let mut names = vec![row.gene.clone()];
    names.extend(row.gene_names.iter().cloned());
    let vocab = GeneVocabulary::new(Some(row.ncbi_gene), names);
    read_one_figure(
        retrieval,
        model,
        api_key,
        as_of,
        reader,
        None,
        &doc,
        legend,
        &row.chemical,
        &chemical,
        &row.gene,
        &vocab,
    )
    .await
}

/// Score every row.
pub async fn score(
    retrieval: &Fetcher,
    model: &Fetcher,
    api_key: Option<&str>,
    as_of: Option<NaiveDate>,
    reader: &FigureReader,
    set: &FigureGoldSet,
) -> FigureScorecard {
    let mut rows = Vec::with_capacity(set.rows.len());
    for row in &set.rows {
        let attempt = read_row(retrieval, model, api_key, as_of, reader, row).await;
        rows.push((row.id, score_attempt(row, &attempt)));
    }
    FigureScorecard { rows }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::ids::Pmid;
    use dr_core::provenance::{FigureDocument, FigureLocus};
    use dr_layer2::figure::{FigureRejection, FigureTrust};
    use dr_sources::figures::ReadingBasis;

    // SYNTHETIC FIXTURES. Every row below is made up to exercise the scorer;
    // none is a reading of a real figure, and none belongs in the gold set.
    const FIXTURE: &str = r#"
version: 1
rows:
  - id: 1
    pmid: 1
    figure_id: fig2
    chemical: compoundx
    chemical_mesh: MESH:D000001
    gene: GENE1
    ncbi_gene: 7402
    verdict: usable
    panel: A
    fold_low: 1.6
    fold_high: 2.0
    direction: increase
    measurand: transcript
    read_by: fixture
    read_on: 2026-11-14
  - id: 2
    pmid: 1
    figure_id: fig3
    chemical: compoundx
    chemical_mesh: MESH:D000001
    gene: GENE1
    ncbi_gene: 7402
    verdict: not_usable
    read_by: fixture
    read_on: 2026-11-14
"#;

    fn reading(panel: &str, fold: f64, direction: Direction) -> VerifiedFigureReading {
        VerifiedFigureReading {
            locus: FigureLocus {
                document: FigureDocument::Pmc {
                    pmid: Pmid::new(1).unwrap(),
                    pmcid: "PMC1".into(),
                },
                figure: "fig2".into(),
                panel: panel.into(),
                image_url: "https://example.org/f.jpg".into(),
                image_sha256: "aa".repeat(32),
            },
            agent: "compoundx".into(),
            measured_entity: "GENE1 mRNA".into(),
            axis_quantity: "Relative GENE1 mRNA".into(),
            reading_basis: ReadingBasis::ReadAgainstAxis,
            fold_change: fold,
            direction,
            measurand: Measurand::Transcript,
            system: "C2C12".into(),
            condition: dr_core::evidence::ExperimentalCondition::Unstated,
        }
    }

    fn set() -> FigureGoldSet {
        FigureGoldSet::from_yaml_str(FIXTURE).unwrap()
    }

    #[test]
    fn the_shipped_gold_set_loads_and_every_row_names_who_read_it() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../bench/extract/figure_gold.yaml");
        let set = FigureGoldSet::from_yaml_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        // `validate` refuses a row with no reader; this says so in the test
        // that guards the file rather than leaving it to the loader alone.
        assert!(set.rows.iter().all(|r| !r.read_by.trim().is_empty()));
    }

    #[test]
    fn a_row_must_be_complete_for_its_verdict_and_name_its_reader() {
        let usable_without_band = FIXTURE.replace("    fold_low: 1.6\n", "");
        assert!(FigureGoldSet::from_yaml_str(&usable_without_band).is_err());
        let inverted = FIXTURE.replace("fold_low: 1.6", "fold_low: 2.5");
        assert!(FigureGoldSet::from_yaml_str(&inverted).is_err());
        let anonymous = FIXTURE.replacen("read_by: fixture", "read_by: \"\"", 1);
        assert!(FigureGoldSet::from_yaml_str(&anonymous).is_err());
        let duplicate = FIXTURE.replace("  - id: 2", "  - id: 1");
        assert!(FigureGoldSet::from_yaml_str(&duplicate).is_err());
        let unknown = FIXTURE.replace("    notes_extra", "").replace(
            "    read_on: 2026-11-14\n  - id: 2",
            "    read_on: 2026-11-14\n    guessed: true\n  - id: 2",
        );
        assert!(FigureGoldSet::from_yaml_str(&unknown).is_err());
    }

    #[test]
    fn a_reading_agrees_only_inside_the_band_on_the_same_panel_direction_and_measurand() {
        let s = set();
        let usable = &s.rows[0];
        assert_eq!(
            compare(usable, &reading("A", 1.8, Direction::Up)),
            FigureRowScore::Agreed
        );
        assert_eq!(
            compare(usable, &reading("a", 1.6, Direction::Up)),
            FigureRowScore::Agreed
        );
        assert!(matches!(
            compare(usable, &reading("A", 2.2, Direction::Up)),
            FigureRowScore::Disagreed { .. }
        ));
        assert!(matches!(
            compare(usable, &reading("B", 1.8, Direction::Up)),
            FigureRowScore::Disagreed { .. }
        ));
        assert!(matches!(
            compare(usable, &reading("A", 1.8, Direction::Down)),
            FigureRowScore::Disagreed { .. }
        ));
        assert_eq!(
            compare(&s.rows[1], &reading("A", 1.8, Direction::Up)),
            FigureRowScore::FalsePositive
        );
    }

    #[test]
    fn precision_counts_only_proposals_and_a_partial_run_writes_no_trust() {
        let s = set();
        let declined = FigureAttempt::Read(FigureOutcome::Rejected {
            rejection: FigureRejection::LegendDoesNotNameTheGene,
        });
        assert_eq!(
            score_attempt(&s.rows[1], &declined),
            FigureRowScore::CorrectlyDeclined
        );
        assert!(matches!(
            score_attempt(&s.rows[0], &declined),
            FigureRowScore::Missed { .. }
        ));

        let card = FigureScorecard {
            rows: vec![
                (1, FigureRowScore::Agreed),
                (2, FigureRowScore::FalsePositive),
                (3, FigureRowScore::CorrectlyDeclined),
            ],
        };
        assert_eq!(card.proposed(), 2);
        assert_eq!(card.precision(), Some(0.5));
        let d = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        let t = card.trust_score(&"ab".repeat(32), d).unwrap();
        assert_eq!((t.proposed, t.correct, t.gold_rows), (2, 1, 3));
        // The score is for this reader, so it is accepted as one.
        let bar = dr_layer2::figure::PrecisionBar::new(0.5, 2).unwrap();
        assert!(FigureTrust::measured(t, bar).unwrap().admits());

        let partial = FigureScorecard {
            rows: vec![
                (1, FigureRowScore::Agreed),
                (
                    2,
                    FigureRowScore::NotAttempted {
                        why: "unread".into(),
                    },
                ),
            ],
        };
        assert!(partial.trust_score("x", d).is_err());
        assert!(
            FigureScorecard { rows: vec![] }
                .trust_score("x", d)
                .is_err()
        );
        assert_eq!(FigureScorecard { rows: vec![] }.precision(), None);
    }
}
