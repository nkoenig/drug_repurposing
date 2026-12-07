//! Reading one paper with a chosen model and reviewing what it said (`D-081`).
//!
//! The screen lists the paper's candidate statements -- sentences that state
//! a magnitude and name a chemical and a gene, the same selection Engine L
//! makes -- and puts any one of them to the reader. The answer goes through
//! `dr_layer2::extract::verify` exactly as in a run, and a person can record
//! whether they agree. A review is a record for the team: it fills no slot
//! and changes no run.

use crate::bg::Task;
use crate::theme::space;
use crate::widgets::{self, Tone, badge, card, kv, mono, muted, section};
use crate::workspace::Workspace;
use chrono::{DateTime, Utc};
use dr_layer2::extract::ExtractionOutcome;
use dr_sources::bioc::BiocDocument;
use dr_sources::reader::ReaderModel;
use egui::{RichText, ScrollArea, TextEdit, Ui};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One chemical-gene pair in one candidate sentence.
#[derive(Debug, Clone, PartialEq)]
pub struct Statement {
    pub passage_index: usize,
    pub section: String,
    pub sentence: String,
    pub chemical: String,
    pub gene: String,
}

/// Every chemical-gene pair in the paper's candidate sentences.
pub fn statements(doc: &BiocDocument) -> Vec<Statement> {
    let mut out: Vec<Statement> = Vec::new();
    for c in doc.candidate_statements(false) {
        for chem in &c.chemicals {
            for gene in &c.genes {
                let s = Statement {
                    passage_index: c.passage_index,
                    section: c.section.as_str().to_string(),
                    sentence: c.sentence.text.clone(),
                    chemical: chem.annotation.text.clone(),
                    gene: gene.annotation.text.clone(),
                };
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The person agrees with what the reader returned.
    Agree,
    Disagree,
}

/// One person's verdict on one reading, appended to the workspace's
/// `.dr-console/reviews/readings.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewRecord {
    pub recorded_at: DateTime<Utc>,
    pub pmid: u32,
    pub chemical: String,
    pub gene: String,
    pub sentence: String,
    pub reader: String,
    /// What the reader and verification returned, in words.
    pub outcome: String,
    pub quote: Option<String>,
    pub fold_change: Option<f64>,
    pub measurand: Option<String>,
    pub verdict: Verdict,
    pub note: String,
}

pub fn load_reviews(ws: &Workspace) -> Result<Vec<ReviewRecord>, String> {
    let path = ws.reviews_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .enumerate()
        .map(|(i, l)| {
            serde_json::from_str(l).map_err(|e| format!("{} line {}: {e}", path.display(), i + 1))
        })
        .collect()
}

pub fn append_review(ws: &Workspace, record: &ReviewRecord) -> Result<(), String> {
    use std::io::Write;
    let path = ws.reviews_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let line = serde_json::to_string(record).map_err(|e| e.to_string())?;
    writeln!(f, "{line}").map_err(|e| format!("{}: {e}", path.display()))
}

/// The outcome in words, as a review records it.
pub fn describe(outcome: &ExtractionOutcome) -> String {
    match outcome {
        ExtractionOutcome::Verified(r) => format!(
            "verified: {:.2}-fold {:?} in {} ({}), in {}",
            r.fold_change,
            r.direction,
            r.measured_entity,
            r.measurand.label(),
            r.system
        ),
        ExtractionOutcome::NoEffectSize { reason } => format!("no effect size: {reason}"),
        ExtractionOutcome::Rejected { rejection } => {
            format!("refused by verification: {}", rejection.label())
        }
    }
}

type ReadResult = Result<ExtractionOutcome, String>;

enum Reading {
    Pending(ReaderModel, Task<ReadResult>),
    Done(ReaderModel, ReadResult),
}

/// The Papers screen.
#[derive(Default)]
pub struct PaperReview {
    pub pmid_text: String,
    /// PMIDs the run this screen was opened from cites, with that run.
    pub cited: Option<(i64, Vec<u32>)>,
    loading: Option<(u32, Task<Result<BiocDocument, String>>)>,
    pub doc: Option<Result<BiocDocument, String>>,
    pub statements: Vec<Statement>,
    readings: BTreeMap<usize, Reading>,
    notes: BTreeMap<usize, String>,
    pub reviews: Vec<ReviewRecord>,
    pub status: Option<(Tone, String)>,
}

impl PaperReview {
    pub fn pmid(&self) -> Option<u32> {
        self.doc
            .as_ref()
            .and_then(|d| d.as_ref().ok())
            .map(|d| d.pmid.get())
    }

    /// Fetch a paper's annotated full text, cached like every other request.
    pub fn open(&mut self, pmid: u32, ws: &Workspace, ctx: &egui::Context) {
        self.pmid_text = pmid.to_string();
        self.doc = None;
        self.statements.clear();
        self.readings.clear();
        self.notes.clear();
        self.status = None;
        let cache = ws.cache_dir();
        self.loading = Some((
            pmid,
            Task::spawn(ctx, move || async move { fetch(cache, pmid).await }),
        ));
    }

    /// Put statement `i` to `reader`.
    pub fn read(&mut self, i: usize, ws: &Workspace, reader: ReaderModel, ctx: &egui::Context) {
        let (Some(Ok(doc)), Some(s)) = (&self.doc, self.statements.get(i)) else {
            return;
        };
        let doc = doc.clone();
        let s = s.clone();
        let cache = ws.cache_dir();
        let r = reader.clone();
        let task = Task::spawn(ctx, move || async move {
            let model = dr_sources::Fetcher::with_timeout(
                dr_sources::cache::Cache::new(cache),
                dr_sources::http::RetryPolicy::default(),
                dr_sources::anthropic::TIMEOUT,
            )
            .map_err(|e| e.to_string())?;
            let passage = &doc.passages[s.passage_index];
            let request = dr_sources::anthropic::ExtractionRequest {
                pmid: doc.pmid.get(),
                section: passage.section.as_str(),
                passage: &passage.text,
                chemical: &s.chemical,
                gene: &s.gene,
            };
            let (proposal, _) = dr_sources::reader::extract(&model, &r, None, &request, None)
                .await
                .map_err(|e| e.to_string())?;
            Ok(dr_layer2::extract::verify(
                &proposal,
                &doc,
                &s.chemical,
                &s.gene,
            ))
        });
        self.readings.insert(i, Reading::Pending(reader, task));
    }

    /// Take finished fetches and readings. Call every frame.
    pub fn poll(&mut self, ws: Option<&Workspace>) {
        if let Some((pmid, t)) = &mut self.loading
            && let Some(r) = t.take()
        {
            let pmid = *pmid;
            self.loading = None;
            if let Ok(doc) = &r {
                self.statements = statements(doc);
            }
            self.doc = Some(r);
            if let Some(ws) = ws {
                match load_reviews(ws) {
                    Ok(all) => self.reviews = all.into_iter().filter(|r| r.pmid == pmid).collect(),
                    Err(e) => self.status = Some((Tone::Bad, e)),
                }
            }
        }
        for reading in self.readings.values_mut() {
            if let Reading::Pending(reader, t) = reading
                && let Some(r) = t.take()
            {
                *reading = Reading::Done(reader.clone(), r);
            }
        }
    }

    fn record(&mut self, i: usize, verdict: Verdict, ws: &Workspace) {
        let (Some(pmid), Some(s), Some(Reading::Done(reader, Ok(outcome)))) =
            (self.pmid(), self.statements.get(i), self.readings.get(&i))
        else {
            return;
        };
        let verified = match outcome {
            ExtractionOutcome::Verified(r) => Some(r),
            _ => None,
        };
        let record = ReviewRecord {
            recorded_at: Utc::now(),
            pmid,
            chemical: s.chemical.clone(),
            gene: s.gene.clone(),
            sentence: s.sentence.clone(),
            reader: reader.to_string(),
            outcome: describe(outcome),
            quote: verified.map(|r| r.quote.clone()),
            fold_change: verified.map(|r| r.fold_change),
            measurand: verified.map(|r| r.measurand.label().to_string()),
            verdict,
            note: self.notes.get(&i).cloned().unwrap_or_default(),
        };
        match append_review(ws, &record) {
            Ok(()) => {
                self.reviews.push(record);
                self.status = Some((
                    Tone::Good,
                    format!("Review recorded to {}.", ws.reviews_path().display()),
                ));
            }
            Err(e) => self.status = Some((Tone::Bad, format!("The review was not recorded: {e}"))),
        }
    }

    /// Draw the screen. `reader` is the chosen model and `key` its provider's.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        ws: Option<&Workspace>,
        reader: Option<&ReaderModel>,
        signed_in: bool,
    ) -> bool {
        let mut open_models = false;
        widgets::headline(ui, "Read and review a paper");
        ui.label(muted("A chosen model reads one sentence at a time, and its answer is checked against the article as in a run. Record whether you agree: a review is kept for the team and fills no slot."));
        ui.add_space(space::S3);
        let Some(ws) = ws else {
            ui.label(muted("Choose a workspace first."));
            return false;
        };
        let ctx = ui.ctx().clone();
        let mut open_pmid = None;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("PMID");
                ui.add(TextEdit::singleline(&mut self.pmid_text).desired_width(140.0))
                    .on_hover_text("The PubMed id of the paper to read");
                let parsed = self.pmid_text.trim().parse::<u32>().ok().filter(|p| *p > 0);
                if widgets::primary(ui, parsed.is_some() && self.loading.is_none(), "Open")
                    .on_hover_text("Fetch the paper's annotated full text")
                    .clicked()
                {
                    open_pmid = parsed;
                }
                if self.loading.is_some() {
                    ui.spinner();
                }
            });
            if let Some((run, pmids)) = &self.cited {
                ui.add_space(space::S2);
                ui.label(muted(format!(
                    "Run {run} cites {} paper(s). For a withheld candidate only its counter-evidence is recorded, so this list is partial.",
                    pmids.len()
                )));
                ui.horizontal_wrapped(|ui| {
                    for p in pmids {
                        if widgets::ghost(ui, true, &p.to_string())
                            .on_hover_text("Open this paper")
                            .clicked()
                        {
                            open_pmid = Some(*p);
                        }
                    }
                });
            }
            ui.add_space(space::S2);
            ui.horizontal(|ui| {
                kv(
                    ui,
                    "Reader",
                    match (reader, signed_in) {
                        (Some(r), true) => mono(r.to_string()),
                        (Some(r), false) => muted(format!("{r}: not signed in")),
                        (None, _) => muted("none chosen"),
                    },
                );
                if widgets::ghost(ui, true, "Models…")
                    .on_hover_text("Sign in and choose the model that reads")
                    .clicked()
                {
                    open_models = true;
                }
            });
        });
        if let Some(p) = open_pmid {
            self.open(p, ws, &ctx);
        }
        if let Some((tone, msg)) = self.status.clone() {
            ui.add_space(space::S2);
            widgets::callout(ui, tone, |ui| {
                ui.label(msg);
            });
        }
        ui.add_space(space::S3);
        match &self.doc {
            None => return open_models,
            Some(Err(e)) => {
                widgets::callout(ui, Tone::Bad, |ui| {
                    ui.label(format!("The paper could not be read: {e}"));
                });
                return open_models;
            }
            Some(Ok(doc)) => {
                if !doc.has_body_text() {
                    widgets::callout(ui, Tone::Warn, |ui| {
                        ui.label("PubTator holds only this paper's title and abstract, which state a direction and almost never a magnitude. Few or no statements is a fact about the text available, not about the paper.");
                    });
                    ui.add_space(space::S2);
                }
            }
        }
        ui.label(muted(format!(
            "{} candidate statement(s): sentences outside methods and references that state a magnitude and name a chemical and a gene.",
            self.statements.len()
        )));
        let mut read = None;
        let mut verdicts = Vec::new();
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, s) in self.statements.iter().enumerate() {
                    ui.add_space(space::S2);
                    card(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            badge(ui, &s.section, Tone::Neutral);
                            ui.label(mono(format!("{} · {}", s.chemical, s.gene)));
                        });
                        ui.label(s.sentence.as_str());
                        match self.readings.get(&i) {
                            None => {
                                let can = reader.is_some() && signed_in;
                                let label = match reader {
                                    Some(r) => format!("Read with {}", r.model),
                                    None => "Read".into(),
                                };
                                if widgets::secondary(ui, can, &label)
                                    .on_hover_text(
                                        "Put this sentence to the model and check its answer",
                                    )
                                    .clicked()
                                {
                                    read = Some(i);
                                }
                            }
                            Some(Reading::Pending(r, _)) => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(muted(format!("{r} is reading…")));
                                });
                            }
                            Some(Reading::Done(r, result)) => {
                                outcome(ui, r, result);
                                if result.is_ok() {
                                    let note = self.notes.entry(i).or_default();
                                    ui.add(
                                        TextEdit::singleline(note)
                                            .hint_text("note (optional)")
                                            .desired_width(f32::INFINITY),
                                    )
                                    .on_hover_text(
                                        "Why you agree or disagree, for whoever reads the review",
                                    );
                                    ui.horizontal(|ui| {
                                        if widgets::secondary(ui, true, "Agree")
                                            .on_hover_text(
                                                "Record that every field of this reading is right",
                                            )
                                            .clicked()
                                        {
                                            verdicts.push((i, Verdict::Agree));
                                        }
                                        if widgets::secondary(ui, true, "Disagree")
                                            .on_hover_text(
                                                "Record that something in this reading is wrong",
                                            )
                                            .clicked()
                                        {
                                            verdicts.push((i, Verdict::Disagree));
                                        }
                                        crate::help::button(ui, crate::help::Help::ReviewVerdict);
                                    });
                                }
                            }
                        }
                    });
                }
                if !self.reviews.is_empty() {
                    ui.add_space(space::S4);
                    section(ui, "Reviews of this paper");
                    for r in &self.reviews {
                        ui.label(mono(format!(
                            "{} · {} · {} · {:?}: {}{}",
                            r.recorded_at.format("%Y-%m-%d %H:%M UTC"),
                            r.reader,
                            format_args!("{} on {}", r.chemical, r.gene),
                            r.verdict,
                            r.outcome,
                            if r.note.is_empty() {
                                String::new()
                            } else {
                                format!(" (note: {})", r.note)
                            }
                        )));
                    }
                }
            });
        if let (Some(i), Some(r)) = (read, reader) {
            self.read(i, ws, r.clone(), &ctx);
        }
        for (i, v) in verdicts {
            self.record(i, v, ws);
        }
        open_models
    }
}

fn outcome(ui: &mut Ui, reader: &ReaderModel, result: &ReadResult) {
    match result {
        Err(e) => {
            widgets::callout(ui, Tone::Bad, |ui| {
                ui.label(format!("{reader} could not read this: {e}"));
            });
        }
        Ok(ExtractionOutcome::Verified(r)) => {
            ui.horizontal_wrapped(|ui| {
                badge(ui, "verified", Tone::Good);
                ui.label(muted(format!("{reader}; the quote is in the article")));
            });
            kv(ui, "Agent", RichText::new(&r.agent));
            kv(
                ui,
                "Measured",
                RichText::new(format!("{} ({})", r.measured_entity, r.measurand.label())),
            );
            kv(
                ui,
                "Change",
                mono(format!("{:.2}-fold, {:?}", r.fold_change, r.direction)),
            );
            kv(ui, "System", RichText::new(&r.system));
            kv(ui, "Condition", RichText::new(r.condition.to_string()));
            kv(ui, "Quote", mono(r.quote.clone()));
        }
        Ok(ExtractionOutcome::NoEffectSize { reason }) => {
            ui.horizontal_wrapped(|ui| {
                badge(ui, "no effect size", Tone::Neutral);
                ui.label(muted(format!("{reader}: {reason}")));
            });
        }
        Ok(ExtractionOutcome::Rejected { rejection }) => {
            ui.horizontal_wrapped(|ui| {
                badge(ui, "refused", Tone::Warn);
                ui.label(muted(format!(
                    "{reader} proposed a reading and verification refused it: {}{}",
                    rejection.label(),
                    if rejection.checked_against_the_article() {
                        " (checked against the article)"
                    } else {
                        " (the model's own word)"
                    }
                )));
            });
        }
    }
}

/// A paper's annotated full text from PubTator, through the cache.
async fn fetch(cache: std::path::PathBuf, pmid: u32) -> Result<BiocDocument, String> {
    use dr_core::provenance::DbSource;
    use dr_sources::cache::CacheKey;
    let fetcher = dr_sources::Fetcher::new(dr_sources::cache::Cache::new(cache))
        .map_err(|e| e.to_string())?;
    let p = dr_core::Pmid::new(pmid).map_err(|e| e.to_string())?;
    let url = dr_sources::pubtator::urls::export_biocjson(&[p], true);
    let resp = fetcher
        .get(&CacheKey::today(DbSource::PubTator, &url))
        .await
        .map_err(|e| format!("fetching PMID {pmid}: {e}"))?;
    dr_sources::bioc::parse_biocjson(&resp.body)
        .map_err(|e| format!("parsing PMID {pmid}: {e}"))?
        .into_iter()
        .find(|d| d.pmid.get() == pmid)
        .ok_or_else(|| format!("PubTator returned no document for PMID {pmid}"))
}
