//! Two runs side by side, with the conditions that make a comparison clean
//! checked first (`D-032`): one cache date, both finished, nothing failed.
//! A difference between two runs that fail those is a difference in what
//! was fetched as much as in what was computed.

use crate::history::{Inputs, RunSummary};
use crate::inspect::CaseView;
use crate::theme::space;
use crate::widgets::{self, Tone, badge, card, mono, muted, section, title};
use dr_run::InputSpec;
use dr_store::EvidenceStore;
use egui::{ScrollArea, Ui};
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub what: String,
    pub tone: Tone,
    pub detail: String,
}

/// The preconditions, each stated whether it holds or not.
pub fn preconditions(a: &RunSummary, b: &RunSummary) -> Vec<Check> {
    let mut out = Vec::new();
    out.push(if a.row.cache_date == b.row.cache_date {
        Check {
            what: "Same cache date".into(),
            tone: Tone::Good,
            detail: format!("both {}", a.row.cache_date),
        }
    } else {
        Check {
            what: "Different cache dates".into(),
            tone: Tone::Bad,
            detail: format!(
                "{} vs {}: live sources move day to day, so a difference can be retrieval drift",
                a.row.cache_date, b.row.cache_date
            ),
        }
    });
    let unfinished: Vec<String> = [a, b]
        .iter()
        .filter(|r| r.row.finished_at.is_none())
        .map(|r| format!("run {}", r.row.run_id))
        .collect();
    out.push(if unfinished.is_empty() {
        Check {
            what: "Both finished".into(),
            tone: Tone::Good,
            detail: String::new(),
        }
    } else {
        Check {
            what: "Not both finished".into(),
            tone: Tone::Bad,
            detail: format!(
                "{} has no finish time: it stopped, or is still running",
                unfinished.join(" and ")
            ),
        }
    });
    out.push(match (a.row.traffic, b.row.traffic) {
        (Some(x), Some(y)) if x.failed == 0 && y.failed == 0 => Check {
            what: "No failed requests".into(),
            tone: Tone::Good,
            detail: format!(
                "{} cached + {} live vs {} cached + {} live",
                x.cached, x.live, y.cached, y.live
            ),
        },
        (Some(x), Some(y)) => Check {
            what: "Requests failed".into(),
            tone: Tone::Bad,
            detail: format!("{} and {} failed: at least one run is short of data", x.failed, y.failed),
        },
        _ => Check {
            what: "Request counts not recorded".into(),
            tone: Tone::Warn,
            detail: "a run written before store schema 3 keeps no counts, so whether it lost requests cannot be checked".into(),
        },
    });
    let ca: BTreeSet<&str> = a.cases.iter().map(|c| c.case_id.as_str()).collect();
    let cb: BTreeSet<&str> = b.cases.iter().map(|c| c.case_id.as_str()).collect();
    out.push(if ca == cb {
        Check {
            what: "Same cases".into(),
            tone: Tone::Good,
            detail: String::new(),
        }
    } else {
        Check {
            what: "Different cases".into(),
            tone: Tone::Warn,
            detail: "only cases present in both are compared below".into(),
        }
    });
    out.push(match (&a.inputs, &b.inputs) {
        (Inputs::Recorded(x), Inputs::Recorded(y)) => {
            let differ = input_differences(x, y);
            if differ.is_empty() {
                Check {
                    what: "Same optional inputs".into(),
                    tone: Tone::Good,
                    detail: String::new(),
                }
            } else {
                Check {
                    what: "Different optional inputs".into(),
                    tone: Tone::Bad,
                    detail: format!(
                        "{} differ, so a difference below can come from them as well as from anything else that changed",
                        differ.join(", ")
                    ),
                }
            }
        }
        _ => Check {
            what: "Inputs not recorded".into(),
            tone: Tone::Warn,
            detail: "a run written before store schema 3 does not say what it loaded, so whether the inputs match cannot be checked".into(),
        },
    });
    out.push(if a.row.arm == b.row.arm {
        Check {
            what: "Same evidence arm".into(),
            tone: Tone::Good,
            detail: a.arm_label().into(),
        }
    } else {
        Check {
            what: "Different evidence arms".into(),
            tone: Tone::Accent,
            detail: format!(
                "{} vs {}: the difference is what the hand-entered measurements contribute",
                a.arm_label(),
                b.arm_label()
            ),
        }
    });
    out
}

/// The optional inputs two runs were given differently, by name. The arm is
/// left out (it has its own check, and differing is often the point), and so
/// are the workspace and cache folders, which say where and not what.
/// Protein structures compare by whether they were compared, which every run
/// since `D-091` does; every other input compares by its path or value.
pub fn input_differences(a: &InputSpec, b: &InputSpec) -> Vec<&'static str> {
    let mut out = Vec::new();
    let mut check = |name, same: bool| {
        if !same {
            out.push(name);
        }
    };
    check(
        "protein structures",
        a.compares_structures() == b.compares_structures(),
    );
    use dr_run::library::Role;
    for (name, role) in [
        ("paralog screen", Role::ParalogScreen),
        ("EMA register", Role::NonUsApprovals),
        ("weights", Role::Weights),
        ("L1000 cell lines", Role::CellLineRegister),
        ("L1000 gene index", Role::L1000GeneIndex),
        ("compound measurements", Role::CompoundMeasurements),
    ] {
        check(
            name,
            a.same_sources(b, role) && a.instead_of_a_file(role) == b.instead_of_a_file(role),
        );
    }
    check(
        "transfer threshold",
        a.transfer_threshold == b.transfer_threshold,
    );
    check("targets examined", a.max_targets == b.max_targets);
    check("signatures per target", a.sigcom_limit == b.sigcom_limit);
    check("paper reading", a.extract == b.extract);
    if a.extract && b.extract {
        check("paper reader", a.reader() == b.reader());
        check(
            "sentences read per paper",
            a.extract_max_statements.is_some()
                && a.extract_max_statements == b.extract_max_statements,
        );
        // The score itself, not its path: a re-score rewrites the file. A
        // run that did not record one cannot be shown to match.
        check(
            "reader trust score",
            a.reader_trust_score.is_some() && a.reader_trust_score == b.reader_trust_score
                || a.reader_trust.is_none()
                    && b.reader_trust.is_none()
                    && !a.read_before_readers_were_gated()
                    && !b.read_before_readers_were_gated(),
        );
    }
    out
}

/// A comparison is clean only if nothing is marked bad.
pub fn is_clean(checks: &[Check]) -> bool {
    checks.iter().all(|c| c.tone != Tone::Bad)
}

/// One case present in both runs.
#[derive(Debug, Clone, PartialEq)]
pub struct CaseDiff {
    pub case_id: String,
    pub emitted: (usize, usize),
    pub withheld: (usize, usize),
    pub screens: (usize, usize),
    pub verdict: (String, String),
    pub emitted_only_in_a: Vec<String>,
    pub emitted_only_in_b: Vec<String>,
}

fn emitted_set(v: &CaseView) -> BTreeSet<String> {
    v.report
        .emitted_candidates
        .iter()
        .map(|c| {
            format!(
                "{} on {}",
                c.candidate.compound().name(),
                c.candidate.target().symbol()
            )
        })
        .collect()
}

fn verdict(v: &CaseView) -> String {
    match &v.abstention {
        None => format!("emitted {}", v.report.emitted_candidates.len()),
        Some(s) => format!("abstained · {}", s.label()),
    }
}

pub fn diff(case_id: &str, a: &CaseView, b: &CaseView) -> CaseDiff {
    let (ea, eb) = (emitted_set(a), emitted_set(b));
    CaseDiff {
        case_id: case_id.into(),
        emitted: (
            a.report.emitted_candidates.len(),
            b.report.emitted_candidates.len(),
        ),
        withheld: (
            a.report.withheld_candidates.len(),
            b.report.withheld_candidates.len(),
        ),
        screens: (
            a.report.proposed_screens.len(),
            b.report.proposed_screens.len(),
        ),
        verdict: (verdict(a), verdict(b)),
        emitted_only_in_a: ea.difference(&eb).cloned().collect(),
        emitted_only_in_b: eb.difference(&ea).cloned().collect(),
    }
}

pub struct Comparison {
    pub a: RunSummary,
    pub b: RunSummary,
    pub checks: Vec<Check>,
    pub cases: Result<Vec<CaseDiff>, String>,
}

impl Comparison {
    pub fn open(a: RunSummary, b: RunSummary, store: &Path) -> Self {
        let checks = preconditions(&a, &b);
        let cases = load_diffs(&a, &b, store);
        Self {
            a,
            b,
            checks,
            cases,
        }
    }

    pub fn show(&self, ui: &mut Ui) {
        widgets::headline(ui, "Compare runs");
        run_chip(ui, "A", &self.a);
        run_chip(ui, "B", &self.b);
        ui.add_space(space::S3);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                card(ui, |ui| {
                    section(ui, "Is this a clean comparison?");
                    if is_clean(&self.checks) {
                        title(ui, "Yes, as far as the store can tell");
                    } else {
                        title(
                            ui,
                            "No: read the differences below with the reasons in mind",
                        );
                    }
                    for c in &self.checks {
                        ui.horizontal_wrapped(|ui| {
                            badge(ui, c.what.clone(), c.tone);
                            if !c.detail.is_empty() {
                                ui.label(muted(c.detail.clone()));
                            }
                        });
                    }
                });
                ui.add_space(space::S3);
                match &self.cases {
                    Err(e) => widgets::callout(ui, Tone::Bad, |ui| {
                        ui.label(e.as_str());
                    }),
                    Ok(diffs) if diffs.is_empty() => {
                        ui.label(muted(
                            "The two runs share no case that both recorded a report for.",
                        ));
                    }
                    Ok(diffs) => {
                        for d in diffs {
                            card(ui, |ui| {
                                title(ui, d.case_id.clone());
                                egui::Grid::new(("diff", &d.case_id))
                                    .num_columns(3)
                                    .spacing([24.0, 4.0])
                                    .show(ui, |ui| {
                                        ui.label(muted(""));
                                        ui.label(muted("A"));
                                        ui.label(muted("B"));
                                        ui.end_row();
                                        row(ui, "Verdict", &d.verdict.0, &d.verdict.1);
                                        row(
                                            ui,
                                            "Emitted",
                                            &d.emitted.0.to_string(),
                                            &d.emitted.1.to_string(),
                                        );
                                        row(
                                            ui,
                                            "Withheld records",
                                            &d.withheld.0.to_string(),
                                            &d.withheld.1.to_string(),
                                        );
                                        row(
                                            ui,
                                            "Proposed screens",
                                            &d.screens.0.to_string(),
                                            &d.screens.1.to_string(),
                                        );
                                    });
                                for (who, list) in
                                    [("A", &d.emitted_only_in_a), ("B", &d.emitted_only_in_b)]
                                {
                                    for e in list {
                                        ui.horizontal_wrapped(|ui| {
                                            badge(ui, format!("only in {who}"), Tone::Accent);
                                            ui.label(e.as_str());
                                        });
                                    }
                                }
                            });
                            ui.add_space(space::S2);
                        }
                    }
                }
            });
    }
}

fn row(ui: &mut Ui, label: &str, a: &str, b: &str) {
    ui.label(muted(label));
    let changed = a != b;
    let t = |s: &str| {
        let r = mono(s.to_string());
        if changed { r.strong() } else { r }
    };
    ui.label(t(a));
    ui.label(t(b));
    ui.end_row();
}

fn run_chip(ui: &mut Ui, letter: &str, r: &RunSummary) {
    // One label, so the letter and its run never wrap apart.
    let mut job = egui::text::LayoutJob::default();
    let p = crate::theme::Palette::current(ui.ctx());
    job.append(
        &format!("{letter}   "),
        0.0,
        egui::TextFormat::simple(egui::FontId::new(14.0, crate::theme::sans_semibold()), p.fg),
    );
    job.append(
        &format!(
            "{} · run {} · {} · cache {} · started {}",
            r.title(),
            r.row.run_id,
            r.arm_label(),
            r.row.cache_date,
            r.time()
        ),
        0.0,
        egui::TextFormat::simple(egui::FontId::proportional(14.0), p.fg),
    );
    ui.label(job);
}

fn load_diffs(a: &RunSummary, b: &RunSummary, store: &Path) -> Result<Vec<CaseDiff>, String> {
    crate::bg::block_on(async {
        let store = EvidenceStore::open_existing(store)
            .await
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for ca in a.cases.iter().filter(|c| c.ran) {
            let Some(cb) = b
                .cases
                .iter()
                .find(|c| c.ran && c.case_id == ca.case_id && c.entry_id == ca.entry_id)
            else {
                continue;
            };
            let read = |json: Option<String>| -> Result<CaseView, String> {
                let j = json.ok_or("a stored row has no report body")?;
                let r = serde_json::from_str(&j)
                    .map_err(|e| format!("cannot read a stored report: {e}"))?;
                Ok(CaseView::new(r, None))
            };
            let va = read(
                store
                    .report_json(ca.case_report_id)
                    .await
                    .map_err(|e| e.to_string())?,
            )?;
            let vb = read(
                store
                    .report_json(cb.case_report_id)
                    .await
                    .map_err(|e| e.to_string())?,
            )?;
            out.push(diff(&ca.case_id, &va, &vb));
        }
        Ok(out)
    })
}
