//! A run opened from the history panel: its report, read back from the
//! store, in tabs. Read-only -- nothing here can change a stored run.
//!
//! The drawing functions take a [`CaseView`] so the wizard's results step
//! shows a fresh run exactly as the inspector will show it later.

use crate::history::{Inputs, RunSummary, arm_label};
use crate::theme::{Palette, space};
use crate::widgets::{self, Tone, badge, card, kv, mono, muted, section, slot_row, title};
use dr_bench::metrics::{AbstentionStage, DrugCounts, SlotTally};
use dr_core::markup::without_tags;
use dr_core::outcome::{
    DoseBasis, EvidenceClass, OutcomeList, OutcomeRecord, RecordDetail, SafetyLabel, TissueLabel,
};
use dr_core::screen::Shortlist;
use dr_layer1::{Layer1Report, Layer1Verdict, TopRank};
use dr_layer3::{Layer3Report, VerifiedCandidate, WithheldCandidate};
use dr_store::{EvidenceStore, RunId};
use egui::{CollapsingHeader, RichText, ScrollArea, Ui};
use std::path::Path;

/// One case's reports, parsed.
#[derive(Debug, Clone)]
pub struct CaseView {
    pub report: Layer3Report,
    pub layer1: Option<Layer1Report>,
    pub abstention: Option<AbstentionStage>,
}

impl CaseView {
    pub fn new(report: Layer3Report, layer1: Option<Layer1Report>) -> Self {
        let abstention = report
            .emitted_candidates
            .is_empty()
            .then(|| dr_bench::classify_abstention(&report));
        Self {
            report,
            layer1,
            abstention,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Summary,
    Candidates,
    Literature,
    Layer1,
    Experiments,
    Inputs,
    Raw,
}

impl Tab {
    const ALL: [Tab; 7] = [
        Tab::Summary,
        Tab::Candidates,
        Tab::Literature,
        Tab::Layer1,
        Tab::Experiments,
        Tab::Inputs,
        Tab::Raw,
    ];
    /// What the tab shows, for its tooltip.
    fn tip(self) -> &'static str {
        match self {
            Tab::Summary => "The verdict and why",
            Tab::Candidates => "Every drug considered, and which evidence slots each filled",
            Tab::Literature => {
                "What papers on the gene report, and the drugs they say improved a model of the disease"
            }
            Tab::Layer1 => "How the paralogs ranked, and whether the order is decided",
            Tab::Experiments => "The lab screen that would change the answer",
            Tab::Inputs => "What this run was given",
            Tab::Raw => "The report exactly as recorded",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Tab::Summary => "Summary",
            Tab::Candidates => "Candidates",
            Tab::Literature => "Literature",
            Tab::Layer1 => "Layer 1",
            Tab::Experiments => "Proposed experiment",
            Tab::Inputs => "Inputs",
            Tab::Raw => "Raw report",
        }
    }
}

/// What the inspector asks the app to do.
#[derive(Debug, Clone, PartialEq)]
pub enum InspectAction {
    CompareWith(RunId),
    RunAgain,
    Export {
        case_report_id: i64,
    },
    /// Open this survey on the Literature screen.
    OpenSurvey(String),
}

pub struct Inspector {
    pub run: RunSummary,
    pub case_index: usize,
    view: Option<Result<CaseView, String>>,
    /// The stored report as JSON, kept unmasked; [`masked_case`] is applied
    /// when it is drawn.
    raw: Option<serde_json::Value>,
    /// Whether the Raw tab shows the case's patient fields.
    pub reveal: bool,
    pub tab: Tab,
    filter: String,
    eligible_only: bool,
}

impl Inspector {
    /// The name of the paper list this run made, when it read the
    /// literature and its report is loaded.
    pub fn survey(&self) -> Option<&str> {
        match &self.view.as_ref()?.as_ref().ok()?.report.literature {
            dr_core::disease_model::LiteratureEvidence::Ran(lit) => Some(lit.survey.as_str()),
            _ => None,
        }
    }

    pub fn open(run: RunSummary, store: &Path) -> Self {
        let mut me = Self {
            run,
            case_index: 0,
            view: None,
            raw: None,
            reveal: false,
            tab: Tab::Summary,
            filter: String::new(),
            eligible_only: false,
        };
        me.load(store);
        me
    }

    /// For a run the wizard has just finished: the reports are in hand.
    pub fn with_view(run: RunSummary, view: CaseView) -> Self {
        let raw = serde_json::to_value(&view.report).ok();
        Self {
            run,
            case_index: 0,
            view: Some(Ok(view)),
            raw,
            reveal: false,
            tab: Tab::Summary,
            filter: String::new(),
            eligible_only: false,
        }
    }

    pub fn view(&self) -> Option<&CaseView> {
        self.view.as_ref().and_then(|v| v.as_ref().ok())
    }

    /// Show the `i`th case of a run of several, as the case picker does.
    pub fn select_case(&mut self, i: usize, store: &Path) {
        if i < self.run.cases.len() && i != self.case_index {
            self.case_index = i;
            self.load(store);
        }
    }

    fn load(&mut self, store: &Path) {
        let Some(case) = self.run.cases.get(self.case_index) else {
            self.view = Some(Err("This run recorded no case.".into()));
            return;
        };
        if !case.ran {
            self.view = Some(Err(format!(
                "This case failed and produced no report: {}",
                case.error
                    .clone()
                    .unwrap_or_else(|| "no error was recorded".into())
            )));
            return;
        }
        let id = case.case_report_id;
        let loaded = crate::bg::block_on(async {
            let store = EvidenceStore::open_existing(store)
                .await
                .map_err(|e| e.to_string())?;
            let report = store.report_json(id).await.map_err(|e| e.to_string())?;
            let layer1 = store.layer1_json(id).await.map_err(|e| e.to_string())?;
            Ok::<_, String>((report, layer1))
        });
        self.view = Some(loaded.and_then(|(report, layer1)| {
            let json = report.ok_or("The stored row has no report body.")?;
            self.raw = serde_json::from_str::<serde_json::Value>(&json).ok();
            let report: Layer3Report = serde_json::from_str(&json)
                .map_err(|e| format!("This build cannot read the stored report: {e}"))?;
            // A Layer 1 report this build cannot read is shown as not
            // available, with the reason, rather than dropped silently.
            let layer1 = layer1.and_then(|j| serde_json::from_str(&j).ok());
            Ok(CaseView::new(report, layer1))
        }));
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        store: &Path,
        others: &[RunSummary],
    ) -> Option<InspectAction> {
        let mut action = None;
        let p = Palette::current(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            widgets::headline(ui, &self.run.title());
            badge(
                ui,
                self.run.arm_label(),
                if self.run.held_its_own_answer() {
                    Tone::Warn
                } else {
                    Tone::Neutral
                },
            );
            let v = self.run.verdict();
            badge(ui, v.label(), v.tone());
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(muted(format!("Run {} · started", self.run.row.run_id)));
            ui.label(mono(
                self.run
                    .started()
                    .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_else(|| self.run.row.started_at.clone()),
            ));
            ui.label(muted("· cache"));
            ui.label(mono(self.run.row.cache_date.clone()));
        });
        ui.add_space(space::S2);
        ui.horizontal_wrapped(|ui| {
            let candidates: Vec<&RunSummary> = others
                .iter()
                .filter(|o| o.row.run_id != self.run.row.run_id)
                .collect();
            egui::ComboBox::from_id_salt("compare-with")
                .selected_text("Compare with…")
                .width(220.0)
                .show_ui(ui, |ui| {
                    if candidates.is_empty() {
                        ui.label(muted("No other run to compare with."));
                    }
                    for o in candidates {
                        let label = format!(
                            "{} · {} · {} {}",
                            o.title(),
                            o.arm_label(),
                            o.row.cache_date,
                            o.time()
                        );
                        if ui.selectable_label(false, label).clicked() {
                            action = Some(InspectAction::CompareWith(o.id()));
                        }
                    }
                })
                .response
                .on_hover_text("Choose another run to compare this one with");
            // A run that read papers can be repeated here only if it read
            // through a signed-in tool; an API reader is the command line's.
            let api_reader = |s: &dr_run::InputSpec| {
                s.reader()
                    .is_some_and(|r| r.provider.cli_binary().is_none())
            };
            let can_repeat = matches!(&self.run.inputs, Inputs::Recorded(s) if !api_reader(s))
                && self.run.cases.len() == 1
                && self.view().is_some();
            let why = match &self.run.inputs {
                Inputs::NotRecorded => {
                    "This run's inputs were not recorded (written before store schema 3)."
                        .to_string()
                }
                Inputs::Unreadable(e) => format!("This run's inputs cannot be read: {e}"),
                Inputs::Recorded(s) if api_reader(s) => {
                    "This run read papers with an API key, which only the command line uses.".into()
                }
                _ if self.run.cases.len() != 1 => {
                    "Only a single-case run can be repeated here.".into()
                }
                _ => String::new(),
            };
            let r = widgets::secondary(ui, can_repeat, "Run again with these inputs")
                .on_hover_text("Set up a new run with this run's case and inputs");
            if r.clicked() {
                action = Some(InspectAction::RunAgain);
            }
            if !can_repeat && !why.is_empty() {
                r.on_disabled_hover_text(why);
            }
            if let Some(case) = self.run.cases.get(self.case_index).filter(|c| c.ran)
                && widgets::secondary(ui, true, "Export…")
                    .on_hover_text("Save this case's candidates as a CSV file")
                    .clicked()
            {
                action = Some(InspectAction::Export {
                    case_report_id: case.case_report_id,
                });
            }
        });
        if self.run.cases.len() > 1 {
            ui.add_space(space::S2);
            let mut chosen = self.case_index;
            egui::ComboBox::from_id_salt("case-in-run")
                .selected_text(case_label(&self.run, self.case_index))
                .width(320.0)
                .show_ui(ui, |ui| {
                    for i in 0..self.run.cases.len() {
                        ui.selectable_value(&mut chosen, i, case_label(&self.run, i));
                    }
                })
                .response
                .on_hover_text("Which case of this run to show");
            self.select_case(chosen, store);
        }
        ui.add_space(space::S3);
        ui.horizontal_wrapped(|ui| {
            for t in Tab::ALL {
                let selected = self.tab == t;
                let text = RichText::new(t.label())
                    .family(crate::theme::sans_medium())
                    .color(if selected { p.fg } else { p.fg_muted });
                if ui
                    .selectable_label(selected, text)
                    .on_hover_text(t.tip())
                    .clicked()
                {
                    self.tab = t;
                }
            }
        });
        ui.separator();
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.tab {
                Tab::Inputs => inputs_tab(ui, &self.run),
                Tab::Raw => match &self.raw {
                    Some(raw) => {
                        ui.checkbox(&mut self.reveal, "Show patient details")
                            .on_hover_text("Show this patient's details instead of masking them");
                        let shown = if self.reveal {
                            raw.clone()
                        } else {
                            masked_case(raw)
                        };
                        let pretty = serde_json::to_string_pretty(&shown).unwrap_or_default();
                        let mut text = pretty.as_str();
                        ui.add(
                            egui::TextEdit::multiline(&mut text)
                                .code_editor()
                                .desired_width(f32::INFINITY),
                        );
                    }
                    None => {
                        ui.label(muted("No report body to show."));
                    }
                },
                tab => match &self.view {
                    None => {
                        ui.spinner();
                    }
                    Some(Err(e)) => widgets::callout(ui, Tone::Bad, |ui| {
                        ui.label(e.as_str());
                    }),
                    Some(Ok(view)) => match tab {
                        Tab::Summary => summary(ui, view),
                        Tab::Candidates => {
                            candidates(ui, view, &mut self.filter, &mut self.eligible_only)
                        }
                        Tab::Literature => {
                            if let Some(survey) = literature(ui, &view.report) {
                                action = Some(InspectAction::OpenSurvey(survey));
                            }
                        }
                        Tab::Layer1 => layer1(ui, view.layer1.as_ref()),
                        Tab::Experiments => experiments(ui, &view.report),
                        Tab::Inputs | Tab::Raw => unreachable!("handled above"),
                    },
                },
            });
        action
    }
}

/// The case fields the wizard masks, as `CaseInput` serializes them.
pub const PATIENT_FIELDS: [&str; 6] = [
    "variant_hgvs",
    "sex",
    "age_at_onset",
    "phenotypes_hpo",
    "prior_treatments",
    "current_medications_rxnorm",
];

/// A report with the case's patient fields replaced by `•••`, so the raw
/// view masks what the case step masks. Present-but-empty fields stay as
/// they are, because an empty list says nothing about the person.
pub fn masked_case(report: &serde_json::Value) -> serde_json::Value {
    let mut out = report.clone();
    if let Some(case) = out.get_mut("case").and_then(|c| c.as_object_mut()) {
        for key in PATIENT_FIELDS {
            if let Some(v) = case.get_mut(key) {
                let hidden = match v {
                    serde_json::Value::Null => continue,
                    serde_json::Value::Array(a) if a.is_empty() => continue,
                    serde_json::Value::Array(a) => format!("••• ({} entries)", a.len()),
                    _ => "•••".to_string(),
                };
                *v = serde_json::Value::String(hidden);
            }
        }
    }
    out
}

fn case_label(run: &RunSummary, i: usize) -> String {
    let c = &run.cases[i];
    let mut s = match &c.entry_id {
        Some(e) => format!("{e} · {}", c.case_id),
        None => c.case_id.clone(),
    };
    if !c.ran {
        s.push_str(" · failed");
    } else if let Some(n) = c.emitted.filter(|n| *n > 0) {
        s.push_str(&format!(" · emitted {n}"));
    }
    s
}

/// The verdict in plain words, with the evidence count behind it.
pub fn summary(ui: &mut Ui, view: &CaseView) {
    let r = &view.report;
    // The result first, in sentences, before any count. A reader who stops
    // after the first card has still been told the answer.
    let plain = r.outcomes.plain();
    if let Some(p) = &plain {
        widgets::callout(
            ui,
            if p.anything_found {
                Tone::Good
            } else {
                Tone::Neutral
            },
            |ui| {
                title(ui, p.result.clone());
                ui.add_space(space::S2);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("What next:").strong());
                    ui.label(p.next.clone());
                });
            },
        );
        ui.add_space(space::S3);
    }
    let sorted = plain.is_some();
    if sorted {
        card(ui, |ui| outcome_counts(ui, view));
        ui.add_space(space::S3);
        for list in [OutcomeList::Reachable, OutcomeList::DeliveryGap] {
            for rec in r.outcomes.in_list(list) {
                card(ui, |ui| outcome_row(ui, r, rec));
                ui.add_space(space::S2);
            }
        }
    }
    if !sorted || view.abstention.is_some() {
        card(ui, |ui| {
            if sorted {
                ui.horizontal(|ui| {
                    section(ui, "The four checks behind the groups");
                    crate::help::button(ui, crate::help::Help::FourSlotCheck);
                });
            } else {
                section(ui, "Verdict");
            }
            match &view.abstention {
                None => {
                    title(
                        ui,
                        format!(
                            "{} candidate(s) emitted · {} withheld",
                            r.emitted_candidates.len(),
                            r.withheld_candidates.len()
                        ),
                    );
                    ui.label(muted(
                        "An emitted candidate has all four slots filled, each with a source, and is an approved drug.",
                    ));
                }
                Some(stage) => abstention(ui, stage),
            }
        });
        ui.add_space(space::S3);
    }
    card(ui, |ui| {
        section(ui, "Case");
        kv(ui, "Disease", r.case.disease_name.clone());
        kv(
            ui,
            "Disease gene",
            mono(format!(
                "{} · {}",
                r.disease_gene.symbol(),
                r.disease_gene.accession()
            )),
        );
        kv(
            ui,
            "Target tissues",
            if r.case.target_tissues.is_empty() {
                "none named".to_string()
            } else {
                r.case.target_tissues.join(", ")
            },
        );
        kv(
            ui,
            "Layer 1 targets",
            format!(
                "{} ranked, {} examined",
                r.layer1_targets, r.targets_examined
            ),
        );
        if r.hazard_keywords.is_empty() {
            kv(
                ui,
                "Hazard keywords",
                "none could be derived, so Slot 4 fails closed",
            );
        } else {
            kv(ui, "Hazard keywords", r.hazard_keywords.join(", "));
        }
    });
    if !sorted {
        for v in &r.emitted_candidates {
            emitted(ui, v);
            ui.add_space(space::S2);
        }
        if !r.proposed_screens.is_empty() && view.abstention.is_some() {
            ui.add_space(space::S3);
            widgets::callout(ui, Tone::Accent, |ui| {
                ui.label(format!(
                    "Nothing is reachable yet, so the result is the experiment that would decide it: {} proposed screen(s), in the Proposed experiment tab.",
                    r.proposed_screens.len()
                ));
            });
        }
    }
}

/// The four groups as counts, each with its own "?" (`D-100`).
///
/// Pairings and distinct drugs are both shown, because the count a reader
/// cares about is drugs and the count the lists are over is pairings, and
/// quoting one as the other is this project's oldest reporting error.
fn outcome_counts(ui: &mut Ui, view: &CaseView) {
    let r = &view.report;
    let Some(counts) = r.outcomes.counts() else {
        return;
    };
    let total: usize = counts.iter().sum();
    ui.horizontal(|ui| {
        section(ui, "What the run found");
        crate::help::button(ui, crate::help::Help::WhatTheRunFound);
    });
    egui::Grid::new(ui.next_auto_id())
        .num_columns(4)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for (list, n) in OutcomeList::ALL.iter().zip(counts) {
                badge(ui, list.plain_label(), list_tone(*list));
                ui.label(mono(format!("{n} of {total}")));
                let drugs = distinct_drugs(&r.outcomes.in_list(*list));
                ui.label(muted(if drugs == 1 {
                    "1 approved drug".to_string()
                } else {
                    format!("{drugs} approved drugs")
                }));
                crate::help::button(ui, crate::help::Help::for_list(*list));
                ui.end_row();
            }
        });
    ui.add_space(space::S2);
    ui.label(muted(format!(
        "A count is of pairings of one compound with one gene, so one drug can appear more than once and in more than one group. {}",
        dr_core::outcome::NOT_SORTED_HERE
    )));

    let unresolved = r.outcomes.in_list(OutcomeList::Unresolved);
    if !unresolved.is_empty() {
        ui.add_space(space::S3);
        ui.horizontal(|ui| {
            section(ui, "What is missing");
            crate::help::button(ui, crate::help::Help::MissingMeasurement);
        });
        let mut missing: Vec<(String, usize, usize)> = Vec::new();
        for rec in &unresolved {
            let what = rec
                .outcome
                .missing
                .clone()
                .unwrap_or_else(|| "not stated".into());
            let approved = usize::from(rec.outcome.labels.approved_drug);
            match missing.iter_mut().find(|(m, _, _)| *m == what) {
                Some(row) => {
                    row.1 += 1;
                    row.2 += approved;
                }
                None => missing.push((what, 1, approved)),
            }
        }
        missing.sort_by_key(|row| std::cmp::Reverse(row.1));
        for (what, n, approved) in missing {
            kv(
                ui,
                &format!("{n} pairing(s), {approved} naming an approved drug"),
                capitalised(&what),
            );
        }
    }

    if counts[0] == 0 {
        ui.add_space(space::S2);
        widgets::callout(ui, Tone::Neutral, |ui| {
            ui.label("Nothing can reach the first group from the console: deciding it needs the drug's own label read for the blood level an approved dose produces, and only `dr layer3 run` does that. A run recorded with it shows what it found.");
        });
    }
    if !r.proposed_screens.is_empty() && counts[0] == 0 {
        ui.add_space(space::S2);
        widgets::callout(ui, Tone::Accent, |ui| {
            ui.label(format!(
                "Nothing is worth trying yet, so the result is the experiment that would decide it: {} proposed screen(s), in the Proposed experiment tab.",
                r.proposed_screens.len()
            ));
        });
    }
}

/// How many distinct approved drugs a set of records names.
fn distinct_drugs(records: &[&OutcomeRecord]) -> usize {
    let mut keys: Vec<String> = records
        .iter()
        .filter(|r| r.outcome.labels.approved_drug)
        .map(|r| r.compound.identity_key())
        .collect();
    keys.sort();
    keys.dedup();
    keys.len()
}

fn list_tone(list: OutcomeList) -> Tone {
    match list {
        OutcomeList::Reachable => Tone::Good,
        OutcomeList::DeliveryGap => Tone::Accent,
        OutcomeList::Unresolved => Tone::Warn,
        OutcomeList::Rejected => Tone::Bad,
    }
}

/// One sorted record: what it is, its amounts, what is missing, and every
/// label. The labels are on the row and not behind "details", because they
/// say how far the record can be trusted.
fn outcome_row(ui: &mut Ui, r: &Layer3Report, rec: &OutcomeRecord) {
    let o = &rec.outcome;
    let l = &o.labels;
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!(
                "{} on {}",
                rec.compound.name(),
                rec.target.symbol()
            ))
            .family(crate::theme::sans_medium()),
        );
        badge(ui, o.list.plain_label(), list_tone(o.list));
        if l.approved_drug {
            badge(ui, "approved drug", Tone::Good);
        } else {
            badge(ui, "not an approved drug", Tone::Bad);
        }
        match l.safety {
            SafetyLabel::Passed => badge(ui, "safety check passed", Tone::Good),
            SafetyLabel::Flagged { .. } => badge(ui, "safety flag", Tone::Bad),
            SafetyLabel::NotChecked => badge(ui, "safety not checked", Tone::Warn),
        };
        match l.evidence_class {
            EvidenceClass::Measured => badge(ui, "measured", Tone::Good),
            EvidenceClass::Predicted => badge(ui, "predicted, not measured", Tone::Warn),
            EvidenceClass::None => badge(ui, "no amount", Tone::Neutral),
        };
        badge(
            ui,
            l.tissue.label(),
            match l.tissue {
                TissueLabel::Matched => Tone::Good,
                TissueLabel::None => Tone::Neutral,
                _ => Tone::Warn,
            },
        );
        badge(
            ui,
            l.dose_basis.label(),
            if l.dose_basis == DoseBasis::ApprovedHuman {
                Tone::Good
            } else {
                Tone::Warn
            },
        );
        crate::help::button(ui, crate::help::Help::RecordLabels);
    });
    for caution in l.cautions() {
        ui.horizontal_wrapped(|ui| {
            badge(ui, "caution", Tone::Bad);
            ui.label(caution);
        });
    }
    if let Some(a) = &o.amounts {
        let mut line = format!("{:.2}x", a.fold_change);
        match (
            a.baseline_level,
            a.resulting_level,
            a.reference_level,
            a.units,
        ) {
            (Some(b), Some(res), Some(reference), Some(u)) => {
                line.push_str(&format!(
                    " · {b:.2} to {res:.2} {u}, against {reference:.2} for the disease gene · levels from {}",
                    a.levels_source.as_deref().unwrap_or("a source not recorded")
                ));
            }
            _ => line.push_str(" · levels not known"),
        }
        ui.label(mono(line));
        if let Some(sentence) = a.reach_sentence(l.levels_context) {
            ui.label(capitalised(&format!("{sentence}.")));
        }
    }
    ui.label(muted(format!(
        "{}{}",
        capitalised(&o.reason),
        o.gap
            .map(|g| format!(" (gap: {})", g.label()))
            .unwrap_or_default()
    )));
    if let Some(missing) = &o.missing {
        ui.label(format!("Missing: {missing}."));
    }
    ui.label(muted(format!(
        "{} · found by {}",
        l.all().join(" · "),
        rec.source_engine
    )));
    let index = r
        .outcomes
        .records()
        .unwrap_or_default()
        .iter()
        .position(|x| std::ptr::eq(x, rec));
    CollapsingHeader::new(muted("details"))
        .id_salt(("outcome", index, rec.compound.name(), rec.target.symbol()))
        .show(ui, |ui| match rec.detail {
            RecordDetail::Emitted { index } => match r.emitted_candidates.get(index) {
                Some(v) => emitted(ui, v),
                None => {
                    ui.label(muted("The four-slot record is not in this report."));
                }
            },
            RecordDetail::Withheld { index } => match r.withheld_candidates.get(index) {
                Some(w) => {
                    ui.horizontal_wrapped(|ui| {
                        slot_row(ui, &w.slots);
                        ui.label(muted("1 target · 2 effect · 3 tissue · 4 safety"));
                    });
                    withheld_details(ui, w);
                }
                None => {
                    ui.label(muted("The four-slot record is not in this report."));
                }
            },
            RecordDetail::NotCarried => {
                ui.label(muted(
                    "No separate four-slot record: this pair already has one from other evidence.",
                ));
            }
        });
}

/// The Candidates tab over the four lists.
fn outcome_candidates(
    ui: &mut Ui,
    r: &Layer3Report,
    filter: &mut String,
    approved_only: &mut bool,
) {
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(filter)
                .hint_text("filter by compound or target")
                .desired_width(240.0),
        )
        .on_hover_text("Show only records naming this compound or target");
        ui.checkbox(approved_only, "Approved drugs only")
            .on_hover_text("Hide compounds that are not approved drugs");
    });
    ui.horizontal(|ui| {
        ui.label(muted(
            "Every pairing of a compound with a gene is in exactly one group. 'Worth trying next' is read highest reach score first; the others, largest change first. Neither order is a ranking of merit: read the labels on each row.",
        ));
        crate::help::button(ui, crate::help::Help::RecordLabels);
    });
    if r.outcomes
        .records()
        .unwrap_or_default()
        .iter()
        .any(|rec| rec.outcome.labels.safety.is_passed())
    {
        ui.label(muted(dr_core::outcome::SAFETY_PASS_SCOPE));
    }
    let f = filter.to_lowercase();
    for list in OutcomeList::ALL {
        let all = r.outcomes.in_list(list);
        let shown: Vec<&OutcomeRecord> = all
            .iter()
            .copied()
            .filter(|rec| {
                (!*approved_only || rec.outcome.labels.approved_drug)
                    && (f.is_empty()
                        || rec.compound.name().to_lowercase().contains(&f)
                        || rec.target.symbol().to_lowercase().contains(&f))
            })
            .collect();
        ui.add_space(space::S3);
        ui.horizontal(|ui| {
            section(
                ui,
                &format!(
                    "{} · {} pairing(s), {} naming an approved drug",
                    capitalised(list.plain_label()),
                    all.len(),
                    all.iter()
                        .filter(|x| x.outcome.labels.approved_drug)
                        .count()
                ),
            );
            crate::help::button(ui, crate::help::Help::for_list(list));
        });
        ui.label(muted(list.plain_meaning()));
        ui.label(muted(format!("Next: {}.", list.next_step())));
        for rec in shown {
            ui.add_space(space::S2);
            outcome_row(ui, r, rec);
        }
    }
}

fn abstention(ui: &mut Ui, stage: &AbstentionStage) {
    match stage {
        AbstentionStage::NoTarget => {
            title(ui, "Abstained: no target");
            ui.label("Layer 1 ranked no target. The variant gate blocked it, or no paralog survived scoring.");
        }
        AbstentionStage::NoCompound { targets_examined } => {
            title(ui, "Abstained: no compound");
            ui.label(format!(
                "{targets_examined} target(s) were believed in, but no engine proposed a single compound."
            ));
        }
        AbstentionStage::AllWithheld {
            considered,
            eligible,
            drugs,
            eligible_slots,
            hazard_keywords_missing,
            ..
        } => {
            title(ui, "Abstained: every candidate was withheld");
            let (cd, ed) = match drugs {
                DrugCounts::Counted {
                    considered,
                    eligible,
                } => (
                    format!("{considered} distinct drug(s)"),
                    format!("{eligible} distinct drug(s)"),
                ),
                DrugCounts::NotCarried => (
                    "a drug count this report does not carry".to_string(),
                    "a drug count this report does not carry".to_string(),
                ),
            };
            ui.label(format!(
                "{considered} candidate record(s) over {cd} were considered. {} were not approved drugs and were never eligible. That leaves {eligible} record(s) over {ed} eligible.",
                stage.not_approved()
            ));
            ui.add_space(space::S2);
            section(
                ui,
                &format!("What blocked the {eligible} eligible record(s)"),
            );
            tally(ui, eligible_slots);
            if *hazard_keywords_missing {
                widgets::callout(ui, Tone::Warn, |ui| {
                    ui.label("No hazard keyword could be derived for this disease, so Slot 4 could not be evaluated for any compound. This abstention reflects our keyword table, not the evidence (OQ-6).");
                });
            }
        }
    }
}

/// Unfilled and failed per slot, both always shown (`D-035`).
pub fn tally(ui: &mut Ui, t: &SlotTally) {
    egui::Grid::new(ui.next_auto_id())
        .num_columns(3)
        .spacing([16.0, 4.0])
        .show(ui, |ui| {
            ui.label(muted("Slot"));
            ui.label(muted("Unfilled"));
            ui.label(muted("Failed"));
            ui.end_row();
            for (i, (slot, c)) in t.all().iter().enumerate() {
                ui.label(format!("{} · {slot}", i + 1));
                ui.label(mono(format!("{} of {}", c.unfilled, t.population)));
                ui.label(mono(format!("{} of {}", c.failed, t.population)));
                ui.end_row();
            }
        });
}

fn emitted(ui: &mut Ui, v: &VerifiedCandidate) {
    let c = &v.candidate;
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            title(
                ui,
                format!("{} on {}", c.compound().name(), c.target().symbol()),
            );
            badge(ui, "emitted", Tone::Good);
            badge(
                ui,
                format!("risk {:?}", c.safety().risk).to_lowercase(),
                Tone::Neutral,
            );
            if v.rests_on_inference {
                badge(ui, "rests on inference", Tone::Warn);
            }
        });
        ui.label(muted(format!(
            "{} · {}",
            v.source_engine,
            c.compound().status().summary()
        )));
        ui.add_space(space::S2);
        let eff = c.compound_to_target();
        kv(
            ui,
            "1 · Target",
            format!(
                "{} [{}]",
                c.target_justification().statement,
                c.target_justification().provenance.citation()
            ),
        );
        kv(
            ui,
            "2 · Effect",
            format!(
                "{:.2}x {} in {} [{}]",
                eff.fold_change(),
                eff.measurand(),
                eff.context(),
                eff.provenance().citation()
            ),
        );
        kv(
            ui,
            "3 · Tissue",
            format!(
                "{} [{}]",
                c.tissue_context().statement,
                c.tissue_context().provenance.citation()
            ),
        );
        if let dr_core::transfer::TissueBasis::Transferred(t) = c.tissue_basis() {
            widgets::callout(ui, Tone::Warn, |ui| {
                ui.label(format!(
                    "Slot 3 is a transfer, not a measurement in the case's tissue: {}",
                    t.describe()
                ));
            });
        }
        kv(
            ui,
            "4 · Safety",
            if c.safety().direction_check_passed {
                "direction check passed"
            } else {
                "direction check failed"
            },
        );
        flags(ui, &c.safety().flags);
        counter(ui, &v.counter_evidence);
    });
}

fn flags(ui: &mut Ui, flags: &[dr_core::candidate::SafetyFlag]) {
    // Blocking flags first: the ordering is `D-042`'s decision.
    for f in flags.iter().filter(|f| f.blocks()) {
        ui.horizontal_wrapped(|ui| {
            badge(ui, f.kind.label(), Tone::Bad);
            ui.label(without_tags(&f.message));
        });
    }
    for f in flags.iter().filter(|f| !f.blocks()) {
        ui.horizontal_wrapped(|ui| {
            badge(ui, f.kind.label(), Tone::Neutral);
            ui.label(muted(without_tags(&f.message)));
        });
    }
}

fn counter(ui: &mut Ui, ce: &dr_layer3::counter_evidence::CounterEvidenceReport) {
    for item in &ce.items {
        ui.horizontal_wrapped(|ui| {
            badge(
                ui,
                format!("counter-evidence · {:?}", item.severity).to_lowercase(),
                Tone::Warn,
            );
            ui.label(item.summary.as_str());
        });
    }
}

fn candidates(ui: &mut Ui, view: &CaseView, filter: &mut String, eligible_only: &mut bool) {
    let r = &view.report;
    if let dr_core::disease_model::LiteratureEvidence::Ran(lit) = &r.literature
        && !lit.also_named.is_empty()
    {
        let names: Vec<String> = lit
            .also_named
            .iter()
            .map(|m| format!("{} ({})", m.compound, m.papers.join(", ")))
            .collect();
        ui.label(muted(format!(
            "Also named in this run's literature survey: {}. See the Literature tab.",
            names.join("; ")
        )));
        ui.add_space(space::S2);
    }
    if r.outcomes.records().is_some() {
        outcome_candidates(ui, r, filter, eligible_only);
        return;
    }
    widgets::callout(ui, Tone::Neutral, |ui| {
        ui.label("This run was recorded before records were sorted into the four lists, so it is shown as reported and withheld.");
    });
    for v in &r.emitted_candidates {
        emitted(ui, v);
        ui.add_space(space::S2);
    }
    ui.add_space(space::S2);
    let eligible = r
        .withheld_candidates
        .iter()
        .filter(|w| w.compound_ref.is_emittable())
        .count();
    section(
        ui,
        &format!(
            "Withheld · {} record(s), {eligible} of them approved drugs",
            r.withheld_candidates.len()
        ),
    );
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(filter)
                .hint_text("filter by compound or target")
                .desired_width(240.0),
        )
        .on_hover_text("Show only candidates naming this compound or target");
        ui.checkbox(eligible_only, "Approved drugs only")
            .on_hover_text("Hide compounds that are not approved drugs");
    });
    ui.label(muted("Slots: 1 target · 2 effect · 3 tissue · 4 safety. Green is filled, a dashed outline is unfilled, red ran and failed."));
    ui.add_space(space::S2);
    let f = filter.to_lowercase();
    for w in r.withheld_candidates.iter().filter(|w| {
        (!*eligible_only || w.compound_ref.is_emittable())
            && (f.is_empty()
                || w.compound.to_lowercase().contains(&f)
                || w.target.symbol().to_lowercase().contains(&f))
    }) {
        withheld(ui, w);
    }
}

fn withheld(ui: &mut Ui, w: &WithheldCandidate) {
    ui.horizontal_wrapped(|ui| {
        slot_row(ui, &w.slots);
        ui.label(
            RichText::new(format!("{} on {}", w.compound, w.target.symbol()))
                .family(crate::theme::sans_medium()),
        );
        ui.label(muted(w.source_engine.clone()));
        if !w.compound_ref.is_emittable() {
            badge(ui, "not an approved drug", Tone::Neutral);
        }
    });
    CollapsingHeader::new(muted("details"))
        .id_salt((&w.compound, w.target.symbol(), &w.source_engine))
        .show(ui, |ui| {
            kv(ui, "Identity", w.compound_ref.status().summary());
            withheld_details(ui, w);
        });
}

fn withheld_details(ui: &mut Ui, w: &WithheldCandidate) {
    kv(ui, "Evidence note", w.rationale.clone());
    if let Some(reason) = w.compound_ref.status().rejection_reason() {
        kv(ui, "Not an approved drug", reason);
    }
    kv(ui, "Safety", w.safety_summary());
    flags(ui, w.safety.flags());
    counter(ui, &w.counter_evidence);
    if !w.build_error.is_empty() {
        kv(ui, "Four-slot check", w.build_error.clone());
    }
}

fn layer1(ui: &mut Ui, l1: Option<&Layer1Report>) {
    let Some(l1) = l1 else {
        widgets::callout(ui, Tone::Neutral, |ui| {
            ui.label("This run's Layer 1 report was not recorded. Runs recorded before store schema 3, and benchmark runs, keep only the Layer 3 report.");
        });
        return;
    };
    card(ui, |ui| {
        section(ui, "Weights");
        ui.label(l1.weights.label());
        ui.label(muted("Every score below is a share of this vector. A different vector can change an order with nothing remeasured."));
    });
    ui.add_space(space::S3);
    match &l1.verdict {
        Layer1Verdict::Abstained {
            reason,
            would_change_this,
            ..
        } => card(ui, |ui| {
            title(ui, "Layer 1 abstained");
            ui.label(reason.as_str());
            for w in would_change_this {
                ui.label(format!("• {w}"));
            }
        }),
        Layer1Verdict::Targets { candidates, .. } => {
            card(ui, |ui| {
                section(ui, "Top rank");
                match l1.verdict.top_rank() {
                    TopRank::NoCandidates => {
                        ui.label("No candidates.");
                    }
                    TopRank::Decided { symbol, margin } => {
                        ui.horizontal_wrapped(|ui| {
                            title(ui, symbol);
                            badge(ui, "decided", Tone::Good);
                            ui.label(muted(format!(
                                "its floor clears every rival's ceiling, by at least {margin:.3}"
                            )));
                        });
                    }
                    TopRank::Contested {
                        symbol,
                        contested_by,
                        decided_against,
                    } => {
                        ui.horizontal_wrapped(|ui| {
                            title(ui, symbol);
                            badge(ui, format!("decided vs {decided_against}"), Tone::Good);
                            badge(
                                ui,
                                format!("contested by {}", contested_by.join(", ")),
                                Tone::Warn,
                            );
                        });
                        ui.label(muted("An order is a finding only when the higher floor clears the lower ceiling. These intervals overlap, so first place is not decided against them."));
                    }
                }
            });
            ui.add_space(space::S3);
            egui::Grid::new("layer1-ranking")
                .striped(true)
                .num_columns(5)
                .spacing([18.0, 6.0])
                .show(ui, |ui| {
                    for h in [
                        "#",
                        "Target",
                        "Composite interval",
                        "Point (an assumption)",
                        "Scored",
                    ] {
                        ui.label(muted(h));
                    }
                    ui.end_row();
                    for (i, c) in candidates.iter().enumerate() {
                        ui.label(mono(format!("{}", i + 1)));
                        ui.label(mono(c.target.symbol().to_string()));
                        ui.label(mono(format!(
                            "[{:.3}, {:.3}]",
                            c.composite.floor(),
                            c.composite.ceiling()
                        )));
                        ui.label(mono(match c.composite.point_estimate() {
                            Some(p) => format!("{p:.3}"),
                            None => "none".into(),
                        }));
                        ui.label(mono(format!("{} of 7", c.scored_dimensions)));
                        ui.end_row();
                    }
                });
        }
    }
}

/// The proposed screens: when nothing is emitted, these are the result.
fn model_result(ui: &mut Ui, r: &dr_core::disease_model::ModelResult) {
    ui.horizontal_wrapped(|ui| {
        badge(
            ui,
            r.effect.label(),
            match r.effect {
                dr_core::disease_model::Effect::Improved => Tone::Good,
                dr_core::disease_model::Effect::Worsened => Tone::Bad,
                _ => Tone::Neutral,
            },
        );
        ui.label(format!("{} in {}", r.readout, r.system));
        if !r.value.is_empty() {
            ui.label(mono(r.value.clone()));
        }
        if !r.in_a_disease_model {
            badge(ui, "not a model of the disease", Tone::Neutral);
        }
    });
    ui.label(muted(format!(
        "{}; {}; read by {}",
        r.piece, r.checked, r.reader
    )));
}

/// The paper's identifier, as a link to its page at PubMed or PMC when it
/// has one. Clicking opens the default browser.
fn paper_link(ui: &mut Ui, r: &dr_core::disease_model::ModelResult) {
    let url = match (r.pmid, &r.pmcid) {
        (Some(pmid), _) => format!("https://pubmed.ncbi.nlm.nih.gov/{pmid}/"),
        (None, Some(pmcid)) => format!("https://pmc.ncbi.nlm.nih.gov/articles/{pmcid}/"),
        (None, None) => {
            ui.label(r.paper.as_str());
            return;
        }
    };
    ui.hyperlink_to(r.paper.as_str(), url)
        .on_hover_text("Open this paper in your browser");
}

/// Results under a bullet per paper, in the order the papers first appear.
fn results_by_paper<'a>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    results: impl Iterator<Item = &'a dr_core::disease_model::ModelResult>,
) {
    let mut papers: Vec<(&str, Vec<&dr_core::disease_model::ModelResult>)> = Vec::new();
    for r in results {
        match papers.iter_mut().find(|(p, _)| *p == r.paper) {
            Some((_, of_paper)) => of_paper.push(r),
            None => papers.push((&r.paper, vec![r])),
        }
    }
    for (n, (_, of_paper)) in papers.iter().enumerate() {
        ui.add_space(space::S1);
        let first = of_paper[0];
        ui.horizontal(|ui| {
            ui.label(RichText::new("\u{2022}").strong());
            if first.title.is_empty() {
                paper_link(ui, first);
            } else {
                ui.add(egui::Label::new(RichText::new(first.title.as_str()).strong()).truncate())
                    .on_hover_text(first.title.as_str());
            }
        });
        ui.indent((&id, n), |ui| {
            if !first.title.is_empty() {
                paper_link(ui, first);
            }
            for r in of_paper {
                model_result(ui, r);
            }
        });
    }
}

/// One card of leads: each numbered, with its short slots, its papers and
/// its safety flags indented beneath.
fn leads_card(
    ui: &mut Ui,
    heading: &str,
    about: &str,
    leads: &[&dr_core::disease_model::DiseaseModelLead],
) {
    card(ui, |ui| {
        section(ui, heading);
        ui.label(muted(about));
        if leads.is_empty() {
            ui.label("None.");
        }
        for (i, l) in leads.iter().enumerate() {
            ui.add_space(space::S3);
            ui.horizontal_wrapped(|ui| {
                widgets::heading(ui, format!("{}. {}", i + 1, l.compound.name()));
                badge(ui, l.compound.status().summary(), Tone::Neutral);
                badge(ui, format!("{} paper(s)", l.papers().len()), Tone::Neutral);
            });
            ui.indent((heading, "lead", i), |ui| {
                for (slot, state) in l.blocked() {
                    ui.label(without_tags(&format!("{slot}: {}", state.describe())));
                }
                results_by_paper(
                    ui,
                    (heading, "papers", i),
                    l.supporting.iter().chain(&l.other),
                );
                flags(ui, l.safety.flags());
            });
        }
    });
}

/// The run's literature survey and its disease-model route (`D-084`).
/// Returns the survey to open when the person asks for its papers.
pub fn literature(ui: &mut Ui, r: &Layer3Report) -> Option<String> {
    use dr_core::disease_model::{
        LiteratureEvidence, ModelSlot, WHAT_A_RESULT_IS, WHAT_THE_SAFETY_CHECK_COVERS,
    };
    let lit = match &r.literature {
        LiteratureEvidence::NotRun => {
            ui.label(muted(
                "This run made no literature survey. Choose it at the Evidence step of a new run.",
            ));
            return None;
        }
        LiteratureEvidence::Failed { why } => {
            widgets::callout(ui, Tone::Bad, |ui| {
                ui.label(format!(
                    "The survey could not be made, which says nothing about the literature: {why}"
                ));
            });
            return None;
        }
        LiteratureEvidence::Ran(lit) => lit,
    };
    let mut open = None;
    card(ui, |ui| {
        section(ui, "Survey");
        ui.label(format!(
            "{} listed, {} fetched, {} read by a model. Searched {}.",
            lit.papers_listed, lit.papers_fetched, lit.papers_read, lit.searched_on
        ));
        if lit.papers_matching > 0 {
            ui.label(muted(format!(
                "Europe PMC reports {} matching record(s); the other indexes report no total.",
                lit.papers_matching
            )));
        }
        for index in &lit.indexes {
            ui.label(muted(index.as_str()));
        }
        if lit.pair_papers > 0 {
            ui.label(format!(
                "{} more paper(s) are listed because a search for a compound and a target returned them.",
                lit.pair_papers
            ));
        }
        kv(ui, "Replication rule", lit.replication.describe());
        ui.label(muted(WHAT_A_RESULT_IS));
        if lit.papers_read == 0 {
            ui.label(muted(
                "No paper has been read by a model, so no result is listed. That is about what was read, not about the papers.",
            ));
        }
        if let Some(note) = lit.unread_note() {
            ui.label(note);
        }
        if widgets::secondary(ui, true, "Open the papers")
            .on_hover_text("Open this survey on the Literature screen, one page per paper")
            .clicked()
        {
            open = Some(lit.survey.clone());
        }
    });
    ui.add_space(space::S3);
    card(ui, |ui| {
        section(ui, "Emitted on the disease-model route");
        ui.label(muted(
            "Drugs a paper reports improving a model of this disease, with all four of this route's slots filled. Not counted with the paralog route's candidates.",
        ));
        if lit.emitted.is_empty() {
            ui.label("None.");
        }
        for (i, c) in lit.emitted.iter().enumerate() {
            ui.add_space(space::S3);
            ui.horizontal_wrapped(|ui| {
                widgets::heading(ui, format!("{}. {}", i + 1, c.compound().name()));
                badge(ui, c.compound().status().summary(), Tone::Good);
                badge(ui, format!("{} paper(s)", c.papers().len()), Tone::Neutral);
                badge(ui, c.tissue().label(), Tone::Neutral);
            });
            ui.indent(("emitted-on-the-model-route", i), |ui| {
                results_by_paper(
                    ui,
                    ("emitted-papers", i),
                    c.supporting().iter().chain(c.other()),
                );
                flags(ui, &c.safety().flags);
            });
        }
    });
    ui.add_space(space::S3);
    let drugs: Vec<_> = lit.drug_leads().collect();
    let not_drugs: Vec<_> = lit
        .leads
        .iter()
        .filter(|l| l.not_an_approved_drug)
        .collect();
    leads_card(
        ui,
        "Leads that are approved drugs",
        "Not emitted. Each says which of the route's slots is short and why.",
        &drugs,
    );
    ui.add_space(space::S3);
    leads_card(
        ui,
        "Leads that are not approved drugs",
        "Never emitted, whatever the papers report: only an approved drug can be a result.",
        &not_drugs,
    );
    if lit.not_compounds > 0 || !lit.also_named.is_empty() {
        ui.add_space(space::S3);
        card(ui, |ui| {
            section(ui, "Also named");
            if lit.not_compounds > 0 {
                ui.label(format!(
                    "{} intervention(s) named are not compounds and are not listed.",
                    lit.not_compounds
                ));
            }
            for m in &lit.also_named {
                ui.label(format!(
                    "{} is also considered on the paralog route; named in {}",
                    m.compound,
                    m.papers.join(", ")
                ));
            }
        });
    }
    let a_check_passed = lit
        .emitted
        .iter()
        .any(|c| c.safety().direction_check_passed)
        || drugs.iter().any(|l| {
            l.state(ModelSlot::SafetyDirection)
                .is_some_and(|s| s.is_filled())
        });
    if a_check_passed {
        ui.add_space(space::S2);
        ui.label(muted(WHAT_THE_SAFETY_CHECK_COVERS));
    }
    open
}

pub fn experiments(ui: &mut Ui, r: &Layer3Report) {
    if r.proposed_screens.is_empty() {
        ui.label(muted("No screen was proposed for this case."));
        return;
    }
    for ps in &r.proposed_screens {
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                title(ui, format!("Screen for {}", ps.target.symbol()));
                badge(
                    ui,
                    format!("{:?}", ps.direction).to_lowercase(),
                    Tone::Neutral,
                );
                badge(ui, ps.target_class.to_string(), Tone::Neutral);
            });
            let basis = match ps.cell_model.basis {
                Some(t) => format!("chosen by tissue category: {}", t.label()),
                None if ps.cell_model.resolved.is_empty() => {
                    "generic: this case names no tissue the vocabulary resolves".to_string()
                }
                None => "generic: no model for this case's tissues in the table".to_string(),
            };
            kv(
                ui,
                "Cell model",
                format!("{} ({basis})", ps.cell_model.model),
            );
            let rd = &ps.readouts;
            kv(
                ui,
                "Measure",
                format!(
                    "{} · {} [ceiling: {}]",
                    rd.abundance.measurand,
                    rd.abundance.assay,
                    rd.abundance_ceiling()
                ),
            );
            if let Some(f) = &rd.functional {
                kv(
                    ui,
                    "And",
                    format!(
                        "{} · {} [ceiling: {}]",
                        f.measurand,
                        f.assay,
                        f.ceiling(rd.class)
                    ),
                );
            }
            if let Some(why) = rd.why_functional() {
                ui.label(muted(why.to_string()));
            }
            let fills = ps.fills();
            kv(
                ui,
                "A result fills",
                if fills.is_empty() {
                    "no slot: this screen confirms a direction and cannot complete a candidate on its own".to_string()
                } else {
                    fills
                        .iter()
                        .map(|s| s.to_string())
                        .collect::<Vec<_>>()
                        .join("; ")
                },
            );
            if fills.contains(&dr_core::Slot::CompoundToTarget) {
                ui.label(muted("A result fills Slot 2 only if it carries:"));
                for req in dr_core::screen::SLOT2_RESULT_REQUIREMENTS {
                    ui.label(muted(format!("  • {req}")));
                }
            }
            kv(ui, "Rationale", ps.rationale.clone());
            ui.add_space(space::S2);
            match &ps.shortlist {
                Shortlist::NotAssembled => {
                    ui.label(muted("Shortlist not assembled: no compound was resolved for this target. That is not the same as no drug waiting on this screen."));
                }
                Shortlist::Assembled(a) => {
                    section(
                        ui,
                        &format!(
                            "Shortlist · {} approved of {} record(s) · {} unblocked by this screen alone",
                            a.entries.len(),
                            a.considered,
                            a.unblocked_count()
                        ),
                    );
                    if a.not_approved > 0 {
                        let kinds = a
                            .not_approved_by_kind
                            .iter()
                            .map(|(k, n)| format!("{n} {k}"))
                            .collect::<Vec<_>>()
                            .join(", ");
                        ui.label(muted(format!(
                            "{} record(s) did not clear invariant 7 and are not listed ({kinds}).",
                            a.not_approved
                        )));
                    }
                    for e in &a.entries {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(e.compound.to_string())
                                    .family(crate::theme::sans_medium()),
                            );
                            if e.unblocked_by_this_screen {
                                badge(ui, "only this screen missing", Tone::Good);
                            } else if e.blocked_by.is_empty() {
                                badge(ui, "nothing blocking", Tone::Neutral);
                            } else {
                                ui.label(muted(format!(
                                    "blocked by {}",
                                    e.blocked_by
                                        .iter()
                                        .map(|s| s.to_string())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                )));
                            }
                        });
                    }
                    ui.label(muted("Ordered by distance from emission. This is not a rank and not a recommendation."));
                    if a.lists_a_drug_whose_safety_check_passed() {
                        widgets::callout(ui, Tone::Warn, |ui| {
                            ui.label(dr_core::screen::SLOT4_ON_A_SHORTLISTED_DRUG);
                        });
                    }
                }
            }
            for lead in &ps.transfer_leads {
                let why = match lead.decision {
                    dr_core::transfer::TransferDecision::BelowThreshold { threshold } => {
                        format!("below threshold {threshold:.3}")
                    }
                    dr_core::transfer::TransferDecision::ThresholdNotSet => {
                        "no threshold set".to_string()
                    }
                    dr_core::transfer::TransferDecision::Admitted => "admitted".to_string(),
                };
                kv(
                    ui,
                    "Transfer lead",
                    format!(
                        "{} · {} ({why})",
                        lead.compound,
                        lead.transferred.describe()
                    ),
                );
            }
        });
        ui.add_space(space::S3);
    }
}

fn inputs_tab(ui: &mut Ui, run: &RunSummary) {
    card(ui, |ui| {
        section(ui, "Run");
        kv(ui, "Evidence", arm_label(&run.row.arm));
        kv(ui, "Cache date", mono(run.row.cache_date.clone()));
        kv(ui, "Cache folder", mono(run.row.cache_dir.clone()));
        kv(ui, "Version", mono(run.row.dr_version.clone()));
        let weights = serde_json::from_str::<dr_rank::WeightVector>(&run.row.weights)
            .map(|w| w.label())
            .unwrap_or_else(|_| "recorded, in a form this build cannot read".into());
        kv(ui, "Weights", weights);
        match run.row.traffic {
            Some(t) => kv(
                ui,
                "Requests",
                mono(format!(
                    "{} cached · {} live · {} absent · {} failed",
                    t.cached, t.live, t.absent, t.failed
                )),
            ),
            None => kv(ui, "Requests", "not recorded"),
        }
        kv(
            ui,
            "Finished",
            match &run.row.finished_at {
                Some(t) => mono(t.clone()),
                None => mono("no finish time: it stopped, or is still running elsewhere"),
            },
        );
    });
    ui.add_space(space::S3);
    card(ui, |ui| {
        section(ui, "Optional inputs");
        match &run.inputs {
            Inputs::NotRecorded => {
                ui.label("Not recorded. This run was written before store schema 3, so which inputs it loaded is known only from its command line below.");
            }
            Inputs::Unreadable(e) => {
                ui.label(format!("Recorded, but this build cannot read them: {e}"));
            }
            Inputs::Recorded(s) => {
                kv(
                    ui,
                    "Workspace",
                    mono(if s.workspace.as_os_str().is_empty() {
                        "the command line's current folder".into()
                    } else {
                        s.workspace.display().to_string()
                    }),
                );
                kv(
                    ui,
                    "Structures",
                    if s.compares_structures() {
                        mono("compared")
                    } else {
                        muted("not compared")
                    },
                );
                for role in dr_run::library::Role::ALL {
                    let mut given = s.sources_in(role).peekable();
                    if given.peek().is_none() {
                        kv(
                            ui,
                            &capitalised(role.label()),
                            muted(s.instead_of_a_file(role).unwrap_or("not used")),
                        );
                    }
                    for source in given {
                        kv(
                            ui,
                            &capitalised(role.label()),
                            mono(format!(
                                "{} ({}){}",
                                source.path.display(),
                                match &source.sha256 {
                                    Some(h) => format!("contents {}", h.short()),
                                    None => "contents hash not recorded".into(),
                                },
                                if source.on_trial { ", on trial" } else { "" }
                            )),
                        );
                    }
                }
                kv(
                    ui,
                    "Transfer threshold",
                    match s.transfer_threshold {
                        Some(t) => mono(format!("{t}")),
                        None => muted("not set"),
                    },
                );
                kv(
                    ui,
                    "Targets / signatures",
                    mono(format!("{} / {}", s.max_targets, s.sigcom_limit)),
                );
                kv(
                    ui,
                    "Paper reading",
                    if s.extract {
                        "on (command line)"
                    } else {
                        "off"
                    },
                );
            }
        }
    });
    ui.add_space(space::S3);
    card(ui, |ui| {
        section(ui, "Command");
        ui.label(mono(run.row.command.clone()));
        widgets::copy_button(ui, &run.row.command);
    });
}

fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}
