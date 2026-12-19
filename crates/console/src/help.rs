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
    L1000GeneIndex,
    OwnMeasurements,
    DataLibrary,
    Mapping,
    // What a finished run produced. These explain figures, not choices.
    WhatTheRunFound,
    ListReachable,
    ListDeliveryGap,
    ListUnresolved,
    ListRejected,
    MissingMeasurement,
    RecordLabels,
    FourSlotCheck,
}

/// Whether a topic explains a decision a person makes or a figure a run
/// produced. It decides one word in the modal and nothing else: a reader of
/// a result is not choosing anything, and heading its bullets "How to
/// choose" told them they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A choice the person makes before a run.
    Decision,
    /// A figure or a list a finished run produced.
    Data,
}

impl Kind {
    const fn bullets_heading(self) -> &'static str {
        match self {
            Self::Decision => "How to choose",
            Self::Data => "How to read it",
        }
    }
}

/// A topic's text: a title, what it is about, and how to read or choose it.
pub struct Topic {
    pub kind: Kind,
    pub title: &'static str,
    pub about: &'static str,
    pub choose: &'static [&'static str],
    /// The settings this decision brings with it, each named exactly as its
    /// control is labelled on screen so a reader can match the two. Empty for
    /// a decision that has none; a topic with settings must cover every one
    /// of them, which a test checks against the labels the step draws.
    pub settings: &'static [(&'static str, &'static str)],
}

impl Help {
    pub const ALL: [Self; 26] = [
        Self::Workspace,
        Self::CaseSource,
        Self::Variant,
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
        Self::L1000GeneIndex,
        Self::OwnMeasurements,
        Self::DataLibrary,
        Self::Mapping,
        Self::WhatTheRunFound,
        Self::ListReachable,
        Self::ListDeliveryGap,
        Self::ListUnresolved,
        Self::ListRejected,
        Self::MissingMeasurement,
        Self::RecordLabels,
        Self::FourSlotCheck,
    ];

    /// The topic for one outcome list.
    pub const fn for_list(list: dr_core::outcome::OutcomeList) -> Self {
        use dr_core::outcome::OutcomeList as L;
        match list {
            L::Reachable => Self::ListReachable,
            L::DeliveryGap => Self::ListDeliveryGap,
            L::Unresolved => Self::ListUnresolved,
            L::Rejected => Self::ListRejected,
        }
    }

    pub fn topic(self) -> Topic {
        match self {
            Self::Workspace => Topic {
                title: "Which folder is the workspace?",
                about: "The workspace is the folder every path is read from and every run is written to: the response cache (.dr-cache), the data files, the case files, and the console's own folder (.dr-console), which holds the run history and any case you type in.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Choose the repository folder: it holds the cache, data/ and cases/.",
                    "Do not choose a network drive or a folder inside OneDrive, Dropbox, Google Drive or iCloud. The run history is a database file that those can corrupt.",
                    "A workspace with an empty cache works, but every run fetches everything live and is slow.",
                ],
            },
            Self::CaseSource => Topic {
                title: "A saved case or a new one?",
                about: "A case is the patient's gene, variant and clinical context. A saved case is a case file already in the workspace. A new case is typed in here and saved to the private .dr-console/cases folder, never to the shared cases/ folder.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Choose a saved case to run one of the anchors or a benchmark case, or to repeat a case you typed before.",
                    "Choose a new case for a patient who has no case file yet.",
                    "Patient details are masked on screen until you choose to show them.",
                ],
            },
            Self::Variant => Topic {
                title: "The variant's consequence and zygosity",
                about: "Layer 1 uses the variant's consequence and how many copies are affected to decide whether raising a related gene (a paralog) could make up for the lost function. That route can only help when function is lost, not when a gene is overactive.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Take both from the genetic report; do not infer them from the gene.",
                    "If the report does not say, stop and ask: a wrong consequence sends Layer 1 down the wrong route without any error.",
                ],
            },
            Self::Structures => Topic {
                title: "Protein structures",
                about: "Dimension 2 compares the 3D structure of the disease gene's protein with each paralog's, over the domain they share. The comparison is built in and every run makes it, downloading AlphaFold models as it needs them.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "There is nothing to choose: every run compares structures.",
                    "A run recorded before this was built in may show structures as not compared; its composites are 0.10 of the scale wider.",
                    "It filters out paralogs that do not share the fold; it rarely separates paralogs within one family.",
                ],
            },
            Self::ParalogScreen => Topic {
                title: "The paralog screen",
                about: "Dimension 7 reads a published double-knockout screen (AbbVie, 36K paralog pairs) for whether one gene buffers the loss of the other. It was run in cancer cell lines, so it measures buffering of cell growth.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Use it whenever you have the file. It is EMA's public medicines report, downloaded as a workbook.",
                    "A buffering hit counts in full. No hit counts as uninformative, not as evidence against, for brain or muscle genes: growth in a cancer line says nothing about neuron function.",
                ],
            },
            Self::EmaRegister => Topic {
                title: "The EMA register",
                about: "The European Medicines Agency's list of centrally authorised medicines. Without it, a drug approved in the EU but not by the FDA stays unresolved and can never be suggested.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Use it whenever you have the file. It is EMA's public medicines report, downloaded as a workbook.",
                    "It covers the EU central procedure only: some older drugs and drugs approved elsewhere, such as Japan, are not in it, and their absence proves nothing.",
                ],
            },
            Self::L1000GeneIndex => Topic {
                title: "The L1000 gene index",
                about: "L1000 measures 978 genes directly, infers about 9,000 more well, and guesses at the rest. This table from GEO (GSE92742, gene info) says which tier each gene is in. Without it the run cannot tell, so it treats every target as not measured and uses no L1000 signature.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Use it whenever you have the file.",
                    "Without it a run still works; it has less tissue evidence to offer and says so.",
                ],
            },
            Self::OwnMeasurements => Topic {
                title: "Your own compound measurements",
                about: "A screen or experiment of yours that measured how much a compound changed a gene. Added under Data, where you say which columns hold the compound, the gene and the fold change, and state what the file does not: what was measured, in which cells, at what dose. The Evidence step no longer offers them (`D-097`); a run is given one with `--source` on the command line, and a repeated run keeps the ones it was given.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "A source fills Slot 2 for the compounds and genes it measured, cited to the name you gave it, and a run using one still on trial is marked.",
                    "Run once with it and once without, then compare the two runs, to see exactly what it changed.",
                    "A measurement in cells unlike the case's tissue fills Slot 2 and not Slot 3.",
                ],
            },
            Self::DataLibrary => Topic {
                title: "The data library",
                about: "The files you have given the app, on this computer, for every project. A file stays where it is. It is recognised by what it contains, so its name and folder do not matter, and it is remembered by a fingerprint of its contents, so the app notices if it is later moved or edited.",
                kind: Kind::Decision,
                settings: &[],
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
                kind: Kind::Decision,
                settings: &[],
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
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Use the register to have cancer-line results weighed and reported.",
                    "Leave the threshold empty to report them as leads only; that is the cautious choice and the default.",
                    "It is a number between 0 and 1. 0.05 counts a cancer-line result only where two lines agree; empty leaves transfer unset and nothing is carried over.",
                    "The measured carry-over to neurons and muscle is small (about 0.02 to 0.04); 0.020 admits all of it. Setting a threshold is the team's call, not a tuning knob.",
                ],
            },
            Self::Weights => Topic {
                title: "Which weights score the paralogs?",
                about: "Layer 1 combines seven dimensions into one composite score with a weight vector. Every composite and every 'decided' ranking is a share of that vector. The designed vector was set by hand and has no recorded derivation (OQ-33); a weight file comes from `dr rank fit` and records the labeled set, the arm and both losses of the fit that produced it.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Use the designed weights unless the team has a fitted file it means to use.",
                    "There is no slider on purpose: adjusting weights until a chosen drug wins is barred, because it fits the scorer to the answer.",
                ],
            },
            Self::SearchBreadth => Topic {
                title: "Targets examined and signatures per target",
                about: "Targets examined is how many of Layer 1's top-ranked genes Layer 2 searches for compounds. Signatures per target is how many L1000 signature hits Layer 2 takes for each.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Keep the defaults (2 and 3) unless you have a reason: they are what the benchmark measured.",
                    "Larger numbers find more candidates, take longer and send more requests.",
                    "Two runs with different settings cannot be compared on candidate counts.",
                ],
            },
            Self::PaperReading => Topic {
                kind: Kind::Decision,
                title: "Read the literature?",
                about: "With this on, the run lists the papers on the case's gene from six publication indexes (Europe PMC, PubMed, PMC, PubTator, Crossref, DOAJ), adds the papers that link each candidate drug to its target, fetches them, and has a model read them. Every answer is checked against the paper's own words. From one reading it takes two things: by how much a drug changed a target gene, which can fill Slot 2, and which drugs a paper says improved a model of the disease, which is a second route reported apart.",
                settings: &[
                    (
                        "Papers on the gene, read whole",
                        "How many of the case gene's own papers are fetched and read right through, taken in the order the indexes list them. Every piece of each one -- abstract, results text, each table, each figure -- is a separate call on the model, so this setting decides most of what a run spends on reading. It feeds the disease-model route and does not change how the drug-and-target papers are read. 1 to 200, and 20 to begin with.",
                    ),
                    (
                        "Pieces per paper, for a drug and a target",
                        "In a paper found because it links a candidate drug to its target, the most pieces naming both of them that are read. This is the setting that governs Slot 2: an amount a drug changed a target gene is read here. Raising it reads further into each such paper and finds amounts stated late in one, at a call per extra piece. 1 to 10, and 3 to begin with.",
                    ),
                    (
                        "Papers that must report an improvement",
                        "How many separate papers must report a drug improving a model of the disease before that drug is listed on the disease-model route. It has no sensible default and starts at 0, which means not set: at 0 the route reads papers, records what it found and lists no result at all. What this number should be is the team's call, because it is the whole of that route's evidence bar. 0 to 10.",
                    ),
                ],
                choose: &[
                    "Use it when you want the papers found and read; it was off in every published figure.",
                    "The model on this computer does the reading, about a minute a piece. Nothing leaves the machine, and readings already made today are not asked again.",
                    "An amount counts as evidence only because that model was checked against 40 effect statements a person had read by hand; on the disease-model route the model's accuracy has not been measured.",
                    "Two runs made with different settings cannot be compared on how much was found: the settings cap the reading, so a smaller number finds less without that being a fact about the papers.",
                ],
            },
            Self::ReaderModel => Topic {
                title: "Which model reads papers?",
                about: "The console reads with the model that runs on this computer: Qwen3.8-27B, through a llama.cpp build the program downloads. There is nothing to choose and no account to sign in to, and no paper leaves the machine. It comes with the score it earned on this project's gold set, so its amounts can fill Slot 2.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Nothing to choose here. To read with another model, run from the command line with --reader, and score it there: a gold-set score belongs to one exact model through one tool, so an unscored reader fills nothing.",
                    "The program downloads the engine for Linux on x86-64 only. Elsewhere, install llama.cpp and name its server with --reader-tool on the command line -- a build the program did not download is unscored, so its amounts fill nothing.",
                    "Each piece takes about a minute on a graphics card with 24 GB. Readings already made today are not asked again.",
                ],
            },
            Self::GoldSetScore => Topic {
                title: "Score the model on the gold set",
                about: "The gold set is 40 sentences that a person read by hand and labelled right or wrong. Scoring puts each one to the model and compares the answers. The score decides whether the model's readings may fill Slot 2.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "The bar: an answer on every row of the project's own gold set, at least 10 proposals, none on a row a person judged unusable, none with the right number on the wrong measurand, and at least 60% of proposals a true reading of the article.",
                    "Scoring is up to 40 calls on the signed-in account, or about an hour on this computer for the model that runs here. Rows this model has already read are served from the cache.",
                    "Score again after changing the model or the prompt; an old score does not carry over.",
                ],
            },
            Self::SignOut => Topic {
                title: "Sign the tool out?",
                about: "Signing out runs the tool's own logout. It signs the tool out on this whole computer, including any terminal sessions that use it, not only in the console.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Sign out to switch accounts or to stop the console reading with this account.",
                    "Leave it signed in otherwise; the console only reads when you ask it to.",
                ],
            },
            Self::WhatTheRunFound => Topic {
                kind: Kind::Data,
                title: "What the run found",
                about: "A run asks one question about each pairing of a compound with a gene it might act on: has anybody measured this compound changing this gene, by how much, where, and at a strength a patient's dose reaches? Each pairing is sorted into exactly one of four groups by the answer. The groups are not grades of a single thing -- three of them say the evidence is missing, points the wrong way, or falls short in a specific way, and only the first says a drug is worth trying.",
                settings: &[],
                choose: &[
                    "The counts are pairings, not drugs: one drug paired with three genes is three of them, and the same drug can appear in two groups. The count of drugs is shown beside each.",
                    "Most runs put almost everything in 'cannot be judged yet'. That is this field, not this program: for rare-disease targets the measurements mostly do not exist.",
                    "A compound that is not an approved drug, and a drug whose safety check flagged something, are both kept and labelled rather than dropped, so the count is never quietly trimmed.",
                    "Some things a run builds are never sorted here at all, and the note under the counts lists them.",
                ],
            },
            Self::ListReachable => Topic {
                kind: Kind::Data,
                title: "Worth trying next",
                about: dr_core::outcome::OutcomeList::Reachable.plain_meaning(),
                settings: &[],
                choose: &[
                    "This is the only group that points at a drug to do something about.",
                    "It is still evidence for a test, not for a prescription. Reaching a level in blood is not reaching it inside the tissue, and nothing here has measured tissue.",
                    "The reach score on the row says how far the drug gets the gene toward its normal level, as a fraction. It is a number, never a pass mark.",
                    "Read the row's labels before acting on it: they say what was measured, in what system, and at what dose.",
                ],
            },
            Self::ListDeliveryGap => Topic {
                kind: Kind::Data,
                title: "Needs more than a drug can deliver",
                about: dr_core::outcome::OutcomeList::DeliveryGap.plain_meaning(),
                settings: &[],
                choose: &[
                    "Expect 0 here. Nothing in the program can put a record in this group yet, so a 0 means the question was never asked, not that no drug falls short.",
                    "What it waits on is a measured ceiling on how much change an approved dose can produce. Until somebody publishes that, a drug that gets part of the way is reported in 'worth trying next' with a low score instead.",
                ],
            },
            Self::ListUnresolved => Topic {
                kind: Kind::Data,
                title: "Cannot be judged yet",
                about: dr_core::outcome::OutcomeList::Unresolved.plain_meaning(),
                settings: &[],
                choose: &[
                    "This is not a negative result. It says nobody has published the measurement, which is a different claim from the drug not working.",
                    "Every row names the one measurement that would move it. The 'What is missing' table groups those, so you can see whether one experiment would clear many rows at once.",
                    "A large count here is the normal outcome for a rare-disease target and is the honest answer: an abstention with a reason is a result.",
                ],
            },
            Self::ListRejected => Topic {
                kind: Kind::Data,
                title: "Ruled out",
                about: dr_core::outcome::OutcomeList::Rejected.plain_meaning(),
                settings: &[],
                choose: &[
                    "This is a real negative: something was measured and it points the wrong way.",
                    "It is about this drug on this gene, not about the drug. The same drug may sit in another group for another gene.",
                    "When a screen measured a gene moving against the route, every other row for that drug and gene carries a caution saying so.",
                ],
            },
            Self::MissingMeasurement => Topic {
                kind: Kind::Data,
                title: "What is missing",
                about: "Every pairing that cannot be judged names the one measurement that would settle it. This table groups them, commonest first, so a reader can see whether one experiment would answer many pairings at once rather than reading every row.",
                settings: &[],
                choose: &[
                    "Read the biggest row first: it is the experiment with the most to gain.",
                    "The count of approved drugs beside each row matters more than the count of pairings. A measurement that would clear 20 pairings naming no approved drug cannot produce a treatment.",
                    "These are measurements nobody has published, not measurements this program failed to fetch. A run that could not reach a source says so separately, in the inputs.",
                ],
            },
            Self::RecordLabels => Topic {
                kind: Kind::Data,
                title: "The labels on a row",
                about: "Each row carries every label the program holds about it, rather than hiding the awkward ones: whether the compound is an approved drug, what its safety check found, whether the amount was measured or predicted, whether it was measured in the tissue the disease affects, and whether an approved dose reaches the strength tested. A label never removes a row; it says how far the row can be trusted.",
                settings: &[],
                choose: &[
                    "'Not an approved drug' means it cannot be given to a patient whatever else the row says. Screening-library codes and tool compounds appear here, on purpose, because dropping them hid them.",
                    "'Safety check passed' means the drug's label does not warn about this disease's own symptoms in a section that forbids its use. It is not a judgement that the drug is safe for this patient, and a drug cleared this way can still be a chemotherapeutic.",
                    "'Safety not checked' and 'safety flag' are different claims: one says no label was read, the other says one was read and warned.",
                    "A 'caution' line is always worth reading: it is the program contradicting part of its own row.",
                ],
            },
            Self::FourSlotCheck => Topic {
                kind: Kind::Data,
                title: "The four checks behind the groups",
                about: "Before the four groups existed, a drug was reported only if four separate checks all passed: a reason to act on the target, a measured amount of the compound's effect on it, evidence in the right tissue, and a safety direction. The run still makes all four checks, and this table says which of them came up empty. It is the engineer's view of the same records, kept because it says where the work is.",
                settings: &[],
                choose: &[
                    "'Unfilled' means the check had nothing to go on. 'Failed' means it ran and the answer was no. They are counted apart on purpose: a failed check used to be counted as a pass.",
                    "Read the eligible count, not the considered count. Most of what a run considers is not an approved drug, so a figure over everything considered is mostly about things that could never be given to anyone.",
                    "A check blocking every eligible row means closing it alone would change nothing. When two checks each block all of them, fixing one moves the result from nothing to nothing.",
                ],
            },
            Self::ReviewVerdict => Topic {
                title: "Agree or disagree with the reading",
                about: "Records whether you, having read the paper, agree with an amount the model read and the check kept: the drug, the gene product measured, the size and direction of the change, and where it was tested. A review is kept for the team in the workspace; it fills no slot and changes no run.",
                kind: Kind::Decision,
                settings: &[],
                choose: &[
                    "Agree when every field is right for the piece it was read from.",
                    "Disagree when any field is wrong.",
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
        if !t.settings.is_empty() {
            ui.add_space(space::S3);
            ui.label(RichText::new("The settings").strong());
            for (name, what) in t.settings {
                ui.add_space(space::S1);
                ui.label(RichText::new(*name).strong());
                ui.label(*what);
            }
        }
        ui.add_space(space::S3);
        ui.label(RichText::new(t.kind.bullets_heading()).strong());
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
