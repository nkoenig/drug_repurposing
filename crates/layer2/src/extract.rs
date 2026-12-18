//! Checking a model's reading against the article it claims to come from.
//!
//! This is the deterministic half of `OQ-13`'s extraction route. The model
//! proposes ([`dr_sources::anthropic`]); nothing it returns reaches a score
//! without passing through [`verify`], and [`verify`] contains no judgement
//! about biology — only checks a reader could repeat.
//!
//! # What this produces, and what it deliberately does not
//!
//! A verified reading is **not** a [`dr_core::evidence::MeasuredEffect`], and
//! [`VerifiedReading::to_measured_effect`] is the only way it becomes one. The
//! conversion takes the identity as *arguments* rather than reading it off the
//! model's answer, because two of the three things still missing are not
//! extraction's to supply:
//!
//! - a [`dr_core::compound::CompoundRef`] with an approved status (invariant 7),
//! - a [`dr_core::GeneRef`] accession (invariant 3), and
//! - [`dr_core::evidence::Levels`] (`D-044`) — a fold change still says nothing
//!   about how much there was, and the article does not report it, so the
//!   conversion fills [`dr_core::evidence::Levels::NotAvailable`] rather than a
//!   number from somewhere else.
//!
//! Keeping [`VerifiedReading`] a separate type is what makes that boundary
//! visible. `D-033` is the warning: a value that *looked* like an effect size
//! was passed into the parameter named for one, and every candidate downstream
//! reported the same fabricated number.
//!
//! # Which rejections are checkable and which are the model's word
//!
//! Only two of these are verified against the article: [`Rejection::QuoteNotInArticle`]
//! and [`Rejection::SectionCannotReportAResult`]. The rest reject the model's
//! own structured answer — they are judgements, recorded in fields a reader can
//! audit rather than folded into a verdict. That distinction is `D-042`'s
//! lesson: a report has to name what actually decided, so a rejection carries
//! the role assignment the model committed to and not just an outcome.

use chrono::NaiveDate;
use dr_core::evidence::{
    Direction, EffectError, ExperimentalCondition, Levels, Measurand, MeasuredEffect,
};
use dr_core::gene::GeneRef;
use dr_core::ids::Pmid;
use dr_core::provenance::{DbSource, Provenance};
use dr_sources::anthropic::{MagnitudeKind, ProposedDirection, ProposedMeasurand, RawProposal};
use dr_sources::bioc::{BiocDocument, Grounding, QuoteLocation, Section, TextOrigin};
use dr_sources::bioc::{GeneVocabulary, parse_biocjson};
use dr_sources::cache::CacheKey;
use dr_sources::free_copy::{ChemicalNames, FreeCopyRoute, FreeCopyVerdict};
use dr_sources::http::Fetcher;
use dr_sources::pubtator;
use dr_sources::reader::{Provider, ReaderModel};

use crate::figure::{FigureRoute, FigureTally, VerifiedFigureReading};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Why a proposal was not accepted.
///
/// Ordered as [`verify`] applies them: the two article checks first, because a
/// claim whose quote is not in the paper is not worth reasoning about.
#[derive(Debug, Clone, PartialEq)]
pub enum Rejection {
    /// The quote is not in the retrieved text. The one check that makes
    /// "never fabricate a citation" structural rather than aspirational.
    QuoteNotInArticle,
    /// The quote is real and sits where this paper reports someone else's
    /// work, or in a section whose type we do not recognise. `METHODS` alone
    /// holds 4,307 of 8,028 magnitudes in the corpus and none is an effect.
    SectionCannotReportAResult { section: String },
    /// The model assigned the candidate gene the agent role and the candidate
    /// chemical the measured role. `D-041`'s `agent_measurand_swap`, five of
    /// the 22 wrong rows.
    RolesSwapped { agent: String, measured: String },
    /// The agent is neither the candidate chemical nor anything resembling it,
    /// so the magnitude belongs to a different agent in the same sentence.
    /// `D-041`'s `another_agent_owns_the_number`.
    AnotherAgentOwnsTheNumber { agent: String, candidate: String },
    /// A scrambled-siRNA control, a knockdown, a receptor-class stimulation.
    AgentIsNotACompound { agent: String },
    /// A muscle mass, a current amplitude, a cell count.
    MeasurandIsNotAGeneProduct { measured: String },
    /// A residual level, a dose, a dispersion statistic. Not a change.
    MagnitudeIsNotAnEffectSize { kind: MagnitudeKind },
    /// `supports_effect_size` was true and no number came with it.
    MagnitudeMissing,
    /// A magnitude with no direction cannot be signed, and `D-041` records
    /// that the sign is the easiest thing to get backwards on an activity
    /// readout: an n-fold increase in *inhibition* is a decrease in activity.
    DirectionNotStated,
    /// Zero or a negative fold change. `Direction` is derived from the number,
    /// so a non-positive one has no reading.
    MagnitudeNotPositive { magnitude: f64 },
    /// The passage states a magnitude without saying where it was measured
    /// (`D-048`). A [`dr_core::evidence::MeasuredEffect`] requires a context
    /// and there is nothing honest to put in it: "measured somewhere" is the
    /// failure that field exists to prevent, and a section label is not a
    /// system. Unlike a missing condition, which is reported, this blocks.
    SystemNotStated,
}

impl Rejection {
    /// Whether this was decided against the article rather than against the
    /// model's own answer. Reported, so a precision figure can say how much of
    /// it rests on the model.
    pub const fn checked_against_the_article(&self) -> bool {
        matches!(
            self,
            Self::QuoteNotInArticle | Self::SectionCannotReportAResult { .. }
        )
    }

    pub fn label(&self) -> String {
        match self {
            Self::QuoteNotInArticle => "quote is not in the retrieved article".into(),
            Self::SectionCannotReportAResult { section } => {
                format!("section `{section}` cannot report this paper's own result")
            }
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
            Self::DirectionNotStated => "no direction, so the magnitude cannot be signed".into(),
            Self::MagnitudeNotPositive { magnitude } => {
                format!("fold change {magnitude} is not positive")
            }
            Self::SystemNotStated => {
                "the passage does not say what system the measurement was made in".into()
            }
        }
    }
}

/// A reading that survived verification.
///
/// Carries the model's role assignment as well as the number, because the
/// assignment is the part a reader has to be able to check.
#[derive(Debug, Clone, PartialEq)]
pub struct VerifiedReading {
    pub pmid: u32,
    /// Where the quote was found. Establishes that the article says it.
    pub location: QuoteLocation,
    pub quote: String,
    pub agent: String,
    pub measured_entity: String,
    /// Positive, and expressed as a fold change: a percent change is converted
    /// here so that one type reaches the rest of the pipeline.
    pub fold_change: f64,
    pub direction: Direction,
    pub measurand: Measurand,
    /// Where the measurement was made: cell line, primary cell, tissue or
    /// organism. Non-empty by construction -- [`Rejection::SystemNotStated`]
    /// is what an empty one becomes.
    pub system: String,
    /// Which experiment inside `system` produced the number (`D-048`).
    pub condition: ExperimentalCondition,
    /// The text the quote was verified against. A free copy names itself
    /// here -- URL, host, version, licence -- so a reading from a preprint is
    /// never cited as the published paper (`D-058`).
    pub text: TextOrigin,
}

impl VerifiedReading {
    /// log2 of the fold change, signed by the stated direction.
    ///
    /// The direction comes from the sentence rather than from the number's
    /// side of 1.0, because a sentence states a decrease as "a 4.8-fold
    /// decrease" and the magnitude alone would read as an increase.
    pub fn log2_fold_change(&self) -> f64 {
        let lfc = self.fold_change.log2();
        match self.direction {
            Direction::Up => lfc,
            Direction::Down => -lfc,
        }
    }

    /// Whether this reading's measurand admits a Slot 2 fill. Identity and
    /// levels are still required; see this module's documentation.
    pub fn measurand_can_fill_slot2(&self) -> bool {
        self.measurand.can_fill_slot2()
    }

    /// Build the Slot 2 effect this reading supports, for a caller that has
    /// already resolved the identity.
    ///
    /// `compound` and `target` are arguments and not fields of the reading:
    /// invariants 3 and 7 are the caller's to satisfy, and a model's verbatim
    /// mention is a name rather than an accession. `route` is the direction the
    /// candidate is being scored for, and a reading that opposes it is refused
    /// rather than re-signed — see
    /// [`Slot2Refusal::DirectionOpposesTheRoute`].
    ///
    /// Carries the article's own system into `context` and its condition into
    /// [`ExperimentalCondition`], so the fill names the experiment it came
    /// from. `Levels` is [`Levels::NotAvailable`]: the article states a ratio
    /// and not what it was a ratio of.
    pub fn to_measured_effect(
        &self,
        compound: &str,
        target: GeneRef,
        route: Direction,
    ) -> Result<MeasuredEffect, Slot2Refusal> {
        if !self.measurand.can_fill_slot2() {
            return Err(Slot2Refusal::MeasurandCannotFillSlot2 {
                measurand: self.measurand.clone(),
            });
        }
        if self.direction != route {
            return Err(Slot2Refusal::DirectionOpposesTheRoute {
                reading: self.direction,
                route,
            });
        }
        let provenance = Provenance::primary(
            Pmid::new(self.pmid).map_err(|_| Slot2Refusal::NotAnEffect {
                error: EffectError::NoContext,
            })?,
            Some(self.locus()),
        );
        MeasuredEffect::new(
            compound,
            target,
            self.log2_fold_change(),
            self.measurand.clone(),
            self.system.clone(),
            self.condition.clone(),
            Levels::NotAvailable,
            provenance,
        )
        .map_err(|error| Slot2Refusal::NotAnEffect { error })
    }

    /// Where in the article the quote sits, as a provenance locus. For a free
    /// copy the locus names the copy: the PMID identifies the paper, and only
    /// this says which text of it was read.
    pub fn locus(&self) -> String {
        let at = format!(
            "{} at offset {}",
            self.location.section.as_str(),
            self.location.offset_in_passage
        );
        match self.text.free_copy() {
            Some(copy) => format!("{at} in {copy}"),
            None => at,
        }
    }
}

/// Whether Engine L reads the papers it retrieves (`D-048`).
///
/// `Off` is the default and is what every benchmark figure in this repository
/// was measured under: Slot 2 comes from the curated table and nowhere else.
/// `On` costs one model call per magnitude-bearing sentence about the pair, so
/// it is opt-in per run rather than a default anyone can trip over.
#[derive(Debug)]
pub enum ExtractionRoute<'a> {
    Off,
    On {
        /// The client the model is called through. Separate from the retrieval
        /// fetcher because it carries `dr_sources::anthropic::TIMEOUT`.
        model: &'a Fetcher,
        /// Which model reads (`D-081`). The key below is this provider's.
        reader: &'a ReaderModel,
        /// Whether this reader's verified readings may fill Slot 2 (`D-081`).
        /// Required, so it cannot be defaulted away (`D-028`).
        trust: &'a ReadingTrust,
        /// `None` serves cached readings only, which is the free path. A miss
        /// without a key is reported as unread, never as "no effect size".
        api_key: Option<&'a str>,
        /// Cap per paper, because one paper can carry dozens of candidate
        /// sentences and each one is a request.
        max_statements_per_paper: usize,
        /// Whether a paper with no PubTator full text is read from a free
        /// copy instead (`D-058`). `Off` by default.
        free_copies: &'a FreeCopyRoute,
        /// Whether figure legends naming the pair have their figures read
        /// (`D-068`). `Off` by default.
        figures: &'a FigureRoute,
        /// Where the reader's signed-in tool is on this machine, or `None`
        /// when it is not installed. A reading already cached is served
        /// without it.
        tool: Option<&'a std::path::Path>,
        /// What the papers are read about (`D-092`). `None` until
        /// [`ExtractionRoute::asking`] supplies it, and then no piece is put
        /// to a model: each is counted as unread.
        asking: Option<&'a Asking>,
    },
}

impl<'a> ExtractionRoute<'a> {
    pub const fn is_on(&self) -> bool {
        matches!(self, Self::On { .. })
    }

    /// This route, reading about `asking`.
    pub fn asking(&self, asking: &'a Asking) -> ExtractionRoute<'a> {
        match self {
            Self::Off => Self::Off,
            Self::On {
                model,
                reader,
                trust,
                api_key,
                max_statements_per_paper,
                free_copies,
                figures,
                tool,
                ..
            } => Self::On {
                model,
                reader,
                trust,
                api_key: *api_key,
                max_statements_per_paper: *max_statements_per_paper,
                free_copies,
                figures,
                tool: *tool,
                asking: Some(asking),
            },
        }
    }
}

// --- trust ------------------------------------------------------------------

/// The precision a reader must reach on the gold set before its readings
/// fill Slot 2 (`D-081`): of the rows it proposed, the share that is a true
/// reading of the article, counting a hand-verified alternate (`D-045`).
pub const MIN_PRECISION_ARTICLE_TRUE: f64 = 0.60;
/// Proposals on rows a person judged unusable. One is enough to refuse: the
/// project's failure mode is a confident wrong answer, and every scored run
/// of the default reader has made none (`D-045`, `D-053`).
pub const MAX_FALSE_POSITIVES: usize = 0;
/// Proposed rows a precision must be measured over, so a reader that proposes
/// two rows and gets both right does not clear the bar on two rows.
pub const MIN_PROPOSED: usize = 10;
/// Agreed proposals whose measurand the gold set knows to be wrong. A right
/// number on the wrong measurand fills Slot 2 with the wrong claim (`D-043`),
/// so one refuses, as a false positive does.
pub const MAX_WRONG_MEASURAND: usize = 0;

/// The gold set a trust score must have been taken on:
/// `bench/extract/effect_size_gold.yaml`, hashed by [`gold_set_sha256`].
/// A score over any other file -- a subset, an edited copy, a stale
/// workspace copy -- is not this reader's precision on the gold set.
/// `the_gold_set_is_the_target_not_a_dial` pins the file to this hash, so
/// editing the set means changing this line too.
pub const GOLD_SET_SHA256: &str =
    "7bcf02e6e6cd87c235cb3fd6ff0f880e9e0f48b04f9ea477ec41a48a0b292bf7";
/// Rows in that gold set.
pub const GOLD_SET_ROWS: usize = 40;

/// SHA-256 of a gold-set file with CRLF read as LF, so a Windows checkout
/// hashes the same as a Unix one.
pub fn gold_set_sha256(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    dr_sources::figures::sha256_hex(text.as_bytes())
}

/// What scoring the gold set with one reader measured, as `dr extract score
/// --write-trust` and the console write it. Tied to the reader's
/// fingerprint, so a score taken under another prompt, schema or model is
/// never this reader's precision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadingTrustScore {
    pub reader: ReaderModel,
    /// [`ReaderModel::fingerprint`] when scored.
    pub fingerprint: String,
    /// SHA-256 of the gold-set file scored.
    pub gold_sha256: String,
    pub gold_rows: usize,
    /// Rows put to the reader. Equal to `gold_rows`: a score over part of
    /// the set is not written.
    pub attempted: usize,
    pub proposed: usize,
    /// Proposals agreeing with the hand-read row.
    pub agreed: usize,
    /// Proposals agreeing with a hand-verified alternate reading.
    pub agreed_on_alternate: usize,
    /// Proposals on rows a person judged unusable.
    pub false_positives: usize,
    /// Agreed proposals (on the row or an alternate) whose measurand the
    /// gold set knows to be wrong. Required: a file written before this was
    /// measured does not parse, rather than reading as zero.
    pub wrong_measurand: usize,
    pub scored_on: NaiveDate,
    /// The cache date the readings were read from, when it was not
    /// `scored_on` (`dr extract score --as-of`).
    #[serde(default)]
    pub readings_from: Option<NaiveDate>,
}

impl ReadingTrustScore {
    /// `None` when nothing was proposed: no precision, not a perfect one. An
    /// agreement on the wrong measurand is not counted as right.
    pub fn precision_article_true(&self) -> Option<f64> {
        (self.proposed > 0).then(|| {
            (self.agreed + self.agreed_on_alternate).saturating_sub(self.wrong_measurand) as f64
                / self.proposed as f64
        })
    }

    /// Why this score does not clear the bar, or `None` when it does.
    pub fn shortfall(&self) -> Option<String> {
        if self.attempted < self.gold_rows {
            return Some(format!(
                "scored on {} of {} gold rows",
                self.attempted, self.gold_rows
            ));
        }
        if self.gold_sha256 != GOLD_SET_SHA256 || self.gold_rows != GOLD_SET_ROWS {
            return Some(format!(
                "scored on a gold set of {} rows that is not bench/extract/effect_size_gold.yaml",
                self.gold_rows
            ));
        }
        if self.wrong_measurand > MAX_WRONG_MEASURAND {
            return Some(format!(
                "{} agreed proposal(s) named the wrong measurand",
                self.wrong_measurand
            ));
        }
        if self.false_positives > MAX_FALSE_POSITIVES {
            return Some(format!(
                "{} proposal(s) on rows a person judged unusable",
                self.false_positives
            ));
        }
        if self.proposed < MIN_PROPOSED {
            return Some(format!(
                "{} proposal(s), fewer than the {MIN_PROPOSED} a precision must be measured over",
                self.proposed
            ));
        }
        match self.precision_article_true() {
            Some(p) if p >= MIN_PRECISION_ARTICLE_TRUE => None,
            Some(p) => Some(format!(
                "precision {:.1}% is under the {:.0}% bar",
                p * 100.0,
                MIN_PRECISION_ARTICLE_TRUE * 100.0
            )),
            None => Some("nothing proposed".into()),
        }
    }
}

/// Whether a reader's verified readings may fill Slot 2 (`D-081`). A state,
/// not an `Option`, for `D-028`'s reason.
/// The reader papers are read through, and what decides its answers apart
/// from the paper (`D-092`): pieces go to a signed-in tool, so a reader
/// reached by API key reads as the same model through its provider's tool.
pub fn reading_fingerprint(reader: &ReaderModel) -> (ReaderModel, String) {
    let reads_as = reader.as_signed_in_tool().unwrap_or_else(|| reader.clone());
    let fingerprint = dr_survey::read::fingerprint(&reads_as);
    (reads_as, fingerprint)
}

#[derive(Debug, Clone, PartialEq)]
pub enum ReadingTrust {
    /// The gold set has not been scored with this reader. Readings are
    /// reported and fill nothing.
    Unmeasured,
    Measured(ReadingTrustScore),
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ReadingTrustError {
    #[error("the trust score is for {scored}, and this run reads with {current}")]
    AnotherReader { scored: String, current: String },
    #[error(
        "the trust score for {reader} was taken under another prompt, schema or setting; \
         score the gold set again"
    )]
    Stale { reader: String },
}

/// Gold-set scores shipped in the program, one per built-in reader
/// (`D-094`). Each was measured by `dr extract score --write-trust`.
const SHIPPED_SCORES: &[&str] = &[include_str!("../trust/local__qwen3.8-27b.json")];

impl ReadingTrust {
    /// The trust `reader` has with no score file named: the program's own
    /// score when it ships one taken under exactly this reader's request,
    /// and `Unmeasured` otherwise. A shipped score that has gone stale is
    /// never used.
    ///
    /// For the model that runs on this computer the score is also for the
    /// llama.cpp build the program pins, so the server at that path must
    /// still be that build. Checking only the request would pin the score to
    /// a file name: another build put or linked there would read under it,
    /// on any computer, with no flag given.
    pub fn shipped(reader: &ReaderModel) -> Self {
        Self::shipped_through(
            reader,
            reader.provider != dr_sources::reader::Provider::Local
                || dr_sources::local_model::engine_is_the_pinned_build(),
        )
    }

    /// [`Self::shipped`], with whether the engine behind the reader is the
    /// build the program pinned given rather than looked up, so a test does
    /// not need that engine installed.
    pub fn shipped_through(reader: &ReaderModel, the_pinned_engine: bool) -> Self {
        if !the_pinned_engine {
            return Self::Unmeasured;
        }
        SHIPPED_SCORES
            .iter()
            .filter_map(|text| serde_json::from_str::<ReadingTrustScore>(text).ok())
            .find_map(|score| Self::measured(score, reader).ok())
            .unwrap_or(Self::Unmeasured)
    }

    /// A measured trust for `reader`, refused when the score is another
    /// reader's or was taken under a different request.
    pub fn measured(
        score: ReadingTrustScore,
        reader: &ReaderModel,
    ) -> Result<Self, ReadingTrustError> {
        let (reads_as, fingerprint) = reading_fingerprint(reader);
        if &score.reader != reader && score.reader != reads_as {
            return Err(ReadingTrustError::AnotherReader {
                scored: score.reader.to_string(),
                current: reader.to_string(),
            });
        }
        if score.fingerprint != fingerprint {
            return Err(ReadingTrustError::Stale {
                reader: reader.to_string(),
            });
        }
        Ok(Self::Measured(score))
    }

    pub fn admits(&self) -> bool {
        matches!(self, Self::Measured(s) if s.shortfall().is_none())
    }

    /// One line for a report.
    pub fn label(&self) -> String {
        match self {
            Self::Unmeasured => {
                "unmeasured: the gold set has not been scored with this reader, so its \
                 readings fill nothing"
                    .into()
            }
            Self::Measured(s) => {
                let p = s
                    .precision_article_true()
                    .map_or("undefined".to_string(), |p| format!("{:.1}%", p * 100.0));
                match s.shortfall() {
                    None => format!(
                        "measured {} on {}: precision {p} over {} proposal(s), {} false \
                         positive(s); readings fill Slot 2",
                        s.scored_on, s.reader, s.proposed, s.false_positives
                    ),
                    Some(why) => format!(
                        "measured {} on {}: {why}, so its readings fill nothing",
                        s.scored_on, s.reader
                    ),
                }
            }
        }
    }
}

/// What reading one pair's papers produced, and what it cost in attempts.
///
/// Carries the funnel rather than only the readings, for `D-046`'s reason: a
/// zero from a retrieval that never ran looks exactly like a zero about the
/// world, so a caller has to be able to tell "no paper had full text" from
/// "every sentence was refused".
#[derive(Debug, Default)]
pub struct PairReadings {
    pub readings: Vec<VerifiedReading>,
    /// Papers whose full text was fetched and parsed.
    pub full_text_read: usize,
    /// Papers whose PMC copy could not be read -- the store was unreachable
    /// or unreadable. Counted apart from `full_text_read` because such a
    /// paper still has its abstract, so it was read and is **not** evidence
    /// that PMC holds nothing (`D-023`).
    pub full_text_unavailable: usize,
    /// Magnitude-bearing sentences that were about this pair.
    pub statements_about_pair: usize,
    /// Sentences put to the model.
    pub attempted: usize,
    /// Sentences the model read and refused, with the rule that decided.
    pub refused: Vec<Rejection>,
    /// Sentences that could not be attempted at all: no credential, or the
    /// request failed. **Not** evidence that the literature says nothing.
    pub unread: usize,
    /// What the free-copy route did for papers PubTator had no full text for.
    pub free_copies: FreeCopyTally,
    /// Every sentence counted in `statements_about_pair`, with where it sat
    /// and how its mentions were grounded, so a caller can see which text a
    /// count came from rather than only how large it was.
    pub selected: Vec<SelectedStatement>,
    /// What the figure route did for this pair (`D-068`).
    pub figures: FigureTally,
    /// Figure readings that survived verification. Not admitted to Slot 2
    /// here: that is [`crate::figure::FigureTrust::admit`]'s decision.
    pub figure_readings: Vec<VerifiedFigureReading>,
    /// Every paper fetched, with the labels of its pieces that name the
    /// pair, read or not.
    pub papers: Vec<(PairPaper, Vec<String>)>,
}

/// One magnitude-bearing sentence selected as about the pair.
#[derive(Debug, Clone, PartialEq)]
pub struct SelectedStatement {
    pub pmid: u32,
    pub section: Section,
    /// Read from a free copy rather than from PubTator's export.
    pub from_free_copy: bool,
    pub sentence: String,
    /// The grounding of every gene and compound mention in the sentence.
    pub groundings: Vec<Grounding>,
}

/// What the free-copy route did across a set of papers (`D-058`).
///
/// Counted by verdict, because "no open copy exists" and "Unpaywall was not
/// configured" are different claims and only the first is about the paper.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeCopyTally {
    /// Whether the route was on. A zero below means nothing when it was off.
    pub route_on: bool,
    /// Papers with no PubTator full text, which are the route's denominator.
    pub papers_without_full_text: usize,
    /// Papers whose PubTator export could not be fetched or parsed. Counted
    /// whether or not the route is on, kept out of `papers_without_full_text`
    /// and never sent to the free-copy route: whether PubTator has their full
    /// text is unknown, which is a fact about this run.
    #[serde(default)]
    pub pubtator_unavailable: usize,
    /// What came of each of those papers.
    pub by_verdict: BTreeMap<FreeCopyVerdict, usize>,
    /// Magnitude-bearing sentences about the pair found in free copies.
    pub statements_about_pair: usize,
}

impl FreeCopyTally {
    /// Papers whose free copy was read.
    pub fn read(&self) -> usize {
        self.by_verdict
            .get(&FreeCopyVerdict::Read)
            .copied()
            .unwrap_or(0)
    }

    pub fn add(&mut self, other: &Self) {
        self.route_on |= other.route_on;
        self.papers_without_full_text += other.papers_without_full_text;
        self.pubtator_unavailable += other.pubtator_unavailable;
        self.statements_about_pair += other.statements_about_pair;
        for (v, n) in &other.by_verdict {
            *self.by_verdict.entry(*v).or_insert(0) += n;
        }
    }
}

/// Why a verified reading still cannot fill Slot 2.
///
/// Separate from [`Rejection`], which is about whether the *reading* is sound.
/// These are about whether a sound reading answers the question Slot 2 asks.
#[derive(Debug, PartialEq)]
pub enum Slot2Refusal {
    /// A promoter reporter or an unstated measurand. Real readings that do not
    /// fill the slot, exactly as `EffectEvidence::DirectionOnly` is after
    /// `D-033`. See [`Measurand::can_fill_slot2`].
    MeasurandCannotFillSlot2 { measurand: Measurand },
    /// The article reports this compound moving the gene the *other* way.
    ///
    /// This is evidence, and it is evidence against the route being scored, so
    /// it must not be folded into support for it. The curated branch of Engine
    /// L signs its magnitude to the desired direction; doing that to an
    /// extracted reading would turn a measured decrease into a fabricated
    /// increase, which is the `D-033` shape — a number reaching a field that
    /// means something else.
    DirectionOpposesTheRoute {
        reading: Direction,
        route: Direction,
    },
    /// The reading is sound and `MeasuredEffect` still refuses it.
    NotAnEffect { error: EffectError },
}

impl Slot2Refusal {
    pub fn label(&self) -> String {
        match self {
            Self::MeasurandCannotFillSlot2 { measurand } => {
                format!("{measurand:?} does not fill Slot 2")
            }
            Self::DirectionOpposesTheRoute { reading, route } => format!(
                "the article reports {reading:?} and this route needs {route:?}; \
                 that is evidence against the route, not for it"
            ),
            Self::NotAnEffect { error } => error.to_string(),
        }
    }
}

/// The result of reading one candidate pair.
#[derive(Debug, Clone, PartialEq)]
pub enum ExtractionOutcome {
    /// A claim the article supports.
    Verified(Box<VerifiedReading>),
    /// The model read the passage and found no effect size for this pair.
    ///
    /// The expected answer for most of a tagger's candidates, and not a
    /// failure: `CLAUDE.md`'s abstention rule one level down. The reason is
    /// kept so a run can be read rather than only counted.
    NoEffectSize { reason: String },
    /// The model proposed and verification refused it.
    Rejected { rejection: Rejection },
}

impl ExtractionOutcome {
    pub const fn is_verified(&self) -> bool {
        matches!(self, Self::Verified(_))
    }

    /// One line naming what decided, for a report. Never a list position
    /// (`D-042`).
    pub fn reason(&self) -> String {
        match self {
            Self::Verified(r) => format!(
                "{:.4}x {} on {} ({})",
                r.fold_change,
                match r.direction {
                    Direction::Up => "increase",
                    Direction::Down => "decrease",
                },
                r.measured_entity,
                r.measurand.label()
            ),
            Self::NoEffectSize { reason } => format!("no effect size: {reason}"),
            Self::Rejected { rejection } => format!("rejected: {}", rejection.label()),
        }
    }
}

/// Whether two surface forms name the same thing, for role checking only.
///
/// Deliberately crude and deliberately not an identity test: invariants 3 and 7
/// say identity is an accession, and this never produces one. All it decides is
/// whether the model put the candidate chemical in the agent slot, which is a
/// question about two strings the tagger and the model both saw.
pub(crate) fn names_the_same_thing(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let (a, b) = (norm(a), norm(b));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a.contains(&b) || b.contains(&a)
}

/// Check one proposal against the article.
///
/// `chemical` and `gene` are the tagger's mentions — what the model was asked
/// about — and are compared against the roles the model assigned.
pub fn verify(
    proposal: &RawProposal,
    document: &BiocDocument,
    chemical: &str,
    gene: &str,
) -> ExtractionOutcome {
    if !proposal.supports_effect_size {
        let reason = if proposal.rejection_reason.trim().is_empty() {
            // `D-042`: a report that cannot source its reason says so rather
            // than substituting the nearest available string.
            "the model refused and gave no reason".to_string()
        } else {
            proposal.rejection_reason.trim().to_string()
        };
        return ExtractionOutcome::NoEffectSize { reason };
    }

    // --- checked against the article -------------------------------------
    let Some(location) = document.locate_verbatim(&proposal.quote) else {
        return ExtractionOutcome::Rejected {
            rejection: Rejection::QuoteNotInArticle,
        };
    };
    if !location.section.reports_a_measured_result() {
        return ExtractionOutcome::Rejected {
            rejection: Rejection::SectionCannotReportAResult {
                section: section_label(&location.section),
            },
        };
    }

    // --- checked against the model's own answer ---------------------------
    // Role assignment first, because every later field is a claim about the
    // pair these two nouns make.
    let agent_is_the_gene = names_the_same_thing(&proposal.agent, gene);
    let measured_is_the_chemical = names_the_same_thing(&proposal.measured_entity, chemical);
    if agent_is_the_gene && measured_is_the_chemical {
        return ExtractionOutcome::Rejected {
            rejection: Rejection::RolesSwapped {
                agent: proposal.agent.clone(),
                measured: proposal.measured_entity.clone(),
            },
        };
    }
    if !names_the_same_thing(&proposal.agent, chemical) {
        return ExtractionOutcome::Rejected {
            rejection: Rejection::AnotherAgentOwnsTheNumber {
                agent: proposal.agent.clone(),
                candidate: chemical.to_string(),
            },
        };
    }
    if !proposal.agent_is_a_compound {
        return ExtractionOutcome::Rejected {
            rejection: Rejection::AgentIsNotACompound {
                agent: proposal.agent.clone(),
            },
        };
    }
    if !proposal.measured_entity_is_the_gene_product
        || proposal.measurand == ProposedMeasurand::NotAGeneProduct
    {
        return ExtractionOutcome::Rejected {
            rejection: Rejection::MeasurandIsNotAGeneProduct {
                measured: proposal.measured_entity.clone(),
            },
        };
    }
    if !proposal.magnitude_kind.is_a_change() {
        return ExtractionOutcome::Rejected {
            rejection: Rejection::MagnitudeIsNotAnEffectSize {
                kind: proposal.magnitude_kind,
            },
        };
    }
    let Some(magnitude) = proposal.magnitude else {
        return ExtractionOutcome::Rejected {
            rejection: Rejection::MagnitudeMissing,
        };
    };
    let direction = match proposal.direction {
        ProposedDirection::Increase => Direction::Up,
        ProposedDirection::Decrease => Direction::Down,
        // "no change" is a real finding and not an effect size; "not stated"
        // leaves the sign unknown. Both block, for different reasons that the
        // caller can tell apart from the proposal itself.
        ProposedDirection::NoChange | ProposedDirection::NotStated => {
            return ExtractionOutcome::Rejected {
                rejection: Rejection::DirectionNotStated,
            };
        }
    };

    let Some(fold_change) = as_fold_change(magnitude, proposal.magnitude_kind) else {
        return ExtractionOutcome::Rejected {
            rejection: Rejection::MagnitudeNotPositive { magnitude },
        };
    };

    // Last, because it is the cheapest to state and the least interesting
    // when an earlier rule already decided: a reading with no system cannot
    // become a `MeasuredEffect` whatever else is right about it.
    let system = proposal.system.trim();
    if system.is_empty() {
        return ExtractionOutcome::Rejected {
            rejection: Rejection::SystemNotStated,
        };
    }

    ExtractionOutcome::Verified(Box::new(VerifiedReading {
        pmid: document.pmid.get(),
        location,
        quote: proposal.quote.clone(),
        agent: proposal.agent.clone(),
        measured_entity: proposal.measured_entity.clone(),
        fold_change,
        direction,
        measurand: to_measurand(&proposal.measurand, &proposal.measured_entity),
        system: system.to_string(),
        condition: ExperimentalCondition::stated(&proposal.condition),
        text: document.origin.clone(),
    }))
}

/// One paper Engine L retrieved for a compound and a target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairPaper {
    pub pmid: Pmid,
    pub doi: Option<String>,
    pub pmcid: Option<String>,
    pub title: String,
}

/// What a paper is being read about: the case's gene and disease, and every
/// gene whose amounts are wanted (`D-092`). The same for every paper of a
/// run, so a piece two compounds or two targets share is read once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asking {
    pub topic: dr_survey::Topic,
    /// The disease gene and every target Layer 1 chose, by symbol.
    pub genes: Vec<String>,
}

fn section_of(piece: &dr_survey::Piece) -> Section {
    match piece.kind {
        dr_survey::PieceKind::Figure => Section::FigureCaption,
        dr_survey::PieceKind::Table | dr_survey::PieceKind::Sheet => Section::TableCaption,
        dr_survey::PieceKind::Text if piece.label == dr_survey::fetch::ABSTRACT_LABEL => {
            Section::Abstract
        }
        dr_survey::PieceKind::Text if piece.label == dr_survey::fetch::LEGENDS_LABEL => {
            Section::FigureCaption
        }
        dr_survey::PieceKind::Text => Section::Results,
    }
}

/// Characters of a piece quoted on a report to say which text a count is of.
const EXCERPT_CHARS: usize = 240;

/// Read the papers linking one chemical to one gene, and verify every answer.
///
/// Each paper is fetched as a page of pieces (`dr_survey::fetch::fetch_text`:
/// PMC's open-access copy, else PubTator's text, else a free copy when
/// `free_copies` is on). A piece is put to the model only when its text or
/// legend names the compound and the gene, each by a name on record for it
/// and as a whole word: the compound by the names PubTator resolved it under,
/// the gene by its HGNC vocabulary (`D-049`).
///
/// **The compound is matched on those two names and no longer on its MeSH
/// grounding.** Selection used `CandidateStatement::is_about`, which required
/// the tagger to have grounded both mentions in one sentence; since `D-092`
/// the text read is PMC's XML, which carries no annotations, so there is
/// nothing to ground against. Two consequences to carry: a paper that writes
/// a synonym the tagger would have grounded to the same MeSH id is **not**
/// selected, so a zero here is partly a claim about our two spellings; and
/// this is name matching of the kind invariant 7 bans for *identity*, kept
/// only because selecting a piece to read is not asserting what the compound
/// is -- the `CompoundRef` a reading becomes still resolves through an
/// accession. The model reads
/// the whole piece once and answers for every gene of the run
/// (`dr_survey::read`), and every amount it gives for this pair goes through
/// [`verify`].
///
/// It performs no scoring and makes no judgement.
pub async fn read_pair(
    fetcher: &Fetcher,
    route: &ExtractionRoute<'_>,
    papers: &[PairPaper],
    chemical: &str,
    chemical_names: &ChemicalNames,
    gene_mention: &str,
    vocab: &GeneVocabulary,
) -> PairReadings {
    let mut out = PairReadings::default();
    let ExtractionRoute::On {
        model,
        reader,
        api_key,
        max_statements_per_paper,
        free_copies,
        figures,
        tool,
        asking,
        ..
    } = route
    else {
        return out;
    };
    // The figure reader is Claude's, and the key is the chosen provider's:
    // with another provider the figures are not read, rather than sent to
    // Anthropic with a key that is not Anthropic's.
    let figures = if reader.provider == Provider::Anthropic {
        *figures
    } else {
        &FigureRoute::Off
    };
    out.free_copies.route_on = free_copies.is_on();
    if let FigureRoute::On(reader) = figures {
        out.figures.route_on = true;
        out.figures.trust = reader.trust.label();
    }
    // Pieces are read through a signed-in tool: the reader itself when it is
    // one, else the same model through its provider's tool.
    let tool_reader = reader.as_signed_in_tool();
    let named_by = |text: &str, names: &[String]| names.iter().any(|n| dr_survey::names(text, n));
    // A gene symbol is matched in its own case and any other name in any
    // case: `REST`, `MAX` and `SET` are symbols and also words.
    let names_the_gene = |text: &str| {
        vocab
            .names_as_written()
            .iter()
            .filter(|n| n.chars().count() >= 3)
            .any(|n| {
                if dr_sources::free_copy::is_symbol(n) {
                    dr_survey::names_exactly(text, n)
                } else {
                    dr_survey::names(text, n)
                }
            })
    };

    for paper in papers {
        let pmid = paper.pmid;
        let row = dr_survey::PaperRow::of_pmid(
            pmid.get(),
            &paper.title,
            paper.doi.as_deref(),
            paper.pmcid.as_deref(),
            vec![dr_survey::Pair {
                compound: chemical.to_string(),
                gene: gene_mention.to_string(),
            }],
        );
        let (mut page, elsewhere) = dr_survey::fetch::fetch_text(fetcher, &row, free_copies).await;
        if elsewhere.pubtator_unavailable {
            out.free_copies.pubtator_unavailable += 1;
        }
        if let Some(verdict) = elsewhere.free_copy {
            out.free_copies.papers_without_full_text += 1;
            *out.free_copies.by_verdict.entry(verdict).or_insert(0) += 1;
        }
        // A paper with only its abstract is still read: the abstract is a
        // piece like any other.
        if page.pieces.is_empty() {
            continue;
        }
        if matches!(page.package, dr_survey::Package::Failed { .. }) {
            out.full_text_unavailable += 1;
        }
        out.full_text_read += 1;
        let from_free_copy = matches!(page.text_from, Some(dr_survey::TextFrom::FreeCopy(_)));

        // Amounts are quoted from text and legends, so only those pieces can
        // carry one; a table's rows and a supplementary sheet cannot.
        let about: Vec<usize> = dr_survey::read::readable(&page)
            .into_iter()
            .filter(|i| {
                let piece = &page.pieces[*i];
                let text = dr_survey::read::quotable(piece);
                !matches!(piece.content, dr_survey::Content::Grid { .. })
                    && named_by(text, chemical_names.names())
                    && names_the_gene(text)
            })
            .collect();
        out.statements_about_pair += about.len();
        if from_free_copy {
            out.free_copies.statements_about_pair += about.len();
        }
        out.selected.extend(about.iter().map(|i| {
            let piece = &page.pieces[*i];
            SelectedStatement {
                pmid: pmid.get(),
                section: section_of(piece),
                from_free_copy,
                sentence: format!(
                    "{}: {}",
                    piece.label,
                    dr_survey::read::quotable(piece)
                        .chars()
                        .take(EXCERPT_CHARS)
                        .collect::<String>()
                ),
                groundings: Vec::new(),
            }
        }));

        if let FigureRoute::On(figure_reader) = figures
            && let PubTatorText::Document(doc) = pubtator_full_text(fetcher, pmid).await
        {
            let (tally, verified) = crate::figure::read_figures(
                fetcher,
                model,
                *api_key,
                figure_reader,
                free_copies.reader().map(|r| &r.pdf),
                &doc,
                chemical,
                chemical_names,
                gene_mention,
                vocab,
            )
            .await;
            out.figures.add(&tally);
            out.figure_readings.extend(verified);
        }

        out.papers.push((
            paper.clone(),
            about
                .iter()
                .take(*max_statements_per_paper)
                .map(|i| page.pieces[*i].label.clone())
                .collect(),
        ));
        let Some(document) = page.document() else {
            continue;
        };
        for index in about.into_iter().take(*max_statements_per_paper) {
            out.attempted += 1;
            let read = match (&tool_reader, asking) {
                (Some(tool_reader), Some(asking)) => dr_survey::read::read_piece(
                    model,
                    tool_reader,
                    tool.map(std::path::Path::to_path_buf),
                    &asking.topic,
                    &asking.genes,
                    &mut page,
                    index,
                )
                .await
                .is_ok(),
                // No signed-in tool for this reader, or nothing said what
                // the run is asking about: not read, which is not "nothing
                // found".
                _ => false,
            };
            if !read {
                out.attempted -= 1;
                out.unread += 1;
                continue;
            }
            let amounts = page.pieces[index]
                .reading
                .iter()
                .flat_map(|r| r.amounts.iter());
            for amount in amounts.filter(|a| a.gene.eq_ignore_ascii_case(gene_mention)) {
                // The name the paper wrote the compound under, of those on
                // record for it. An amount whose agent is none of them is
                // another compound's and is not this pair's to refuse.
                let Some(written) = std::iter::once(chemical)
                    .chain(chemical_names.names().iter().map(String::as_str))
                    .find(|n| names_the_same_thing(&amount.agent, n))
                else {
                    continue;
                };
                match verify(&amount.proposal(), &document, written, gene_mention) {
                    ExtractionOutcome::Verified(r) => out.readings.push(*r),
                    ExtractionOutcome::Rejected { rejection } => out.refused.push(rejection),
                    ExtractionOutcome::NoEffectSize { .. } => {}
                }
            }
        }
    }

    out
}

/// What PubTator's export said about one paper.
enum PubTatorText {
    /// The paper's document, which may hold only the title and abstract.
    Document(BiocDocument),
    /// The export answered and does not carry this paper.
    NotInExport,
    /// The request or the parse failed: whether PubTator has the paper's
    /// full text is unknown.
    Unavailable,
}

/// PubTator's annotated export of one paper.
async fn pubtator_full_text(fetcher: &Fetcher, pmid: Pmid) -> PubTatorText {
    let url = pubtator::urls::export_biocjson(&[pmid], true);
    let Ok(resp) = fetcher
        .get(&CacheKey::today(DbSource::PubTator, &url))
        .await
    else {
        return PubTatorText::Unavailable;
    };
    match parse_biocjson(&resp.body) {
        Ok(docs) => docs
            .into_iter()
            .find(|d| d.pmid == pmid)
            .map_or(PubTatorText::NotInExport, PubTatorText::Document),
        Err(_) => PubTatorText::Unavailable,
    }
}

/// One magnitude type reaches the rest of the pipeline.
///
/// A percent change is a change *from* the control, so 78% becomes 1.78x and
/// the direction carries the sign. The absolute value is taken because a
/// sentence states a decrease either as "-26%" or as "a 26% decrease" with the
/// direction in the words, and both mean the same 1.26x.
fn as_fold_change(magnitude: f64, kind: MagnitudeKind) -> Option<f64> {
    let m = magnitude.abs();
    if !m.is_finite() {
        return None;
    }
    let fold = match kind {
        MagnitudeKind::Fold => m,
        MagnitudeKind::PercentChange => 1.0 + m / 100.0,
        _ => return None,
    };
    (fold > 0.0).then_some(fold)
}

pub(crate) fn to_measurand(proposed: &ProposedMeasurand, measured_entity: &str) -> Measurand {
    match proposed {
        ProposedMeasurand::Transcript => Measurand::Transcript,
        ProposedMeasurand::Protein => Measurand::Protein,
        ProposedMeasurand::TranscriptAndProtein => Measurand::TranscriptAndProtein,
        ProposedMeasurand::PromoterReporter => Measurand::PromoterReporter,
        ProposedMeasurand::Activity => Measurand::Activity,
        ProposedMeasurand::NotAGeneProduct => {
            Measurand::NotAGeneProduct(measured_entity.to_string())
        }
        ProposedMeasurand::Unspecified => Measurand::Unspecified,
    }
}

fn section_label(section: &Section) -> String {
    match section {
        Section::Unknown(s) if s.is_empty() => "unknown".to_string(),
        Section::Unknown(s) => format!("unknown:{s}"),
        other => other.as_str().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_sources::bioc::parse_biocjson;
    use serde_json::json;

    /// A one-passage article, built as the API sends one.
    fn article(section_type: &str, text: &str) -> BiocDocument {
        let body = json!({
            "PubTator3": [{
                "pmid": 22028826,
                "pmcid": "PMC3198810",
                "passages": [{
                    "infons": { "section_type": section_type, "type": "paragraph" },
                    "offset": 0,
                    "text": text,
                    "annotations": []
                }]
            }]
        })
        .to_string();
        parse_biocjson(&body).expect("fixture must parse").remove(0)
    }

    const PASSAGE: &str = "In Figure 5B-C, nabumetone treatment resulted in a 1.2-fold increase in utrophin protein, confirming that the observed upregulation of utrophin mRNA led to an increase in protein levels.";

    fn good() -> RawProposal {
        RawProposal {
            supports_effect_size: true,
            agent: "nabumetone".into(),
            agent_is_a_compound: true,
            measured_entity: "utrophin protein".into(),
            measured_entity_is_the_gene_product: true,
            magnitude: Some(1.2),
            magnitude_kind: MagnitudeKind::Fold,
            direction: ProposedDirection::Increase,
            measurand: ProposedMeasurand::Protein,
            quote: "nabumetone treatment resulted in a 1.2-fold increase in utrophin protein"
                .into(),
            system: "mdx mouse muscle".into(),
            condition: "1 nM, 24 h, protein".into(),
            rejection_reason: String::new(),
        }
    }

    #[test]
    fn a_reading_whose_quote_is_in_the_article_verifies() {
        let doc = article("RESULTS", PASSAGE);
        let out = verify(&good(), &doc, "nabumetone", "utrophin");
        let ExtractionOutcome::Verified(r) = out else {
            panic!("expected a verified reading, got {out:?}");
        };
        assert_eq!(r.pmid, 22028826);
        assert!((r.fold_change - 1.2).abs() < 1e-9);
        assert_eq!(r.direction, Direction::Up);
        assert_eq!(r.measurand, Measurand::Protein);
        assert!(r.measurand_can_fill_slot2());
        // The known-answer case for `OQ-13`: the deterministic route labelled
        // this `mrna` from the trailing clause and the sentence says protein.
        assert_ne!(r.measurand, Measurand::Transcript);
    }

    #[test]
    fn an_invented_quote_is_rejected_against_the_article() {
        // The structural half of "never fabricate a citation". The claim is
        // perfectly plausible and the article does not contain it.
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.quote = "nabumetone treatment resulted in a 3.9-fold increase in utrophin protein".into();
        let out = verify(&p, &doc, "nabumetone", "utrophin");
        assert_eq!(
            out,
            ExtractionOutcome::Rejected {
                rejection: Rejection::QuoteNotInArticle
            }
        );
        let ExtractionOutcome::Rejected { rejection } = &out else {
            unreachable!()
        };
        assert!(rejection.checked_against_the_article());
    }

    #[test]
    fn a_real_quote_in_the_methods_is_not_this_papers_result() {
        let doc = article("METHODS", PASSAGE);
        let out = verify(&good(), &doc, "nabumetone", "utrophin");
        match out {
            ExtractionOutcome::Rejected {
                rejection: Rejection::SectionCannotReportAResult { section },
            } => assert_eq!(section, "methods"),
            other => panic!("expected a section rejection, got {other:?}"),
        }
    }

    #[test]
    fn a_swapped_pair_is_rejected() {
        // `D-041`'s `agent_measurand_swap`: the tagger pairs a chemical and a
        // gene, and the gene is what was administered.
        let doc = article(
            "RESULTS",
            "We found that AngII increased muscle triglyceride by 78% in the quadriceps.",
        );
        let p = RawProposal {
            supports_effect_size: true,
            agent: "AngII".into(),
            agent_is_a_compound: true,
            measured_entity: "muscle triglyceride".into(),
            measured_entity_is_the_gene_product: true,
            magnitude: Some(78.0),
            magnitude_kind: MagnitudeKind::PercentChange,
            direction: ProposedDirection::Increase,
            measurand: ProposedMeasurand::Unspecified,
            quote: "AngII increased muscle triglyceride by 78%".into(),
            system: "mdx mouse muscle".into(),
            condition: "1 nM, 24 h, protein".into(),
            rejection_reason: String::new(),
        };
        let out = verify(&p, &doc, "triglyceride", "AngII");
        assert!(
            matches!(
                out,
                ExtractionOutcome::Rejected {
                    rejection: Rejection::RolesSwapped { .. }
                }
            ),
            "got {out:?}"
        );
    }

    #[test]
    fn a_number_belonging_to_another_agent_is_rejected() {
        let doc = article(
            "RESULTS",
            "At 1 hr post TNF-alpha treatment, the levels of NFkappaB p65 at these promoters were increased 21-fold.",
        );
        let mut p = good();
        p.agent = "TNF-alpha".into();
        p.measured_entity = "NFkappaB p65".into();
        p.magnitude = Some(21.0);
        p.quote = "the levels of NFkappaB p65 at these promoters were increased 21-fold".into();
        // The candidate chemical was E2, a second agent in the same experiment.
        let out = verify(&p, &doc, "E2", "NFkappaB");
        assert!(
            matches!(
                out,
                ExtractionOutcome::Rejected {
                    rejection: Rejection::AnotherAgentOwnsTheNumber { .. }
                }
            ),
            "got {out:?}"
        );
    }

    #[test]
    fn a_residual_level_is_not_an_effect_size() {
        let doc = article(
            "RESULTS",
            "Addition of 50 pM AII reversibly reduced NPo to 40% of the control value.",
        );
        let mut p = good();
        p.agent = "AII".into();
        p.measured_entity = "NPo".into();
        p.magnitude = Some(40.0);
        p.magnitude_kind = MagnitudeKind::ResidualLevel;
        p.direction = ProposedDirection::Decrease;
        p.quote = "reduced NPo to 40% of the control value".into();
        let out = verify(&p, &doc, "AII", "NPo");
        match out {
            ExtractionOutcome::Rejected {
                rejection: Rejection::MagnitudeIsNotAnEffectSize { kind },
            } => assert_eq!(kind, MagnitudeKind::ResidualLevel),
            other => panic!("expected a magnitude rejection, got {other:?}"),
        }
    }

    #[test]
    fn a_measured_entity_that_is_not_the_gene_product_is_rejected() {
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.measured_entity_is_the_gene_product = false;
        p.measured_entity = "muscle mass".into();
        assert!(matches!(
            verify(&p, &doc, "nabumetone", "utrophin"),
            ExtractionOutcome::Rejected {
                rejection: Rejection::MeasurandIsNotAGeneProduct { .. }
            }
        ));
    }

    #[test]
    fn a_control_is_not_a_compound() {
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.agent_is_a_compound = false;
        assert!(matches!(
            verify(&p, &doc, "nabumetone", "utrophin"),
            ExtractionOutcome::Rejected {
                rejection: Rejection::AgentIsNotACompound { .. }
            }
        ));
    }

    #[test]
    fn a_refusal_carries_its_reason_and_is_not_a_rejection() {
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.supports_effect_size = false;
        p.rejection_reason = "rule 3: the number is a dose".into();
        match verify(&p, &doc, "nabumetone", "utrophin") {
            ExtractionOutcome::NoEffectSize { reason } => {
                assert_eq!(reason, "rule 3: the number is a dose");
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn a_refusal_with_no_reason_says_so_rather_than_inventing_one() {
        // `D-042` in miniature: a report that cannot source its reason says
        // the reason is missing.
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.supports_effect_size = false;
        p.rejection_reason = "   ".into();
        match verify(&p, &doc, "nabumetone", "utrophin") {
            ExtractionOutcome::NoEffectSize { reason } => {
                assert!(reason.contains("gave no reason"), "{reason}");
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn a_percent_change_becomes_a_fold_change_and_the_direction_signs_it() {
        let doc = article(
            "RESULTS",
            "Serum levels fell, with pretreatment resulting in a 26% decrease in utrophin protein.",
        );
        let mut p = good();
        p.magnitude = Some(26.0);
        p.magnitude_kind = MagnitudeKind::PercentChange;
        p.direction = ProposedDirection::Decrease;
        p.quote = "a 26% decrease in utrophin protein".into();
        let ExtractionOutcome::Verified(r) = verify(&p, &doc, "nabumetone", "utrophin") else {
            panic!("expected a verified reading");
        };
        assert!((r.fold_change - 1.26).abs() < 1e-9);
        assert_eq!(r.direction, Direction::Down);
        // The sign comes from the sentence, not from the number's side of 1.0.
        assert!(r.log2_fold_change() < 0.0);
    }

    #[test]
    fn an_unstated_direction_blocks_because_the_sign_is_unknown() {
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.direction = ProposedDirection::NotStated;
        assert!(matches!(
            verify(&p, &doc, "nabumetone", "utrophin"),
            ExtractionOutcome::Rejected {
                rejection: Rejection::DirectionNotStated
            }
        ));
    }

    #[test]
    fn an_unspecified_measurand_verifies_but_cannot_fill_slot2() {
        // `D-043`: an honest reading of 30 of the 40 gold rows, and not a fill.
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.measurand = ProposedMeasurand::Unspecified;
        let ExtractionOutcome::Verified(r) = verify(&p, &doc, "nabumetone", "utrophin") else {
            panic!("expected a verified reading");
        };
        assert_eq!(r.measurand, Measurand::Unspecified);
        assert!(!r.measurand_can_fill_slot2());
    }

    #[test]
    fn only_the_article_checks_claim_to_be_checked_against_the_article() {
        // Guards the honesty of any precision figure split by this flag.
        assert!(Rejection::QuoteNotInArticle.checked_against_the_article());
        assert!(
            Rejection::SectionCannotReportAResult {
                section: "methods".into()
            }
            .checked_against_the_article()
        );
        for r in [
            Rejection::RolesSwapped {
                agent: "a".into(),
                measured: "b".into(),
            },
            Rejection::AnotherAgentOwnsTheNumber {
                agent: "a".into(),
                candidate: "b".into(),
            },
            Rejection::AgentIsNotACompound { agent: "a".into() },
            Rejection::MeasurandIsNotAGeneProduct {
                measured: "a".into(),
            },
            Rejection::MagnitudeIsNotAnEffectSize {
                kind: MagnitudeKind::ResidualLevel,
            },
            Rejection::MagnitudeMissing,
            Rejection::DirectionNotStated,
            Rejection::MagnitudeNotPositive { magnitude: 0.0 },
        ] {
            assert!(
                !r.checked_against_the_article(),
                "{r:?} is the model's word, not the article's"
            );
        }
    }

    #[test]
    fn every_rejection_label_names_its_rule_and_its_operands() {
        let cases = [
            (
                Rejection::QuoteNotInArticle,
                "quote is not in the retrieved article",
            ),
            (
                Rejection::SectionCannotReportAResult {
                    section: "discussion".into(),
                },
                "section `discussion` cannot report this paper's own result",
            ),
            (
                Rejection::RolesSwapped {
                    agent: "AngII".into(),
                    measured: "triglyceride".into(),
                },
                "roles swapped: agent `AngII`, measured `triglyceride`",
            ),
            (
                Rejection::AnotherAgentOwnsTheNumber {
                    agent: "TNF-alpha".into(),
                    candidate: "E2".into(),
                },
                "the number belongs to `TNF-alpha`, not to `E2`",
            ),
            (
                Rejection::AgentIsNotACompound {
                    agent: "siRNA".into(),
                },
                "`siRNA` is not a compound",
            ),
            (
                Rejection::MeasurandIsNotAGeneProduct {
                    measured: "muscle mass".into(),
                },
                "`muscle mass` is not the gene's product",
            ),
            (
                Rejection::MagnitudeIsNotAnEffectSize {
                    kind: MagnitudeKind::ResidualLevel,
                },
                "ResidualLevel is not a magnitude of change",
            ),
            (
                Rejection::MagnitudeMissing,
                "claimed an effect size with no magnitude",
            ),
            (
                Rejection::DirectionNotStated,
                "no direction, so the magnitude cannot be signed",
            ),
            (
                Rejection::MagnitudeNotPositive { magnitude: 0.0 },
                "fold change 0 is not positive",
            ),
            (
                Rejection::SystemNotStated,
                "the passage does not say what system the measurement was made in",
            ),
        ];
        for (rejection, label) in cases {
            assert_eq!(rejection.label(), label);
        }
        assert!(!Rejection::SystemNotStated.checked_against_the_article());
    }

    #[test]
    fn a_claimed_effect_with_no_number_is_rejected() {
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.magnitude = None;
        assert_eq!(
            verify(&p, &doc, "nabumetone", "utrophin"),
            ExtractionOutcome::Rejected {
                rejection: Rejection::MagnitudeMissing
            }
        );
    }

    #[test]
    fn a_zero_or_non_finite_fold_is_not_a_magnitude() {
        let doc = article("RESULTS", PASSAGE);
        for m in [0.0, f64::INFINITY, f64::NAN] {
            let mut p = good();
            p.magnitude = Some(m);
            assert!(
                matches!(
                    verify(&p, &doc, "nabumetone", "utrophin"),
                    ExtractionOutcome::Rejected {
                        rejection: Rejection::MagnitudeNotPositive { .. }
                    }
                ),
                "{m}"
            );
        }
        // `verify` never reaches it with another kind, and the conversion
        // still refuses one rather than reading it as a fold.
        assert_eq!(as_fold_change(40.0, MagnitudeKind::ResidualLevel), None);
        assert_eq!(
            as_fold_change(-26.0, MagnitudeKind::PercentChange),
            Some(1.26)
        );
    }

    #[test]
    fn a_no_change_finding_is_not_signed_into_an_effect() {
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.direction = ProposedDirection::NoChange;
        assert_eq!(
            verify(&p, &doc, "nabumetone", "utrophin"),
            ExtractionOutcome::Rejected {
                rejection: Rejection::DirectionNotStated
            }
        );
    }

    #[test]
    fn a_reading_that_never_says_where_it_measured_is_refused() {
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.system = "   ".into();
        assert_eq!(
            verify(&p, &doc, "nabumetone", "utrophin"),
            ExtractionOutcome::Rejected {
                rejection: Rejection::SystemNotStated
            }
        );
    }

    #[test]
    fn a_not_a_gene_product_measurand_is_rejected_even_when_the_flag_says_otherwise() {
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.measurand = ProposedMeasurand::NotAGeneProduct;
        assert!(matches!(
            verify(&p, &doc, "nabumetone", "utrophin"),
            ExtractionOutcome::Rejected {
                rejection: Rejection::MeasurandIsNotAGeneProduct { .. }
            }
        ));
    }

    #[test]
    fn an_empty_agent_never_names_the_candidate() {
        assert!(!names_the_same_thing("", "nabumetone"));
        assert!(!names_the_same_thing("--", "nabumetone"));
        assert!(names_the_same_thing("Nabumetone (25 uM)", "nabumetone"));
        let doc = article("RESULTS", PASSAGE);
        let mut p = good();
        p.agent = String::new();
        assert!(matches!(
            verify(&p, &doc, "nabumetone", "utrophin"),
            ExtractionOutcome::Rejected {
                rejection: Rejection::AnotherAgentOwnsTheNumber { .. }
            }
        ));
    }

    #[test]
    fn every_proposed_measurand_maps_to_its_evidence_type() {
        let cases = [
            (ProposedMeasurand::Transcript, Measurand::Transcript),
            (ProposedMeasurand::Protein, Measurand::Protein),
            (
                ProposedMeasurand::TranscriptAndProtein,
                Measurand::TranscriptAndProtein,
            ),
            (
                ProposedMeasurand::PromoterReporter,
                Measurand::PromoterReporter,
            ),
            (ProposedMeasurand::Activity, Measurand::Activity),
            (ProposedMeasurand::Unspecified, Measurand::Unspecified),
            (
                ProposedMeasurand::NotAGeneProduct,
                Measurand::NotAGeneProduct("muscle mass".into()),
            ),
        ];
        for (proposed, expected) in cases {
            assert_eq!(to_measurand(&proposed, "muscle mass"), expected);
        }
        // Only these admit a Slot 2 fill (`D-043`).
        let doc = article("RESULTS", PASSAGE);
        for (proposed, fills) in [
            (ProposedMeasurand::Transcript, true),
            (ProposedMeasurand::TranscriptAndProtein, true),
            (ProposedMeasurand::Activity, true),
            (ProposedMeasurand::PromoterReporter, false),
        ] {
            let mut p = good();
            p.measurand = proposed.clone();
            let ExtractionOutcome::Verified(r) = verify(&p, &doc, "nabumetone", "utrophin") else {
                panic!("{proposed:?} should verify");
            };
            assert_eq!(r.measurand_can_fill_slot2(), fills, "{proposed:?}");
        }
    }

    #[test]
    fn an_unrecognised_section_is_named_rather_than_blank() {
        assert_eq!(section_label(&Section::Unknown(String::new())), "unknown");
        assert_eq!(
            section_label(&Section::Unknown("SUPPL_TABLE".into())),
            "unknown:SUPPL_TABLE"
        );
        assert_eq!(section_label(&Section::Results), "results");
    }

    #[test]
    fn an_outcome_reason_names_what_decided() {
        let doc = article("RESULTS", PASSAGE);
        let verified = verify(&good(), &doc, "nabumetone", "utrophin");
        assert!(verified.is_verified());
        assert_eq!(
            verified.reason(),
            format!(
                "1.2000x increase on utrophin protein ({})",
                Measurand::Protein.label()
            )
        );

        let mut down = good();
        down.direction = ProposedDirection::Decrease;
        let decreased = verify(&down, &doc, "nabumetone", "utrophin");
        assert!(
            decreased.reason().contains("decrease"),
            "{}",
            decreased.reason()
        );

        let refused = ExtractionOutcome::NoEffectSize {
            reason: "rule 3".into(),
        };
        assert!(!refused.is_verified());
        assert_eq!(refused.reason(), "no effect size: rule 3");

        let rejected = ExtractionOutcome::Rejected {
            rejection: Rejection::MagnitudeMissing,
        };
        assert!(!rejected.is_verified());
        assert_eq!(
            rejected.reason(),
            "rejected: claimed an effect size with no magnitude"
        );
    }

    #[test]
    fn a_verified_reading_becomes_a_slot_two_effect_only_on_its_own_terms() {
        let doc = article("RESULTS", PASSAGE);
        let ExtractionOutcome::Verified(r) = verify(&good(), &doc, "nabumetone", "utrophin") else {
            panic!("expected a verified reading");
        };
        let utrn = GeneRef::new(dr_core::ids::Accession::ncbi_gene(7402).unwrap(), "UTRN");

        let eff = r
            .to_measured_effect("Nabumetone", utrn.clone(), Direction::Up)
            .unwrap();
        assert_eq!(eff.measurand(), &Measurand::Protein);
        assert_eq!(eff.levels(), &Levels::NotAvailable);
        // "In Figure 5B-C, " precedes the quote.
        assert_eq!(r.locus(), "results at offset 16");

        // A decrease is evidence against an upregulation route, never re-signed.
        let refusal = r
            .to_measured_effect("Nabumetone", utrn.clone(), Direction::Down)
            .unwrap_err();
        assert_eq!(
            refusal,
            Slot2Refusal::DirectionOpposesTheRoute {
                reading: Direction::Up,
                route: Direction::Down
            }
        );
        assert!(refusal.label().contains("evidence against the route"));

        let mut reporter = (*r).clone();
        reporter.measurand = Measurand::PromoterReporter;
        let refusal = reporter
            .to_measured_effect("Nabumetone", utrn.clone(), Direction::Up)
            .unwrap_err();
        assert_eq!(refusal.label(), "PromoterReporter does not fill Slot 2");

        // A reading that cannot name a valid PMID has no citation to carry.
        let mut uncited = (*r).clone();
        uncited.pmid = 0;
        let refusal = uncited
            .to_measured_effect("Nabumetone", utrn.clone(), Direction::Up)
            .unwrap_err();
        assert!(matches!(refusal, Slot2Refusal::NotAnEffect { .. }));
        assert_eq!(refusal.label(), EffectError::NoContext.to_string());
    }

    #[test]
    fn a_score_says_which_part_of_the_bar_it_misses() {
        let reader = ReaderModel::scored_default();
        let ok = ReadingTrustScore {
            reader: reader.clone(),
            fingerprint: reader.fingerprint(),
            gold_sha256: GOLD_SET_SHA256.into(),
            gold_rows: 40,
            attempted: 40,
            proposed: 10,
            agreed: 6,
            agreed_on_alternate: 0,
            false_positives: 0,
            wrong_measurand: 0,
            scored_on: "2026-11-21".parse().unwrap(),
            readings_from: None,
        };
        assert_eq!(
            ok.shortfall(),
            None,
            "exactly 60% over exactly 10 clears it"
        );
        let partial = ReadingTrustScore {
            attempted: 39,
            ..ok.clone()
        };
        assert_eq!(partial.shortfall().unwrap(), "scored on 39 of 40 gold rows");
        let low = ReadingTrustScore {
            agreed: 5,
            ..ok.clone()
        };
        assert_eq!(
            low.shortfall().unwrap(),
            "precision 50.0% is under the 60% bar"
        );
        // A right number on the wrong measurand is a wrong Slot 2 fill.
        let mislabelled = ReadingTrustScore {
            agreed: 10,
            wrong_measurand: 1,
            ..ok.clone()
        };
        assert_eq!(mislabelled.precision_article_true(), Some(0.9));
        assert_eq!(
            mislabelled.shortfall().unwrap(),
            "1 agreed proposal(s) named the wrong measurand"
        );
        // A score over any other gold file is not this one's.
        let subset = ReadingTrustScore {
            gold_sha256: "6a".repeat(32),
            gold_rows: 35,
            attempted: 35,
            ..ok
        };
        assert!(subset.shortfall().unwrap().contains("not bench/extract"));
    }

    #[test]
    fn the_gold_set_hash_does_not_depend_on_line_endings() {
        assert_eq!(gold_set_sha256(b"a\r\nb\n"), gold_set_sha256(b"a\nb\n"));
    }

    #[test]
    fn the_route_is_off_unless_a_caller_turns_it_on() {
        assert!(!ExtractionRoute::Off.is_on());
        let fetcher = Fetcher::new(dr_sources::Cache::new(
            std::env::temp_dir().join("dr-layer2-route-is-on"),
        ))
        .unwrap();
        assert!(
            ExtractionRoute::On {
                model: &fetcher,
                reader: &dr_sources::reader::ReaderModel::scored_default(),
                trust: &ReadingTrust::Unmeasured,
                api_key: None,
                max_statements_per_paper: 1,
                free_copies: &dr_sources::free_copy::FreeCopyRoute::Off,
                figures: &crate::figure::FigureRoute::Off,
                tool: None,
                asking: None,
            }
            .is_on()
        );
        // Saying what the papers are read about keeps every other setting.
        let asking = Asking {
            topic: dr_survey::Topic {
                gene: "GENE1".into(),
                names: vec!["GENE1".into()],
                disease: None,
                scope: dr_survey::Scope::TitleOrAbstract,
            },
            genes: vec!["GENE1".into(), "GENE2".into()],
        };
        assert!(!ExtractionRoute::Off.asking(&asking).is_on());
        let on = ExtractionRoute::On {
            model: &fetcher,
            reader: &dr_sources::reader::ReaderModel::scored_default(),
            trust: &ReadingTrust::Unmeasured,
            api_key: None,
            max_statements_per_paper: 7,
            free_copies: &dr_sources::free_copy::FreeCopyRoute::Off,
            figures: &crate::figure::FigureRoute::Off,
            tool: None,
            asking: None,
        };
        match on.asking(&asking) {
            ExtractionRoute::On {
                asking: Some(a),
                max_statements_per_paper: 7,
                ..
            } => assert_eq!(a.genes.len(), 2),
            other => panic!("{other:?}"),
        }
    }
}
