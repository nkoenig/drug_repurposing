//! The Models screen: sign in to Claude Code or the Codex CLI, or use the
//! model that runs on this computer (`D-093`), and score a model on the gold
//! set (`D-081`).
//!
//! **A run's papers are not read by the model chosen here.** The console
//! reads with the model that runs on this computer and offers no choice of
//! another (`D-094`); naming a different reader is the command line's, where
//! its gold-set score must be named too. What the choice here decides is
//! which model scoring measures and which one proposes a mapping for a data
//! table on the Data screen.

use crate::accounts::{Accounts, Status, login_command};
use crate::score::ScoreRun;
use crate::theme::space;
use crate::widgets::{self, Tone, badge, card, kv, mono, muted, section};
use crate::workspace::{EXTRACTION_GOLD, Workspace};
use dr_sources::reader::{Provider, ReaderModel};
use egui::{RichText, TextEdit, Ui};

/// What the screen asks the app to do.
#[derive(Debug, Default, PartialEq)]
pub struct ModelsAction {
    /// A different model was chosen.
    pub chose: Option<ReaderModel>,
    /// Score the chosen model on the gold set.
    pub score: bool,
}

/// Model names offered for a tool. Full names rather than aliases such as
/// `opus`: a gold-set score belongs to one model, and an alias can move.
/// Codex offers none here; its model is typed.
pub fn suggested_models(provider: Provider) -> &'static [&'static str] {
    match provider {
        Provider::ClaudeCode => &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"],
        _ => &[],
    }
}

/// What a person should know before choosing a model that runs here.
pub fn local_model_note(
    spec: &dr_sources::local_model::ModelSpec,
    models_dir: Option<&std::path::Path>,
) -> String {
    let size = spec.bytes as f64 / 1e9;
    let place = match models_dir {
        Some(dir) if dir.join(spec.folder).join(spec.file).is_file() => {
            format!("It is already in {}.", dir.display())
        }
        Some(dir) => format!(
            "The first reading downloads it ({size:.1} GB) and llama.cpp into {}.",
            dir.display()
        ),
        None => format!("The first reading downloads it ({size:.1} GB) and llama.cpp."),
    };
    format!(
        "An open model ({}) that runs on this computer's graphics card: no account, and no paper leaves the machine. It needs a card with about 24 GB of memory and takes about a minute per piece. {place}",
        spec.license
    )
}

/// The Models screen's own state: the model name being typed per tool.
#[derive(Default)]
pub struct ModelsState {
    typed: std::collections::BTreeMap<Provider, String>,
}

pub fn show(
    ui: &mut Ui,
    state: &mut ModelsState,
    accounts: &mut Accounts,
    chosen: Option<&ReaderModel>,
    ws: Option<&Workspace>,
    scoring: &mut Option<ScoreRun>,
) -> ModelsAction {
    let mut action = ModelsAction::default();
    let ctx = ui.ctx().clone();
    widgets::headline(ui, "Models for reading papers");
    ui.label(muted("Signing in to Claude Code or the Codex CLI uses your own Claude or ChatGPT account: the tool's login opens your browser, and the console never sees a password or a key. A run's papers are read by the model on this computer, so an account here is for scoring a model on the gold set and for proposing a mapping for a data table; each of those counts against the account's usage."));
    ui.add_space(space::S3);
    for provider in Provider::CLI {
        let (bin, status, checking, logging_in, output, error) = match accounts.get(provider) {
            Some(a) => (
                a.bin.clone(),
                a.status.clone(),
                a.is_checking(),
                a.is_logging_in(),
                a.login_output(),
                a.error.clone(),
            ),
            None => continue,
        };
        let mut sign_in = false;
        let mut sign_out = false;
        let mut cancel = false;
        let mut check = false;
        card(ui, |ui| {
            let p = crate::theme::Palette::current(ui.ctx());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(provider.label()).family(crate::theme::sans_medium()));
                match (&bin, &status) {
                    (None, _) => badge(ui, "not installed", Tone::Neutral),
                    (_, Some(Status::SignedIn { .. })) => badge(ui, "signed in", Tone::Good),
                    (_, Some(Status::SignedOut)) => badge(ui, "not signed in", Tone::Neutral),
                    (_, None) => badge(ui, "checking", Tone::Neutral),
                };
                if checking || logging_in {
                    ui.spinner();
                }
            });
            let Some(bin) = &bin else {
                ui.label(muted(format!(
                    "The `{}` command-line tool is not on this computer's PATH.",
                    provider.cli_binary().unwrap_or("")
                )));
                ui.hyperlink_to("How to install it", provider.key_page());
                return;
            };
            ui.label(muted(format!("Uses {}", bin.display())));
            match &status {
                Some(Status::SignedIn { plan }) => {
                    if let Some(plan) = plan {
                        kv(ui, "Account", RichText::new(plan));
                    }
                    let current = chosen
                        .filter(|r| r.provider == provider)
                        .map(|r| r.model.clone());
                    let typed = state
                        .typed
                        .entry(provider)
                        .or_insert_with(|| current.clone().unwrap_or_default());
                    ui.horizontal(|ui| {
                        ui.label("Model");
                        ui.add(
                            TextEdit::singleline(typed)
                                .hint_text("the model's full name")
                                .desired_width(260.0),
                        )
                        .on_hover_text("The full name of the model that will read papers");
                        crate::help::button(ui, crate::help::Help::ReaderModel);
                        let suggestions = suggested_models(provider);
                        if !suggestions.is_empty() {
                            egui::ComboBox::from_id_salt(("reader-model", provider.slug()))
                                .selected_text("choose")
                                .show_ui(ui, |ui| {
                                    for m in suggestions {
                                        if ui.selectable_label(false, *m).clicked() {
                                            *typed = (*m).to_string();
                                        }
                                    }
                                })
                                .response
                                .on_hover_text("Pick a model by its full name");
                        }
                        let t = typed.trim().to_string();
                        let is_current = current.as_deref() == Some(t.as_str());
                        if widgets::primary(
                            ui,
                            !t.is_empty() && !is_current,
                            "Read with this model",
                        )
                        .on_hover_text(
                            "Make this the model that scoring and data-table mappings use",
                        )
                        .clicked()
                        {
                            action.chose = Some(ReaderModel::new(provider, t));
                        }
                    });
                    ui.horizontal(|ui| {
                        if widgets::ghost(
                            ui,
                            !logging_in,
                            &format!(
                                "Sign {} out on this computer",
                                provider.cli_binary().unwrap_or("")
                            ),
                        )
                        .on_hover_text("Sign the tool out everywhere on this computer")
                        .clicked()
                        {
                            sign_out = true;
                        }
                        crate::help::button(ui, crate::help::Help::SignOut);
                    });
                }
                _ => {
                    ui.horizontal(|ui| {
                        if logging_in {
                            ui.label("Finish signing in in your browser.");
                            if widgets::ghost(ui, true, "Cancel")
                                .on_hover_text("Stop waiting for the browser sign-in")
                                .clicked()
                            {
                                cancel = true;
                            }
                        } else if widgets::primary(ui, !checking, "Sign in")
                            .on_hover_text(
                                "Sign in to your account in the browser, through the tool",
                            )
                            .clicked()
                        {
                            sign_in = true;
                        }
                        if widgets::ghost(ui, !checking, "Check again")
                            .on_hover_text("Ask the tool again whether it is signed in")
                            .clicked()
                        {
                            check = true;
                        }
                    });
                    for line in output.iter().rev().take(6).rev() {
                        ui.label(mono(line.clone()));
                    }
                    ui.label(muted(format!(
                        "If no browser opens, run `{}` in a terminal, then press Check again.",
                        login_command(provider)
                    )));
                }
            }
            if let Some(e) = &error {
                ui.label(RichText::new(e).color(p.danger));
            }
        });
        if sign_in {
            accounts.sign_in(provider, &ctx);
        }
        if sign_out {
            accounts.sign_out(provider, &ctx);
        }
        if cancel {
            accounts.cancel_sign_in(provider);
        }
        if check {
            accounts.refresh(provider, &ctx);
        }
        ui.add_space(space::S3);
    }

    for spec in dr_sources::local_model::MODELS {
        let reader = ReaderModel::new(Provider::Local, spec.id);
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(spec.title).family(crate::theme::sans_medium()));
                badge(ui, "on this computer", Tone::Good);
            });
            ui.label(muted(local_model_note(
                spec,
                dr_sources::local_model::models_dir().as_deref(),
            )));
            ui.hyperlink_to("About this model", spec.page);
            let can_run = crate::accounts::local_model_can_run();
            if !can_run {
                ui.label(muted(format!(
                    "It cannot run here: {}",
                    crate::wizard::NO_LOCAL_ENGINE
                )));
            }
            if widgets::primary(
                ui,
                can_run && chosen != Some(&reader),
                "Read with this model",
            )
            .on_hover_text("Make this the model that scoring and data-table mappings use")
            .clicked()
            {
                action.chose = Some(reader);
            }
        });
        ui.add_space(space::S3);
    }

    card(ui, |ui| {
        section(ui, "The model that scoring measures");
        let Some(reader) = chosen else {
            ui.label(muted(
                "None chosen. Sign in above and pick one of the account's models.",
            ));
            return;
        };
        kv(ui, "Model", mono(reader.to_string()));
        let signed_in = accounts.is_signed_in(reader.provider);
        let Some(ws) = ws else {
            ui.label(muted(
                "Choose a workspace to see this model's gold-set score.",
            ));
            return;
        };
        kv(
            ui,
            "Gold-set score",
            match ws.reading_trust(reader) {
                Ok(t) => RichText::new(t.label()),
                Err(e) => muted(e),
            },
        );
        ui.label(muted(format!(
            "A reading fills Slot 2 only when this model has been scored on the hand-read gold set ({EXTRACTION_GOLD}) and reached {:.0}% precision as a true reading of the article, over at least {} proposals, with no proposal on a row a person judged unusable. Until then its readings are shown in the report and fill nothing.",
            dr_layer2::extract::MIN_PRECISION_ARTICLE_TRUE * 100.0,
            dr_layer2::extract::MIN_PROPOSED
        )));
        ui.add_space(space::S2);
        match scoring {
            Some(s) if s.is_running() => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!(
                        "Scoring {}: {} of {} rows",
                        s.reader, s.done, s.total
                    ));
                    if widgets::danger(ui, true, "Cancel")
                        .on_hover_text("Stop scoring; no score is written")
                        .clicked()
                    {
                        s.cancel();
                    }
                });
            }
            _ => {
                let rows = ScoreRun::gold_rows(ws);
                match &rows {
                    Ok(n) => {
                        ui.label(muted(format!("Scoring reads {n} gold rows: up to {n} model calls on your {} account. Rows this model has already read are served from the cache.", reader.provider.label())));
                    }
                    Err(e) => {
                        ui.label(muted(format!(
                            "The gold set cannot be read from this workspace: {e}"
                        )));
                    }
                }
                ui.horizontal(|ui| {
                    if widgets::secondary(ui, signed_in && rows.is_ok(), "Score on the gold set")
                        .on_hover_text(
                            "Measure whether this model's readings may count as evidence",
                        )
                        .clicked()
                    {
                        action.score = true;
                    }
                    crate::help::button(ui, crate::help::Help::GoldSetScore);
                });
                if !signed_in {
                    ui.label(muted(format!(
                        "Sign in to {} to score it.",
                        reader.provider.label()
                    )));
                }
            }
        }
        if let Some(s) = scoring.as_ref()
            && let Some(result) = &s.result
        {
            ui.add_space(space::S2);
            ui.label(muted(format!("Gold-set scoring of {}", s.reader)));
            match result {
                Ok(r) => {
                    for l in &r.lines {
                        ui.label(mono(l.clone()));
                    }
                    match &r.trust {
                        Ok((path, label)) => {
                            ui.label(RichText::new(label));
                            ui.label(muted(format!("Written to {}.", path.display())));
                        }
                        Err(e) => {
                            ui.label(muted(format!("No score written: {e}")));
                        }
                    }
                }
                Err(e) => {
                    ui.label(muted(e.clone()));
                }
            }
        }
    });
    action
}
