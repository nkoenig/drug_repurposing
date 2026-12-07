//! Help for the decisions the console asks a person to make.
//!
//! Every decision control carries a one-phrase tooltip. The harder ones also
//! have a "?" beside them, which opens a modal saying what the decision is
//! about and how to choose.

use crate::theme::space;
use crate::widgets::{self, muted};
use egui::{Id, RichText, Ui};

/// A decision explained at length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Help {
    Workspace,
    CaseSource,
    Variant,
    EvidenceArm,
    Structures,
    ParalogScreen,
    EmaRegister,
    TumourLineTransfer,
    Weights,
    SearchBreadth,
    PaperReading,
    ReaderModel,
    GoldSetScore,
    SignOut,
    ReviewVerdict,
    Compare,
    RunAgain,
    Export,
    L1000GeneIndex,
    OwnMeasurements,
    DataLibrary,
    Mapping,
}

/// A topic's text: a title, what the decision is about, and how to choose.
pub struct Topic {
    pub title: &'static str,
    pub about: &'static str,
    pub choose: &'static [&'static str],
}

impl Help {
    pub const ALL: [Self; 22] = [
        Self::Workspace,
        Self::CaseSource,
        Self::Variant,
        Self::EvidenceArm,
        Self::Structures,
        Self::ParalogScreen,
        Self::EmaRegister,
        Self::TumourLineTransfer,
        Self::Weights,
        Self::SearchBreadth,
        Self::PaperReading,
        Self::ReaderModel,
        Self::GoldSetScore,
        Self::SignOut,
        Self::ReviewVerdict,
        Self::Compare,
        Self::RunAgain,
        Self::Export,
        Self::L1000GeneIndex,
        Self::OwnMeasurements,
        Self::DataLibrary,
        Self::Mapping,
    ];

    pub fn topic(self) -> Topic {
        match self {
            Self::Workspace => Topic {
                title: "Which folder is the workspace?",
                about: "The workspace is the folder every path is read from and every run is written to: the response cache (.dr-cache), the data files, the case files, and the console's own folder (.dr-console), which holds the run history and any case you type in.",
                choose: &[
                    "Choose the repository folder: it holds the cache, data/ and cases/.",
                    "Do not choose a network drive or a folder inside OneDrive, Dropbox, Google Drive or iCloud. The run history is a database file that those can corrupt.",
                    "A workspace with an empty cache works, but every run fetches everything live and is slow.",
                ],
            },
            Self::CaseSource => Topic {
                title: "A saved case or a new one?",
                about: "A case is the patient's gene, variant and clinical context. A saved case is a case file already in the workspace. A new case is typed in here and saved to the private .dr-console/cases folder, never to the shared cases/ folder.",
                choose: &[
                    "Choose a saved case to run one of the anchors or a benchmark case, or to repeat a case you typed before.",
                    "Choose a new case for a patient who has no case file yet.",
                    "Patient details are masked on screen until you choose to show them.",
                ],
            },
            Self::Variant => Topic {
                title: "The variant's consequence and zygosity",
                about: "Layer 1 uses the variant's consequence and how many copies are affected to decide whether raising a related gene (a paralog) could make up for the lost function. That route can only help when function is lost, not when a gene is overactive.",
                choose: &[
                    "Take both from the genetic report; do not infer them from the gene.",
                    "If the report does not say, stop and ask: a wrong consequence sends Layer 1 down the wrong route without any error.",
                ],
            },
            Self::EvidenceArm => Topic {
                title: "Use all evidence, or run a blind test?",
                about: "The project holds a few measurements entered by hand from its own documents, such as the Rarebase neuron screen's allopurinol result for CDKL2. They are cited and real, but they are the answer for the anchor cases. A blind test hides them to show what the pipeline finds on its own.",
                choose: &[
                    "Use all evidence for an ordinary run: it is the best answer the project can give.",
                    "Run a blind test to check what the pipeline would find for a case that has no such measurement, which is every new case.",
                    "Whenever you quote a result, say which of the two it came from.",
                ],
            },
            Self::Structures => Topic {
                title: "Protein structures (Foldseek)",
                about: "Dimension 2 compares the 3D structure of the disease gene's protein with each paralog's, over the domain they share. It needs the Foldseek program and downloads AlphaFold models into the folder you name.",
                choose: &[
                    "Use it when Foldseek is installed; it is unavailable on this machine otherwise.",
                    "Without it, dimension 2 is unscored and every composite score is 0.10 of the scale wider, which makes rankings harder to decide.",
                    "It filters out paralogs that do not share the fold; it rarely separates paralogs within one family.",
                ],
            },
            Self::ParalogScreen => Topic {
                title: "The paralog screen",
                about: "Dimension 7 reads a published double-knockout screen (AbbVie, 36K paralog pairs) for whether one gene buffers the loss of the other. It was run in cancer cell lines, so it measures buffering of cell growth.",
                choose: &[
                    "Use it whenever you have the file. It is EMA's public medicines report, downloaded as a workbook.",
                    "A buffering hit counts in full. No hit counts as uninformative, not as evidence against, for brain or muscle genes: growth in a cancer line says nothing about neuron function.",
                ],
            },
            Self::EmaRegister => Topic {
                title: "The EMA register",
                about: "The European Medicines Agency's list of centrally authorised medicines. Without it, a drug approved in the EU but not by the FDA stays unresolved and can never be suggested.",
                choose: &[
                    "Use it whenever you have the file. It is EMA's public medicines report, downloaded as a workbook.",
                    "It covers the EU central procedure only: some older drugs and drugs approved elsewhere, such as Japan, are not in it, and their absence proves nothing.",
                ],
            },
            Self::L1000GeneIndex => Topic {
                title: "The L1000 gene index",
                about: "L1000 measures 978 genes directly, infers about 9,000 more well, and guesses at the rest. This table from GEO (GSE92742, gene info) says which tier each gene is in. Without it the run cannot tell, so it treats every target as not measured and uses no L1000 signature.",
                choose: &[
                    "Use it whenever you have the file.",
                    "Without it a run still works; it has less tissue evidence to offer and says so.",
                ],
            },
            Self::OwnMeasurements => Topic {
                title: "Your own compound measurements",
                about: "A screen or experiment of yours that measured how much a compound changed a gene. Added under Data, where you say which columns hold the compound, the gene and the fold change, and state what the file does not: what was measured, in which cells, at what dose.",
                choose: &[
                    "Tick a source to let it fill Slot 2. It is cited to the name you gave it, and runs that use a source still on trial are marked.",
                    "Run once with it and once without, then compare the two runs, to see exactly what it changed.",
                    "A measurement in cells unlike the case's tissue fills Slot 2 and not Slot 3.",
                ],
            },
            Self::DataLibrary => Topic {
                title: "The data library",
                about: "The files you have given the app, on this computer, for every project. A file stays where it is. It is recognised by what it contains, so its name and folder do not matter, and it is remembered by a fingerprint of its contents, so the app notices if it is later moved or edited.",
                choose: &[
                    "Add a file once; every run can then choose it.",
                    "A file the app recognises is ready at once. A table in a layout of its own needs a mapping first.",
                    "A file that is not useful to any step can be kept as held: it is listed, and no run reads it.",
                    "Removing an entry forgets it. The file itself is never deleted.",
                ],
            },
            Self::Mapping => Topic {
                title: "Mapping a table",
                about: "A mapping tells the app how to read your table: which column is the compound, which the gene, which the fold change. Whatever the file does not say you state yourself, once, for the whole file, and it is recorded as stated by you. The app then reads every row and lists each one it could not read, with the reason.",
                choose: &[
                    "The effect column must be a fold change or a log2 fold change. A z-score, a rank, a p-value or an enrichment score is not an effect size; do not map one.",
                    "State what was measured truthfully. If you do not know whether it was RNA or protein, choose not stated: the rows are kept and cannot fill Slot 2.",
                    "Check the rows shown against your file before adding. Look for one row whose answer you already know.",
                    "You can ask a signed-in model to propose the mapping. You see exactly what it will be shown before anything is sent; choose column names only for a file that may hold patient information. Its proposal fills in the form and nothing else: a statement about the experiment is kept only when the text it rests on is in the table, and you still check and add it yourself.",
                ],
            },
            Self::TumourLineTransfer => Topic {
                title: "L1000 cell lines and the transfer threshold",
                about: "Most L1000 drug signatures come from cancer cell lines. The cell-line register says which line is which tissue, so that a cancer-line result can be weighed for how well it carries over to the case's tissue. The threshold is the smallest measured carry-over that lets such a result count as tissue evidence (Slot 3).",
                choose: &[
                    "Use the register to have cancer-line results weighed and reported.",
                    "Leave the threshold empty to report them as leads only; that is the cautious choice and the default.",
                    "The measured carry-over to neurons and muscle is small (about 0.02 to 0.04); 0.020 admits all of it. Setting a threshold is the team's call, not a tuning knob.",
                ],
            },
            Self::Weights => Topic {
                title: "Which weights score the paralogs?",
                about: "Layer 1 combines seven dimensions into one composite score with a weight vector. Every composite and every 'decided' ranking is a share of that vector. The designed weights were set by hand; a weight file comes from `dr rank fit` and records how it was fitted.",
                choose: &[
                    "Use the designed weights unless the team has a fitted file it means to use.",
                    "There is no slider on purpose: changing weights until a chosen drug wins fits the scorer to the answer.",
                ],
            },
            Self::SearchBreadth => Topic {
                title: "Targets examined and signatures per target",
                about: "Targets examined is how many of Layer 1's top-ranked genes Layer 2 searches for compounds. Signatures per target is how many L1000 signature hits Layer 2 takes for each.",
                choose: &[
                    "Keep the defaults (2 and 3) unless you have a reason: they are what the benchmark measured.",
                    "Larger numbers find more candidates, take longer and send more requests.",
                    "Two runs with different settings cannot be compared on candidate counts.",
                ],
            },
            Self::PaperReading => Topic {
                title: "Read papers with a model?",
                about: "With paper reading on, the chosen model reads each sentence that states a size of effect for a candidate drug and gene. Every answer is checked against the article. A checked reading fills Slot 2, the drug's measured effect on the gene, only when the model has been scored on the gold set and cleared the bar.",
                choose: &[
                    "Use it when you want the literature read for effect sizes; it is off in every published figure.",
                    "It needs the model's tool signed in under Models, and each sentence is one call on that account.",
                    "Sentences per paper caps the calls: one paper can hold dozens of candidate sentences.",
                ],
            },
            Self::ReaderModel => Topic {
                title: "Which model reads papers?",
                about: "The model that reads, and the tool it runs through. A gold-set score belongs to one exact model through one tool: the same model through Claude Code and through the API are scored separately.",
                choose: &[
                    "Type the model's full name, such as claude-opus-5-5, not an alias such as opus. An alias can come to mean another model, and the score would not follow it.",
                    "A larger model reads more carefully and uses more of the account per call.",
                    "A model fills nothing until it has been scored.",
                ],
            },
            Self::GoldSetScore => Topic {
                title: "Score the model on the gold set",
                about: "The gold set is 40 sentences that a person read by hand and labelled right or wrong. Scoring puts each one to the model and compares the answers. The score decides whether the model's readings may fill Slot 2.",
                choose: &[
                    "The bar: an answer on every row of the project's own gold set, at least 10 proposals, none on a row a person judged unusable, none with the right number on the wrong measurand, and at least 60% of proposals a true reading of the article.",
                    "Scoring is up to 40 calls on the signed-in account. Rows this model has already read are served from the cache.",
                    "Score again after changing the model or the prompt; an old score does not carry over.",
                ],
            },
            Self::SignOut => Topic {
                title: "Sign the tool out?",
                about: "Signing out runs the tool's own logout. It signs the tool out on this whole computer, including any terminal sessions that use it, not only in the console.",
                choose: &[
                    "Sign out to switch accounts or to stop the console reading with this account.",
                    "Leave it signed in otherwise; the console only reads when you ask it to.",
                ],
            },
            Self::ReviewVerdict => Topic {
                title: "Agree or disagree with the reading",
                about: "Records whether you, having read the sentence, agree with what the model and the check returned: the drug, the gene product measured, the size and direction of the change, and the experiment it came from. A review is kept for the team in the workspace; it fills no slot and changes no run.",
                choose: &[
                    "Agree when every field is right for this sentence.",
                    "Disagree when any field is wrong, or when the model found no effect and there is one. Say which field in the note.",
                ],
            },
            Self::Compare => Topic {
                title: "Compare two runs",
                about: "Shows what differs between two recorded runs. The comparison is called clean only when both runs used the same cache date and the same inputs, both finished, and no request failed.",
                choose: &[
                    "Compare a run with its blind test, or the same case before and after a change.",
                    "If the comparison is not clean, a difference may come from data fetched on a different day rather than from the change you made.",
                ],
            },
            Self::RunAgain => Topic {
                title: "Run again with these inputs",
                about: "Fills the wizard with this run's case and inputs, ready to run. The new run records under today's cache date, so anything not already cached for today is fetched again.",
                choose: &[
                    "Use it to repeat a run after a change, or to check that a result reproduces.",
                    "A repeat on another day is not a clean comparison unless the cache date matches.",
                ],
            },
            Self::Export => Topic {
                title: "Export candidates",
                about: "Writes the case's candidate drugs to a CSV file. The file holds no case fields, but its name carries the case id, and its targets point to the diagnosis.",
                choose: &[
                    "Read what the dialog says the file reveals before saving it.",
                    "Share the file only where the case itself may be shared.",
                ],
            },
        }
    }
}

fn open_id() -> Id {
    Id::unique("dr-console-help-open")
}

/// A "?" beside a decision. Clicking it opens that decision's help.
pub fn button(ui: &mut Ui, topic: Help) -> egui::Response {
    let r = ui
        .add(egui::Button::new(RichText::new("?").strong()).small())
        .on_hover_text(format!("About this: {}", topic.topic().title));
    if r.clicked() {
        open(ui.ctx(), topic);
    }
    r
}

pub fn open(ctx: &egui::Context, topic: Help) {
    ctx.data_mut(|d| d.insert_temp(open_id(), topic));
}

/// The help open now, if any.
pub fn current(ctx: &egui::Context) -> Option<Help> {
    ctx.data(|d| d.get_temp::<Help>(open_id()))
}

pub fn close(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Help>(open_id()));
}

/// Draw the open help, if any. The app calls this once a frame.
pub fn show(ctx: &egui::Context) {
    let Some(topic) = current(ctx) else { return };
    let t = topic.topic();
    let modal = egui::Modal::new(Id::unique("dr-console-help")).show(ctx, |ui| {
        ui.set_max_width(520.0);
        widgets::title(ui, t.title);
        ui.add_space(space::S2);
        ui.label(t.about);
        ui.add_space(space::S3);
        ui.label(RichText::new("How to choose").strong());
        for line in t.choose {
            ui.horizontal_wrapped(|ui| {
                ui.label(muted("•"));
                ui.label(*line);
            });
        }
        ui.add_space(space::S3);
        widgets::secondary(ui, true, "Close").clicked()
    });
    if modal.inner || modal.should_close() {
        close(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_topic_says_what_the_decision_is_and_how_to_choose() {
        for h in Help::ALL {
            let t = h.topic();
            assert!(!t.title.is_empty(), "{h:?}");
            assert!(t.about.len() > 60, "{h:?} explains too little");
            assert!(!t.choose.is_empty(), "{h:?} says nothing about choosing");
        }
    }

    #[test]
    fn a_topic_opens_and_closes() {
        let ctx = egui::Context::default();
        assert_eq!(current(&ctx), None);
        open(&ctx, Help::Weights);
        assert_eq!(current(&ctx), Some(Help::Weights));
        close(&ctx);
        assert_eq!(current(&ctx), None);
    }
}
