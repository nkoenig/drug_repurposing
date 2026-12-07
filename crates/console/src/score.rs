//! Scoring a reader on the gold set from the console (`D-081`), the same
//! measurement `dr extract score --write-trust` makes.

use crate::workspace::{EXTRACTION_GOLD, Workspace};
use dr_bench::extract_gold::{GoldSet, Scorecard};
use dr_sources::Fetcher;
use dr_sources::cache::Cache;
use dr_sources::reader::ReaderModel;
use std::path::PathBuf;
use std::sync::mpsc;

pub enum ScoreEvent {
    /// Rows put to the reader so far, and how many there are.
    Row(usize, usize),
    Done(Result<ScoreResult, String>),
}

/// What a finished scoring found.
pub struct ScoreResult {
    /// The scorecard in plain lines.
    pub lines: Vec<String>,
    /// Where the trust score was written, and what it says; or why none was.
    pub trust: Result<(PathBuf, String), String>,
}

/// A scoring in progress.
pub struct ScoreRun {
    pub reader: ReaderModel,
    rx: mpsc::Receiver<ScoreEvent>,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
    pub done: usize,
    pub total: usize,
    pub result: Option<Result<ScoreResult, String>>,
}

impl ScoreRun {
    /// Rows in the workspace's gold set, for the cost shown before scoring.
    pub fn gold_rows(ws: &Workspace) -> Result<usize, String> {
        GoldSet::from_yaml_file(&ws.root.join(EXTRACTION_GOLD)).map(|g| g.rows.len())
    }

    pub fn start(ws: &Workspace, reader: ReaderModel, ctx: egui::Context) -> Result<Self, String> {
        let gold_path = ws.root.join(EXTRACTION_GOLD);
        let gold_bytes =
            std::fs::read(&gold_path).map_err(|e| format!("{}: {e}", gold_path.display()))?;
        let set = GoldSet::from_yaml_file(&gold_path)?;
        let total = set.rows.len();
        let cache = Cache::new(ws.cache_dir());
        let fetcher = Fetcher::new(cache.clone()).map_err(|e| e.to_string())?;
        let model_fetcher = Fetcher::with_timeout(
            cache,
            dr_sources::http::RetryPolicy::default(),
            dr_sources::anthropic::TIMEOUT,
        )
        .map_err(|e| e.to_string())?;
        let trust_path = ws.reader_trust_path(&reader);
        let (tx, rx) = mpsc::channel();
        let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel::<()>();
        let r = reader.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime always builds");
            let send = |e: ScoreEvent| {
                let _ = tx.send(e);
                ctx.request_repaint();
            };
            rt.block_on(async {
                let work = async {
                    let mut outcomes = Vec::with_capacity(total);
                    for (i, row) in set.rows.iter().enumerate() {
                        let o = dr_bench::extract_gold::read_row(
                            &fetcher,
                            &model_fetcher,
                            &r,
                            None,
                            row,
                            None,
                        )
                        .await;
                        outcomes.push((row.n, o));
                        send(ScoreEvent::Row(i + 1, total));
                    }
                    let card = dr_bench::extract_gold::score(&set, &outcomes);
                    let trust = write_trust(&card, &r, &gold_bytes, &trust_path);
                    send(ScoreEvent::Done(Ok(ScoreResult {
                        lines: summary(&card),
                        trust,
                    })));
                };
                tokio::select! {
                    () = work => {}
                    _ = cancel_rx => send(ScoreEvent::Done(Err("Cancelled. No score was written.".into()))),
                }
            });
        });
        Ok(Self {
            reader,
            rx,
            cancel: Some(cancel_tx),
            done: 0,
            total,
            result: None,
        })
    }

    /// Drain events. Returns true when the scoring has just ended.
    pub fn pump(&mut self) -> bool {
        let mut ended = false;
        while let Ok(e) = self.rx.try_recv() {
            match e {
                ScoreEvent::Row(d, t) => {
                    self.done = d;
                    self.total = t;
                }
                ScoreEvent::Done(r) => {
                    self.result = Some(r);
                    self.cancel = None;
                    ended = true;
                }
            }
        }
        ended
    }

    pub fn is_running(&self) -> bool {
        self.result.is_none()
    }

    pub fn cancel(&mut self) {
        if let Some(c) = self.cancel.take() {
            let _ = c.send(());
        }
    }
}

impl Drop for ScoreRun {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn write_trust(
    card: &Scorecard,
    reader: &ReaderModel,
    gold_bytes: &[u8],
    path: &std::path::Path,
) -> Result<(PathBuf, String), String> {
    let score = card.reading_trust_score(
        reader,
        &dr_layer2::extract::gold_set_sha256(gold_bytes),
        chrono::Utc::now().date_naive(),
        None,
    )?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let json = serde_json::to_string_pretty(&score).map_err(|e| e.to_string())?;
    // Through a temporary file and a rename, so a run starting meanwhile
    // never reads half a score.
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))?;
    let label = dr_layer2::extract::ReadingTrust::Measured(score).label();
    Ok((path.to_path_buf(), label))
}

fn summary(card: &Scorecard) -> Vec<String> {
    let pct = |p: Option<f64>| p.map_or("undefined".to_string(), |p| format!("{:.1}%", p * 100.0));
    vec![
        format!(
            "{} of {} rows read; {} not attempted",
            card.attempted(),
            card.scores.len(),
            card.not_attempted()
        ),
        format!(
            "proposed {}: {} agreed, {} on an alternate reading, {} disagreed, {} false positive(s)",
            card.proposed(),
            card.agreed(),
            card.agreed_on_alternate(),
            card.disagreed(),
            card.false_positives()
        ),
        format!(
            "declined {} correctly, missed {} usable row(s)",
            card.correctly_declined(),
            card.missed()
        ),
        format!(
            "precision {} against the hand-read row, {} as a true reading of the article",
            pct(card.precision()),
            pct(card.precision_article_true())
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Over the project's gold set, every row read, a score is written
    /// whole where the wizard reads it.
    #[test]
    fn a_score_over_the_whole_gold_set_is_written() {
        let gold = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../bench/extract/effect_size_gold.yaml");
        let bytes = std::fs::read(&gold).unwrap();
        let set = GoldSet::from_yaml_file(&gold).unwrap();
        let outcomes: Vec<_> = set
            .rows
            .iter()
            .map(|r| {
                (
                    r.n,
                    Ok(dr_layer2::extract::ExtractionOutcome::NoEffectSize {
                        reason: "test".into(),
                    }),
                )
            })
            .collect();
        let card = dr_bench::extract_gold::score(&set, &outcomes);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reader-trust/x.json");
        let reader = ReaderModel::scored_default();
        let (written, label) = write_trust(&card, &reader, &bytes, &path).unwrap();
        assert_eq!(written, path);
        assert!(label.contains("fill nothing"), "{label}");
        let back: dr_layer2::extract::ReadingTrustScore =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!((back.gold_rows, back.proposed), (40, 0));
        assert!(!path.with_extension("json.tmp").exists());
    }
}
