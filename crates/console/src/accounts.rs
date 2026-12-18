//! Signing in to a model provider for reading papers (`D-081`).
//!
//! The console reads through each provider's own command-line tool -- Claude
//! Code (`claude`) or the Codex CLI (`codex`) -- signed in to the person's
//! Claude or ChatGPT account. Signing in runs the tool's own login, which
//! opens a browser; the console never sees a password, a token or a key. It
//! asks the tool whether it is signed in, and keeps nothing the tool reports
//! about the account beyond the plan's name.

use crate::bg::Task;
use dr_sources::reader::Provider;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What a tool says about its sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    SignedIn {
        /// The plan or method the tool names ("max", "Logged in using
        /// ChatGPT"), when it names one. Never the account's email.
        plan: Option<String>,
    },
    SignedOut,
}

/// A login the tool is running.
pub trait Login: Send {
    /// What the tool has printed so far: often the URL it opened.
    fn output(&self) -> Vec<String>;
    /// Whether the tool has exited.
    fn finished(&mut self) -> bool;
    fn cancel(&mut self);
}

/// The command-line tools, as the console uses them.
pub trait Tools: Send + Sync {
    fn find(&self, provider: Provider) -> Option<PathBuf>;
    fn status(&self, provider: Provider, bin: &Path) -> Result<Status, String>;
    fn login(&self, provider: Provider, bin: &Path) -> Result<Box<dyn Login>, String>;
    fn logout(&self, provider: Provider, bin: &Path) -> Result<(), String>;
}

/// The tools installed on this machine.
pub struct SystemTools;

/// No tools at all: what a test runs against unless it supplies its own.
pub struct NoTools;

impl Tools for NoTools {
    fn find(&self, _: Provider) -> Option<PathBuf> {
        None
    }
    fn status(&self, _: Provider, _: &Path) -> Result<Status, String> {
        Err("no tools".into())
    }
    fn login(&self, _: Provider, _: &Path) -> Result<Box<dyn Login>, String> {
        Err("no tools".into())
    }
    fn logout(&self, _: Provider, _: &Path) -> Result<(), String> {
        Err("no tools".into())
    }
}

/// The terminal command that signs `provider` in, for when no browser opens.
pub fn login_command(provider: Provider) -> &'static str {
    match provider {
        Provider::ClaudeCode => "claude auth login",
        Provider::Codex => "codex login",
        _ => "",
    }
}

/// A command for `bin` without the variables that would make it use an API
/// key instead of the signed-in account, so what the status says is what a
/// reading will use.
fn command(bin: &Path) -> std::process::Command {
    let mut cmd = std::process::Command::new(bin);
    for var in dr_sources::reader::cli::API_KEY_VARS {
        cmd.env_remove(var);
    }
    cmd
}

fn run(bin: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    command(bin)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("`{}` could not run: {e}", bin.display()))
}

/// Claude Code's `auth status --json`, read for whether it is signed in and
/// the plan. The email it also reports is not kept. Signed in with an API
/// key is not signed in to an account, so it reads as signed out.
pub fn claude_status(json: &str) -> Result<Status, String> {
    let v: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| format!("Claude Code's status did not parse: {e}"))?;
    let api_key = v["authMethod"].as_str() == Some("api_key") || v["apiKeySource"].is_string();
    Ok(if v["loggedIn"].as_bool() == Some(true) && !api_key {
        Status::SignedIn {
            plan: v["subscriptionType"].as_str().map(str::to_string),
        }
    } else {
        Status::SignedOut
    })
}

impl Tools for SystemTools {
    fn find(&self, provider: Provider) -> Option<PathBuf> {
        dr_sources::reader::cli::find(provider)
    }

    fn status(&self, provider: Provider, bin: &Path) -> Result<Status, String> {
        match provider {
            Provider::ClaudeCode => {
                let out = run(bin, &["auth", "status", "--json"])?;
                claude_status(&String::from_utf8_lossy(&out.stdout))
            }
            Provider::Codex => {
                // Exits 0 when signed in.
                let out = run(bin, &["login", "status"])?;
                Ok(if out.status.success() {
                    let text = String::from_utf8_lossy(&out.stdout);
                    Status::SignedIn {
                        plan: text.lines().next().map(|l| l.trim().to_string()),
                    }
                } else {
                    Status::SignedOut
                })
            }
            _ => Err(format!("{} is not a command-line tool", provider.label())),
        }
    }

    fn login(&self, provider: Provider, bin: &Path) -> Result<Box<dyn Login>, String> {
        let args: &[&str] = match provider {
            Provider::ClaudeCode => &["auth", "login", "--claudeai"],
            Provider::Codex => &["login"],
            _ => return Err(format!("{} is not a command-line tool", provider.label())),
        };
        let mut child = command(bin)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("`{}` could not start: {e}", bin.display()))?;
        let lines = Arc::new(Mutex::new(Vec::new()));
        let streams: Vec<Box<dyn std::io::Read + Send>> = [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        .collect();
        for stream in streams {
            let lines = lines.clone();
            std::thread::spawn(move || {
                use std::io::BufRead;
                for line in std::io::BufReader::new(stream)
                    .lines()
                    .map_while(Result::ok)
                {
                    let clean = strip_ansi(&line);
                    if !clean.trim().is_empty() {
                        lines.lock().unwrap().push(clean);
                    }
                }
            });
        }
        Ok(Box::new(ChildLogin { child, lines }))
    }

    fn logout(&self, provider: Provider, bin: &Path) -> Result<(), String> {
        let args: &[&str] = match provider {
            Provider::ClaudeCode => &["auth", "logout"],
            Provider::Codex => &["logout"],
            _ => return Err(format!("{} is not a command-line tool", provider.label())),
        };
        let out = run(bin, args)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }
}

struct ChildLogin {
    child: std::process::Child,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Login for ChildLogin {
    fn output(&self) -> Vec<String> {
        self.lines.lock().unwrap().clone()
    }
    fn finished(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
    fn cancel(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for ChildLogin {
    fn drop(&mut self) {
        if !self.finished() {
            self.cancel();
        }
    }
}

/// Terminal colour codes out of a tool's output.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// One tool's state.
pub struct Account {
    pub provider: Provider,
    /// Where the tool is, or `None` when it is not installed.
    pub bin: Option<PathBuf>,
    /// The last status read; `None` until the first check returns.
    pub status: Option<Status>,
    checking: Option<Task<Result<Status, String>>>,
    login: Option<Box<dyn Login>>,
    last_check: Option<Instant>,
    pub error: Option<String>,
}

impl Account {
    pub fn is_signed_in(&self) -> bool {
        matches!(self.status, Some(Status::SignedIn { .. }))
    }
    pub fn is_checking(&self) -> bool {
        self.checking.is_some()
    }
    pub fn is_logging_in(&self) -> bool {
        self.login.is_some()
    }
    /// What the running login has printed.
    pub fn login_output(&self) -> Vec<String> {
        self.login.as_ref().map(|l| l.output()).unwrap_or_default()
    }
}

/// While a login runs, how often the tool is asked whether it has finished.
const LOGIN_POLL: Duration = Duration::from_secs(2);

/// Every command-line tool's account.
pub struct Accounts {
    pub accounts: Vec<Account>,
    tools: Arc<dyn Tools>,
}

impl Accounts {
    /// Find each tool. Status is read in the background on the first poll.
    pub fn new(tools: Arc<dyn Tools>) -> Self {
        let accounts = Provider::CLI
            .into_iter()
            .map(|provider| Account {
                provider,
                bin: tools.find(provider),
                status: None,
                checking: None,
                login: None,
                last_check: None,
                error: None,
            })
            .collect();
        Self { accounts, tools }
    }

    pub fn get(&self, provider: Provider) -> Option<&Account> {
        self.accounts.iter().find(|a| a.provider == provider)
    }

    fn get_mut(&mut self, provider: Provider) -> Option<&mut Account> {
        self.accounts.iter_mut().find(|a| a.provider == provider)
    }

    /// The tool `provider` reads through: a signed-in tool's program, or
    /// the local model's engine. Asked of the same `Tools` as everything
    /// else here, so a test's stand-in decides it.
    pub fn tool(&self, provider: Provider) -> Option<PathBuf> {
        if provider == Provider::Local {
            return self.tools.find(provider);
        }
        self.get(provider).and_then(|a| a.bin.clone())
    }

    /// Whether `provider` can read now. An API provider never can here,
    /// and a model on this computer needs no account, only its engine.
    pub fn is_signed_in(&self, provider: Provider) -> bool {
        if provider == Provider::Local {
            return local_model_can_run();
        }
        self.get(provider).is_some_and(Account::is_signed_in)
    }

    /// Ask the tool again.
    pub fn refresh(&mut self, provider: Provider, ctx: &egui::Context) {
        let tools = self.tools.clone();
        let Some(a) = self.get_mut(provider) else {
            return;
        };
        let Some(bin) = a.bin.clone() else { return };
        if a.checking.is_some() {
            return;
        }
        a.last_check = Some(Instant::now());
        a.error = None;
        a.checking = Some(Task::spawn(ctx, move || async move {
            tools.status(provider, &bin)
        }));
    }

    /// Run the tool's login, which opens a browser.
    pub fn sign_in(&mut self, provider: Provider, ctx: &egui::Context) {
        let tools = self.tools.clone();
        let Some(a) = self.get_mut(provider) else {
            return;
        };
        let Some(bin) = a.bin.clone() else { return };
        a.error = None;
        match tools.login(provider, &bin) {
            Ok(l) => a.login = Some(l),
            Err(e) => a.error = Some(e),
        }
        ctx.request_repaint();
    }

    pub fn cancel_sign_in(&mut self, provider: Provider) {
        if let Some(a) = self.get_mut(provider)
            && let Some(mut l) = a.login.take()
        {
            l.cancel();
        }
    }

    /// Sign the tool out on this computer.
    pub fn sign_out(&mut self, provider: Provider, ctx: &egui::Context) {
        let tools = self.tools.clone();
        let Some(a) = self.get_mut(provider) else {
            return;
        };
        let Some(bin) = a.bin.clone() else { return };
        let failed = tools
            .logout(provider, &bin)
            .err()
            .map(|e| format!("Sign-out failed: {e}"));
        self.refresh(provider, ctx);
        if let Some(a) = self.get_mut(provider) {
            a.error = failed;
        }
    }

    /// Take finished checks, and while a login runs, check again until it
    /// is signed in or the tool exits. Call every frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let mut again = Vec::new();
        for a in &mut self.accounts {
            if let Some(t) = &mut a.checking
                && let Some(r) = t.take()
            {
                a.checking = None;
                match r {
                    Ok(s) => a.status = Some(s),
                    Err(e) => a.error = Some(e),
                }
            }
            if a.bin.is_some() && a.last_check.is_none() {
                again.push(a.provider);
            }
            let signed_in = a.is_signed_in();
            if let Some(l) = &mut a.login {
                if signed_in {
                    // Signed in: the tool's login has done its work.
                    a.login = None;
                } else if l.finished() {
                    a.login = None;
                    again.push(a.provider);
                } else {
                    if a.last_check.is_none_or(|t| t.elapsed() >= LOGIN_POLL) {
                        again.push(a.provider);
                    }
                    ctx.request_repaint_after(LOGIN_POLL);
                }
            }
        }
        for p in again {
            self.refresh(p, ctx);
        }
    }
}

/// Whether the model on this computer has an engine to run on: the
/// program's own copy is there, or can be downloaded for this computer.
pub fn local_model_can_run() -> bool {
    dr_sources::reader::cli::find(Provider::Local).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_codes_status_is_read_without_its_email() {
        let s = claude_status(
            r#"{"loggedIn":true,"authMethod":"claude.ai","email":"someone@example.com","subscriptionType":"max"}"#,
        )
        .unwrap();
        assert_eq!(
            s,
            Status::SignedIn {
                plan: Some("max".into())
            }
        );
        assert!(!format!("{s:?}").contains("example.com"));
        assert_eq!(
            claude_status(r#"{"loggedIn":false}"#).unwrap(),
            Status::SignedOut
        );
        assert!(claude_status("not json").is_err());
        // An exported key is not an account, and readings never use it.
        assert_eq!(
            claude_status(
                r#"{"loggedIn":true,"authMethod":"api_key","apiKeySource":"ANTHROPIC_API_KEY"}"#
            )
            .unwrap(),
            Status::SignedOut
        );
    }

    #[test]
    fn with_no_tools_nothing_is_found_and_nothing_runs() {
        let p = Provider::ClaudeCode;
        let bin = Path::new("/nowhere");
        assert!(NoTools.find(p).is_none());
        assert!(NoTools.status(p, bin).is_err());
        assert!(NoTools.login(p, bin).is_err());
        assert!(NoTools.logout(p, bin).is_err());
        assert!(SystemTools.status(Provider::Anthropic, bin).is_err());
        assert!(SystemTools.login(Provider::Anthropic, bin).is_err());
        assert!(SystemTools.logout(Provider::Anthropic, bin).is_err());
        assert!(
            SystemTools.status(p, bin).is_err(),
            "a tool that cannot run"
        );
        let a = Accounts::new(Arc::new(NoTools));
        assert!(a.accounts.iter().all(|x| x.bin.is_none()));
    }

    #[test]
    fn colour_codes_are_taken_out_of_a_tools_output() {
        assert_eq!(
            strip_ansi("\u{1b}[1mOpen\u{1b}[0m https://x"),
            "Open https://x"
        );
    }

    /// A stand-in tool whose sign-in is a file next to it.
    #[cfg(unix)]
    fn stand_in(dir: &Path, provider: Provider) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let state = dir.join(format!("{}.signed-in", provider.slug()));
        let st = state.display();
        let script = match provider {
            Provider::ClaudeCode => format!(
                "case \"$1 $2\" in\n\
                 'auth status') if [ -f '{st}' ]; then echo '{{\"loggedIn\":true,\"subscriptionType\":\"max\",\"email\":\"x@example.com\"}}'; else echo '{{\"loggedIn\":false}}'; fi;;\n\
                 'auth login') echo 'Opening \x1b[1mhttps://claude.ai/oauth/authorize\x1b[0m'; touch '{st}';;\n\
                 'auth logout') rm -f '{st}';;\n\
                 esac"
            ),
            _ => format!(
                "case \"$1 $2\" in\n\
                 'login status') if [ -f '{st}' ]; then echo 'Logged in using ChatGPT'; else exit 1; fi;;\n\
                 'login ') echo 'Starting local login server'; touch '{st}';;\n\
                 'logout ') echo 'nothing to remove' >&2; exit 1;;\n\
                 esac"
            ),
        };
        let p = dir.join(provider.cli_binary().unwrap());
        std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    /// The system tools, found in one folder.
    #[cfg(unix)]
    struct In(PathBuf);

    #[cfg(unix)]
    impl Tools for In {
        fn find(&self, p: Provider) -> Option<PathBuf> {
            Some(self.0.join(p.cli_binary()?))
        }
        fn status(&self, p: Provider, bin: &Path) -> Result<Status, String> {
            SystemTools.status(p, bin)
        }
        fn login(&self, p: Provider, bin: &Path) -> Result<Box<dyn Login>, String> {
            SystemTools.login(p, bin)
        }
        fn logout(&self, p: Provider, bin: &Path) -> Result<(), String> {
            SystemTools.logout(p, bin)
        }
    }

    #[cfg(unix)]
    fn settle(a: &mut Accounts, ctx: &egui::Context, until: impl Fn(&Accounts) -> bool) {
        for _ in 0..200 {
            a.poll(ctx);
            if until(a) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(unix)]
    #[test]
    fn each_tool_signs_in_reports_its_plan_and_signs_out_through_its_own_commands() {
        let dir = tempfile::tempdir().unwrap();
        for p in Provider::CLI {
            stand_in(dir.path(), p);
        }
        let ctx = egui::Context::default();
        let mut a = Accounts::new(Arc::new(In(dir.path().to_path_buf())));
        settle(&mut a, &ctx, |a| {
            a.accounts.iter().all(|x| x.status.is_some())
        });
        assert!(!a.is_signed_in(Provider::ClaudeCode));
        assert!(!a.is_signed_in(Provider::Codex));
        assert!(
            !a.is_signed_in(Provider::Anthropic),
            "an API provider never signs in here"
        );

        for p in Provider::CLI {
            a.sign_in(p, &ctx);
            settle(&mut a, &ctx, |a| a.is_signed_in(p));
            assert!(a.is_signed_in(p), "{p:?}");
            assert!(!a.get(p).unwrap().is_logging_in());
        }
        assert_eq!(
            a.get(Provider::ClaudeCode).unwrap().status,
            Some(Status::SignedIn {
                plan: Some("max".into())
            }),
            "the plan, and not the email"
        );
        assert_eq!(
            a.get(Provider::Codex).unwrap().status,
            Some(Status::SignedIn {
                plan: Some("Logged in using ChatGPT".into())
            })
        );

        a.sign_out(Provider::ClaudeCode, &ctx);
        settle(&mut a, &ctx, |a| !a.is_signed_in(Provider::ClaudeCode));
        assert!(!a.is_signed_in(Provider::ClaudeCode));
        a.sign_out(Provider::Codex, &ctx);
        assert!(
            a.get(Provider::Codex)
                .unwrap()
                .error
                .as_deref()
                .is_some_and(|e| e.contains("nothing to remove"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_login_that_keeps_running_shows_its_output_until_cancelled() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("claude");
        std::fs::write(
            &p,
            "#!/bin/sh\ncase \"$1 $2\" in\n'auth status') echo '{\"loggedIn\":false}';;\n'auth login') echo 'Visit https://claude.ai/oauth/authorize'; sleep 30;;\nesac\n",
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ctx = egui::Context::default();
        let mut a = Accounts::new(Arc::new(In(dir.path().to_path_buf())));
        a.sign_in(Provider::ClaudeCode, &ctx);
        settle(&mut a, &ctx, |a| {
            !a.get(Provider::ClaudeCode)
                .unwrap()
                .login_output()
                .is_empty()
        });
        let acct = a.get(Provider::ClaudeCode).unwrap();
        assert!(acct.is_logging_in());
        assert_eq!(
            acct.login_output(),
            ["Visit https://claude.ai/oauth/authorize"]
        );
        a.cancel_sign_in(Provider::ClaudeCode);
        assert!(!a.get(Provider::ClaudeCode).unwrap().is_logging_in());
        assert_eq!(login_command(Provider::Codex), "codex login");
    }

    #[test]
    #[ignore = "runs the real Claude Code on this machine"]
    fn the_real_claude_code_reports_its_status() {
        let bin = SystemTools
            .find(Provider::ClaudeCode)
            .expect("claude is installed");
        let s = SystemTools.status(Provider::ClaudeCode, &bin).unwrap();
        assert!(matches!(s, Status::SignedIn { .. } | Status::SignedOut));
    }
}
