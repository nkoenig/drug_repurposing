//! Shared test plumbing: a cache that must answer every request, and a writer
//! that fails on demand.

use super::super::*;
use dr_sources::http::RetryPolicy;
use std::io;

/// A seeded cache in its own temporary directory, and a fetcher over it that
/// does not retry.
///
/// [`Offline::run`] checks after every command that nothing was fetched live:
/// a test that silently reaches the network is slow, flaky in CI, and measures
/// whatever the host said that day rather than the code under test.
///
/// The directory is removed with everything under it when this drops.
pub struct Offline {
    pub root: PathBuf,
    pub fetcher: Fetcher,
    _dir: tempfile::TempDir,
}

impl Offline {
    pub fn new(tag: &str) -> Self {
        let dir = tempfile::Builder::new()
            .prefix(&format!("dr-cli-{tag}-"))
            .tempdir()
            .unwrap();
        let root = dir.path().to_path_buf();
        let fetcher = Fetcher::with_retry_policy(Cache::new(&root), RetryPolicy::none()).unwrap();
        Self {
            root,
            fetcher,
            _dir: dir,
        }
    }

    pub fn cache(&self) -> &Cache {
        self.fetcher.cache()
    }

    /// Seed `body` as today's answer to `url` from `source`.
    pub fn seed(&self, source: DbSource, url: impl Into<String>, body: &str) {
        self.cache()
            .put(&CacheKey::today(source, url), body)
            .unwrap();
    }

    /// Seed `body` as today's PubTator answer to `url`. The CLI's own
    /// `fetch` keys every URL it is handed, HGNC's included, under PubTator.
    pub fn seed_pubtator(&self, url: impl Into<String>, body: &str) {
        self.seed(DbSource::PubTator, url, body);
    }

    /// A file inside this test's directory.
    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn write(&self, name: &str, contents: &str) -> PathBuf {
        let p = self.path(name);
        std::fs::write(&p, contents).unwrap();
        p
    }

    /// Run `dr <args>` with `--cache` pointed here and no model credential,
    /// and return what it wrote to stdout.
    pub async fn run(&self, args: &[&str]) -> (Result<()>, String) {
        let mut out = Vec::new();
        let result = self.run_into(args, &mut out).await;
        (result, String::from_utf8(out).unwrap())
    }

    pub async fn run_into(&self, args: &[&str], out: &mut dyn Write) -> Result<()> {
        // What is on by default would read papers and run this machine's
        // real signed-in tool; a test turns reading back on with
        // `--literature`.
        let mut argv = vec![
            "dr",
            "--cache",
            self.root.to_str().unwrap(),
            "--no-exposure",
            "--no-literature",
            "--no-ema",
            "--no-redundancy",
            "--no-transfer-threshold",
        ];
        // These tests were written for the API reader the gold set was
        // first scored with; one about another reader names it.
        if !args.contains(&"--reader") {
            argv.extend_from_slice(&["--reader", "anthropic:claude-opus-5-5"]);
        }
        argv.extend_from_slice(args);
        let mut cli = Cli::try_parse_from(argv).unwrap();
        // Whatever this machine has installed, a test runs only the tool it
        // names with `--reader-tool`.
        cli.no_installed_tools = true;
        let result = execute_with(cli, &self.fetcher, None, out).await;
        self.assert_offline();
        result
    }

    /// `run`, insisting on success.
    pub async fn ok(&self, args: &[&str]) -> String {
        let (result, out) = self.run(args).await;
        if let Err(e) = result {
            panic!("dr {args:?} failed: {e:#}");
        }
        out
    }

    /// `run`, insisting on failure, and returning the error chain.
    pub async fn err(&self, args: &[&str]) -> String {
        let (result, _) = self.run(args).await;
        format!("{:#}", result.expect_err("expected the command to fail"))
    }

    pub fn assert_offline(&self) {
        let t = self.fetcher.traffic();
        let urls: Vec<String> = self
            .fetcher
            .failures()
            .entries()
            .iter()
            .map(|f| format!("{:?} {}", f.source, f.url))
            .collect();
        // A stand-in tool a test ran by name is not the network.
        assert_eq!(
            t.live_fetches - self.fetcher.tool_runs(),
            0,
            "the test reached for the network; seed these: {urls:#?}"
        );
    }
}

/// A committed fixture under `crates/cli/tests/fixtures/`.
pub fn fixture(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("reading {}: {e}", p.display()))
}

/// A path relative to the repository root.
pub fn repo_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// Accepts `writes_left` writes, then fails every one after with
/// `BrokenPipe` -- what `dr ... | head` produces.
struct FailAfter {
    writes_left: usize,
    written: Vec<u8>,
}

impl Write for FailAfter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.writes_left == 0 {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "reader went away",
            ));
        }
        self.writes_left -= 1;
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Fail `render`'s writer at every write it makes, one run per write, and
/// require each run to return the error.
///
/// A renderer that swallowed a write error would report success on a
/// truncated report, which a caller piping into a file could not tell from a
/// complete one.
pub fn assert_write_errors_propagate(mut render: impl FnMut(&mut dyn Write) -> Result<()>) {
    let mut full = FailAfter {
        writes_left: usize::MAX,
        written: Vec::new(),
    };
    render(&mut full).expect("renders with a working writer");
    let total = usize::MAX - full.writes_left;
    assert!(total > 0, "the renderer wrote nothing");
    for k in 0..total {
        let mut w = FailAfter {
            writes_left: k,
            written: Vec::new(),
        };
        let result = render(&mut w);
        assert!(
            result.is_err(),
            "write {} of {total} failed and the renderer still reported success",
            k + 1
        );
        assert!(
            full.written.starts_with(&w.written),
            "a failed write changed what was written before it"
        );
    }
}
