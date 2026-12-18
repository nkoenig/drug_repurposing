//! The built-in reader: an open model run on this computer (`D-093`).
//!
//! Nothing here is linked into the program. On first use the weights and a
//! pinned build of llama.cpp are downloaded into the models folder, each
//! checked against a SHA-256 written in this file; the program then starts
//! llama.cpp's server on a local port, asks it over HTTP, and stops it when
//! the run ends. A reading is a reading and not evidence, exactly as for
//! every other reader (invariant 5).

use crate::anthropic::ModelError;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// One open model the program can run, and the settings its gold-set score
/// was measured with. Changing any field makes a new reader: every one is in
/// [`ModelSpec::settings`], which the reader's cache fingerprint and the
/// fingerprint a gold-set score is checked against both cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelSpec {
    /// What `--reader local:<id>` names.
    pub id: &'static str,
    pub title: &'static str,
    /// The folder under the models folder, and the file in it.
    pub folder: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
    /// Tokens of question, thinking and answer together.
    pub context: u32,
    /// Tokens the model may think before it must answer. Uncapped, the model
    /// measured here never answered its first gold row.
    pub thinking_budget: u32,
    pub license: &'static str,
    /// The makers' own page.
    pub page: &'static str,
}

/// Qwen3.8-27B at 4 bits: 91.7% over 12 proposals with 0 false positives on
/// the gold set, 2026-12-17, with exactly these settings.
pub const QWEN_27B: ModelSpec = ModelSpec {
    id: "qwen3.8-27b",
    title: "Qwen3.8-27B (4-bit)",
    folder: "qwen3.8-27b",
    file: "Qwen3.8-27B-UD-Q4_K_M.gguf",
    url: "https://huggingface.co/unsloth/Qwen3.8-27B-GGUF/resolve/4af51b3542f775b0a8e4b310bfb3f17e01c306c9/Qwen3.8-27B-UD-Q4_K_M.gguf",
    sha256: "1bce504dfecd84153666928a41d8a66706f0158d3a317bc5196b72819d7dc529",
    bytes: 16_564_259_744,
    context: 32_768,
    thinking_budget: 2_048,
    license: "Apache-2.0",
    page: "https://huggingface.co/Qwen/Qwen3.8-27B",
};

/// Every model the program can run.
pub const MODELS: &[&ModelSpec] = &[&QWEN_27B];

/// The model `id` names, if the program knows it.
pub fn model(id: &str) -> Option<&'static ModelSpec> {
    MODELS.iter().copied().find(|m| m.id == id)
}

impl ModelSpec {
    /// Everything about the model and how it is run that decides an answer.
    pub fn settings(&self) -> serde_json::Value {
        serde_json::json!({
            "model": self.id,
            "weights_sha256": self.sha256,
            "engine": ENGINE.build,
            "context": self.context,
            "thinking_budget": self.thinking_budget,
            "temperature": 0,
            "seed": 0,
        })
    }
}

/// The pinned llama.cpp build the program downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineSpec {
    pub build: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
    /// The folder the archive unpacks to, and the server in it.
    pub folder: &'static str,
    pub server: &'static str,
    /// The unpacked server's own hash. The archive's hash is checked once,
    /// at download; this one is what says the file still sitting at
    /// [`engine_path`] is that build and not another put there since.
    pub server_sha256: &'static str,
}

/// llama.cpp's own release for Linux on x86-64, Vulkan build.
pub const ENGINE: EngineSpec = EngineSpec {
    build: "b13418",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b13418/llama-b13418-bin-ubuntu-vulkan-x64.tar.gz",
    sha256: "07d460140ef88c75309d2052c8bf76c85bad5260976e8b1610e94fd4e31cc7f5",
    bytes: 29_248_369,
    folder: "llama-b13418",
    server: "llama-server",
    server_sha256: "2aa3c9c98a35a2242c5e37f1617d906aca7d5c7464bf428903d856abb5f7c595",
};

/// Whether [`ENGINE`] runs on this computer. Elsewhere the person installs
/// llama.cpp and names its server with `--reader-tool`.
pub const fn engine_is_built_for_this_computer() -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
}

/// Whether the server at [`engine_path`] is the build the program pinned,
/// by its own hash.
///
/// The gold-set score is for that build, so this is what the shipped score
/// rests on: without it the score is pinned to a *file name*, and any
/// llama.cpp built with another backend, or for another architecture, put or
/// linked at that path reads under 91.7% with no flag given. It is answered
/// once per process, since hashing the file on every question would cost
/// more than it tells.
///
/// It does not hash the `libggml-*` libraries the server loads beside it, so
/// a swapped compute backend is still unseen.
pub fn engine_is_the_pinned_build() -> bool {
    static CHECKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CHECKED.get_or_init(|| {
        engine_path().is_some_and(|p| {
            sha256_of(&p).is_ok_and(|hex| hex.eq_ignore_ascii_case(ENGINE.server_sha256))
        })
    })
}

/// How long one answer may take. The longest gold row took 215 s.
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(600);
/// How long a download may send nothing before it is given up on.
const STALL_TIMEOUT: Duration = Duration::from_secs(120);
/// How long the model may take to load before it answers its health check.
pub const LOAD_TIMEOUT: Duration = Duration::from_secs(300);
/// A server left behind by a run that was killed frees the graphics card
/// after this long without a question.
const IDLE_SECONDS: u32 = 600;

/// The models folder: `DR_MODELS_DIR`, else a per-user cache folder.
pub fn models_dir() -> Option<PathBuf> {
    let var = |k: &str| std::env::var(k).ok();
    models_dir_from(
        var("DR_MODELS_DIR"),
        var("LOCALAPPDATA"),
        var("XDG_CACHE_HOME"),
        var("HOME"),
    )
}

fn models_dir_from(
    chosen: Option<String>,
    local_app_data: Option<String>,
    xdg_cache: Option<String>,
    home: Option<String>,
) -> Option<PathBuf> {
    let set = |v: Option<String>| v.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    set(chosen)
        .or_else(|| set(local_app_data).map(|d| d.join("dr-models")))
        .or_else(|| set(xdg_cache).map(|d| d.join("dr-models")))
        .or_else(|| set(home).map(|d| d.join(".cache").join("dr-models")))
}

/// Where the program's own copy of the server is, downloaded or not yet.
pub fn engine_path() -> Option<PathBuf> {
    models_dir().map(|d| engine_in(&d, &ENGINE))
}

fn engine_in(dir: &Path, engine: &EngineSpec) -> PathBuf {
    dir.join("llama.cpp")
        .join(engine.folder)
        .join(engine.server)
}

/// Where things are, and what to download when they are not.
#[derive(Debug, Clone)]
pub struct Install {
    pub dir: PathBuf,
    pub engine: EngineSpec,
    /// Tests name the port a stand-in answers on; a run takes a free one.
    port: Option<u16>,
    load_timeout: Duration,
    answer_timeout: Duration,
    /// Whether the program's own engine can be downloaded for this computer.
    downloads_engine: bool,
}

impl Install {
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            engine: ENGINE,
            port: None,
            load_timeout: LOAD_TIMEOUT,
            answer_timeout: ANSWER_TIMEOUT,
            downloads_engine: engine_is_built_for_this_computer(),
        }
    }

    fn model_path(&self, spec: &ModelSpec) -> PathBuf {
        self.dir.join(spec.folder).join(spec.file)
    }
}

fn unavailable(why: impl Into<String>) -> ModelError {
    ModelError::ToolUnavailable {
        provider: crate::reader::Provider::Local.label().into(),
        why: why.into(),
    }
}

/// Ask the local model one question and return its answer, which is JSON
/// text in the shape of `schema`.
///
/// `engine` is the llama.cpp server to run: the program's own copy, which is
/// downloaded if it is not there yet, or one the person named.
pub async fn answer(
    engine: &Path,
    model_id: &str,
    system: &str,
    schema: &serde_json::Value,
    user: &str,
    has_image: bool,
) -> Result<String, ModelError> {
    let spec = spec_for(model_id, has_image)?;
    let dir = models_dir().ok_or_else(|| unavailable("no models folder: set DR_MODELS_DIR"))?;
    answer_in(&Install::at(dir), engine, spec, system, schema, user).await
}

/// The model `model_id` names, if the program runs it and the question is
/// one it can be asked.
fn spec_for(model_id: &str, has_image: bool) -> Result<&'static ModelSpec, ModelError> {
    let known: Vec<&str> = MODELS.iter().map(|m| m.id).collect();
    let spec = model(model_id).ok_or_else(|| {
        let known = known.join(", ");
        unavailable(format!(
            "no local model is called {model_id:?}; the program runs: {known}"
        ))
    })?;
    if has_image {
        return Err(unavailable(
            "showing the local model a picture is not built yet",
        ));
    }
    Ok(spec)
}

async fn answer_in(
    install: &Install,
    engine: &Path,
    spec: &ModelSpec,
    system: &str,
    schema: &serde_json::Value,
    user: &str,
) -> Result<String, ModelError> {
    let weights = install.model_path(spec);
    if let Some(why) = given_up(engine, &weights) {
        return Err(unavailable(format!(
            "not asked again in this run, after: {why}"
        )));
    }
    ensure_engine(install, engine).await?;
    fetch_file(spec.url, &weights, spec.sha256, spec.bytes, spec.title).await?;
    let server = match server_for(install, engine, &weights, spec).await {
        Ok(s) => s,
        Err(e) => {
            // A model that did not load will not load for the next piece.
            give_up(engine, &weights, e.to_string());
            return Err(e);
        }
    };
    let answer = server.chat(spec, system, schema, user).await;
    match &answer {
        Err(ChatError::TimedOut) => {
            let n = server.timeouts.fetch_add(1, Ordering::SeqCst) + 1;
            if n >= TIMEOUTS_BEFORE_GIVING_UP {
                give_up(
                    engine,
                    &weights,
                    format!(
                        "{n} answers in a row took longer than {:?}; this \
                         computer is too slow for the model, which needs a graphics card \
                         with about 24 GB of memory",
                        install.answer_timeout
                    ),
                );
            }
        }
        _ => server.timeouts.store(0, Ordering::SeqCst),
    }
    answer.map_err(ChatError::into_model_error)
}

/// How many answers in a row may time out before a run stops asking. On a
/// computer with no usable graphics card every piece would otherwise wait
/// out [`ANSWER_TIMEOUT`].
const TIMEOUTS_BEFORE_GIVING_UP: u32 = 2;

/// Engines and weights this process has stopped asking, with the reason.
static GIVEN_UP: std::sync::Mutex<Vec<(PathBuf, PathBuf, String)>> =
    std::sync::Mutex::new(Vec::new());

fn given_up(engine: &Path, weights: &Path) -> Option<String> {
    let list = GIVEN_UP.lock().unwrap_or_else(|e| e.into_inner());
    list.iter()
        .find(|(e, w, _)| e == engine && w == weights)
        .map(|(_, _, why)| why.clone())
}

fn give_up(engine: &Path, weights: &Path, why: String) {
    let mut list = GIVEN_UP.lock().unwrap_or_else(|e| e.into_inner());
    list.push((engine.to_path_buf(), weights.to_path_buf(), why));
}

/// Ask again on a later run of this process.
///
/// `dr` is one run per process, so there giving up lasts exactly as long as
/// the run it is about. The console is one process over many runs, and
/// without this a single slow load — a cold 16.6 GB read, or a graphics card
/// busy for a moment — would make every later run in that session report its
/// pieces unread, citing a run that has ended, until the app was restarted.
pub fn ask_again() {
    GIVEN_UP.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Why one question got no answer.
enum ChatError {
    TimedOut,
    Other(ModelError),
}

impl ChatError {
    fn into_model_error(self) -> ModelError {
        match self {
            Self::TimedOut => ModelError::Unparseable {
                reason: format!("the local model: no answer within {ANSWER_TIMEOUT:?}"),
            },
            Self::Other(e) => e,
        }
    }
}

/// Make sure the server at `engine` is there, downloading the program's own
/// copy if that is the one named.
async fn ensure_engine(install: &Install, engine: &Path) -> Result<(), ModelError> {
    let ours = engine_in(&install.dir, &install.engine);
    if engine.is_file() {
        // Our own path holding something that is not our own build: the
        // score the reader would read under was taken on ours.
        if engine == ours
            && !sha256_of(engine)
                .map_err(|e| unavailable(format!("reading {}: {e}", engine.display())))?
                .eq_ignore_ascii_case(install.engine.server_sha256)
        {
            return Err(unavailable(format!(
                "the llama.cpp server at {} is not the build the program pinned ({}); move it \
                 aside, or name your own with --reader-tool",
                engine.display(),
                install.engine.build
            )));
        }
        return Ok(());
    }
    if engine != ours {
        return Err(unavailable(format!(
            "there is no llama.cpp server at {}",
            engine.display()
        )));
    }
    if !install.downloads_engine {
        return Err(unavailable(
            "the program downloads llama.cpp for Linux on x86-64 only; install llama.cpp \
             and name its `llama-server` with --reader-tool",
        ));
    }
    let home = install.dir.join("llama.cpp");
    let archive = home.join(format!("{}.tar.gz", install.engine.folder));
    fetch_file(
        install.engine.url,
        &archive,
        install.engine.sha256,
        install.engine.bytes,
        "llama.cpp",
    )
    .await?;
    unpack(&archive, &home, install.engine.folder)
        .map_err(|e| unavailable(format!("unpacking llama.cpp: {e}")))?;
    if engine.is_file() {
        Ok(())
    } else {
        Err(unavailable(format!(
            "llama.cpp's archive holds no {}",
            install.engine.server
        )))
    }
}

/// Unpack a `.tar.gz` whose one top folder is `folder` into `into`.
///
/// Unpacked beside its place and moved there whole, so a run that is killed
/// part-way never leaves a server without the libraries it loads.
fn unpack(archive: &Path, into: &Path, folder: &str) -> std::io::Result<()> {
    let staging = into.join(format!(".unpacking-{}-{}", folder, std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)?;
    let file = std::fs::File::open(archive)?;
    tar::Archive::new(flate2::read::GzDecoder::new(file)).unpack(&staging)?;
    let place = into.join(folder);
    // Whatever is there has no server in it, or we would not be unpacking.
    let _ = std::fs::remove_dir_all(&place);
    let moved = std::fs::rename(staging.join(folder), &place);
    let _ = std::fs::remove_dir_all(&staging);
    // Another run may have put it there first; the caller looks.
    if place.is_dir() { Ok(()) } else { moved }
}

/// The lowercase SHA-256 hex of a file.
fn sha256_of(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// The note beside a file that says its contents were checked.
fn checked_note(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".sha256");
    dest.with_file_name(name)
}

/// Make `dest` hold the file at `url` whose SHA-256 is `sha256`.
///
/// A file already there is hashed once and then trusted by its note; a
/// download that stopped part-way is resumed; a file with the wrong contents
/// is removed and reported, never used.
async fn fetch_file(
    url: &str,
    dest: &Path,
    sha256: &str,
    bytes: u64,
    what: &str,
) -> Result<(), ModelError> {
    let io = |doing: &str, e: std::io::Error| unavailable(format!("{doing} {what}: {e}"));
    let note = checked_note(dest);
    if dest.is_file() && std::fs::read_to_string(&note).is_ok_and(|n| n.trim() == sha256) {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io("making a folder for", e))?;
    }
    let check = |path: PathBuf| async move {
        tokio::task::spawn_blocking(move || sha256_of(&path))
            .await
            .expect("hashing does not panic")
    };
    if dest.is_file() {
        // Put there by hand or by an earlier version: checked once.
        if check(dest.to_path_buf())
            .await
            .map_err(|e| io("checking", e))?
            == sha256
        {
            std::fs::write(&note, sha256).map_err(|e| io("noting the check of", e))?;
            return Ok(());
        }
        return Err(unavailable(format!(
            "{} is not the {what} this program was scored with (its SHA-256 differs); \
             move it away and the program downloads its own",
            dest.display()
        )));
    }
    let part = {
        let mut name = dest.file_name().unwrap_or_default().to_os_string();
        name.push(".part");
        dest.with_file_name(name)
    };
    download(url, &part, bytes, what).await?;
    let got = check(part.clone()).await.map_err(|e| io("checking", e))?;
    if got != sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(unavailable(format!(
            "the download of {what} does not match its published SHA-256 \
             (wanted {sha256}, got {got}); nothing was kept"
        )));
    }
    std::fs::rename(&part, dest).map_err(|e| io("keeping", e))?;
    std::fs::write(&note, sha256).map_err(|e| io("noting the check of", e))?;
    Ok(())
}

/// Download `url` to `part`, carrying on from what `part` already holds.
async fn download(url: &str, part: &Path, bytes: u64, what: &str) -> Result<(), ModelError> {
    use std::io::Write;
    let failed = |e: String| unavailable(format!("downloading {what}: {e}"));
    let have = std::fs::metadata(part).map_or(0, |m| m.len());
    let client = reqwest::Client::builder()
        .user_agent(concat!("dr-sources/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| failed(e.to_string()))?;
    let mut request = client.get(url);
    if have > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let mut response = request.send().await.map_err(|e| failed(e.to_string()))?;
    let status = response.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        // Everything is already here; the caller checks it.
        return Ok(());
    }
    if !status.is_success() {
        return Err(failed(format!("the host answered {status}")));
    }
    let resumed = status == reqwest::StatusCode::PARTIAL_CONTENT;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(part)
        .map_err(|e| failed(e.to_string()))?;
    let mut done = if resumed { have } else { 0 };
    eprintln!(
        "local model: downloading {what} ({:.1} GB) to {}",
        bytes as f64 / 1e9,
        part.display()
    );
    let mut next_report = done / (bytes.max(20) / 20) + 1;
    // A transfer that sends nothing for this long has stalled; what is
    // already here is kept and the next run carries on from it.
    while let Some(chunk) = tokio::time::timeout(STALL_TIMEOUT, response.chunk())
        .await
        .map_err(|_| {
            failed(format!(
                "nothing arrived for {STALL_TIMEOUT:?}; run again to carry on"
            ))
        })?
        .map_err(|e| failed(e.to_string()))?
    {
        file.write_all(&chunk).map_err(|e| failed(e.to_string()))?;
        done += chunk.len() as u64;
        if done / (bytes.max(20) / 20) >= next_report {
            next_report = done / (bytes.max(20) / 20) + 1;
            eprintln!(
                "local model: {what} {}%",
                (done * 100 / bytes.max(1)).min(100)
            );
        }
    }
    Ok(())
}

/// A running llama.cpp server holding one model.
#[derive(Debug)]
struct Server {
    engine: PathBuf,
    weights: PathBuf,
    base: String,
    child: std::sync::Mutex<std::process::Child>,
    /// One question at a time, so an answer's time limit starts when the
    /// model starts on it and not while it waits behind another.
    turn: tokio::sync::Mutex<()>,
    /// Answers in a row that ran out of time.
    timeouts: AtomicU32,
    answer_timeout: Duration,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The servers this process started. Shared by every run in the process, so
/// the model is loaded once.
static SERVERS: tokio::sync::Mutex<Vec<Arc<Server>>> = tokio::sync::Mutex::const_new(Vec::new());

/// Stop every server this process started. A program that reads with the
/// local model calls this before it exits; one that is killed leaves a
/// server that frees the graphics card after ten idle minutes.
pub async fn stop_all() {
    SERVERS.lock().await.clear();
}

impl Server {
    fn is_running(&self) -> bool {
        self.child
            .lock()
            .is_ok_and(|mut c| matches!(c.try_wait(), Ok(None)))
    }

    async fn chat(
        &self,
        spec: &ModelSpec,
        system: &str,
        schema: &serde_json::Value,
        user: &str,
    ) -> Result<String, ChatError> {
        let _turn = self.turn.lock().await;
        let body = serde_json::json!({
            "model": spec.id,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user },
            ],
            "temperature": 0,
            "seed": 0,
            "response_format": {
                "type": "json_schema",
                "json_schema": { "name": "reading", "schema": schema, "strict": true },
            },
        });
        let failed = |reason: String| {
            ChatError::Other(ModelError::Unparseable {
                reason: format!("the local model: {reason}"),
            })
        };
        let lost = |e: reqwest::Error| match e.is_timeout() {
            true => ChatError::TimedOut,
            false => failed(e.to_string()),
        };
        // A client per question: a pooled connection does not outlive the
        // runtime that opened it, and a process can have several.
        let client = reqwest::Client::builder()
            .timeout(self.answer_timeout)
            .build()
            .map_err(|e| failed(e.to_string()))?;
        let response = client
            .post(format!("{}/v1/chat/completions", self.base))
            .json(&body)
            .send()
            .await
            .map_err(lost)?;
        let status = response.status();
        let text = response.text().await.map_err(lost)?;
        if !status.is_success() {
            let shown: String = text.chars().take(300).collect();
            return Err(failed(format!("answered {status}: {shown}")));
        }
        let v: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| failed(format!("its reply is not JSON: {e}")))?;
        let choice = &v["choices"][0];
        if choice["finish_reason"].as_str() == Some("length") {
            // Cut off, so the JSON is incomplete and is not a reading.
            return Err(ChatError::Other(ModelError::Truncated {
                max_tokens: spec.context,
            }));
        }
        choice["message"]["content"]
            .as_str()
            .filter(|t| !t.trim().is_empty())
            .map(str::to_string)
            .ok_or(ChatError::Other(ModelError::NoTextBlock))
    }
}

/// The running server for `engine` and `weights`, started if there is none.
async fn server_for(
    install: &Install,
    engine: &Path,
    weights: &Path,
    spec: &ModelSpec,
) -> Result<Arc<Server>, ModelError> {
    let mut servers = SERVERS.lock().await;
    servers.retain(|s| s.is_running());
    if let Some(s) = servers
        .iter()
        .find(|s| s.engine == engine && s.weights == weights)
    {
        return Ok(s.clone());
    }
    let server = Arc::new(start(install, engine, weights, spec).await?);
    servers.push(server.clone());
    Ok(server)
}

/// A port nothing is listening on.
fn free_port() -> std::io::Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port())
}

async fn start(
    install: &Install,
    engine: &Path,
    weights: &Path,
    spec: &ModelSpec,
) -> Result<Server, ModelError> {
    let port = match install.port {
        Some(p) => p,
        None => free_port().map_err(|e| unavailable(format!("finding a free port: {e}")))?,
    };
    let log_path = install.dir.join("llama-server.log");
    let log = std::fs::File::create(&log_path)
        .and_then(|f| Ok((f.try_clone()?, f)))
        .map_err(|e| unavailable(format!("writing {}: {e}", log_path.display())))?;
    let mut cmd = std::process::Command::new(engine);
    cmd.arg("-m")
        .arg(weights)
        .args([
            "-ngl",
            "99",
            "-np",
            "1",
            "--no-webui",
            "--host",
            "127.0.0.1",
        ])
        .args(["-c", &spec.context.to_string()])
        .args(["--reasoning-budget", &spec.thinking_budget.to_string()])
        .args(["--sleep-idle-seconds", &IDLE_SECONDS.to_string()])
        .args(["--port", &port.to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(log.0)
        .stderr(log.1);
    eprintln!("local model: loading {} (this takes a moment)", spec.title);
    let child = cmd
        .spawn()
        .map_err(|e| unavailable(format!("`{}` could not start: {e}", engine.display())))?;
    let server = Server {
        engine: engine.to_path_buf(),
        weights: weights.to_path_buf(),
        base: format!("http://127.0.0.1:{port}"),
        child: std::sync::Mutex::new(child),
        turn: tokio::sync::Mutex::new(()),
        timeouts: AtomicU32::new(0),
        answer_timeout: install.answer_timeout,
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| unavailable(e.to_string()))?;
    let deadline = std::time::Instant::now() + install.load_timeout;
    loop {
        if !server.is_running() {
            return Err(unavailable(format!(
                "llama.cpp stopped while loading the model: {}",
                last_lines(&log_path)
            )));
        }
        let healthy = client
            .get(format!("{}/health", server.base))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success());
        // Answered by our own server, not by another on a port we lost.
        if healthy && server.is_running() {
            return Ok(server);
        }
        if std::time::Instant::now() >= deadline {
            return Err(unavailable(format!(
                "the model did not load within {:?}: {}",
                install.load_timeout,
                last_lines(&log_path)
            )));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// The end of the server's log, for an error a person can act on.
fn last_lines(log: &Path) -> String {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().rev().take(3).collect();
    let tail: Vec<&str> = lines.into_iter().rev().collect();
    if tail.is_empty() {
        "it wrote no log".into()
    } else {
        tail.join(" | ").chars().take(400).collect()
    }
}

#[cfg(test)]
mod tests;
