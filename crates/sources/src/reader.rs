//! Reading a passage with a chosen model: Claude, ChatGPT or Gemini (`D-081`).
//!
//! Every provider gets the same task: [`anthropic::SYSTEM_PROMPT`], one
//! passage and one candidate pair, and a reply constrained to the same
//! schema, returned as the same [`RawProposal`]. So `dr_layer2::extract::verify`
//! checks every model's answer the same way, and the gold set scores every
//! model on the same 40 rows.
//!
//! What differs is only the wire format, and that a reading from any model is
//! **unmeasured** until the gold set has been scored with it. That second fact
//! is not held here: `dr_layer2::extract::ReadingTrust` decides whether a
//! verified reading may fill Slot 2, keyed on [`ReaderModel::fingerprint`].
//!
//! The OpenAI and Gemini request and response shapes follow each provider's
//! published API reference as read on 2026-11-21. Neither has been called
//! from this repository, so their parsers are tested against documented
//! shapes and not against a response either API actually sent (`D-038`).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

use crate::anthropic::{self, ExtractionRequest, MAX_TOKENS, ModelError, RawProposal};
use crate::cache::{CacheKey, CachedResponse};
use crate::http::Fetcher;
use dr_core::provenance::DbSource;

const OPENAI_ENDPOINT: &str = "https://api.openai.com/v1/responses";
const OPENAI_MODELS: &str = "https://api.openai.com/v1/models";
const GOOGLE_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";
const ANTHROPIC_MODELS: &str = "https://api.anthropic.com/v1/models";

/// Who serves the model, and how it is reached: a provider's API with a key,
/// or a provider's own command-line tool signed in to the person's account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Anthropic,
    #[serde(rename = "openai")]
    OpenAi,
    Google,
    /// Claude Code (`claude`), signed in to a Claude account (`D-081`).
    #[serde(rename = "claude-code")]
    ClaudeCode,
    /// The Codex CLI (`codex`), signed in to a ChatGPT account (`D-081`).
    Codex,
    /// An open model run on this computer by llama.cpp (`D-093`): no
    /// account, no key, and nothing leaves the machine.
    Local,
}

impl Provider {
    /// Reached through an API key.
    pub const ALL: [Self; 3] = [Self::Anthropic, Self::OpenAi, Self::Google];
    /// Reached through a signed-in command-line tool.
    pub const CLI: [Self; 2] = [Self::ClaudeCode, Self::Codex];
    /// Run on this computer.
    pub const LOCAL: [Self; 1] = [Self::Local];

    /// The command-line tool this provider runs, if it is one.
    pub const fn cli_binary(self) -> Option<&'static str> {
        match self {
            Self::ClaudeCode => Some("claude"),
            Self::Codex => Some("codex"),
            // llama.cpp's server, which the program downloads itself.
            Self::Local => Some("llama-server"),
            _ => None,
        }
    }

    /// The product people know the account by, then the company.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Anthropic => "Claude (Anthropic)",
            Self::OpenAi => "ChatGPT (OpenAI)",
            Self::Google => "Gemini (Google)",
            Self::ClaudeCode => "Claude (Claude Code)",
            Self::Codex => "ChatGPT (Codex CLI)",
            Self::Local => "Open model (on this computer)",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::Google => "google",
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Local => "local",
        }
    }

    /// The environment variable the command line reads the key from.
    pub const fn env_var(self) -> &'static str {
        match self {
            Self::Anthropic => "ANTHROPIC_API_KEY",
            Self::OpenAi => "OPENAI_API_KEY",
            Self::Google => "GEMINI_API_KEY",
            // Signed in through the tool itself; no key.
            Self::ClaudeCode | Self::Codex | Self::Local => "",
        }
    }

    /// Where a person makes an API key. A subscription login (claude.ai,
    /// ChatGPT, Gemini) does not authorise another app to call the models;
    /// an API key does, and is billed to the API account.
    pub const fn key_page(self) -> &'static str {
        match self {
            Self::Anthropic => "https://console.anthropic.com/settings/keys",
            Self::OpenAi => "https://platform.openai.com/api-keys",
            Self::Google => "https://aistudio.google.com/apikey",
            Self::ClaudeCode => "https://docs.claude.com/en/docs/claude-code/setup",
            Self::Codex => "https://github.com/openai/codex",
            Self::Local => crate::local_model::QWEN_27B.page,
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .chain(Self::CLI)
            .chain(Self::LOCAL)
            .find(|p| p.slug() == s)
    }

    /// Readings cache under their own source per provider, so one provider's
    /// answers are never served for another's request.
    fn cache_source(self) -> DbSource {
        DbSource::Other(format!("{}-extraction", self.slug()))
    }
}

/// One model at one provider: what reads a passage.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ReaderModel {
    pub provider: Provider,
    pub model: String,
}

impl std::fmt::Display for ReaderModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.provider.slug(), self.model)
    }
}

impl std::str::FromStr for ReaderModel {
    type Err = String;

    /// `provider:model`, as the command line's `--reader` takes it.
    fn from_str(s: &str) -> Result<Self, String> {
        let (p, m) = s
            .split_once(':')
            .ok_or_else(|| format!("expected provider:model, got {s:?}"))?;
        let provider = Provider::from_slug(p.trim()).ok_or_else(|| {
            format!(
                "unknown provider {p:?}: expected anthropic, openai, google, claude-code, codex or local"
            )
        })?;
        let model = m.trim();
        if model.is_empty() {
            return Err("the model is empty".into());
        }
        Ok(Self {
            provider,
            model: model.to_string(),
        })
    }
}

impl ReaderModel {
    pub fn new(provider: Provider, model: impl Into<String>) -> Self {
        Self {
            provider,
            model: model.into(),
        }
    }

    /// This reader as a signed-in tool: itself when it is one, and the same
    /// model through its company's tool when it is reached by API key.
    /// Gemini has no such tool here.
    pub fn as_signed_in_tool(&self) -> Option<Self> {
        let provider = match self.provider {
            Provider::ClaudeCode | Provider::Anthropic => Provider::ClaudeCode,
            Provider::Codex | Provider::OpenAi => Provider::Codex,
            Provider::Local => Provider::Local,
            Provider::Google => return None,
        };
        Some(Self::new(provider, self.model.clone()))
    }

    /// The model the extraction route has been scored with (`D-045`,
    /// `D-053`), and the command line's default.
    pub fn scored_default() -> Self {
        Self::new(Provider::Anthropic, anthropic::MODEL)
    }

    /// The settings that decide a local model's answers apart from the
    /// prompt: weights, engine build, window, thinking cap. `None` for a
    /// reader that has none of its own to state.
    pub fn local_settings(&self) -> Option<serde_json::Value> {
        (self.provider == Provider::Local)
            .then(|| crate::local_model::model(&self.model).map(|m| m.settings()))
            .flatten()
    }

    /// The reader a run uses when none is named: the open model that runs
    /// on this computer (`D-094`).
    pub fn default_reader() -> Self {
        Self::new(Provider::Local, crate::local_model::QWEN_27B.id)
    }

    /// The request this reader sends for `request`.
    pub fn body(&self, request: &ExtractionRequest<'_>) -> serde_json::Value {
        match self.provider {
            Provider::Anthropic => request.body_for(&self.model),
            Provider::OpenAi => json!({
                "model": self.model,
                "instructions": anthropic::SYSTEM_PROMPT,
                "input": [{ "role": "user", "content": request.user_message() }],
                "text": { "format": {
                    "type": "json_schema",
                    "name": "effect_size_reading",
                    "schema": nullable_by_type(),
                    "strict": true
                }},
                "max_output_tokens": MAX_TOKENS,
                // Not kept at OpenAI after answering: a passage can come
                // from a paper the team is reviewing for a patient.
                "store": false
            }),
            // What the tool is given. The tool's own framing is not in it, so
            // the fingerprint also names the provider, which is the tool.
            Provider::ClaudeCode => json!({
                "model": self.model,
                "system": anthropic::SYSTEM_PROMPT,
                "schema": anthropic::response_schema(),
                "args": CLAUDE_CODE_ARGS,
                "user": request.user_message()
            }),
            Provider::Codex => json!({
                "model": self.model,
                "developer_instructions": anthropic::SYSTEM_PROMPT,
                "schema": nullable_by_type(),
                "args": CODEX_ARGS,
                "user": request.user_message()
            }),
            // The model's settings are in it, so a change of weights, engine
            // or thinking limit is a new fingerprint.
            Provider::Local => json!({
                "settings": crate::local_model::model(&self.model)
                    .map_or(serde_json::Value::Null, |m| m.settings()),
                "model": self.model,
                "system": anthropic::SYSTEM_PROMPT,
                "schema": nullable_by_type(),
                "user": request.user_message()
            }),
            Provider::Google => json!({
                "systemInstruction": { "parts": [{ "text": anthropic::SYSTEM_PROMPT }] },
                "contents": [{ "role": "user", "parts": [{ "text": request.user_message() }] }],
                "generationConfig": {
                    "responseMimeType": "application/json",
                    "responseJsonSchema": nullable_by_type(),
                    "maxOutputTokens": MAX_TOKENS
                }
            }),
        }
    }

    /// Everything that decides an answer except the passage: provider,
    /// model, prompt, schema and settings. A gold-set score holds for this
    /// fingerprint and no other, so editing the prompt makes every score
    /// stale rather than silently carrying it over.
    pub fn fingerprint(&self) -> String {
        let probe = ExtractionRequest {
            pmid: 0,
            section: "",
            passage: "",
            chemical: "",
            gene: "",
        };
        let body = self.body(&probe);
        crate::figures::sha256_hex(format!("{self}\n{body}").as_bytes())
    }

    /// The cache query. The body identifies the request, except that
    /// Gemini names the model in the URL rather than the body.
    fn cache_query(&self, body: &serde_json::Value) -> String {
        match self.provider {
            Provider::Google => format!("{}\n{body}", self.model),
            _ => body.to_string(),
        }
    }

    /// The key a reading of `request` by this reader is cached under.
    pub fn cache_key_for(
        &self,
        request: &ExtractionRequest<'_>,
        as_of: Option<NaiveDate>,
    ) -> CacheKey {
        self.cache_key(&self.body(request), as_of)
    }

    fn cache_key(&self, body: &serde_json::Value, as_of: Option<NaiveDate>) -> CacheKey {
        let source = self.provider.cache_source();
        let query = self.cache_query(body);
        match as_of {
            Some(d) => CacheKey::new(source, query, d),
            None => CacheKey::today(source, query),
        }
    }
}

/// The extraction schema with `magnitude` nullable by a type list, which is
/// the form OpenAI's strict mode and Gemini's JSON Schema both document.
/// Claude keeps its own form, so its request and its cached readings are
/// unchanged.
fn nullable_by_type() -> serde_json::Value {
    let mut s = anthropic::response_schema();
    s["properties"]["magnitude"] = json!({ "type": ["number", "null"] });
    s
}

/// The environment's key for `provider`, if set and not blank.
pub fn api_key_from_env(provider: Provider) -> Option<String> {
    std::env::var(provider.env_var())
        .ok()
        .filter(|k| !k.trim().is_empty())
}

/// Ask `reader` to read one passage.
///
/// Cached per provider by request and date, exactly as
/// [`anthropic::extract_as_of`] is: a cached reading needs no key, the key is
/// needed only on a miss, and a miss is always written under today's date.
pub async fn extract(
    fetcher: &Fetcher,
    reader: &ReaderModel,
    api_key: Option<&str>,
    request: &ExtractionRequest<'_>,
    as_of: Option<NaiveDate>,
) -> Result<(RawProposal, CachedResponse), ModelError> {
    let tool = cli::find(reader.provider);
    extract_with_tool(fetcher, reader, api_key, request, as_of, tool).await
}

/// [`extract`], with the tool or local engine a reader that needs one runs,
/// or none: then only a cached reading is served.
pub async fn extract_with_tool(
    fetcher: &Fetcher,
    reader: &ReaderModel,
    api_key: Option<&str>,
    request: &ExtractionRequest<'_>,
    as_of: Option<NaiveDate>,
    tool: Option<std::path::PathBuf>,
) -> Result<(RawProposal, CachedResponse), ModelError> {
    let endpoint = match reader.provider {
        Provider::Anthropic => {
            return anthropic::extract_with_model(fetcher, &reader.model, api_key, request, as_of)
                .await;
        }
        Provider::ClaudeCode | Provider::Codex | Provider::Local => {
            return cli::extract_with(fetcher, reader, request, as_of, tool).await;
        }
        Provider::OpenAi => OPENAI_ENDPOINT.to_string(),
        Provider::Google => format!("{GOOGLE_BASE}/models/{}:generateContent", reader.model),
    };
    extract_at(fetcher, &endpoint, reader, api_key, request, as_of).await
}

async fn extract_at(
    fetcher: &Fetcher,
    endpoint: &str,
    reader: &ReaderModel,
    api_key: Option<&str>,
    request: &ExtractionRequest<'_>,
    as_of: Option<NaiveDate>,
) -> Result<(RawProposal, CachedResponse), ModelError> {
    let body = reader.body(request);
    let read_key = reader.cache_key(&body, as_of);
    let write_key = reader.cache_key(&body, None);
    let parse = |b: &str| parse_response(reader.provider, b);
    if let Ok(Some(hit)) = fetcher.cached(&read_key) {
        return Ok((parse(&hit.body)?, hit));
    }
    if as_of.is_some()
        && let Ok(Some(hit)) = fetcher.cached(&write_key)
    {
        return Ok((parse(&hit.body)?, hit));
    }
    let key = api_key.ok_or_else(|| ModelError::NoKeyFor {
        provider: reader.provider.label().into(),
        env: reader.provider.env_var().into(),
    })?;
    // The key travels in a header, never in the URL: a failed request's URL
    // is kept in the run's traffic record.
    let headers = auth_headers(reader.provider, key);
    let response = fetcher
        .post_json_with_headers(&write_key, endpoint, &body.to_string(), &headers)
        .await?;
    Ok((parse(&response.body)?, response))
}

fn auth_headers(provider: Provider, key: &str) -> Vec<(&'static str, String)> {
    match provider {
        Provider::ClaudeCode | Provider::Codex | Provider::Local => vec![],
        Provider::Anthropic => vec![
            ("x-api-key", key.to_string()),
            ("anthropic-version", anthropic::API_VERSION.to_string()),
        ],
        Provider::OpenAi => vec![("authorization", format!("Bearer {key}"))],
        Provider::Google => vec![("x-goog-api-key", key.to_string())],
    }
}

/// A provider's response, read into a proposal. Refusals and truncations are
/// errors, never readings, for the reason [`anthropic::parse_response`] gives.
pub fn parse_response(provider: Provider, body: &str) -> Result<RawProposal, ModelError> {
    let text = match provider {
        Provider::Anthropic => return anthropic::parse_response(body),
        Provider::ClaudeCode => cli::claude_code_text(body)?,
        Provider::Codex | Provider::Local => body.to_string(),
        Provider::OpenAi => openai_text(body)?,
        Provider::Google => google_text(body)?,
    };
    serde_json::from_str(text.trim()).map_err(|e| ModelError::Unparseable {
        reason: format!("proposal: {e}"),
    })
}

#[derive(Deserialize)]
struct OpenAiResponse {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    incomplete_details: Option<OpenAiIncomplete>,
    #[serde(default)]
    output: Vec<OpenAiItem>,
}

#[derive(Deserialize)]
struct OpenAiIncomplete {
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiItem {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    content: Vec<OpenAiContent>,
}

#[derive(Deserialize)]
struct OpenAiContent {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    refusal: String,
}

fn openai_text(body: &str) -> Result<String, ModelError> {
    let r: OpenAiResponse = serde_json::from_str(body).map_err(|e| ModelError::Unparseable {
        reason: format!("response envelope: {e}"),
    })?;
    if r.status.as_deref() == Some("incomplete") {
        let reason = r
            .incomplete_details
            .and_then(|d| d.reason)
            .unwrap_or_else(|| "unstated".into());
        return Err(if reason == "max_output_tokens" {
            ModelError::Truncated {
                max_tokens: MAX_TOKENS,
            }
        } else {
            ModelError::Refused {
                category: reason,
                explanation: "the response is incomplete".into(),
            }
        });
    }
    let messages = r.output.iter().filter(|i| i.kind == "message");
    let mut text = String::new();
    for c in messages.flat_map(|m| &m.content) {
        match c.kind.as_str() {
            "refusal" => {
                return Err(ModelError::Refused {
                    category: "refusal".into(),
                    explanation: c.refusal.clone(),
                });
            }
            "output_text" => text.push_str(&c.text),
            _ => {}
        }
    }
    if text.trim().is_empty() {
        return Err(ModelError::NoTextBlock);
    }
    Ok(text)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleResponse {
    #[serde(default)]
    candidates: Vec<GoogleCandidate>,
    #[serde(default)]
    prompt_feedback: Option<GoogleFeedback>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleFeedback {
    #[serde(default)]
    block_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleCandidate {
    #[serde(default)]
    content: Option<GoogleContent>,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct GoogleContent {
    #[serde(default)]
    parts: Vec<GooglePart>,
}

#[derive(Deserialize)]
struct GooglePart {
    #[serde(default)]
    text: String,
    #[serde(default)]
    thought: bool,
}

fn google_text(body: &str) -> Result<String, ModelError> {
    let r: GoogleResponse = serde_json::from_str(body).map_err(|e| ModelError::Unparseable {
        reason: format!("response envelope: {e}"),
    })?;
    if let Some(reason) = r.prompt_feedback.and_then(|f| f.block_reason) {
        return Err(ModelError::Refused {
            category: reason,
            explanation: "the prompt was blocked".into(),
        });
    }
    let c = r
        .candidates
        .into_iter()
        .next()
        .ok_or(ModelError::NoTextBlock)?;
    match c.finish_reason.as_deref() {
        None | Some("STOP") => {}
        Some("MAX_TOKENS") => {
            return Err(ModelError::Truncated {
                max_tokens: MAX_TOKENS,
            });
        }
        Some(other) => {
            return Err(ModelError::Refused {
                category: other.to_string(),
                explanation: "the candidate stopped before a complete answer".into(),
            });
        }
    }
    // Thought parts carry reasoning, not the answer.
    let text: String = c
        .content
        .map(|c| c.parts)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| !p.thought)
        .map(|p| p.text)
        .collect();
    if text.trim().is_empty() {
        return Err(ModelError::NoTextBlock);
    }
    Ok(text)
}

/// Claude Code's flags for one reading: print mode, no tools, no session
/// saved, no settings or MCP servers from the machine, structured output.
/// The model, system prompt and schema are added per call.
pub const CLAUDE_CODE_ARGS: &[&str] = &[
    "-p",
    "--output-format",
    "json",
    "--tools",
    "",
    "--no-session-persistence",
    "--strict-mcp-config",
    "--setting-sources",
    "",
];

/// Codex's flags for one reading: non-interactive, read-only sandbox, no
/// session saved, prompt on stdin. The model, instructions, schema and
/// output file are added per call.
pub const CODEX_ARGS: &[&str] = &[
    "exec",
    "--ephemeral",
    "--skip-git-repo-check",
    "--sandbox",
    "read-only",
    "--color",
    "never",
];

/// Running a signed-in command-line tool as the reader (`D-081`).
pub mod cli {
    use super::*;

    /// Environment variables that make a tool bill an API key instead of
    /// the signed-in account. Claude Code in `-p` mode uses
    /// `ANTHROPIC_API_KEY` whenever it is set, so a key exported for the
    /// command line's API reader would silently move the console's readings
    /// onto it. Removed from every tool run and every sign-in check.
    pub const API_KEY_VARS: &[&str] = &[
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "OPENAI_API_KEY",
        "CODEX_API_KEY",
    ];

    /// Where `provider`'s tool is, if it is on `PATH`.
    pub fn find(provider: Provider) -> Option<std::path::PathBuf> {
        if provider == Provider::Local {
            // The program's own copy, which it downloads on first use where
            // one is built for this computer. Elsewhere there is none
            // unless the person put one there.
            return crate::local_model::engine_path().filter(|p| {
                p.is_file() || crate::local_model::engine_is_built_for_this_computer()
            });
        }
        let name = provider.cli_binary()?;
        let path = std::env::var_os("PATH")?;
        let exts: Vec<String> = if cfg!(windows) {
            std::env::var("PATHEXT")
                .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
                .split(';')
                .map(str::to_ascii_lowercase)
                .collect()
        } else {
            vec![String::new()]
        };
        std::env::split_paths(&path).find_map(|dir| {
            exts.iter()
                .map(|e| dir.join(format!("{name}{e}")))
                .find(|p| p.is_file())
        })
    }

    /// The llama.cpp server at `bin`, when the reader is the local model and
    /// that server is not the program's own pinned build. Its readings are
    /// another reader's: the pinned build is what the fingerprint names.
    pub fn named_engine(reader: &ReaderModel, bin: Option<&std::path::Path>) -> Option<String> {
        let bin = bin.filter(|_| reader.provider == Provider::Local)?;
        (Some(bin) != crate::local_model::engine_path().as_deref())
            .then(|| bin.display().to_string())
    }

    /// [`extract`] with the tool at `bin`, or none installed.
    pub(super) async fn extract_with(
        fetcher: &Fetcher,
        reader: &ReaderModel,
        request: &ExtractionRequest<'_>,
        as_of: Option<NaiveDate>,
        bin: Option<std::path::PathBuf>,
    ) -> Result<(RawProposal, CachedResponse), ModelError> {
        let body = reader.body(request);
        // A reading through an engine the person named is kept apart from
        // one through the program's own build.
        let mut keyed = body.clone();
        if let Some(engine) = named_engine(reader, bin.as_deref()) {
            keyed["engine_named_by_the_person"] = engine.into();
        }
        let read_key = reader.cache_key(&keyed, as_of);
        let write_key = reader.cache_key(&keyed, None);
        let parse = |b: &str| parse_response(reader.provider, b);
        if let Ok(Some(hit)) = fetcher.cached(&read_key) {
            return Ok((parse(&hit.body)?, hit));
        }
        if as_of.is_some()
            && let Ok(Some(hit)) = fetcher.cached(&write_key)
        {
            return Ok((parse(&hit.body)?, hit));
        }
        let Some(bin) = bin else {
            fetcher.record_tool_failure(&write_key, reader.provider.label());
            return Err(unavailable(
                reader.provider,
                format!(
                    "the `{}` command-line tool is not installed",
                    reader.provider.cli_binary().unwrap_or("")
                ),
            ));
        };
        fetcher.count_tool_run();
        // Parsed before it is kept: a failed run is never cached.
        let proposal = match run(
            &bin,
            reader,
            anthropic::SYSTEM_PROMPT,
            &anthropic::response_schema(),
            &nullable_by_type(),
            &request.user_message(),
            None,
        )
        .await
        .and_then(|output| Ok((parse(&output)?, output)))
        {
            Ok(p) => p,
            Err(e) => {
                fetcher.record_tool_failure(&write_key, reader.provider.label());
                return Err(e);
            }
        };
        let cached = fetcher.store(&write_key, &proposal.1)?;
        Ok((proposal.0, cached))
    }

    fn unavailable(provider: Provider, why: String) -> ModelError {
        ModelError::ToolUnavailable {
            provider: provider.label().into(),
            why,
        }
    }

    /// Run the tool once and return what is cached: Claude Code's JSON
    /// result, or Codex's final message.
    async fn run(
        bin: &std::path::Path,
        reader: &ReaderModel,
        system: &str,
        claude_schema: &serde_json::Value,
        codex_schema: &serde_json::Value,
        user: &str,
        image: Option<&QuestionImage<'_>>,
    ) -> Result<String, ModelError> {
        use tokio::io::AsyncWriteExt;
        let provider = reader.provider;
        if provider == Provider::Local {
            return crate::local_model::answer(
                bin,
                &reader.model,
                system,
                codex_schema,
                user,
                image.is_some(),
            )
            .await;
        }
        if image.is_some() && provider != Provider::ClaudeCode {
            return Err(unavailable(
                provider,
                "showing it an image is built for Claude Code only".into(),
            ));
        }
        // An empty folder, so the tool reads no project file and no
        // instructions from wherever the app was started.
        let dir = tempfile::tempdir().map_err(|e| ModelError::Unparseable {
            reason: format!("creating a working folder: {e}"),
        })?;
        let out_file = dir.path().join("last-message.json");
        let mut cmd = tokio::process::Command::new(bin);
        cmd.current_dir(dir.path());
        for var in API_KEY_VARS {
            cmd.env_remove(var);
        }
        match provider {
            Provider::ClaudeCode => {
                // From a file, not an argument: on Windows an npm install is
                // `claude.cmd`, and Rust refuses a batch-file argument with a
                // newline in it, which the prompt has.
                let prompt = dir.path().join("system-prompt.txt");
                std::fs::write(&prompt, system).map_err(|e| ModelError::Unparseable {
                    reason: format!("writing the prompt: {e}"),
                })?;
                // An image goes in as a message, which Claude Code takes
                // only as a stream of JSON lines, answered the same way.
                let streamed = ["--input-format", "stream-json", "--verbose"];
                cmd.args(CLAUDE_CODE_ARGS.iter().map(|a| match (*a, image) {
                    ("json", Some(_)) => "stream-json",
                    (a, _) => a,
                }))
                .args(image.map(|_| streamed.as_slice()).unwrap_or_default())
                .arg("--model")
                .arg(&reader.model)
                .arg("--system-prompt-file")
                .arg(&prompt)
                .arg("--json-schema")
                .arg(claude_schema.to_string());
            }
            Provider::Codex => {
                let schema = dir.path().join("schema.json");
                std::fs::write(&schema, codex_schema.to_string()).map_err(|e| {
                    ModelError::Unparseable {
                        reason: format!("writing the schema: {e}"),
                    }
                })?;
                let instructions =
                    serde_json::to_string(system).expect("a string always serializes");
                cmd.args(CODEX_ARGS)
                    .arg("--model")
                    .arg(&reader.model)
                    .arg("-c")
                    .arg(format!("developer_instructions={instructions}"))
                    .arg("--output-schema")
                    .arg(&schema)
                    .arg("--output-last-message")
                    .arg(&out_file)
                    .arg("-");
            }
            _ => unreachable!("only command-line providers run a tool"),
        }
        cmd.stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| {
            unavailable(
                provider,
                format!("`{}` could not start: {e}", bin.display()),
            )
        })?;
        let sent = match image {
            Some(image) => image.message(user),
            None => user.to_string(),
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(sent.as_bytes()).await;
        }
        let out = tokio::time::timeout(anthropic::TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| ModelError::Unparseable {
                reason: format!(
                    "{} did not answer within {:?}",
                    provider.label(),
                    anthropic::TIMEOUT
                ),
            })?
            .map_err(|e| ModelError::Unparseable {
                reason: format!("running {}: {e}", provider.label()),
            })?;
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        match provider {
            Provider::ClaudeCode => {
                if image.is_none()
                    && !out.status.success()
                    && serde_json::from_str::<serde_json::Value>(&stdout).is_err()
                {
                    return Err(failed(provider, &out.stderr));
                }
                match image {
                    None => Ok(stdout),
                    Some(_) => result_line(&stdout).ok_or_else(|| failed(provider, &out.stderr)),
                }
            }
            _ => {
                if !out.status.success() {
                    return Err(failed(provider, &out.stderr));
                }
                std::fs::read_to_string(&out_file).map_err(|e| ModelError::Unparseable {
                    reason: format!("reading Codex's final message: {e}"),
                })
            }
        }
    }

    #[derive(Debug)]
    /// One structured question for a signed-in tool that is not a paper
    /// reading. `schema` must suit both tools: every property required, no
    /// extra properties, no nullable types.
    pub struct ToolQuestion<'a> {
        pub system: &'a str,
        pub schema: serde_json::Value,
        pub user: &'a str,
        /// A picture shown with the question. Claude Code only.
        pub image: Option<QuestionImage<'a>>,
    }

    /// One image shown with a question.
    #[derive(Debug, Clone, Copy)]
    pub struct QuestionImage<'a> {
        /// `image/jpeg`, `image/png`.
        pub mime: &'a str,
        pub bytes: &'a [u8],
    }

    impl QuestionImage<'_> {
        /// The one input line Claude Code reads: a user message holding the
        /// image and then the text.
        pub fn message(&self, text: &str) -> String {
            use base64::Engine as _;
            let data = base64::engine::general_purpose::STANDARD.encode(self.bytes);
            let mut line = serde_json::json!({
                "type": "user",
                "message": { "role": "user", "content": [
                    { "type": "image",
                      "source": { "type": "base64", "media_type": self.mime, "data": data } },
                    { "type": "text", "text": text }
                ]}
            })
            .to_string();
            line.push('\n');
            line
        }
    }

    /// The `result` line of Claude Code's streamed output, which has the
    /// shape of its whole output when it is not streaming.
    pub(super) fn result_line(stdout: &str) -> Option<String> {
        stdout
            .lines()
            .rev()
            .find(|l| {
                serde_json::from_str::<serde_json::Value>(l)
                    .is_ok_and(|v| v["type"].as_str() == Some("result"))
            })
            .map(str::to_string)
    }

    /// Ask `reader`'s signed-in tool one question and return its structured
    /// answer. Nothing is cached: the answer is a draft for a person, not a
    /// source a run reads.
    pub async fn ask(
        reader: &ReaderModel,
        question: &ToolQuestion<'_>,
    ) -> Result<serde_json::Value, ModelError> {
        ask_with(reader, question, find(reader.provider)).await
    }

    /// [`ask`] with the tool at `bin`, or none installed.
    pub async fn ask_with(
        reader: &ReaderModel,
        question: &ToolQuestion<'_>,
        bin: Option<std::path::PathBuf>,
    ) -> Result<serde_json::Value, ModelError> {
        let Some(name) = reader.provider.cli_binary() else {
            return Err(unavailable(
                reader.provider,
                "this question goes through a signed-in tool: Claude Code or the Codex CLI".into(),
            ));
        };
        let Some(bin) = bin else {
            return Err(unavailable(
                reader.provider,
                format!("the `{name}` command-line tool is not installed"),
            ));
        };
        let output = run(
            &bin,
            reader,
            question.system,
            &question.schema,
            &question.schema,
            question.user,
            question.image.as_ref(),
        )
        .await?;
        let text = match reader.provider {
            Provider::ClaudeCode => claude_code_text(&output)?,
            _ => output,
        };
        serde_json::from_str(text.trim()).map_err(|e| ModelError::Unparseable {
            reason: format!("{}'s answer is not JSON: {e}", reader.provider.label()),
        })
    }

    /// [`ask`], kept: the answer is cached under `(tool and purpose, the
    /// whole question, today)`, so a run that rests on it can be replayed
    /// within the day (invariant 4). A failed or unparseable run is never
    /// cached.
    pub async fn ask_cached(
        fetcher: &Fetcher,
        reader: &ReaderModel,
        question: &ToolQuestion<'_>,
        purpose: &str,
    ) -> Result<(serde_json::Value, CachedResponse), ModelError> {
        ask_cached_with(fetcher, reader, question, purpose, find(reader.provider)).await
    }

    /// [`ask_cached`] with the tool at `bin`, or none installed.
    pub async fn ask_cached_with(
        fetcher: &Fetcher,
        reader: &ReaderModel,
        question: &ToolQuestion<'_>,
        purpose: &str,
        bin: Option<std::path::PathBuf>,
    ) -> Result<(serde_json::Value, CachedResponse), ModelError> {
        ask_cached_as_of(fetcher, reader, question, purpose, bin, None, &|_| Ok(())).await
    }

    /// Where the answer to `question` is kept: under the tool and purpose,
    /// the whole question and the date.
    fn question_key(
        reader: &ReaderModel,
        question: &ToolQuestion<'_>,
        purpose: &str,
        date: chrono::NaiveDate,
        bin: Option<&std::path::Path>,
    ) -> CacheKey {
        CacheKey::new(
            dr_core::provenance::DbSource::Other(format!("{}-{purpose}", reader.provider.slug())),
            format!(
                "{}{}\n{}\n{}\n{}\n{}",
                reader.fingerprint(),
                named_engine(reader, bin).map_or(String::new(), |e| format!(
                    "\nengine named by the person: {e}"
                )),
                question.system,
                question.schema,
                question.user,
                // A picture is part of the question.
                question.image.as_ref().map_or(String::new(), |i| {
                    use sha2::Digest;
                    format!("{}:{:x?}", i.mime, sha2::Sha256::digest(i.bytes).as_slice())
                })
            ),
            date,
        )
    }

    /// Put `answer` into the cache as the tool's answer to `question` on
    /// `date`, for tests and tools that must not run a model.
    pub fn store_answer(
        fetcher: &Fetcher,
        reader: &ReaderModel,
        question: &ToolQuestion<'_>,
        purpose: &str,
        answer: &serde_json::Value,
        date: chrono::NaiveDate,
    ) -> Result<(), ModelError> {
        let body = match reader.provider {
            Provider::ClaudeCode => serde_json::json!({
                "type": "result", "subtype": "success", "is_error": false,
                "structured_output": answer,
            })
            .to_string(),
            _ => answer.to_string(),
        };
        let key = question_key(reader, question, purpose, date, None);
        fetcher.store(&key, &body)?;
        Ok(())
    }

    /// [`ask_cached_with`], or with `as_of`, the answer cached on that date
    /// and nothing else: the tool is not run, and a question with no answer
    /// from that day is an error (`D-048`). The same question, model and
    /// instructions gave that answer, and no later date makes it another.
    /// An answer `accept` refuses is an error and is not cached, so a
    /// malformed one is asked for again.
    pub async fn ask_cached_as_of(
        fetcher: &Fetcher,
        reader: &ReaderModel,
        question: &ToolQuestion<'_>,
        purpose: &str,
        bin: Option<std::path::PathBuf>,
        as_of: Option<chrono::NaiveDate>,
        accept: &dyn Fn(&serde_json::Value) -> Result<(), String>,
    ) -> Result<(serde_json::Value, CachedResponse), ModelError> {
        let key = question_key(
            reader,
            question,
            purpose,
            as_of.unwrap_or_else(|| chrono::Utc::now().date_naive()),
            bin.as_deref(),
        );
        let parse = |output: &str| -> Result<serde_json::Value, ModelError> {
            let text = match reader.provider {
                Provider::ClaudeCode => claude_code_text(output)?,
                _ => output.to_string(),
            };
            serde_json::from_str(text.trim()).map_err(|e| ModelError::Unparseable {
                reason: format!("{}'s answer is not JSON: {e}", reader.provider.label()),
            })
        };
        if let Ok(Some(hit)) = fetcher.cached(&key) {
            return Ok((parse(&hit.body)?, hit));
        }
        if let Some(date) = as_of {
            return Err(unavailable(
                reader.provider,
                format!("no answer to this question was cached on {date}"),
            ));
        }
        let (Some(_), Some(bin)) = (reader.provider.cli_binary(), bin) else {
            fetcher.record_tool_failure(&key, reader.provider.label());
            return Err(unavailable(
                reader.provider,
                "this question goes through a signed-in tool (Claude Code or the Codex CLI), and it is not installed".into(),
            ));
        };
        fetcher.count_tool_run();
        let answered = run(
            &bin,
            reader,
            question.system,
            &question.schema,
            &question.schema,
            question.user,
            question.image.as_ref(),
        )
        .await
        .and_then(|output| {
            let value = parse(&output)?;
            accept(&value).map_err(|reason| ModelError::Unparseable { reason })?;
            Ok((value, output))
        });
        match answered {
            Ok((value, output)) => Ok((value, fetcher.store(&key, &output)?)),
            Err(e) => {
                fetcher.record_tool_failure(&key, reader.provider.label());
                Err(e)
            }
        }
    }

    fn failed(provider: Provider, stderr: &[u8]) -> ModelError {
        let text: String = String::from_utf8_lossy(stderr).chars().take(400).collect();
        ModelError::Unparseable {
            reason: format!("{} failed: {}", provider.label(), text.trim()),
        }
    }

    /// The proposal in Claude Code's `--output-format json` result.
    pub(super) fn claude_code_text(body: &str) -> Result<String, ModelError> {
        let v: serde_json::Value =
            serde_json::from_str(body).map_err(|e| ModelError::Unparseable {
                reason: format!("Claude Code's result: {e}"),
            })?;
        if v["is_error"].as_bool() == Some(true) || v["subtype"].as_str() != Some("success") {
            return Err(ModelError::Refused {
                // An auth or API error reports `subtype: "success"` with
                // `is_error: true`; that is not a category.
                category: v["subtype"]
                    .as_str()
                    .filter(|s| *s != "success")
                    .unwrap_or("error")
                    .to_string(),
                explanation: v["result"]
                    .as_str()
                    .unwrap_or("no explanation")
                    .chars()
                    .take(300)
                    .collect(),
            });
        }
        match &v["structured_output"] {
            serde_json::Value::Object(_) => Ok(v["structured_output"].to_string()),
            _ => v["result"]
                .as_str()
                .filter(|t| !t.trim().is_empty())
                .map(str::to_string)
                .ok_or(ModelError::NoTextBlock),
        }
    }
}

/// A model a signed-in account can use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: Option<String>,
}

/// How long listing a provider's models may take.
const LIST_TIMEOUT: Duration = Duration::from_secs(30);

/// The models `api_key` can use at `provider`. Also how a key is checked
/// before it is kept: a key the provider refuses lists nothing.
///
/// Not cached. A model list is not evidence and holds no answer.
pub async fn list_models(provider: Provider, api_key: &str) -> Result<Vec<ModelInfo>, String> {
    let base = match provider {
        Provider::ClaudeCode | Provider::Codex => {
            return Err(format!("{} lists no models", provider.label()));
        }
        // The models the program itself can run; nothing is asked.
        Provider::Local => {
            return Ok(crate::local_model::MODELS
                .iter()
                .map(|m| ModelInfo {
                    id: m.id.to_string(),
                    display_name: Some(m.title.to_string()),
                })
                .collect());
        }
        Provider::Anthropic => ANTHROPIC_MODELS.to_string(),
        Provider::OpenAi => OPENAI_MODELS.to_string(),
        Provider::Google => format!("{GOOGLE_BASE}/models"),
    };
    list_models_at(provider, api_key, &base).await
}

/// [`list_models`] from `models_url`, the provider's model-list endpoint.
async fn list_models_at(
    provider: Provider,
    api_key: &str,
    models_url: &str,
) -> Result<Vec<ModelInfo>, String> {
    let client = reqwest::Client::builder()
        .timeout(LIST_TIMEOUT)
        .build()
        .map_err(|e| format!("building the http client: {e}"))?;
    let get = |url: String| {
        let mut req = client.get(url);
        for (name, value) in auth_headers(provider, api_key) {
            req = req.header(name, value);
        }
        async move {
            let resp = req
                .send()
                .await
                .map_err(|e| format!("request failed: {e}"))?;
            let status = resp.status();
            let text = resp
                .text()
                .await
                .map_err(|e| format!("reading the reply: {e}"))?;
            if !status.is_success() {
                let excerpt: String = crate::http::scrub(&text, api_key)
                    .chars()
                    .take(300)
                    .collect();
                return Err(format!(
                    "{} refused the key (HTTP {status}): {excerpt}",
                    provider.label()
                ));
            }
            serde_json::from_str::<serde_json::Value>(&text)
                .map_err(|e| format!("the model list did not parse: {e}"))
        }
    };
    let mut out = Vec::new();
    match provider {
        Provider::ClaudeCode | Provider::Codex | Provider::Local => {}
        Provider::Anthropic => {
            let mut after: Option<String> = None;
            loop {
                let url = match &after {
                    Some(a) => format!("{models_url}?limit=1000&after_id={a}"),
                    None => format!("{models_url}?limit=1000"),
                };
                let v = get(url).await?;
                out.extend(models_anthropic(&v));
                match (v["has_more"].as_bool(), v["last_id"].as_str()) {
                    (Some(true), Some(last)) => after = Some(last.to_string()),
                    _ => break,
                }
            }
        }
        Provider::OpenAi => out.extend(models_openai(&get(models_url.into()).await?)),
        Provider::Google => {
            let mut token: Option<String> = None;
            loop {
                let url = match &token {
                    Some(t) => format!("{models_url}?pageSize=1000&pageToken={t}"),
                    None => format!("{models_url}?pageSize=1000"),
                };
                let v = get(url).await?;
                out.extend(models_google(&v));
                match v["nextPageToken"].as_str() {
                    Some(t) if !t.is_empty() => token = Some(t.to_string()),
                    _ => break,
                }
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out.dedup_by(|a, b| a.id == b.id);
    Ok(out)
}

fn models_anthropic(v: &serde_json::Value) -> Vec<ModelInfo> {
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            Some(ModelInfo {
                id: m["id"].as_str()?.to_string(),
                display_name: m["display_name"].as_str().map(str::to_string),
            })
        })
        .collect()
}

fn models_openai(v: &serde_json::Value) -> Vec<ModelInfo> {
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            Some(ModelInfo {
                id: m["id"].as_str()?.to_string(),
                display_name: None,
            })
        })
        .collect()
}

/// Only models that answer `generateContent`, the method this reader calls.
fn models_google(v: &serde_json::Value) -> Vec<ModelInfo> {
    v["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            m["supportedGenerationMethods"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x == "generateContent"))
        })
        .filter_map(|m| {
            let name = m["name"].as_str()?;
            Some(ModelInfo {
                id: name.strip_prefix("models/").unwrap_or(name).to_string(),
                display_name: m["displayName"].as_str().map(str::to_string),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cache;
    use crate::test_support::scratch;

    fn request() -> ExtractionRequest<'static> {
        ExtractionRequest {
            pmid: 22028826,
            section: "RESULTS",
            passage: "Nabumetone increased utrophin mRNA 1.8-fold in C2C12 myotubes.",
            chemical: "Nabumetone",
            gene: "utrophin",
        }
    }

    const PROPOSAL: &str = r#"{"supports_effect_size":true,"agent":"Nabumetone","agent_is_a_compound":true,"measured_entity":"utrophin mRNA","measured_entity_is_the_gene_product":true,"magnitude":1.8,"magnitude_kind":"fold","direction":"increase","measurand":"transcript","system":"C2C12 myotubes","condition":"","quote":"Nabumetone increased utrophin mRNA 1.8-fold","rejection_reason":""}"#;

    #[test]
    fn a_reader_names_its_provider_and_model_and_parses_back() {
        let r: ReaderModel = "openai:gpt-6.2-astra".parse().unwrap();
        assert_eq!(r, ReaderModel::new(Provider::OpenAi, "gpt-6.2-astra"));
        assert_eq!(r.to_string(), "openai:gpt-6.2-astra");
        assert!("claude-opus-5-5".parse::<ReaderModel>().is_err());
        assert!("mistral:large".parse::<ReaderModel>().is_err());
        assert!("google: ".parse::<ReaderModel>().is_err());
        assert_eq!(
            ReaderModel::scored_default().to_string(),
            format!("anthropic:{}", anthropic::MODEL)
        );
    }

    #[test]
    fn the_scored_model_sends_exactly_the_request_its_readings_were_cached_under() {
        let req = request();
        assert_eq!(
            ReaderModel::scored_default().body(&req),
            req.body(),
            "choosing the scored model must not miss the readings already on disk"
        );
    }

    #[test]
    fn a_fingerprint_changes_with_the_model_and_not_with_the_passage() {
        let a = ReaderModel::scored_default();
        let b = ReaderModel::new(Provider::Anthropic, "claude-sonnet-5-5");
        let c = ReaderModel::new(Provider::Google, anthropic::MODEL);
        assert_ne!(a.fingerprint(), b.fingerprint());
        assert_ne!(a.fingerprint(), c.fingerprint());
        assert_eq!(a.fingerprint(), a.clone().fingerprint());
    }

    #[test]
    fn every_provider_is_asked_the_same_question_under_the_same_schema() {
        let req = request();
        for p in [Provider::OpenAi, Provider::Google] {
            let body = ReaderModel::new(p, "m").body(&req).to_string();
            assert!(
                body.contains("Seven rules decide almost every case"),
                "{p:?}"
            );
            assert!(body.contains("Candidate gene mention: utrophin"), "{p:?}");
            assert!(body.contains("\"rejection_reason\""), "{p:?}");
            assert!(body.contains("[\"number\",\"null\"]"), "{p:?}");
        }
        let openai = ReaderModel::new(Provider::OpenAi, "m").body(&req);
        assert_eq!(openai["store"], false, "a passage is not kept at OpenAI");
        assert_eq!(openai["text"]["format"]["strict"], true);
    }

    #[test]
    fn openai_answers_refusals_and_truncations_are_told_apart() {
        let ok = json!({"status":"completed","output":[
            {"type":"reasoning","content":[]},
            {"type":"message","role":"assistant","content":[{"type":"output_text","text":PROPOSAL}]}
        ]});
        let p = parse_response(Provider::OpenAi, &ok.to_string()).unwrap();
        assert_eq!(p.magnitude, Some(1.8));
        let refusal = json!({"status":"completed","output":[
            {"type":"message","content":[{"type":"refusal","refusal":"no"}]}]});
        assert!(matches!(
            parse_response(Provider::OpenAi, &refusal.to_string()),
            Err(ModelError::Refused { .. })
        ));
        let cut = json!({"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"output":[]});
        assert!(matches!(
            parse_response(Provider::OpenAi, &cut.to_string()),
            Err(ModelError::Truncated { .. })
        ));
        let filtered =
            json!({"status":"incomplete","incomplete_details":{"reason":"content_filter"}});
        assert!(matches!(
            parse_response(Provider::OpenAi, &filtered.to_string()),
            Err(ModelError::Refused { category, .. }) if category == "content_filter"
        ));
        assert!(matches!(
            parse_response(Provider::OpenAi, r#"{"output":[]}"#),
            Err(ModelError::NoTextBlock)
        ));
    }

    #[test]
    fn gemini_answers_skip_thoughts_and_a_block_is_a_refusal() {
        let ok = json!({"candidates":[{"content":{"role":"model","parts":[
            {"text":"thinking about it","thought":true},{"text":PROPOSAL}]},"finishReason":"STOP"}]});
        let p = parse_response(Provider::Google, &ok.to_string()).unwrap();
        assert_eq!(p.system, "C2C12 myotubes");
        let blocked = json!({"promptFeedback":{"blockReason":"SAFETY"}});
        assert!(matches!(
            parse_response(Provider::Google, &blocked.to_string()),
            Err(ModelError::Refused { category, .. }) if category == "SAFETY"
        ));
        let cut = json!({"candidates":[{"content":{"parts":[{"text":"{\"supp"}]},"finishReason":"MAX_TOKENS"}]});
        assert!(matches!(
            parse_response(Provider::Google, &cut.to_string()),
            Err(ModelError::Truncated { .. })
        ));
        let recited = json!({"candidates":[{"finishReason":"RECITATION"}]});
        assert!(matches!(
            parse_response(Provider::Google, &recited.to_string()),
            Err(ModelError::Refused { category, .. }) if category == "RECITATION"
        ));
    }

    #[tokio::test]
    async fn a_cached_reading_needs_no_key_and_a_miss_without_one_names_the_variable() {
        let (_tmp, root) = scratch("reader-cache");
        let fetcher = Fetcher::new(Cache::new(&root)).unwrap();
        let reader = ReaderModel::new(Provider::Google, "gemini-test");
        let req = request();
        let miss = extract(&fetcher, &reader, None, &req, None).await;
        assert!(
            matches!(&miss, Err(ModelError::NoKeyFor { env, .. }) if env == "GEMINI_API_KEY"),
            "{miss:?}"
        );
        let answer =
            json!({"candidates":[{"content":{"parts":[{"text":PROPOSAL}]},"finishReason":"STOP"}]});
        let key = reader.cache_key(&reader.body(&req), None);
        fetcher.cache().put(&key, &answer.to_string()).unwrap();
        let (p, hit) = extract(&fetcher, &reader, None, &req, None).await.unwrap();
        assert!(hit.from_cache);
        assert_eq!(p.agent, "Nabumetone");
        // The same request to another Gemini model is a different question.
        let other = ReaderModel::new(Provider::Google, "gemini-other");
        assert!(extract(&fetcher, &other, None, &req, None).await.is_err());
    }

    #[test]
    fn model_lists_read_each_providers_shape() {
        let a = models_anthropic(
            &json!({"data":[{"id":"claude-opus-5-5","display_name":"Claude Opus 5.5"}]}),
        );
        assert_eq!(a[0].display_name.as_deref(), Some("Claude Opus 5.5"));
        let o =
            models_openai(&json!({"object":"list","data":[{"id":"gpt-x","owned_by":"openai"}]}));
        assert_eq!(o[0].id, "gpt-x");
        let g = models_google(&json!({"models":[
            {"name":"models/gemini-x","displayName":"Gemini X","supportedGenerationMethods":["generateContent"]},
            {"name":"models/embedding-y","supportedGenerationMethods":["embedContent"]}
        ]}));
        assert_eq!(
            g.len(),
            1,
            "a model that cannot generate content is not offered"
        );
        assert_eq!(g[0].id, "gemini-x");
    }

    #[tokio::test]
    async fn a_model_list_is_read_page_by_page_and_a_refused_key_says_so_without_echoing_it() {
        use crate::test_support::serve;
        let (base, seen) = serve(vec![
            (
                "200 OK",
                "",
                r#"{"data":[{"id":"claude-a"}],"has_more":true,"last_id":"claude-a"}"#.to_string(),
            ),
            (
                "200 OK",
                "",
                r#"{"data":[{"id":"claude-b","display_name":"B"}],"has_more":false}"#.to_string(),
            ),
        ])
        .await;
        let m = list_models_at(Provider::Anthropic, "sk-ant", &format!("{base}/v1/models"))
            .await
            .unwrap();
        assert_eq!(
            m.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["claude-a", "claude-b"]
        );
        let reqs = seen.requests();
        assert!(reqs[1].contains("after_id=claude-a"), "{}", reqs[1]);
        assert!(reqs[0].contains("x-api-key: sk-ant"));

        let (base, seen) = serve(vec![
            ("200 OK", "", r#"{"models":[{"name":"models/g-1","supportedGenerationMethods":["generateContent"]}],"nextPageToken":"p2"}"#.to_string()),
            ("200 OK", "", r#"{"models":[{"name":"models/g-2","supportedGenerationMethods":["generateContent"]}]}"#.to_string()),
        ])
        .await;
        let m = list_models_at(Provider::Google, "gk", &format!("{base}/v1beta/models"))
            .await
            .unwrap();
        assert_eq!(m.len(), 2);
        assert!(seen.requests()[1].contains("pageToken=p2"));
        assert!(
            !seen.requests()[0].contains("key=gk"),
            "the key is not in the URL"
        );

        let (base, _) = serve(vec![(
            "401 Unauthorized",
            "",
            r#"{"error":{"message":"Incorrect API key provided: sk-wrong"}}"#.to_string(),
        )])
        .await;
        let err = list_models_at(Provider::OpenAi, "sk-wrong", &format!("{base}/v1/models"))
            .await
            .unwrap_err();
        assert!(
            err.contains("ChatGPT (OpenAI) refused the key (HTTP 401"),
            "{err}"
        );
        assert!(
            !err.contains("sk-wrong"),
            "the key is scrubbed from the reply: {err}"
        );
    }

    #[tokio::test]
    async fn a_live_reading_is_posted_with_the_key_in_a_header_and_cached() {
        use crate::test_support::serve;
        let ok_openai = json!({"status":"completed","output":[
            {"type":"message","content":[{"type":"output_text","text":PROPOSAL}]}]})
        .to_string();
        let ok_google =
            json!({"candidates":[{"content":{"parts":[{"text":PROPOSAL}]},"finishReason":"STOP"}]})
                .to_string();
        for (provider, body, header) in [
            (Provider::OpenAi, ok_openai, "authorization: bearer sk-live"),
            (Provider::Google, ok_google, "x-goog-api-key: sk-live"),
        ] {
            let (base, seen) = serve(vec![("200 OK", "", body.clone())]).await;
            let (_tmp, root) = scratch("reader-live");
            let fetcher = Fetcher::new(Cache::new(&root)).unwrap();
            let reader = ReaderModel::new(provider, "m-1");
            let req = request();
            let (p, resp) = extract_at(
                &fetcher,
                &format!("{base}/x"),
                &reader,
                Some("sk-live"),
                &req,
                None,
            )
            .await
            .unwrap();
            assert_eq!(p.magnitude, Some(1.8));
            assert!(!resp.from_cache);
            let sent = seen.requests()[0].to_ascii_lowercase();
            assert!(sent.contains(header), "{provider:?}: {sent}");
            assert!(
                !sent.lines().next().unwrap().contains("sk-live"),
                "not in the URL"
            );
            // The second ask is the cache's, with no key.
            let (_, again) = extract(&fetcher, &reader, None, &req, None).await.unwrap();
            assert!(again.from_cache, "{provider:?}");
            assert_eq!(seen.hits(), 1);
        }
    }

    #[test]
    fn a_claude_code_result_is_read_from_its_structured_output() {
        let proposal: serde_json::Value = serde_json::from_str(PROPOSAL).unwrap();
        let ok = json!({"type":"result","subtype":"success","is_error":false,
            "result": "", "structured_output": proposal});
        let p = parse_response(Provider::ClaudeCode, &ok.to_string()).unwrap();
        assert_eq!(p.agent, "Nabumetone");
        // Without structured output, the result text is the answer.
        let text = json!({"type":"result","subtype":"success","is_error":false,"result": PROPOSAL});
        assert!(parse_response(Provider::ClaudeCode, &text.to_string()).is_ok());
        let err =
            json!({"type":"result","subtype":"error_max_turns","is_error":true,"result":"stopped"});
        assert!(matches!(
            parse_response(Provider::ClaudeCode, &err.to_string()),
            Err(ModelError::Refused { category, .. }) if category == "error_max_turns"
        ));
        let empty = json!({"type":"result","subtype":"success","is_error":false,"result":""});
        assert!(matches!(
            parse_response(Provider::ClaudeCode, &empty.to_string()),
            Err(ModelError::NoTextBlock)
        ));
        // Codex caches its final message, which is the proposal itself.
        assert!(parse_response(Provider::Codex, PROPOSAL).is_ok());
    }

    #[tokio::test]
    async fn a_cached_reading_by_a_command_line_tool_runs_no_tool() {
        let (_tmp, root) = scratch("reader-cli-cache");
        let fetcher = Fetcher::new(Cache::new(&root)).unwrap();
        let req = request();
        for provider in Provider::CLI.into_iter().chain(Provider::LOCAL) {
            let reader = ReaderModel::new(provider, "some-model");
            let body = match provider {
                Provider::ClaudeCode => json!({"type":"result","subtype":"success",
                    "is_error":false,"structured_output":
                    serde_json::from_str::<serde_json::Value>(PROPOSAL).unwrap()})
                .to_string(),
                _ => PROPOSAL.to_string(),
            };
            fetcher
                .cache()
                .put(&reader.cache_key_for(&req, None), &body)
                .unwrap();
            let (p, hit) = extract(&fetcher, &reader, None, &req, None).await.unwrap();
            assert!(hit.from_cache, "{provider:?}");
            assert_eq!(p.system, "C2C12 myotubes");
            assert!(reader.provider.cli_binary().is_some());
            assert_eq!(
                reader.to_string().parse::<ReaderModel>().unwrap(),
                reader,
                "{provider:?} round-trips"
            );
        }
        // A command-line reading is a different question from an API one.
        let api = ReaderModel::scored_default();
        let cli = ReaderModel::new(Provider::ClaudeCode, anthropic::MODEL);
        assert_ne!(api.fingerprint(), cli.fingerprint());
        assert_ne!(
            api.cache_key_for(&req, None).query,
            cli.cache_key_for(&req, None).query
        );
        assert!(list_models(Provider::Codex, "").await.is_err());
    }

    /// An executable shell script standing in for a tool.
    #[cfg(unix)]
    fn stand_in(dir: &std::path::Path, name: &str, script: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_question_with_an_image_is_streamed_to_claude_code_and_refused_by_codex() {
        let (tmp, _) = scratch("reader-cli-image");
        let log = tmp.path().join("claude.log");
        let result = json!({"type":"result","subtype":"success","is_error":false,
            "structured_output": {"seen": true}})
        .to_string();
        let claude = stand_in(
            tmp.path(),
            "claude",
            &format!(
                "printf '%s\\n' \"$@\" > '{}'\ncat >> '{}'\nprintf '%s\\n' '{{\"type\":\"system\"}}' 'not json' '{result}'",
                log.display(),
                log.display()
            ),
        );
        let image = cli::QuestionImage {
            mime: "image/png",
            bytes: b"\x89PNG",
        };
        let question = cli::ToolQuestion {
            system: "s",
            schema: json!({"type": "object"}),
            user: "what is in panel m?",
            image: Some(image),
        };
        let reader = ReaderModel::new(Provider::ClaudeCode, "claude-haiku-5-5");
        let answer = cli::ask_with(&reader, &question, Some(claude))
            .await
            .unwrap();
        assert_eq!(answer, json!({"seen": true}));
        let seen = std::fs::read_to_string(&log).unwrap();
        for arg in ["--input-format", "stream-json", "--verbose"] {
            assert!(seen.lines().any(|l| l == arg), "{arg} missing from {seen}");
        }
        assert!(!seen.lines().any(|l| l == "json"), "{seen}");
        let sent: serde_json::Value = serde_json::from_str(seen.lines().last().unwrap()).unwrap();
        let content = &sent["message"]["content"];
        assert_eq!(content[0]["source"]["media_type"], "image/png");
        assert_eq!(content[0]["source"]["data"], "iVBORw==");
        assert_eq!(content[1]["text"], "what is in panel m?");

        // A run that printed no result line failed, whatever its exit code.
        let silent = stand_in(
            tmp.path(),
            "claude-silent",
            "cat > /dev/null; echo oops >&2",
        );
        let err = cli::ask_with(&reader, &question, Some(silent))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("oops"), "{err}");

        let codex = ReaderModel::new(Provider::Codex, "gpt-5");
        let err = cli::ask_with(&codex, &question, Some(tmp.path().join("codex")))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("Claude Code only"), "{err}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_command_line_tool_is_run_once_and_its_answer_cached() {
        let (tmp, root) = scratch("reader-cli-run");
        let fetcher = Fetcher::new(Cache::new(&root)).unwrap();
        let req = request();
        let result = json!({"type":"result","subtype":"success","is_error":false,
            "structured_output": serde_json::from_str::<serde_json::Value>(PROPOSAL).unwrap()})
        .to_string();
        // The stand-in records its arguments and what it was sent.
        let log = tmp.path().join("claude.log");
        let claude = stand_in(
            tmp.path(),
            "claude",
            &format!(
                "printf '%s\\n' \"$@\" > '{}'\nprev=''; for a in \"$@\"; do [ \"$prev\" = --system-prompt-file ] && cat \"$a\" >> '{}'; prev=\"$a\"; done\ncat >> '{}'\nprintf '%s' '{result}'",
                log.display(),
                log.display(),
                log.display()
            ),
        );
        let reader = ReaderModel::new(Provider::ClaudeCode, "claude-haiku-5-5");
        let (p, resp) = cli::extract_with(&fetcher, &reader, &req, None, Some(claude.clone()))
            .await
            .unwrap();
        assert_eq!(p.agent, "Nabumetone");
        assert!(!resp.from_cache);
        let seen = std::fs::read_to_string(&log).unwrap();
        for arg in [
            "-p",
            "--json-schema",
            "--system-prompt-file",
            "claude-haiku-5-5",
            "--no-session-persistence",
        ] {
            assert!(seen.lines().any(|l| l == arg), "{arg} missing from {seen}");
        }
        assert!(
            seen.contains("Candidate gene mention: utrophin"),
            "the passage goes on stdin"
        );
        assert!(
            seen.contains(crate::anthropic::SYSTEM_PROMPT),
            "the prompt goes in a file, whole"
        );
        assert_eq!(
            fetcher.traffic().live_fetches,
            1,
            "a tool run is live traffic"
        );
        // Asked again, the cache answers and the tool is not run.
        std::fs::remove_file(&log).unwrap();
        let (_, again) = cli::extract_with(&fetcher, &reader, &req, None, Some(claude))
            .await
            .unwrap();
        assert!(again.from_cache);
        assert!(!log.exists());
        assert_eq!(
            fetcher.traffic().cache_hits,
            1,
            "and a replay is a cache hit"
        );

        // Codex writes its final message to the file it is given.
        let codex = stand_in(
            tmp.path(),
            "codex",
            &format!(
                "cat > /dev/null\nwhile [ $# -gt 0 ]; do if [ \"$1\" = --output-last-message ]; then out=\"$2\"; fi; shift; done\nprintf '%s' '{PROPOSAL}' > \"$out\""
            ),
        );
        let reader = ReaderModel::new(Provider::Codex, "gpt-test");
        let (p, _) = cli::extract_with(&fetcher, &reader, &req, None, Some(codex))
            .await
            .unwrap();
        assert_eq!(p.system, "C2C12 myotubes");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_tool_that_fails_or_is_missing_is_an_error_and_nothing_is_cached() {
        let (tmp, root) = scratch("reader-cli-fail");
        let fetcher = Fetcher::new(Cache::new(&root)).unwrap();
        let req = request();
        let reader = ReaderModel::new(Provider::Codex, "gpt-test");
        let failing = stand_in(
            tmp.path(),
            "codex",
            "cat > /dev/null\necho 'not signed in' >&2\nexit 3",
        );
        let err = cli::extract_with(&fetcher, &reader, &req, None, Some(failing))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not signed in"), "{err}");
        let missing = cli::extract_with(&fetcher, &reader, &req, None, None)
            .await
            .unwrap_err();
        assert!(
            matches!(missing, ModelError::ToolUnavailable { .. }),
            "{missing}"
        );
        assert!(
            fetcher
                .cache()
                .get(&reader.cache_key_for(&req, None))
                .unwrap()
                .is_none(),
            "a failed run is never cached"
        );
        assert_eq!(
            fetcher.traffic().failures,
            2,
            "a failed run and a missing tool are each a failed request"
        );
        let claude = ReaderModel::new(Provider::ClaudeCode, "m");
        let refused = stand_in(
            tmp.path(),
            "claude",
            "cat > /dev/null\nprintf '%s' '{\"type\":\"result\",\"subtype\":\"error_max_turns\",\"is_error\":true,\"result\":\"stopped\"}'",
        );
        assert!(matches!(
            cli::extract_with(&fetcher, &claude, &req, None, Some(refused)).await,
            Err(ModelError::Refused { .. })
        ));
    }

    #[test]
    fn every_provider_names_itself_and_parses_back_from_its_slug() {
        for p in Provider::ALL
            .into_iter()
            .chain(Provider::CLI)
            .chain(Provider::LOCAL)
        {
            assert_eq!(Provider::from_slug(p.slug()), Some(p));
            assert!(!p.label().is_empty());
            assert!(p.key_page().starts_with("https://"));
            assert_eq!(p.env_var().is_empty(), p.cli_binary().is_some(), "{p:?}");
        }
        assert_eq!(Provider::from_slug("gemini-cli"), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_tool_that_cannot_start_or_exits_silently_is_an_error() {
        let (tmp, root) = scratch("reader-cli-start");
        let fetcher = Fetcher::new(Cache::new(&root)).unwrap();
        let req = request();
        let reader = ReaderModel::new(Provider::ClaudeCode, "m");
        let nowhere = tmp.path().join("no-such-claude");
        assert!(matches!(
            cli::extract_with(&fetcher, &reader, &req, None, Some(nowhere)).await,
            Err(ModelError::ToolUnavailable { .. })
        ));
        let silent = stand_in(
            tmp.path(),
            "claude",
            "cat > /dev/null\necho 'session expired' >&2\nexit 1",
        );
        let err = cli::extract_with(&fetcher, &reader, &req, None, Some(silent))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("session expired"), "{err}");
    }

    #[tokio::test]
    async fn the_local_model_needs_no_account_and_its_settings_are_in_its_fingerprint() {
        let spec = &crate::local_model::QWEN_27B;
        let local: ReaderModel = "local:qwen3.8-27b".parse().unwrap();
        assert_eq!(local, ReaderModel::new(Provider::Local, spec.id));
        assert_eq!(local.as_signed_in_tool(), Some(local.clone()));
        assert!(auth_headers(Provider::Local, "sk-secret").is_empty());
        assert_eq!(
            cli::find(Provider::Local),
            crate::local_model::engine_path()
        );
        let listed = list_models(Provider::Local, "").await.unwrap();
        assert_eq!(listed[0].id, spec.id);
        assert_eq!(listed[0].display_name.as_deref(), Some(spec.title));

        // Weights, engine and thinking limit decide an answer, so they are
        // in the request the fingerprint is made from.
        let body = local.body(&request());
        assert_eq!(body["settings"]["weights_sha256"], spec.sha256);
        assert_eq!(body["settings"], spec.settings());
        let unknown = ReaderModel::new(Provider::Local, "llama");
        assert!(unknown.body(&request())["settings"].is_null());
        assert_ne!(local.fingerprint(), unknown.fingerprint());

        // A model the program does not run is refused before anything is
        // downloaded or started, and nothing is cached.
        let (_tmp, root) = scratch("reader-local");
        let fetcher = Fetcher::new(Cache::new(&root)).unwrap();
        let question = cli::ToolQuestion {
            system: "s",
            schema: json!({ "type": "object" }),
            user: "u",
            image: None,
        };
        let engine = || Some(std::path::PathBuf::from("/nowhere/llama-server"));
        let e = cli::ask_cached_as_of(
            &fetcher,
            &unknown,
            &question,
            "test",
            engine(),
            None,
            &|_| Ok(()),
        )
        .await
        .unwrap_err();
        assert!(e.to_string().contains("no local model is called"), "{e}");
        let e = cli::extract_with(&fetcher, &unknown, &request(), None, engine())
            .await
            .unwrap_err();
        assert!(e.to_string().contains("no local model is called"), "{e}");
        let e = cli::ask_with(&unknown, &question, engine())
            .await
            .unwrap_err();
        assert!(e.to_string().contains("no local model is called"), "{e}");
        assert_eq!(fetcher.traffic().failures, 2);

        // An answer already kept is served with no engine at all.
        let today = chrono::Utc::now().date_naive();
        cli::store_answer(&fetcher, &local, &question, "test", &json!({"a": 1}), today).unwrap();
        let (answer, hit) =
            cli::ask_cached_as_of(&fetcher, &local, &question, "test", None, None, &|_| Ok(()))
                .await
                .unwrap();
        assert_eq!(answer["a"], 1);
        assert!(hit.from_cache);

        // The program's own engine is served it too. An engine the person
        // named is another reader: it is not served the pinned build's
        // answer, so one build's reading never passes for the other's.
        let own = crate::local_model::engine_path();
        assert_eq!(cli::named_engine(&local, own.as_deref()), None);
        assert_eq!(cli::named_engine(&local, None), None);
        let other = std::path::Path::new("/elsewhere/llama-server");
        assert_eq!(
            cli::named_engine(&local, Some(other)).as_deref(),
            Some("/elsewhere/llama-server")
        );
        let codex = ReaderModel::new(Provider::Codex, "m");
        assert_eq!(cli::named_engine(&codex, Some(other)), None);
        let ask = |bin: Option<std::path::PathBuf>| {
            cli::ask_cached_as_of(
                &fetcher,
                &local,
                &question,
                "test",
                bin,
                Some(today),
                &|_| Ok(()),
            )
        };
        assert!(ask(own).await.is_ok());
        let e = ask(Some(other.to_path_buf())).await.unwrap_err();
        assert!(e.to_string().contains("cannot read here"), "{e}");
    }

    #[test]
    fn the_key_travels_in_a_header_for_every_provider() {
        for p in Provider::ALL {
            let h = auth_headers(p, "sk-secret");
            assert!(h.iter().any(|(_, v)| v.contains("sk-secret")), "{p:?}");
        }
    }
}
