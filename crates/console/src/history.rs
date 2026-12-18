//! The left panel: every run in the evidence store, newest first, grouped by
//! day, each with its case, its evidence arm and its verdict.

use chrono::{DateTime, Local, NaiveDate, Utc};
use dr_run::InputSpec;
use dr_store::{CaseReportRow, EvidenceStore, RunId, RunRow};
use std::path::Path;

use crate::widgets::Tone;

/// What a run's recorded inputs are.
#[derive(Debug, Clone, PartialEq)]
pub enum Inputs {
    Recorded(Box<InputSpec>),
    /// Written before store schema 3, or by a writer that did not describe
    /// its inputs. Not "no inputs".
    NotRecorded,
    /// Recorded in a shape this build cannot read.
    Unreadable(String),
}

/// One run, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct RunSummary {
    pub row: RunRow,
    pub cases: Vec<CaseReportRow>,
    pub inputs: Inputs,
}

/// The verdict a history row shows. Ordered so the worst fact about a run
/// wins: a run that emitted something and also lost requests is short of
/// data first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// No finish time. The store cannot tell a run that was cancelled or
    /// crashed from one still running in another process, so the label
    /// claims neither.
    Unfinished,
    /// Every case failed.
    Failed,
    /// Some cases failed, or requests failed, so the run is short of data and
    /// not a clean result.
    ShortOfData {
        ran: i64,
        of: i64,
    },
    Emitted {
        candidates: i64,
    },
    Abstained,
}

impl Verdict {
    pub fn label(&self) -> String {
        match self {
            Self::Unfinished => "unfinished".into(),
            Self::Failed => "failed".into(),
            Self::ShortOfData { ran, of } if ran < of => {
                format!("short of data · {ran} of {of} ran")
            }
            Self::ShortOfData { .. } => "short of data".into(),
            Self::Emitted { candidates } => format!("emitted {candidates}"),
            Self::Abstained => "abstained".into(),
        }
    }

    pub fn tone(&self) -> Tone {
        match self {
            Self::Unfinished => Tone::Warn,
            Self::Failed | Self::ShortOfData { .. } => Tone::Bad,
            Self::Emitted { .. } => Tone::Good,
            Self::Abstained => Tone::Neutral,
        }
    }
}

impl RunSummary {
    pub fn id(&self) -> RunId {
        RunId(self.row.run_id)
    }

    /// The case a single-case run was about, or how many a benchmark run had.
    pub fn title(&self) -> String {
        match self.cases.as_slice() {
            [] => "no case recorded".into(),
            [one] => one.case_id.clone(),
            many => format!("{} cases", many.len()),
        }
    }

    pub fn arm_label(&self) -> &'static str {
        arm_label(&self.row.arm)
    }

    /// Whether this run held this project's hand-entered measurements.
    ///
    /// Only a run recorded before `D-099` can: no run holds them now, so this
    /// is the state worth flagging, and it is the one that used to be normal.
    pub fn held_its_own_answer(&self) -> bool {
        self.row.arm == "curated"
    }

    pub fn verdict(&self) -> Verdict {
        if self.row.finished_at.is_none() {
            return Verdict::Unfinished;
        }
        if self.row.cases > 0 && self.row.failed_cases == self.row.cases {
            return Verdict::Failed;
        }
        let requests_failed = self.row.traffic.is_some_and(|t| t.failed > 0);
        if self.row.failed_cases > 0 || requests_failed {
            return Verdict::ShortOfData {
                ran: self.row.cases - self.row.failed_cases,
                of: self.row.cases,
            };
        }
        if self.row.emitted > 0 {
            Verdict::Emitted {
                candidates: self.row.emitted,
            }
        } else {
            Verdict::Abstained
        }
    }

    pub fn started(&self) -> Option<DateTime<Local>> {
        DateTime::parse_from_rfc3339(&self.row.started_at)
            .ok()
            .map(|t| t.with_timezone(&Local))
    }

    pub fn day(&self) -> Option<NaiveDate> {
        self.started().map(|t| t.date_naive())
    }

    pub fn time(&self) -> String {
        self.started()
            .map(|t| t.format("%H:%M").to_string())
            .unwrap_or_else(|| "--:--".into())
    }

    /// Does the filter text match this run's case, gene or arm?
    pub fn matches(&self, filter: &str) -> bool {
        let f = filter.trim().to_lowercase();
        if f.is_empty() {
            return true;
        }
        let mut hay = vec![
            self.title(),
            self.arm_label().to_string(),
            self.row.cache_date.clone(),
        ];
        for c in &self.cases {
            hay.push(c.case_id.clone());
            hay.extend(c.entry_id.clone());
            hay.extend(c.disease_gene_symbol.clone());
        }
        hay.iter().any(|h| h.to_lowercase().contains(&f))
    }
}

pub fn arm_label(arm: &str) -> &'static str {
    match arm {
        "curated" => "HAND-ENTERED ANSWERS HELD",
        "blinded" => "retrieval only",
        _ => "arm not recorded",
    }
}

/// Every run in the store at `path`, newest first. A store that does not
/// exist yet is an empty history, not an error: nothing has been recorded.
pub async fn load(path: &Path) -> Result<Vec<RunSummary>, String> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let store = EvidenceStore::open_existing(path)
        .await
        .map_err(|e| e.to_string())?;
    let rows = store.runs().await.map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let cases = store
            .case_reports(RunId(row.run_id))
            .await
            .map_err(|e| e.to_string())?;
        let inputs = match row.inputs.as_deref() {
            None => Inputs::NotRecorded,
            Some(json) => match InputSpec::from_json(json) {
                Ok(spec) => Inputs::Recorded(Box::new(spec)),
                Err(e) => Inputs::Unreadable(format!("{e:#}")),
            },
        };
        out.push(RunSummary { row, cases, inputs });
    }
    Ok(out)
}

/// Runs grouped by local day, in the order given.
pub fn by_day<'a>(
    runs: impl IntoIterator<Item = &'a RunSummary>,
) -> Vec<(Option<NaiveDate>, Vec<&'a RunSummary>)> {
    let mut groups: Vec<(Option<NaiveDate>, Vec<&RunSummary>)> = Vec::new();
    for r in runs {
        let d = r.day();
        match groups.last_mut() {
            Some((day, list)) if *day == d => list.push(r),
            _ => groups.push((d, vec![r])),
        }
    }
    groups
}

/// "Today · 20 Nov", "Yesterday · 19 Nov", "Mon 16 Nov 2026".
pub fn day_heading(day: Option<NaiveDate>, today: NaiveDate) -> String {
    let Some(d) = day else {
        return "date not readable".into();
    };
    if d == today {
        format!("Today · {}", d.format("%-d %b"))
    } else if Some(d) == today.pred_opt() {
        format!("Yesterday · {}", d.format("%-d %b"))
    } else {
        d.format("%a %-d %b %Y").to_string()
    }
}

/// Used by the compare view and tests: a UTC timestamp's local day.
pub fn utc_day(ts: &str) -> Option<NaiveDate> {
    ts.parse::<DateTime<Utc>>()
        .ok()
        .map(|t| t.with_timezone(&Local).date_naive())
}
