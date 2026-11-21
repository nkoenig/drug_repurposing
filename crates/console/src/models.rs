//! The Models screen: sign in to a provider, choose the model that reads
//! papers, and score it on the gold set (`D-081`).

use crate::accounts::{Accounts, KeyHome};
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

pub fn show(
    ui: &mut Ui,
    accounts: &mut Accounts,
    chosen: Option<&ReaderModel>,
    ws: Option<&Workspace>,
    scoring: &mut Option<ScoreRun>,
) -> ModelsAction {
    let mut action = ModelsAction::default();
    let ctx = ui.ctx().clone();
    widgets::headline(ui, "Models for reading papers");
    ui.label(muted("Sign in with an API key from the provider's developer console. A Claude, ChatGPT or Gemini subscription does not let another app use its models; an API key does, and each reading is billed to that API account. The key is kept in this computer's keychain and is never written to the workspace, a run's record or its command line."));
    ui.add_space(space::S3);
    for provider in Provider::ALL {
        let mut sign_in = false;
        let mut sign_out = false;
        let (signed_in, checking, home, models, notice, error) = {
            let a = accounts.get(provider);
            (
                a.is_signed_in(),
                a.is_checking(),
                a.home,
                a.models.clone(),
                a.notice.clone(),
                a.error.clone(),
            )
        };
        if signed_in && models.is_none() && !checking {
            accounts.ensure_models(provider, &ctx);
        }
        card(ui, |ui| {
            let p = crate::theme::Palette::current(ui.ctx());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(provider.label()).family(crate::theme::sans_medium()));
                if signed_in {
                    badge(ui, "signed in", Tone::Good);
                } else {
                    badge(ui, "not signed in", Tone::Neutral);
                }
                if checking {
                    ui.spinner();
                }
            });
            if signed_in {
                ui.label(muted(match home {
                    Some(KeyHome::ThisSession) => "Key held for this session only.",
                    _ => "Key kept in the keychain.",
                }));
                if let Some(models) = &models {
                    let current = chosen
                        .filter(|r| r.provider == provider)
                        .map(|r| r.model.clone());
                    let mut pick = current.clone();
                    egui::ComboBox::from_id_salt(("reader-model", provider.slug()))
                        .selected_text(
                            current
                                .clone()
                                .unwrap_or_else(|| "choose a model to read with".into()),
                        )
                        .width(360.0)
                        .show_ui(ui, |ui| {
                            for m in models {
                                let text = match &m.display_name {
                                    Some(d) => format!("{} · {d}", m.id),
                                    None => m.id.clone(),
                                };
                                ui.selectable_value(&mut pick, Some(m.id.clone()), text);
                            }
                        });
                    if pick != current
                        && let Some(m) = pick
                    {
                        action.chose = Some(ReaderModel::new(provider, m));
                    }
                }
                if widgets::ghost(ui, true, "Sign out").clicked() {
                    sign_out = true;
                }
            } else {
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(accounts_typed(accounts, provider))
                            .password(true)
                            .hint_text("paste an API key")
                            .desired_width(360.0),
                    );
                    if widgets::primary(ui, !checking, "Sign in").clicked() {
                        sign_in = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(muted(format!(
                        "The command line reads {}.",
                        provider.env_var()
                    )));
                    ui.hyperlink_to("Get a key", provider.key_page());
                });
            }
            if let Some(n) = &notice {
                ui.label(RichText::new(n).color(p.warning));
            }
            if let Some(e) = &error {
                ui.label(RichText::new(e).color(p.danger));
            }
        });
        if sign_in {
            accounts.sign_in(provider, &ctx);
        }
        if sign_out {
            accounts.sign_out(provider);
        }
        ui.add_space(space::S3);
    }

    card(ui, |ui| {
        section(ui, "The model that reads papers");
        let Some(reader) = chosen else {
            ui.label(muted(
                "None chosen. Sign in above and pick one of the account's models.",
            ));
            return;
        };
        kv(ui, "Model", mono(reader.to_string()));
        let signed_in = accounts.key(reader.provider).is_some();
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
                    if widgets::danger(ui, true, "Cancel").clicked() {
                        s.cancel();
                    }
                });
            }
            _ => {
                let rows = ScoreRun::gold_rows(ws);
                match &rows {
                    Ok(n) => {
                        ui.label(muted(format!("Scoring reads {n} gold rows: up to {n} model calls, billed to the {} API account. Rows already read by this model are served from the cache and cost nothing.", reader.provider.label())));
                    }
                    Err(e) => {
                        ui.label(muted(format!(
                            "The gold set cannot be read from this workspace: {e}"
                        )));
                    }
                }
                if widgets::secondary(ui, signed_in && rows.is_ok(), "Score on the gold set")
                    .clicked()
                {
                    action.score = true;
                }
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

fn accounts_typed(accounts: &mut Accounts, provider: Provider) -> &mut String {
    &mut accounts
        .accounts
        .iter_mut()
        .find(|a| a.provider == provider)
        .expect("every provider has an account")
        .typed
}
