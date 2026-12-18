//! Running one case off the UI thread, with progress, cancel and recording.

use dr_layer1::CaseInput;
use dr_layer2::extract::ExtractionRoute;
use dr_layer3::RunStage;
use dr_run::{CaseRun, InputSpec, Recording, Resolved};
use dr_sources::Fetcher;
use dr_sources::cache::Cache;
use dr_sources::http::TrafficCounts;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// What a run reports while it goes.
pub enum RunEvent {
    /// What loading the inputs said (a screen's size, where a file came from).
    Notes(Vec<String>),
    /// The store row this run is being recorded under.
    Recording(i64),
    Stage(RunStage),
    Finished(Box<Finished>),
    Failed(String),
    Cancelled,
}

pub struct Finished {
    pub run_id: Option<i64>,
    pub run: CaseRun,
}

/// A run in progress.
pub struct RunHandle {
    rx: mpsc::Receiver<RunEvent>,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
    fetcher: Arc<Fetcher>,
    started: Instant,
    pub notes: Vec<String>,
    pub stage: Option<RunStage>,
    /// Whether the run surveys the literature, and so has that stage.
    pub surveys: bool,
    pub run_id: Option<i64>,
    /// How the run ended, until the caller takes it.
    pub outcome: Option<Outcome>,
    /// Whether the run has ended, which stays true after `outcome` is taken.
    ended: bool,
}

pub enum Outcome {
    Finished(Box<Finished>),
    Failed(String),
    Cancelled,
}

impl RunHandle {
    /// Start a run of `case` under `spec`, recording to `store`.
    ///
    pub fn start(
        spec: InputSpec,
        case: CaseInput,
        case_file: PathBuf,
        store: PathBuf,
        ctx: egui::Context,
    ) -> Result<Self, String> {
        let fetcher = Arc::new(
            Fetcher::new(Cache::new(spec.cache_dir()))
                .map_err(|e| format!("building the http client: {e}"))?,
        );
        // A new store's schema is created here, on the caller's thread,
        // because runs go side by side: two workers that each found no
        // schema would both try to create it, and the second would fail.
        if !store.is_file() {
            if let Some(dir) = store.parent() {
                std::fs::create_dir_all(dir)
                    .map_err(|e| format!("creating {}: {e}", dir.display()))?;
            }
            crate::bg::block_on(dr_store::EvidenceStore::open(&store))
                .map_err(|e| format!("creating the evidence store: {e}"))?;
        }
        // Giving up on the local model lasts for one run. This process
        // outlives a run, so a slow load in an earlier one must not leave
        // every later run reporting its pieces unread.
        dr_sources::local_model::ask_again();
        let surveys = spec.survey.is_some();
        let (tx, rx) = mpsc::channel();
        let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel::<()>();
        let worker_fetcher = fetcher.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime always builds");
            let send = |e: RunEvent| {
                let _ = tx.send(e);
                ctx.request_repaint();
            };
            rt.block_on(async {
                tokio::select! {
                    () = work(&worker_fetcher, &spec, &case, &case_file, &store, &send) => {}
                    _ = cancel_rx => send(RunEvent::Cancelled),
                }
            });
        });
        Ok(Self {
            rx,
            cancel: Some(cancel_tx),
            fetcher,
            started: Instant::now(),
            notes: Vec::new(),
            stage: None,
            surveys,
            run_id: None,
            outcome: None,
            ended: false,
        })
    }

    /// A handle whose run is driven by the returned sender instead of a
    /// worker: it stays running until the test sends an ending event. For
    /// tests of what the app does while a run is going, which a real run can
    /// only reach over the network.
    #[doc(hidden)]
    pub fn driven_for_test() -> (Self, mpsc::Sender<RunEvent>) {
        let (tx, rx) = mpsc::channel();
        let fetcher = Arc::new(
            Fetcher::new(Cache::new(
                std::env::temp_dir().join("dr-console-test-cache"),
            ))
            .expect("an http client builds"),
        );
        let handle = Self {
            rx,
            cancel: None,
            fetcher,
            started: Instant::now(),
            notes: Vec::new(),
            stage: None,
            surveys: false,
            run_id: None,
            outcome: None,
            ended: false,
        };
        (handle, tx)
    }

    /// Drain events. Returns true when the run has just ended.
    pub fn pump(&mut self) -> bool {
        let mut ended = false;
        while let Ok(e) = self.rx.try_recv() {
            // Anything after a terminal event is stale.
            if self.ended {
                break;
            }
            match e {
                RunEvent::Notes(n) => self.notes.extend(n),
                RunEvent::Recording(id) => self.run_id = Some(id),
                RunEvent::Stage(s) => self.stage = Some(s),
                RunEvent::Finished(f) => {
                    self.outcome = Some(Outcome::Finished(f));
                    ended = true;
                }
                RunEvent::Failed(m) => {
                    self.outcome = Some(Outcome::Failed(m));
                    ended = true;
                }
                RunEvent::Cancelled => {
                    self.outcome = Some(Outcome::Cancelled);
                    ended = true;
                }
            }
            if ended {
                self.ended = true;
            }
        }
        ended
    }

    /// Stop the run. It keeps no finish time in the store, so it reads back
    /// as unfinished and never as a result.
    pub fn cancel(&mut self) {
        if let Some(c) = self.cancel.take() {
            let _ = c.send(());
        }
    }

    /// Whether the run is still going. Not derived from `outcome`, which the
    /// wizard takes when it shows the result: a finished run whose outcome
    /// had been taken used to read as running again.
    pub fn is_running(&self) -> bool {
        !self.ended
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Live request counts, read straight from the fetcher's counters.
    pub fn traffic(&self) -> TrafficCounts {
        self.fetcher.traffic()
    }
}

/// A handle dropped while its run is going cancels the run, which is then
/// recorded as unfinished. Stated here because it used to happen by accident,
/// when the cancel channel's sender was dropped; callers that replace a
/// handle check `is_running` first.
impl Drop for RunHandle {
    fn drop(&mut self) {
        self.cancel();
    }
}

async fn work(
    fetcher: &Fetcher,
    spec: &InputSpec,
    case: &CaseInput,
    case_file: &std::path::Path,
    store: &std::path::Path,
    send: &(dyn Fn(RunEvent) + Sync),
) {
    let resolved = match Resolved::load_fetching(spec, fetcher).await {
        Ok(r) => r,
        Err(e) => return send(RunEvent::Failed(format!("loading the run's inputs: {e:#}"))),
    };
    send(RunEvent::Notes(resolved.notes.clone()));
    if let Some(dir) = store.parent()
        && let Err(e) = std::fs::create_dir_all(dir)
    {
        return send(RunEvent::Failed(format!("creating {}: {e}", dir.display())));
    }
    let command = spec.equivalent_command(case_file, Some(store));
    let recorded = resolved.recorded(spec);
    let recording = match Recording::begin(Some(store), &recorded, command, &resolved.weights).await
    {
        Ok(r) => r,
        Err(e) => {
            return send(RunEvent::Failed(format!(
                "opening the evidence store: {e:#}"
            )));
        }
    };
    let run_id = recording.run_id().map(|r| r.0);
    if let Some(id) = run_id {
        send(RunEvent::Recording(id));
    }
    let mut on_stage = |s: RunStage| send(RunEvent::Stage(s));
    // Paper reading, when the spec turns it on (`D-081`). Free copies and
    // figures stay on the command line.
    let model_fetcher = match Fetcher::with_timeout(
        Cache::new(spec.cache_dir()),
        dr_sources::http::RetryPolicy::default(),
        dr_sources::anthropic::TIMEOUT,
    ) {
        Ok(f) => f,
        Err(e) => return send(RunEvent::Failed(format!("building the model client: {e}"))),
    };
    let reader = spec.reader();
    let max_statements = match (&reader, spec.extract_max_statements) {
        (Some(_), None) => {
            return send(RunEvent::Failed(
                "this run reads papers and names no statement cap per paper".into(),
            ));
        }
        (_, n) => n.unwrap_or(0),
    };
    // The tool the wizard found through the console's accounts, never one
    // looked up again here: a test's stand-in decides what can run.
    let reader_tool = spec.survey.as_ref().and_then(|s| s.reader_tool.clone());
    let route = match &reader {
        Some(reader) => ExtractionRoute::On {
            model: &model_fetcher,
            reader,
            trust: &resolved.reading_trust,
            // The console reads through a signed-in command-line tool.
            api_key: None,
            max_statements_per_paper: max_statements,
            free_copies: &dr_sources::free_copy::FreeCopyRoute::Off,
            figures: &dr_layer2::figure::FigureRoute::Off,
            tool: reader_tool.as_deref(),
            asking: None,
        },
        None => ExtractionRoute::Off,
    };
    // The console does not look up label blood levels yet (`D-087`).
    let result = dr_run::run_case(
        fetcher,
        spec,
        &resolved,
        case,
        &route,
        &dr_layer3::exposure::ExposureRoute::Off,
        &mut on_stage,
    )
    .await;
    match result {
        Ok(run) => {
            let recorded = async {
                recording.case(None, &run.layer3, Some(&run.layer1)).await?;
                recording.finish(fetcher.traffic()).await
            }
            .await;
            match recorded {
                Ok(()) => send(RunEvent::Finished(Box::new(Finished { run_id, run }))),
                Err(e) => send(RunEvent::Failed(format!(
                    "the run finished but could not be recorded: {e:#}"
                ))),
            }
        }
        Err(e) => {
            let msg = e.to_string();
            // Recorded as a failed case and a finished run, so the history
            // shows "failed" rather than "unfinished".
            let _ = recording.failure(None, &case.case_id, &msg).await;
            let _ = recording.finish(fetcher.traffic()).await;
            send(RunEvent::Failed(msg));
        }
    }
}
