# Evidence Console (`dr-console`)

A desktop app for the research team. The right side is a six-step wizard
that runs one case through the pipeline (Workspace → Case → Evidence →
Review → Run → Results). The left side lists every past run in the
evidence store; clicking one opens its report.

It is local-only: it opens no network port and is not patient-facing
(`D-080`). It runs a case through `dr-run`, the same library `dr layer3 run`
uses, so a console run and a command-line run with the same inputs are the
same run. The review step prints the equivalent `dr` command.

## Build and run

```
cargo run -p dr-console --release
```

On first launch it asks for a **workspace**: any local folder. The cache
(`.dr-cache/`), the evidence store and the cases live there, and every such
path resolves from it, never from the folder the app was started in. The
console keeps its own files in `<workspace>/.dr-console/`: the evidence store
(`evidence.sqlite`) and any case entered in the wizard (`cases/`). That
folder is gitignored, because a case can hold a real patient's details. The
case step and the Raw tab mask patient fields until asked. Export writes
candidate rows only, and says so before writing.

Data files are not kept in the workspace. **Data** (top right) is the data
library (`D-082`): add a file from wherever it is, and it is recognised by
what it contains. A table in a layout of its own is mapped there first. The
library is one file in the user's data folder, shared with `dr data`.

A signed-in model can propose a table's mapping. The screen shows exactly
what the model would be sent before sending it, with a names-only choice for
a file that may hold patient information. The proposal fills in the form; a
person still checks the rows and adds the file. The project's own
hand-entered measurements are listed there too, with their hash.

Settings (the workspace, the theme, the reader) are kept in the user's config folder:
`%APPDATA%\dr-console\config\config.json` on Windows.

## Windows

```
cargo build -p dr-console --release
```

builds `target\release\dr-console.exe` with its icon embedded and no
console window. To install it with a desktop shortcut, put
`packaging\windows\install-dr-console.ps1` next to the `.exe` and run:

```
powershell -ExecutionPolicy Bypass -File .\install-dr-console.ps1
```

Known limits on Windows:

- **The model that reads papers does not run here.** The program downloads
  llama.cpp for Linux on x86-64 only, so install llama.cpp yourself and name
  its `llama-server` with `--reader-tool`, or choose a reader that signs in.
  A build you name is one the gold set has not scored, so its amounts fill
  Slot 2 nowhere.
- **Renderer.** Windows starts with wgpu (Direct3D 12), which survives
  Remote Desktop where OpenGL often does not. If it fails, the app relaunches
  itself once with OpenGL. `DR_CONSOLE_RENDERER=glow` or `=wgpu` forces one.
  A start failure is written to `%APPDATA%\dr-console\config\last-start-error.txt`.
- **Unsigned.** The first launch shows a SmartScreen prompt until the
  executable is signed.
- **Free copies and figure reading** stay on the command line
  (`--free-copies`, `--figures`).

## Reading papers with a model

**Models** in the top bar signs in through Claude Code (`claude`) or the Codex
CLI (`codex`), using your own Claude or ChatGPT account. **Sign in** runs the
tool's login, which opens your browser. The console never sees a password or a
key. If no browser opens, run `claude auth login` or `codex login` in a terminal
and press **Check again**. **Sign out** signs that tool out on this computer.

Type or pick the model's full name. A model's readings fill Slot 2 only once it
has been scored on `bench/extract/effect_size_gold.yaml` and cleared the bar
(`D-081`). The score is written to `<workspace>/.dr-console/reader-trust/`.
Until then, readings are shown in the report and fill nothing. **Score on the
gold set** makes that measurement: up to one model call per row on your account.
Rows already read are served from the cache.

The wizard's evidence step then offers paper reading as one more input that
needs a choice. **Papers** reads one paper statement by statement, and records
whether you agree with each reading in `.dr-console/reviews/readings.jsonl`. A
review fills no slot.

## Tests

`cargo test -p dr-console` drives the app headlessly: no GPU, no network.
Two more suites need a real workspace and are `#[ignore]`d:

```
# A real CDKL5 run (curated, then blind) through the console's runner.
DR_CONSOLE_LIVE_WORKSPACE=<workspace> cargo test -p dr-console \
  --test a_real_run_from_the_console -- --ignored --nocapture --test-threads 1

# PNGs of every screen in both themes (needs a GPU or a software adapter).
DR_CONSOLE_LIVE_WORKSPACE=<workspace> DR_CONSOLE_SHOTS=<out dir> \
  cargo test -p dr-console --test screenshots -- --ignored --nocapture
```

## Look

Colours, type scale, radii and components follow Halyard's design tokens
(`kitefold-labs/halyard/design/halyard-design/tokens.json`); `src/theme.rs`
names the source of every value and a test pins them. The fonts are Halyard's
bundled Space Grotesk and JetBrains Mono, both under the SIL Open Font
License (`assets/fonts/OFL.txt`). Each is one variable font, and the weights
Halyard uses are set on its `wght` axis.
