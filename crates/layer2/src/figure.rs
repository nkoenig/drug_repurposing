//! Figure readings as their own tier (`D-068`, building `D-058` step 4).
//!
//! `D-058` decided that numbers appearing only in figures are counted
//! automatically, at a lower trust tier, and that the tier's trust is measured
//! on a hand-read figure gold set before any figure reading counts. This
//! module is the deterministic half: [`verify_figure`] checks a model's
//! [`RawFigureReading`] against what the article can confirm, and
//! [`FigureTrust`] decides whether a verified reading may reach Slot 2.
//!
//! # What is checked against the article
//!
//! A chart has no sentence to quote, so the text route's quote check cannot
//! run. Three things can be checked instead: the legend names the compound
//! (by the MeSH id the tagger or the free-copy name match resolved it to), the
//! legend names the gene (by [`GeneVocabulary`]), and the panel the model read
//! is a panel the legend describes. Everything else is the model's word, kept
//! in fields a reader can audit ([`FigureRejection::checked_against_the_article`]).
//!
//! # What may reach Slot 2
//!
//! Only a reading [`FigureTrust::admit`] accepts, and only through
//! [`AdmittedFigureReading::to_measured_effect`], which builds a
//! [`MeasuredEffect`] whose provenance is [`Provenance::FigureReading`]. There
//! is no conversion to `Primary` (invariant 2): the paper never states the
//! number. While the trust is [`FigureTrust::Unmeasured`], which it is until
//! a gold set is scored, readings are reported on the funnel and fill nothing.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use dr_core::evidence::{
    Direction, EffectError, ExperimentalCondition, Levels, Measurand, MeasuredEffect,
};
use dr_core::gene::GeneRef;
use dr_core::provenance::{FigureDocument, FigureLocus, Provenance};
use dr_sources::anthropic::{MagnitudeKind, ProposedDirection, ProposedMeasurand};
use dr_sources::bioc::{
    AnnotationKind, BiocDocument, BiocPassage, GeneVocabulary, Section, TextOrigin,
};
use dr_sources::figures::{
    self, FigureImage, FigureRequest, RawFigureReading, ReadingBasis, pmc_figure_url,
};
use dr_sources::free_copy::{ChemicalNames, CopyFormat};
use dr_sources::http::Fetcher;
use dr_sources::pdftotext::{PdfPageRenderer, PdfToText};
use serde::{Deserialize, Serialize};

use crate::extract::{Slot2Refusal, names_the_same_thing, to_measurand};

/// How far a model's magnitude may sit from the ratio of its own two values
/// and still be the same number: rounding, not judgement. A larger gap means
/// the model did arithmetic on something other than what it reported reading.
pub const ROUNDING_TOLERANCE: f64 = 0.05;

/// Why a figure reading was not accepted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum FigureRejection {
    /// The legend names no panel the model said it read.
    PanelNotInLegend {
        panel: String,
    },
    /// The legend does not name the compound, so no panel of this figure is
    /// documented as being about it.
    LegendDoesNotNameTheCompound,
    LegendDoesNotNameTheGene,
    RolesSwapped {
        agent: String,
        measured: String,
    },
    AnotherAgentOwnsTheNumber {
        agent: String,
        candidate: String,
    },
    AgentIsNotACompound {
        agent: String,
    },
    MeasurandIsNotAGeneProduct {
        measured: String,
    },
    MagnitudeIsNotAnEffectSize {
        kind: MagnitudeKind,
    },
    MagnitudeMissing,
    /// Claimed an effect size and said it read no number.
    NumberNotRead,
    DirectionNotStated,
    MagnitudeNotPositive {
        magnitude: f64,
    },
    /// The magnitude is not the ratio of the two values the model read.
    MagnitudeDisagreesWithValues {
        magnitude: f64,
        implied: f64,
    },
    /// The stated direction is the opposite of what the values show.
    DirectionDisagreesWithValues,
    SystemNotStated,
}

impl FigureRejection {
    /// Whether this was decided against the article rather than against the
    /// model's own answer.
    pub const fn checked_against_the_article(&self) -> bool {
        matches!(
            self,
            Self::PanelNotInLegend { .. }
                | Self::LegendDoesNotNameTheCompound
                | Self::LegendDoesNotNameTheGene
        )
    }

    pub fn label(&self) -> String {
        match self {
            Self::PanelNotInLegend { panel } => {
                format!("the legend describes no panel `{panel}`")
            }
            Self::LegendDoesNotNameTheCompound => "the legend does not name the compound".into(),
            Self::LegendDoesNotNameTheGene => "the legend does not name the gene".into(),
            Self::RolesSwapped { agent, measured } => {
                format!("roles swapped: agent `{agent}`, measured `{measured}`")
            }
            Self::AnotherAgentOwnsTheNumber { agent, candidate } => {
                format!("the number belongs to `{agent}`, not to `{candidate}`")
            }
            Self::AgentIsNotACompound { agent } => format!("`{agent}` is not a compound"),
            Self::MeasurandIsNotAGeneProduct { measured } => {
                format!("`{measured}` is not the gene's product")
            }
            Self::MagnitudeIsNotAnEffectSize { kind } => {
                format!("{kind:?} is not a magnitude of change")
            }
            Self::MagnitudeMissing => "claimed an effect size with no magnitude".into(),
            Self::NumberNotRead => "claimed an effect size and read no number".into(),
            Self::DirectionNotStated => "no direction, so the magnitude cannot be signed".into(),
            Self::MagnitudeNotPositive { magnitude } => {
                format!("fold change {magnitude} is not positive")
            }
            Self::MagnitudeDisagreesWithValues { magnitude, implied } => format!(
                "magnitude {magnitude} is not the {implied:.3} its own control and treated values give"
            ),
            Self::DirectionDisagreesWithValues => {
                "the stated direction is the opposite of what the values show".into()
            }
            Self::SystemNotStated => {
                "the legend does not say what system the measurement was made in".into()
            }
        }
    }
}

/// A figure reading that survived [`verify_figure`]. Not evidence: only
/// [`FigureTrust::admit`] makes one usable, and only for Slot 2 at the
/// figure tier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifiedFigureReading {
    pub locus: FigureLocus,
    pub agent: String,
    pub measured_entity: String,
    /// The axis label, verbatim from the model.
    pub axis_quantity: String,
    pub reading_basis: ReadingBasis,
    /// At least 1.0: the direction carries the sign.
    pub fold_change: f64,
    pub direction: Direction,
    pub measurand: Measurand,
    pub system: String,
    pub condition: ExperimentalCondition,
}

impl VerifiedFigureReading {
    pub fn log2_fold_change(&self) -> f64 {
        let lfc = self.fold_change.log2();
        match self.direction {
            Direction::Up => lfc,
            Direction::Down => -lfc,
        }
    }
}

/// The result of reading one figure for one pair.
#[derive(Debug, Clone, PartialEq)]
pub enum FigureOutcome {
    Verified(Box<VerifiedFigureReading>),
    /// The model read the figure and found no effect size for this pair.
    NoEffectSize {
        reason: String,
    },
    Rejected {
        rejection: FigureRejection,
    },
}

/// Panel labels a legend describes: `(A)`, `(B, C)`, `(D–F)`, `A)`, `A.` or
/// `A:` opening a sentence. Upper-cased.
pub fn legend_panels(legend: &str) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let chars: Vec<char> = legend.chars().collect();
    // Parenthesised groups of letters, commas, dashes and "and".
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '('
            && let Some(len) = chars[i + 1..].iter().position(|c| *c == ')')
        {
            let inner: String = chars[i + 1..i + 1 + len].iter().collect();
            add_group(&inner, &mut out);
            i += len + 1;
        }
        i += 1;
    }
    // A letter opening the legend or a sentence, closed by `)`, `.` or `:`.
    for (k, c) in chars.iter().enumerate() {
        if !c.is_ascii_alphabetic() {
            continue;
        }
        let opens =
            k == 0 || (k >= 2 && chars[k - 1] == ' ' && matches!(chars[k - 2], '.' | ';' | ')'));
        let closes = chars
            .get(k + 1)
            .is_some_and(|n| matches!(n, ')' | '.' | ':'))
            && chars.get(k + 2).is_none_or(|n| n.is_whitespace());
        if opens && closes {
            out.insert(c.to_ascii_uppercase().to_string());
        }
    }
    out
}

fn add_group(inner: &str, out: &mut std::collections::BTreeSet<String>) {
    let t = inner.trim();
    if t.is_empty() || t.len() > 16 {
        return;
    }
    let normal = t.replace(" and ", ",").replace(['–', '—'], "-");
    let parts: Vec<&str> = normal.split(',').map(str::trim).collect();
    let mut found = Vec::new();
    for p in parts {
        let bytes = p.as_bytes();
        match bytes {
            [a] if a.is_ascii_alphabetic() => found.push(a.to_ascii_uppercase()),
            [a, b'-', b] if a.is_ascii_alphabetic() && b.is_ascii_alphabetic() => {
                let (lo, hi) = (a.to_ascii_uppercase(), b.to_ascii_uppercase());
                if lo > hi {
                    return;
                }
                found.extend(lo..=hi);
            }
            _ => return,
        }
    }
    out.extend(found.into_iter().map(|b| (b as char).to_string()));
}

/// Whether `panel` is one the legend describes. An empty panel is a
/// single-panel figure, which is right only when the legend names no panels.
pub fn legend_names_panel(legend: &str, panel: &str) -> bool {
    let p = panel
        .trim()
        .trim_start_matches("panel")
        .trim_start_matches("Panel")
        .trim()
        .trim_matches(|c| c == '(' || c == ')')
        .trim()
        .to_ascii_uppercase();
    let panels = legend_panels(legend);
    if p.is_empty() {
        return panels.is_empty();
    }
    panels.contains(&p)
}

/// Whether the legend's own mentions name the compound and the gene.
fn legend_names(
    legend: &BiocPassage,
    chemical: &ChemicalNames,
    vocab: &GeneVocabulary,
) -> (bool, bool) {
    let chem = legend
        .annotations
        .iter()
        .any(|a| a.mesh_id().is_some_and(|m| m == chemical.mesh()));
    let gene = legend
        .annotations
        .iter()
        .filter(|a| a.kind == AnnotationKind::Gene)
        .any(|a| vocab.match_of(a).is_some());
    (chem, gene)
}

/// Whether this passage is a figure legend the pair may be read from.
pub fn is_legend_about_pair(
    p: &BiocPassage,
    chemical: &ChemicalNames,
    vocab: &GeneVocabulary,
) -> bool {
    matches!(p.section, Section::FigureCaption | Section::FreeCopyLegend)
        && legend_names(p, chemical, vocab) == (true, true)
}

/// Check one figure reading against the legend it came with.
///
/// `chemical` and `gene` are the mentions the model was asked about.
#[allow(clippy::too_many_arguments)]
pub fn verify_figure(
    reading: &RawFigureReading,
    legend: &BiocPassage,
    locus: FigureLocusParts,
    chemical: &str,
    chemical_names: &ChemicalNames,
    gene: &str,
    vocab: &GeneVocabulary,
) -> FigureOutcome {
    let reject = |rejection| FigureOutcome::Rejected { rejection };
    if !reading.supports_effect_size {
        let reason = reading.rejection_reason.trim();
        return FigureOutcome::NoEffectSize {
            reason: if reason.is_empty() {
                "the model refused and gave no reason".into()
            } else {
                reason.to_string()
            },
        };
    }

    // --- checked against the article -------------------------------------
    let (names_chem, names_gene) = legend_names(legend, chemical_names, vocab);
    if !names_chem {
        return reject(FigureRejection::LegendDoesNotNameTheCompound);
    }
    if !names_gene {
        return reject(FigureRejection::LegendDoesNotNameTheGene);
    }
    if !legend_names_panel(&legend.text, &reading.panel) {
        return reject(FigureRejection::PanelNotInLegend {
            panel: reading.panel.clone(),
        });
    }

    // --- checked against the model's own answer ---------------------------
    if names_the_same_thing(&reading.agent, gene)
        && names_the_same_thing(&reading.measured_entity, chemical)
    {
        return reject(FigureRejection::RolesSwapped {
            agent: reading.agent.clone(),
            measured: reading.measured_entity.clone(),
        });
    }
    if !names_the_same_thing(&reading.agent, chemical) {
        return reject(FigureRejection::AnotherAgentOwnsTheNumber {
            agent: reading.agent.clone(),
            candidate: chemical.to_string(),
        });
    }
    if !reading.agent_is_a_compound {
        return reject(FigureRejection::AgentIsNotACompound {
            agent: reading.agent.clone(),
        });
    }
    if !reading.measured_entity_is_the_gene_product
        || reading.measurand == ProposedMeasurand::NotAGeneProduct
    {
        return reject(FigureRejection::MeasurandIsNotAGeneProduct {
            measured: reading.measured_entity.clone(),
        });
    }
    if !reading.magnitude_kind.is_a_change() {
        return reject(FigureRejection::MagnitudeIsNotAnEffectSize {
            kind: reading.magnitude_kind,
        });
    }
    if reading.reading_basis == ReadingBasis::NotRead {
        return reject(FigureRejection::NumberNotRead);
    }
    let Some(magnitude) = reading.magnitude else {
        return reject(FigureRejection::MagnitudeMissing);
    };
    let direction = match reading.direction {
        ProposedDirection::Increase => Direction::Up,
        ProposedDirection::Decrease => Direction::Down,
        ProposedDirection::NoChange | ProposedDirection::NotStated => {
            return reject(FigureRejection::DirectionNotStated);
        }
    };
    let m = magnitude.abs();
    if !m.is_finite() || m == 0.0 {
        return reject(FigureRejection::MagnitudeNotPositive { magnitude });
    }
    // A fold change below 1 is a decrease stated as a ratio; a percent change
    // is a change from the control. Both become a fold of at least 1, with
    // the direction carrying the sign.
    let (fold, ratio_says_up) = match reading.magnitude_kind {
        MagnitudeKind::Fold if m < 1.0 => (1.0 / m, Some(false)),
        MagnitudeKind::Fold => (m, (m > 1.0).then_some(true)),
        MagnitudeKind::PercentChange => {
            let f = 1.0 + m / 100.0;
            (f, None)
        }
        _ => unreachable!("is_a_change() admits only fold and percent change"),
    };
    if ratio_says_up.is_some_and(|up| up != (direction == Direction::Up)) {
        return reject(FigureRejection::DirectionDisagreesWithValues);
    }
    if let (Some(c), Some(t)) = (reading.control_value, reading.treated_value)
        && c.is_finite()
        && t.is_finite()
        && c > 0.0
    {
        if (t > c) != (direction == Direction::Up) && t != c {
            return reject(FigureRejection::DirectionDisagreesWithValues);
        }
        let implied = match reading.magnitude_kind {
            MagnitudeKind::PercentChange => ((t - c) / c * 100.0).abs(),
            _ => t / c,
        };

        if (m - implied).abs() > ROUNDING_TOLERANCE * implied.abs().max(f64::EPSILON) {
            return reject(FigureRejection::MagnitudeDisagreesWithValues { magnitude, implied });
        }
    }
    let system = reading.system.trim();
    if system.is_empty() {
        return reject(FigureRejection::SystemNotStated);
    }

    FigureOutcome::Verified(Box::new(VerifiedFigureReading {
        locus: FigureLocus {
            document: locus.document,
            figure: locus.figure,
            panel: reading.panel.trim().to_string(),
            image_url: locus.image_url,
            image_sha256: locus.image_sha256,
        },
        agent: reading.agent.clone(),
        measured_entity: reading.measured_entity.clone(),
        axis_quantity: reading.axis_quantity.clone(),
        reading_basis: reading.reading_basis,
        fold_change: fold,
        direction,
        measurand: to_measurand(&reading.measurand, &reading.measured_entity),
        system: system.to_string(),
        condition: ExperimentalCondition::stated(&reading.condition),
    }))
}

/// Everything in a [`FigureLocus`] except the panel, which the reading names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FigureLocusParts {
    pub document: FigureDocument,
    pub figure: String,
    pub image_url: String,
    pub image_sha256: String,
}

impl FigureLocusParts {
    pub fn new(document: FigureDocument, figure: impl Into<String>, image: &FigureImage) -> Self {
        Self {
            document,
            figure: figure.into(),
            image_url: image.fetched_from.clone(),
            image_sha256: image.sha256.clone(),
        }
    }
}

// --- trust ------------------------------------------------------------------

/// What scoring a figure gold set measured, as `dr extract figures score`
/// writes it. Tied to the reader it measured: a score from another prompt,
/// schema or model is not this reader's precision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FigureTrustScore {
    /// [`dr_sources::figures::reader_fingerprint`] at scoring time.
    pub reader: String,
    pub model: String,
    /// SHA-256 of the gold-set file scored.
    pub gold_sha256: String,
    /// Rows in the gold set.
    pub gold_rows: usize,
    /// Rows the route proposed a verified reading for.
    pub proposed: usize,
    /// Of those, readings that agree with the hand-read row.
    pub correct: usize,
    pub scored_on: NaiveDate,
}

impl FigureTrustScore {
    /// `correct / proposed`, or `None` when nothing was proposed: a route that
    /// proposed nothing has no precision, not a perfect one.
    pub fn precision(&self) -> Option<f64> {
        (self.proposed > 0).then(|| self.correct as f64 / self.proposed as f64)
    }
}

/// The bar a figure precision must clear before figure readings count. The
/// team's to set (`D-058`'s threshold question): there is no default.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PrecisionBar {
    min_precision: f64,
    min_proposed: usize,
}

impl PrecisionBar {
    /// `min_precision` in (0, 1]; `min_proposed` at least 1, so a precision
    /// over one proposed row cannot clear any bar by accident.
    pub fn new(min_precision: f64, min_proposed: usize) -> Result<Self, TrustError> {
        if !(min_precision > 0.0 && min_precision <= 1.0) {
            return Err(TrustError::BarOutOfRange { min_precision });
        }
        if min_proposed == 0 {
            return Err(TrustError::NoMinimumRows);
        }
        Ok(Self {
            min_precision,
            min_proposed,
        })
    }

    pub const fn min_precision(&self) -> f64 {
        self.min_precision
    }

    pub const fn min_proposed(&self) -> usize {
        self.min_proposed
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum TrustError {
    #[error("the precision bar must be in (0, 1], got {min_precision}")]
    BarOutOfRange { min_precision: f64 },
    #[error("the bar must require at least one proposed gold row")]
    NoMinimumRows,
    #[error(
        "the trust score was measured for reader {scored}, and this build's figure reader is {current}; \
         re-score the gold set"
    )]
    AnotherReader { scored: String, current: String },
    #[error("the trust score was measured with model {scored}, not {current}")]
    AnotherModel { scored: String, current: String },
}

/// Whether figure readings may fill Slot 2 (`D-068`). A state, not an
/// `Option`, and a required part of [`FigureRoute::On`], so it cannot be
/// defaulted away (`D-028`).
#[derive(Debug, Clone, PartialEq)]
pub enum FigureTrust {
    /// No gold set has been scored. Readings are reported and fill nothing.
    Unmeasured,
    Measured {
        score: FigureTrustScore,
        bar: PrecisionBar,
    },
}

impl FigureTrust {
    /// A measured trust, refused when the score is for a different reader.
    pub fn measured(score: FigureTrustScore, bar: PrecisionBar) -> Result<Self, TrustError> {
        let current = figures::reader_fingerprint();
        if score.reader != current {
            return Err(TrustError::AnotherReader {
                scored: score.reader,
                current,
            });
        }
        if score.model != dr_sources::anthropic::MODEL {
            return Err(TrustError::AnotherModel {
                scored: score.model,
                current: dr_sources::anthropic::MODEL.to_string(),
            });
        }
        Ok(Self::Measured { score, bar })
    }

    /// Whether the measured precision clears the bar.
    pub fn admits(&self) -> bool {
        match self {
            Self::Unmeasured => false,
            Self::Measured { score, bar } => {
                score.proposed >= bar.min_proposed
                    && score.precision().is_some_and(|p| p >= bar.min_precision)
            }
        }
    }

    /// A reading that may fill Slot 2, or the reading back when it may not.
    pub fn admit(
        &self,
        reading: VerifiedFigureReading,
    ) -> Result<AdmittedFigureReading, Box<VerifiedFigureReading>> {
        match self {
            Self::Measured { score, bar } if self.admits() => Ok(AdmittedFigureReading {
                reading,
                precision: score.precision().unwrap_or(0.0),
                proposed: score.proposed,
                bar: *bar,
            }),
            _ => Err(Box::new(reading)),
        }
    }

    /// One line for a report.
    pub fn label(&self) -> String {
        match self {
            Self::Unmeasured => {
                "unmeasured: no figure gold set scored, so figure readings fill nothing".into()
            }
            Self::Measured { score, bar } => format!(
                "measured {} on {} proposed of {} gold rows ({}); bar {:.2} on at least {} -- {}",
                score
                    .precision()
                    .map_or("no precision".to_string(), |p| format!("{p:.3}")),
                score.proposed,
                score.gold_rows,
                score.scored_on,
                bar.min_precision,
                bar.min_proposed,
                if self.admits() {
                    "admitted"
                } else {
                    "below the bar, so figure readings fill nothing"
                }
            ),
        }
    }
}

/// A verified figure reading the trust gate admitted. The only figure value
/// that can become a [`MeasuredEffect`].
#[derive(Debug, Clone, PartialEq)]
pub struct AdmittedFigureReading {
    reading: VerifiedFigureReading,
    precision: f64,
    proposed: usize,
    bar: PrecisionBar,
}

impl AdmittedFigureReading {
    pub fn reading(&self) -> &VerifiedFigureReading {
        &self.reading
    }

    /// The measured precision this reading is admitted under, which travels
    /// next to it into the report.
    pub fn trust_note(&self) -> String {
        format!(
            "read off a figure; figure-reader precision {:.3} on {} proposed gold rows, bar {:.2}",
            self.precision, self.proposed, self.bar.min_precision
        )
    }

    /// The Slot 2 effect, at the figure tier. As
    /// [`crate::extract::VerifiedReading::to_measured_effect`]: identity is the
    /// caller's, a reading opposing the route is refused, and `Levels` is
    /// `NotAvailable`.
    pub fn to_measured_effect(
        &self,
        compound: &str,
        target: GeneRef,
        route: Direction,
    ) -> Result<MeasuredEffect, Slot2Refusal> {
        let r = &self.reading;
        if !r.measurand.can_fill_slot2() {
            return Err(Slot2Refusal::MeasurandCannotFillSlot2 {
                measurand: r.measurand.clone(),
            });
        }
        if r.direction != route {
            return Err(Slot2Refusal::DirectionOpposesTheRoute {
                reading: r.direction,
                route,
            });
        }
        MeasuredEffect::new(
            compound,
            target,
            r.log2_fold_change(),
            r.measurand.clone(),
            r.system.clone(),
            r.condition.clone(),
            Levels::NotAvailable,
            Provenance::figure_reading(r.locus.clone()),
        )
        .map_err(|error: EffectError| Slot2Refusal::NotAnEffect { error })
    }
}

// --- the route ----------------------------------------------------------------

/// Whether Engine L reads figures. `Off` by default, and off in every figure
/// in this repository.
#[derive(Debug, Clone, Default)]
pub enum FigureRoute {
    #[default]
    Off,
    On(FigureReader),
}

impl FigureRoute {
    pub const fn is_on(&self) -> bool {
        matches!(self, Self::On(_))
    }
}

#[derive(Debug, Clone)]
pub struct FigureReader {
    pub trust: FigureTrust,
    pub renderer: PdfPageRenderer,
    /// Figures read per paper per pair. Each is a model call with an image.
    pub max_figures_per_paper: usize,
}

impl FigureReader {
    pub fn new(trust: FigureTrust) -> Self {
        Self {
            trust,
            renderer: PdfPageRenderer::default(),
            max_figures_per_paper: 3,
        }
    }
}

/// What reading figures did, stage by stage, for a report (`D-050`'s rule:
/// a zero must be attributable to the stage that produced it).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FigureTally {
    pub route_on: bool,
    /// [`FigureTrust::label`], so a report says whether readings could count.
    #[serde(default)]
    pub trust: String,
    /// Legends that name both the compound and the gene.
    pub legends_about_pair: usize,
    pub images_read: usize,
    /// Why an image was not obtained, by reason. Not claims about the paper.
    pub images_unavailable: BTreeMap<String, usize>,
    /// Figures put to the model.
    pub attempted: usize,
    /// Figures that could not be read: no credential, or the request failed.
    pub unread: usize,
    pub no_effect_size: usize,
    pub refused_by_rule: BTreeMap<String, usize>,
    pub verified: usize,
    /// Verified readings the trust gate admitted. Zero while unmeasured.
    pub admitted: usize,
}

impl FigureTally {
    pub fn add(&mut self, other: &Self) {
        self.route_on |= other.route_on;
        if self.trust.is_empty() {
            self.trust.clone_from(&other.trust);
        }
        self.legends_about_pair += other.legends_about_pair;
        self.images_read += other.images_read;
        for (k, v) in &other.images_unavailable {
            *self.images_unavailable.entry(k.clone()).or_insert(0) += v;
        }
        self.attempted += other.attempted;
        self.unread += other.unread;
        self.no_effect_size += other.no_effect_size;
        for (k, v) in &other.refused_by_rule {
            *self.refused_by_rule.entry(k.clone()).or_insert(0) += v;
        }
        self.verified += other.verified;
        self.admitted += other.admitted;
    }
}

/// What reading one figure came to.
#[derive(Debug, Clone, PartialEq)]
pub enum FigureAttempt {
    /// No image: the reason, which is about the route and not the paper.
    ImageUnavailable {
        reason: String,
    },
    /// The model could not be asked or did not answer.
    Unread {
        reason: String,
    },
    Read(FigureOutcome),
}

/// The figure's label for a locus: BioC's id when the export has one, else
/// the legend's opening words up to the first full stop.
fn figure_label(legend: &BiocPassage) -> String {
    if let Some(id) = legend.figure.as_ref().and_then(|f| f.id.clone()) {
        return id;
    }
    let opening: String = legend.text.chars().take(24).collect();
    opening
        .split_once('.')
        .map_or(opening.trim().to_string(), |(a, _)| a.trim().to_string())
}

/// The image for one legend: the PMC figure file, or the free copy's page.
async fn image_for(
    fetcher: &Fetcher,
    doc: &BiocDocument,
    legend: &BiocPassage,
    reader: &FigureReader,
    pdf_text: Option<&PdfToText>,
) -> Result<(FigureImage, FigureDocument), String> {
    match &doc.origin {
        TextOrigin::PubTator | TextOrigin::PmcOpenAccess => {
            let pmcid = doc.pmcid.as_deref().ok_or("the export names no PMCID")?;
            let file = legend
                .figure
                .as_ref()
                .ok_or("the caption names no image file")?;
            let url = pmc_figure_url(pmcid, &file.file)
                .ok_or("the figure file name is not a bare name")?;
            let image = figures::fetch_image(fetcher, &url)
                .await
                .map_err(|e| e.to_string())?;
            let pmcid = if pmcid.starts_with("PMC") {
                pmcid.to_string()
            } else {
                format!("PMC{pmcid}")
            };
            Ok((
                image,
                FigureDocument::Pmc {
                    pmid: doc.pmid,
                    pmcid,
                },
            ))
        }
        TextOrigin::FreeCopy(copy) => {
            if copy.format != CopyFormat::Pdf {
                return Err("figures in a JATS free copy are not read".into());
            }
            let pdf_text = pdf_text.ok_or("the free-copy route is off")?;
            let url = copy.fetched_from.as_deref().unwrap_or(&copy.url);
            let image =
                figures::pdf_legend_image(fetcher, url, &legend.text, pdf_text, &reader.renderer)
                    .await
                    .map_err(|e| e.to_string())?;
            Ok((
                image,
                FigureDocument::FreeCopy {
                    pmid: doc.pmid,
                    url: url.to_string(),
                    version: copy.version.label().to_string(),
                },
            ))
        }
    }
}

/// Read one legend's figure for one pair, end to end.
#[allow(clippy::too_many_arguments)]
pub async fn read_one_figure(
    retrieval: &Fetcher,
    model: &Fetcher,
    api_key: Option<&str>,
    as_of: Option<NaiveDate>,
    reader: &FigureReader,
    pdf_text: Option<&PdfToText>,
    doc: &BiocDocument,
    legend: &BiocPassage,
    chemical: &str,
    chemical_names: &ChemicalNames,
    gene: &str,
    vocab: &GeneVocabulary,
) -> FigureAttempt {
    let (image, document) = match image_for(retrieval, doc, legend, reader, pdf_text).await {
        Ok(x) => x,
        Err(reason) => return FigureAttempt::ImageUnavailable { reason },
    };
    let figure = figure_label(legend);
    let request = FigureRequest {
        pmid: doc.pmid.get(),
        figure: &figure,
        legend: &legend.text,
        chemical,
        gene,
        image: &image,
    };
    match figures::read_figure(model, api_key, &request, as_of).await {
        Ok((reading, _)) => FigureAttempt::Read(verify_figure(
            &reading,
            legend,
            FigureLocusParts::new(document, figure, &image),
            chemical,
            chemical_names,
            gene,
            vocab,
        )),
        Err(e) => FigureAttempt::Unread {
            reason: e.to_string(),
        },
    }
}

/// Read the figures of one document whose legends name the pair.
#[allow(clippy::too_many_arguments)]
pub async fn read_figures(
    retrieval: &Fetcher,
    model: &Fetcher,
    api_key: Option<&str>,
    reader: &FigureReader,
    pdf_text: Option<&PdfToText>,
    doc: &BiocDocument,
    chemical: &str,
    chemical_names: &ChemicalNames,
    gene: &str,
    vocab: &GeneVocabulary,
) -> (FigureTally, Vec<VerifiedFigureReading>) {
    let mut tally = FigureTally {
        route_on: true,
        trust: reader.trust.label(),
        ..FigureTally::default()
    };
    let mut verified = Vec::new();
    let legends: Vec<&BiocPassage> = doc
        .passages
        .iter()
        .filter(|p| is_legend_about_pair(p, chemical_names, vocab))
        .collect();
    tally.legends_about_pair = legends.len();
    for legend in legends.into_iter().take(reader.max_figures_per_paper) {
        match read_one_figure(
            retrieval,
            model,
            api_key,
            None,
            reader,
            pdf_text,
            doc,
            legend,
            chemical,
            chemical_names,
            gene,
            vocab,
        )
        .await
        {
            FigureAttempt::ImageUnavailable { reason } => {
                *tally.images_unavailable.entry(reason).or_insert(0) += 1;
            }
            FigureAttempt::Unread { .. } => {
                tally.images_read += 1;
                tally.unread += 1;
            }
            FigureAttempt::Read(outcome) => {
                tally.images_read += 1;
                tally.attempted += 1;
                match outcome {
                    FigureOutcome::Verified(r) => {
                        tally.verified += 1;
                        if reader.trust.admits() {
                            tally.admitted += 1;
                        }
                        verified.push(*r);
                    }
                    FigureOutcome::NoEffectSize { .. } => tally.no_effect_size += 1,
                    FigureOutcome::Rejected { rejection } => {
                        *tally.refused_by_rule.entry(rejection.label()).or_insert(0) += 1;
                    }
                }
            }
        }
    }
    (tally, verified)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::ids::Pmid;
    use dr_core::provenance::EvidenceTier;
    use dr_sources::bioc::{BiocAnnotation, MentionSource};

    // Fixtures throughout: the compound, gene, MeSH id, PMCID and numbers are
    // made up for these tests and name no real measurement.

    fn chem() -> ChemicalNames {
        ChemicalNames::new("MESH:D000001", ["compoundx".to_string()])
    }

    fn vocab() -> GeneVocabulary {
        GeneVocabulary::new(Some(7402), ["GENE1".to_string()])
    }

    fn ann(kind: AnnotationKind, id: Option<&str>, text: &str, at: usize) -> BiocAnnotation {
        BiocAnnotation {
            kind,
            identifier: id.map(str::to_string),
            text: text.to_string(),
            offset_in_passage: at,
            document_offset: at,
            source: MentionSource::Tagger,
        }
    }

    fn legend(text: &str, chemical: bool, gene: bool) -> BiocPassage {
        let mut annotations = Vec::new();
        if chemical && let Some(at) = text.find("compoundx") {
            annotations.push(ann(
                AnnotationKind::Chemical,
                Some("MESH:D000001"),
                "compoundx",
                at,
            ));
        }
        if gene && let Some(at) = text.find("GENE1") {
            annotations.push(ann(AnnotationKind::Gene, Some("7402"), "GENE1", at));
        }
        BiocPassage {
            section: Section::FigureCaption,
            document_offset: 0,
            text: text.to_string(),
            annotations,
            figure: None,
        }
    }

    const LEGEND: &str =
        "Figure 2. compoundx raises GENE1. (A) GENE1 mRNA in C2C12 myotubes. (B) Protein.";

    fn parts() -> FigureLocusParts {
        FigureLocusParts {
            document: FigureDocument::Pmc {
                pmid: Pmid::new(1).unwrap(),
                pmcid: "PMC1".into(),
            },
            figure: "fig2".into(),
            image_url: "https://example.org/f.jpg".into(),
            image_sha256: "cd".repeat(32),
        }
    }

    fn reading() -> RawFigureReading {
        RawFigureReading {
            supports_effect_size: true,
            panel: "A".into(),
            agent: "compoundx".into(),
            agent_is_a_compound: true,
            measured_entity: "GENE1 mRNA".into(),
            measured_entity_is_the_gene_product: true,
            axis_quantity: "Relative GENE1 mRNA".into(),
            reading_basis: ReadingBasis::ReadAgainstAxis,
            control_value: Some(1.0),
            treated_value: Some(1.8),
            magnitude: Some(1.8),
            magnitude_kind: MagnitudeKind::Fold,
            direction: ProposedDirection::Increase,
            measurand: ProposedMeasurand::Transcript,
            system: "C2C12 myotubes".into(),
            condition: "10 uM, 24 h".into(),
            rejection_reason: String::new(),
        }
    }

    fn check(r: &RawFigureReading, l: &BiocPassage) -> FigureOutcome {
        verify_figure(r, l, parts(), "compoundx", &chem(), "GENE1", &vocab())
    }

    fn rejection(o: FigureOutcome) -> FigureRejection {
        match o {
            FigureOutcome::Rejected { rejection } => rejection,
            other => panic!("expected a rejection, got {other:?}"),
        }
    }

    #[test]
    fn panels_are_read_from_parentheses_ranges_and_sentence_openings() {
        let p = legend_panels("Figure 1. (A, B) Doses. (C–E) Times. F) Blots. G. Summary.");
        let got: Vec<&str> = p.iter().map(String::as_str).collect();
        assert_eq!(got, ["A", "B", "C", "D", "E", "F", "G"]);
        assert!(legend_panels("Mean ± SEM (n = 3) of three experiments.").is_empty());
        assert!(legend_names_panel(LEGEND, "A"));
        assert!(legend_names_panel(LEGEND, "panel (B)"));
        assert!(!legend_names_panel(LEGEND, "C"));
        assert!(
            !legend_names_panel(LEGEND, ""),
            "a multi-panel legend needs a panel"
        );
        assert!(legend_names_panel(
            "Figure 1. compoundx raises GENE1 mRNA.",
            ""
        ));
    }

    #[test]
    fn a_sound_reading_is_verified_with_its_locus_and_condition() {
        let FigureOutcome::Verified(v) = check(&reading(), &legend(LEGEND, true, true)) else {
            panic!("not verified");
        };
        assert_eq!(v.locus.panel, "A");
        assert_eq!(v.locus.figure, "fig2");
        assert!((v.fold_change - 1.8).abs() < 1e-9);
        assert_eq!(v.direction, Direction::Up);
        assert_eq!(v.measurand, Measurand::Transcript);
        assert_eq!(v.condition.description(), Some("10 uM, 24 h"));
    }

    #[test]
    fn the_article_side_checks_are_the_legend_and_the_panel() {
        let r = rejection(check(&reading(), &legend(LEGEND, false, true)));
        assert_eq!(r, FigureRejection::LegendDoesNotNameTheCompound);
        assert!(r.checked_against_the_article());
        let r = rejection(check(&reading(), &legend(LEGEND, true, false)));
        assert_eq!(r, FigureRejection::LegendDoesNotNameTheGene);
        let mut other_panel = reading();
        other_panel.panel = "D".into();
        let r = rejection(check(&other_panel, &legend(LEGEND, true, true)));
        assert!(matches!(r, FigureRejection::PanelNotInLegend { .. }));
        assert!(r.checked_against_the_article());
    }

    #[test]
    fn a_magnitude_must_be_the_arithmetic_of_the_values_the_model_read() {
        let mut r = reading();
        r.magnitude = Some(2.5);
        let rej = rejection(check(&r, &legend(LEGEND, true, true)));
        assert!(
            matches!(rej, FigureRejection::MagnitudeDisagreesWithValues { .. }),
            "{rej:?}"
        );
        assert!(!rej.checked_against_the_article());
        // Within rounding is the same number.
        let mut r = reading();
        r.magnitude = Some(1.83);
        assert!(matches!(
            check(&r, &legend(LEGEND, true, true)),
            FigureOutcome::Verified(_)
        ));
        // A decrease read as a ratio below 1 is a fold of 2 down, and the
        // stated direction must agree with it.
        let mut down = reading();
        down.control_value = Some(1.0);
        down.treated_value = Some(0.5);
        down.magnitude = Some(0.5);
        down.direction = ProposedDirection::Decrease;
        let FigureOutcome::Verified(v) = check(&down, &legend(LEGEND, true, true)) else {
            panic!("decrease not verified");
        };
        assert!((v.fold_change - 2.0).abs() < 1e-9);
        assert!((v.log2_fold_change() + 1.0).abs() < 1e-9);
        down.direction = ProposedDirection::Increase;
        assert_eq!(
            rejection(check(&down, &legend(LEGEND, true, true))),
            FigureRejection::DirectionDisagreesWithValues
        );
    }

    #[test]
    fn the_model_side_rules_each_reject_on_their_own_field() {
        let l = legend(LEGEND, true, true);
        type Edit = Box<dyn Fn(&mut RawFigureReading)>;
        let cases: Vec<(Edit, &str)> = vec![
            (Box::new(|r| r.agent = "vehicle".into()), "another_agent"),
            (
                Box::new(|r| r.agent_is_a_compound = false),
                "not_a_compound",
            ),
            (
                Box::new(|r| r.measured_entity_is_the_gene_product = false),
                "not_gene_product",
            ),
            (
                Box::new(|r| r.magnitude_kind = MagnitudeKind::ResidualLevel),
                "not_a_change",
            ),
            (
                Box::new(|r| r.reading_basis = ReadingBasis::NotRead),
                "not_read",
            ),
            (Box::new(|r| r.magnitude = None), "missing"),
            (
                Box::new(|r| r.direction = ProposedDirection::NotStated),
                "direction",
            ),
            (Box::new(|r| r.system = " ".into()), "system"),
        ];
        for (edit, name) in cases {
            let mut r = reading();
            edit(&mut r);
            let rej = rejection(check(&r, &l));
            assert!(!rej.checked_against_the_article(), "{name}: {rej:?}");
        }
        let mut refused = reading();
        refused.supports_effect_size = false;
        refused.rejection_reason = String::new();
        assert_eq!(
            check(&refused, &l),
            FigureOutcome::NoEffectSize {
                reason: "the model refused and gave no reason".into()
            }
        );
    }

    fn score(proposed: usize, correct: usize) -> FigureTrustScore {
        FigureTrustScore {
            reader: figures::reader_fingerprint(),
            model: dr_sources::anthropic::MODEL.into(),
            gold_sha256: "ef".repeat(32),
            gold_rows: 30,
            proposed,
            correct,
            scored_on: NaiveDate::from_ymd_opt(2026, 11, 14).unwrap(),
        }
    }

    fn verified() -> VerifiedFigureReading {
        match check(&reading(), &legend(LEGEND, true, true)) {
            FigureOutcome::Verified(v) => *v,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_unmeasured_trust_admits_nothing() {
        let t = FigureTrust::Unmeasured;
        assert!(!t.admits());
        assert!(t.admit(verified()).is_err());
        assert!(t.label().contains("fill nothing"));
    }

    #[test]
    fn a_bar_has_no_default_and_a_score_must_clear_both_its_halves() {
        assert!(PrecisionBar::new(0.0, 5).is_err());
        assert!(PrecisionBar::new(1.2, 5).is_err());
        assert!(PrecisionBar::new(0.8, 0).is_err());
        let bar = PrecisionBar::new(0.8, 10).unwrap();
        let low = FigureTrust::measured(score(20, 15), bar).unwrap();
        assert!(!low.admits(), "0.75 is under 0.80");
        let few = FigureTrust::measured(score(5, 5), bar).unwrap();
        assert!(!few.admits(), "5 proposed is under the 10 the bar asks for");
        let none = FigureTrust::measured(score(0, 0), PrecisionBar::new(0.1, 1).unwrap()).unwrap();
        assert!(!none.admits(), "nothing proposed is no precision");
        let ok = FigureTrust::measured(score(20, 17), bar).unwrap();
        assert!(ok.admits());
        assert!(ok.label().contains("admitted"));
    }

    #[test]
    fn a_score_for_another_reader_or_model_is_refused() {
        let bar = PrecisionBar::new(0.8, 1).unwrap();
        let mut s = score(20, 20);
        s.reader = "00".repeat(32);
        assert!(matches!(
            FigureTrust::measured(s, bar),
            Err(TrustError::AnotherReader { .. })
        ));
        let mut s = score(20, 20);
        s.model = "another-model".into();
        assert!(matches!(
            FigureTrust::measured(s, bar),
            Err(TrustError::AnotherModel { .. })
        ));
    }

    #[test]
    fn an_admitted_reading_fills_slot_two_at_the_figure_tier_and_never_primary() {
        let t = FigureTrust::measured(score(20, 18), PrecisionBar::new(0.8, 10).unwrap()).unwrap();
        let admitted = t.admit(verified()).unwrap();
        let gene = GeneRef::new(dr_core::ids::Accession::ncbi_gene(7402).unwrap(), "GENE1");
        let eff = admitted
            .to_measured_effect("compoundx", gene.clone(), Direction::Up)
            .unwrap();
        assert_eq!(eff.provenance().tier(), EvidenceTier::FigureReading);
        assert!(eff.provenance().is_figure_reading());
        assert!(eff.provenance().citation().contains("panel A"));
        assert!(admitted.trust_note().contains("0.900"));
        assert!(matches!(
            admitted.to_measured_effect("compoundx", gene, Direction::Down),
            Err(Slot2Refusal::DirectionOpposesTheRoute { .. })
        ));
    }
}
