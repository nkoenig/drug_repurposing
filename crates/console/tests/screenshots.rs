//! Renders the console off-screen in its real states and writes PNGs, for a
//! person to look at. `#[ignore]`d: it needs a GPU adapter (or a software
//! one) and a real workspace with recorded runs.
//!
//! ```text
//! DR_CONSOLE_LIVE_WORKSPACE=/path/to/workspace DR_CONSOLE_SHOTS=/path/to/out \
//!   [DR_CONSOLE_SHOTS_RUN=1, to also click a real run through: warm cache only] \
//!   cargo test -p dr-console --test screenshots -- --ignored --nocapture
//! ```

use dr_console::ConsoleApp;
use dr_console::config::{Config, ThemeChoice};
use dr_console::inspect::Tab;
use dr_console::wizard::{Choice, Step};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;
use std::time::Duration;

fn harness<'a>(app: ConsoleApp) -> Harness<'a, ConsoleApp> {
    Harness::builder()
        .with_size(egui::vec2(1320.0, 860.0))
        .with_pixels_per_point(1.5)
        .with_accessibility_check(false)
        .wgpu()
        .build_ui_state(|ui, app: &mut ConsoleApp| app.show(ui), app)
}

fn settle(h: &mut Harness<'_, ConsoleApp>) {
    // Background tasks (a gene lookup, a store read) finish on their own
    // threads, so step until they have landed.
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(25));
    }
    h.run_steps(4);
}

fn shoot(h: &mut Harness<'_, ConsoleApp>, out: &std::path::Path, name: &str) {
    settle(h);
    let img = h
        .render()
        .expect("rendering needs a GPU or software adapter");
    let path = out.join(format!("{name}.png"));
    img.save(&path).unwrap();
    println!("wrote {}", path.display());
}

#[test]
#[ignore = "needs a GPU adapter and a real workspace"]
fn render_every_screen() {
    let ws = PathBuf::from(
        std::env::var_os("DR_CONSOLE_LIVE_WORKSPACE").expect("set DR_CONSOLE_LIVE_WORKSPACE"),
    );
    let out = PathBuf::from(std::env::var_os("DR_CONSOLE_SHOTS").expect("set DR_CONSOLE_SHOTS"));
    std::fs::create_dir_all(&out).unwrap();

    for theme in [ThemeChoice::Dark, ThemeChoice::Light] {
        let tag = match theme {
            ThemeChoice::Dark => "dark",
            ThemeChoice::Light => "light",
        };
        let config = Config {
            workspace: Some(ws.clone()),
            theme: Some(theme),
            reader: None,
        };
        let mut h = harness(ConsoleApp::with_config(config, false));
        shoot(&mut h, &out, &format!("{tag}-1-workspace"));

        h.state_mut().wizard.step = Step::Workspace;
        h.get_by_label("Next").click();
        settle(&mut h);
        let i = h
            .state()
            .wizard
            .case
            .files
            .iter()
            .position(|f| f.path.ends_with("cdkl5_n1.yaml"))
            .expect("cases/cdkl5_n1.yaml in the workspace");
        h.state_mut().wizard.case.select_for_test(i);
        shoot(&mut h, &out, &format!("{tag}-2-case"));

        h.get_by_label("Next").click();
        shoot(&mut h, &out, &format!("{tag}-3-evidence-unchosen"));
        {
            let e = &mut h.state_mut().wizard.evidence;
            e.structures.choice = Choice::Skip;
            e.redundancy.choice = Choice::Use;
            e.redundancy.path = "data/benchmark/flister2024/h1299_paralog_gi.tsv".into();
            e.ema.choice = Choice::Use;
            e.ema.path = "data/ema/ema_medicines.xlsx".into();
            e.genes.choice = Choice::Skip;
            e.cells.choice = Choice::Skip;
        }
        shoot(&mut h, &out, &format!("{tag}-3-evidence-chosen"));
        h.get_by_label("Next").click();
        shoot(&mut h, &out, &format!("{tag}-4-review"));
        // Opt-in: on a cold cache date this run fetches live.
        if theme == ThemeChoice::Dark && std::env::var_os("DR_CONSOLE_SHOTS_RUN").is_some() {
            // A real run, clicked through the GUI: on a warm cache date it
            // replays in seconds.
            h.get_by_label("Run").click();
            h.run_steps(3);
            shoot(&mut h, &out, "dark-5-running");
            let started = std::time::Instant::now();
            while h.state().wizard.step != Step::Results {
                assert!(
                    started.elapsed() < Duration::from_secs(600),
                    "the run did not finish"
                );
                h.step();
                std::thread::sleep(Duration::from_millis(100));
            }
            shoot(&mut h, &out, "dark-6-results");
        }

        // A recorded run, opened from the history panel.
        let runs: Vec<i64> = h.state().history.iter().map(|r| r.row.run_id).collect();
        assert!(runs.len() >= 2, "record a curated and a blind run first");
        let curated = h
            .state()
            .history
            .iter()
            .find(|r| r.row.arm == "curated" && r.title() == "cdkl5_n1")
            .map(|r| r.row.run_id)
            .unwrap();
        let blind = h
            .state()
            .history
            .iter()
            .find(|r| r.row.arm == "blinded" && r.title() == "cdkl5_n1")
            .map(|r| r.row.run_id)
            .unwrap();
        h.state_mut().open_run(curated);
        shoot(&mut h, &out, &format!("{tag}-5-inspect-summary"));
        for (tab, name) in [
            (Tab::Candidates, "candidates"),
            (Tab::Layer1, "layer1"),
            (Tab::Inputs, "inputs"),
        ] {
            if let dr_console::app::View::Inspect(i) = &mut h.state_mut().view {
                i.tab = tab;
            }
            shoot(&mut h, &out, &format!("{tag}-5-inspect-{name}"));
        }
        h.state_mut().open_run(blind);
        shoot(&mut h, &out, &format!("{tag}-6-blind-summary"));
        if let dr_console::app::View::Inspect(i) = &mut h.state_mut().view {
            i.tab = Tab::Experiments;
        }
        shoot(&mut h, &out, &format!("{tag}-6-blind-experiment"));
        h.state_mut().compare_runs(curated, blind);
        shoot(&mut h, &out, &format!("{tag}-7-compare"));
    }
}
