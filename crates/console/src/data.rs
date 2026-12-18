//! The Data screen: the data library, and adding a file to it.
//!
//! A file the app recognises is added at once. A table in a layout of its
//! own is profiled, mapped by the person, read through the mapping with
//! every unread row listed, and only then added.

use crate::theme::space;
use crate::widgets::{self, Tone, badge, callout, card, mono, muted, section};
use dr_core::evidence::Measurand;
use dr_core::tissue::Tissue;
use dr_run::library::{ContentHash, Role};
use dr_run::registry::{Added, DataLibrary, Status, Use};
use dr_run::review::{self, Proposal, Sharing};
use dr_run::table::{
    Applied, EffectUnit, GeneNaming, Mapping, Proposer, Table, TableProfile, apply, profile,
    read_table,
};
use dr_sources::reader::ReaderModel;
use egui::{RichText, TextEdit, Ui};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What a person is asked to state about a table, as they type it.
pub struct Draft {
    pub compound: Option<usize>,
    pub gene: Option<usize>,
    pub gene_naming: GeneNaming,
    pub effect: Option<usize>,
    pub effect_unit: EffectUnit,
    pub padj: Option<usize>,
    /// `None` until chosen: what was measured is never assumed.
    pub measurand: Option<Measurand>,
    pub cell_model: String,
    pub tissues: Vec<Tissue>,
    pub dose: String,
    pub timepoint: String,
    pub citation: String,
    /// The model whose proposal was put into this draft, if one was.
    pub proposed_by: Option<String>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            compound: None,
            gene: None,
            gene_naming: GeneNaming::Symbol,
            effect: None,
            effect_unit: EffectUnit::Log2FoldChange,
            padj: None,
            measurand: None,
            cell_model: String::new(),
            tissues: Vec::new(),
            dose: String::new(),
            timepoint: String::new(),
            citation: String::new(),
            proposed_by: None,
        }
    }
}

impl Draft {
    /// The mapping this draft states, or what is still missing from it.
    pub fn mapping(&self, table: &Table) -> Result<Mapping, String> {
        let col = |i: Option<usize>, what: &str| {
            i.and_then(|i| table.columns.get(i).cloned())
                .ok_or_else(|| format!("Choose the column that holds the {what}."))
        };
        let text = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
        Ok(Mapping {
            sheet: match &table.kind {
                dr_run::table::TableKind::Workbook { sheet, .. } => Some(sheet.clone()),
                dr_run::table::TableKind::Delimited { .. } => None,
            },
            compound: col(self.compound, "compound")?,
            gene: col(self.gene, "gene")?,
            gene_naming: self.gene_naming,
            effect: col(self.effect, "fold change")?,
            effect_unit: self.effect_unit,
            padj: self.padj.and_then(|i| table.columns.get(i).cloned()),
            measurand: self
                .measurand
                .clone()
                .ok_or("Say what was measured, or choose not stated.")?,
            cell_model: text(&self.cell_model).ok_or("Say which cells or tissue were measured.")?,
            tissues: self.tissues.clone(),
            dose: text(&self.dose),
            timepoint: text(&self.timepoint),
            citation: text(&self.citation).ok_or("Say how a report should cite this source.")?,
            as_of: chrono::Utc::now(),
            proposed_by: match &self.proposed_by {
                Some(reader) => Proposer::Model {
                    reader: reader.clone(),
                },
                None => Proposer::Person,
            },
        })
    }

    /// Put a checked proposal into the draft. Only what the proposal kept
    /// is written; what it left out stays as the person had it.
    pub fn take(&mut self, p: &Proposal) {
        if p.compound.is_some() {
            self.compound = p.compound;
        }
        if p.gene.is_some() {
            self.gene = p.gene;
        }
        if let Some(n) = p.gene_naming {
            self.gene_naming = n;
        }
        if let (Some(e), Some(u)) = (p.effect, p.effect_unit) {
            self.effect = Some(e);
            self.effect_unit = u;
        }
        if p.padj.is_some() {
            self.padj = p.padj;
        }
        if let Some(m) = &p.measurand {
            self.measurand = Some(m.value.clone());
        }
        if let Some(c) = &p.cell_model {
            self.cell_model = c.value.clone();
        }
        if let Some(t) = &p.tissues {
            self.tissues = t.value.clone();
        }
        if let Some(d) = &p.dose {
            self.dose = d.value.clone();
        }
        if let Some(t) = &p.timepoint {
            self.timepoint = t.value.clone();
        }
        self.proposed_by = Some(p.reader.clone());
    }
}

/// A table being mapped.
pub struct AddFlow {
    pub file: PathBuf,
    pub looked_like: String,
    pub table: Table,
    pub profile: TableProfile,
    pub draft: Draft,
    /// The last check: the mapping and what reading through it gave.
    pub checked: Option<(Mapping, Result<Applied, String>)>,
    pub hold_note: String,
    /// What a model would be shown, while the person decides whether to send it.
    pub preview: Option<Sharing>,
    /// A question a model has been sent and not yet answered.
    pub asking: Option<crate::bg::Task<Result<Proposal, String>>>,
    /// The last answer, checked against the table.
    pub proposal: Option<Result<Proposal, String>>,
}

#[derive(Default)]
pub struct DataScreen {
    /// The model chosen under Models, which a table may be shown to.
    pub reader: Option<ReaderModel>,
    /// The path typed or browsed to.
    pub path: String,
    pub message: Option<(Tone, String)>,
    pub flow: Option<AddFlow>,
    /// Each entry's file status, by id. Hashing a file is not free, so this
    /// is refreshed when the library changes and on request, not per frame.
    statuses: BTreeMap<String, Status>,
    statuses_for: usize,
}

const MEASURANDS: [(&str, Measurand); 5] = [
    ("RNA (transcript)", Measurand::Transcript),
    ("Protein", Measurand::Protein),
    (
        "RNA and protein, both reported",
        Measurand::TranscriptAndProtein,
    ),
    ("Activity of the gene's product", Measurand::Activity),
    ("Not stated", Measurand::Unspecified),
];

impl DataScreen {
    pub fn refresh(&mut self, library: &DataLibrary) {
        self.statuses = library
            .entries
            .iter()
            .map(|e| (e.id.clone(), e.status()))
            .collect();
        self.statuses_for = library.entries.len();
    }

    /// Begin adding `path`: add it if it is recognised, and otherwise open
    /// the mapping steps. Returns whether the library changed.
    pub fn add(&mut self, library: &mut DataLibrary, path: &Path) -> bool {
        self.flow = None;
        match library.add(path) {
            Ok(Added::Entry(id)) => {
                let e = library.get(&id).expect("just added");
                self.message = Some((Tone::Good, format!("Added {}: {}.", e.name, e.summary)));
                self.path.clear();
                true
            }
            Ok(Added::AlreadyHeld(id)) => {
                let name = library.get(&id).map(|e| e.name.clone()).unwrap_or_default();
                self.message = Some((
                    Tone::Neutral,
                    format!(
                        "That file is already in the library as {name}. Its location is updated."
                    ),
                ));
                true
            }
            Ok(Added::NeedsMapping { looked_like }) => {
                match read_table(path, None) {
                    Ok(table) => {
                        self.message = None;
                        self.flow = Some(AddFlow {
                            file: path.to_path_buf(),
                            looked_like,
                            profile: profile(&table),
                            table,
                            draft: Draft::default(),
                            checked: None,
                            hold_note: String::new(),
                            preview: None,
                            asking: None,
                            proposal: None,
                        });
                    }
                    Err(e) => {
                        self.message = Some((
                            Tone::Warn,
                            format!(
                                "This is {looked_like}, which the app cannot read as a table: {e}"
                            ),
                        ));
                    }
                }
                false
            }
            Err(e) => {
                self.message = Some((Tone::Warn, format!("{e:#}")));
                false
            }
        }
    }

    /// Draw the screen. Returns whether the library changed and should be
    /// saved.
    pub fn show(&mut self, ui: &mut Ui, library: &mut DataLibrary) -> bool {
        if self.statuses_for != library.entries.len() {
            self.refresh(library);
        }
        let mut changed = false;
        ui.horizontal(|ui| {
            widgets::headline(ui, "Data");
            crate::help::button(ui, crate::help::Help::DataLibrary);
        });
        ui.label(muted("The files you have given the app. A file stays where it is and is recognised by what it contains, so its name and folder do not matter. Every run chooses from this list."));
        ui.add_space(space::S3);

        card(ui, |ui| {
            section(ui, "Add a file");
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.path)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(420.0)
                        .hint_text("path to a file"),
                )
                .on_hover_text("The file to add");
                if widgets::secondary(ui, true, "Browse…")
                    .on_hover_text("Pick the file")
                    .clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_file()
                {
                    self.path = p.display().to_string();
                }
                if widgets::primary(ui, !self.path.trim().is_empty(), "Add")
                    .on_hover_text("Find out what the file is and add it")
                    .clicked()
                {
                    let path = PathBuf::from(self.path.trim());
                    changed |= self.add(library, &path);
                }
            });
            if let Some((tone, text)) = &self.message {
                callout(ui, *tone, |ui| {
                    ui.label(text);
                });
            }
        });

        if self.flow.is_some() {
            ui.add_space(space::S3);
            changed |= self.mapping_steps(ui, library);
        }

        ui.add_space(space::S3);
        changed |= self.entries(ui, library);
        ui.add_space(space::S3);
        card(ui, |ui| {
            section(ui, "Shipped with the app");
            let shipped = dr_run::library::shipped_project_measurements();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(shipped.name).family(crate::theme::sans_medium()));
                ui.label(widgets::mono(format!("sha256 {}", shipped.sha256.short())));
            });
            ui.label(muted(format!(
                "{}. No run reads them: they are this project's record of what it \
                 measured, not an input, so a run never starts out holding its own answer.",
                capital(&shipped.summary)
            )));
        });
        ui.add_space(space::S3);
        card(ui, |ui| {
            section(ui, "Not added yet");
            let mut any = false;
            for role in Role::ALL {
                if role == Role::Weights
                    || role == Role::CompoundMeasurements
                    || library.in_role(role).next().is_some()
                {
                    continue;
                }
                any = true;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(capital(role.label())).family(crate::theme::sans_medium()),
                    );
                    ui.label(muted(format!(
                        "{} Without it: {}",
                        role.used_for(),
                        role.when_empty()
                    )));
                });
            }
            if !any {
                ui.label(muted(
                    "Every kind of file a run can use has at least one entry.",
                ));
            }
        });
        if changed {
            self.refresh(library);
        }
        changed
    }

    fn entries(&mut self, ui: &mut Ui, library: &mut DataLibrary) -> bool {
        let mut changed = false;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                section(ui, "In your library");
                if widgets::ghost(ui, true, "Check files")
                    .on_hover_text(
                        "Look again at whether each file is still where it was and unchanged",
                    )
                    .clicked()
                {
                    self.refresh(library);
                }
            });
            if library.entries.is_empty() {
                ui.label(muted("Nothing yet. Add the files you have: for example EMA's medicines report, a paralog screen, the L1000 tables from GEO, or a compound screen of your own. A run works without any of them and says what it was not given."));
                return;
            }
            let mut act: Option<(String, Act)> = None;
            for e in &library.entries {
                let status = self.statuses.get(&e.id).cloned().unwrap_or(Status::Ready);
                ui.add_space(space::S2);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&e.name).family(crate::theme::sans_medium()));
                    match &status {
                        Status::Ready => badge(ui, "ready", Tone::Good),
                        Status::Missing => badge(ui, "file not found", Tone::Bad),
                        Status::Changed { .. } => badge(ui, "file has changed", Tone::Bad),
                        Status::Held => badge(ui, "held, not used", Tone::Neutral),
                    };
                    if e.on_trial {
                        badge(ui, "on trial", Tone::Warn);
                    }
                });
                let used = match &e.use_as {
                    Use::Known { format } => {
                        format!(
                            "{}: {}. {}",
                            capital(format.role().label()),
                            format.label(),
                            e.summary
                        )
                    }
                    Use::Mapped { mapping } => format!(
                        "Compound measurements, through your mapping. {}. Cited as: {}.",
                        e.summary, mapping.citation
                    ),
                    Use::Held { looked_like, note } => format!("{}: {note}", capital(looked_like)),
                };
                ui.label(muted(used));
                ui.label(mono(format!(
                    "{}  (contents {})",
                    e.path.display(),
                    e.sha256.short()
                )));
                ui.horizontal(|ui| {
                    match &status {
                        Status::Missing => {
                            ui.label(muted("Runs that name it will stop."));
                            if widgets::secondary(ui, true, "Find file…")
                                .on_hover_text(
                                    "Show where the file is now; its contents must be the same",
                                )
                                .clicked()
                                && let Some(p) = rfd::FileDialog::new().pick_file()
                            {
                                act = Some((e.id.clone(), Act::Relink(p)));
                            }
                        }
                        Status::Changed { .. } => {
                            ui.label(muted(
                                "Its contents are not what was added, so runs refuse it.",
                            ));
                            if widgets::secondary(ui, true, "Add as it is now")
                                .on_hover_text("Add the file's current contents as a new entry")
                                .clicked()
                            {
                                act = Some((e.id.clone(), Act::Readd(e.path.clone())));
                            }
                        }
                        Status::Ready | Status::Held => {}
                    }
                    if e.on_trial
                        && widgets::ghost(ui, true, "End trial")
                            .on_hover_text("Stop marking runs that use this source")
                            .clicked()
                    {
                        act = Some((e.id.clone(), Act::Accept));
                    }
                    if widgets::ghost(ui, true, "Remove")
                        .on_hover_text("Forget this entry; the file itself is not deleted")
                        .clicked()
                    {
                        act = Some((e.id.clone(), Act::Remove));
                    }
                });
            }
            if let Some((id, act)) = act {
                let result = match act {
                    Act::Relink(p) => library.relink(&id, &p),
                    Act::Accept => library.clear_trial(&id),
                    Act::Remove => library.remove(&id).map(|_| ()),
                    // The entry is replaced only once the file has been
                    // read again, and a mapped table keeps its mapping.
                    Act::Readd(p) => match library.get(&id).map(|e| e.use_as.clone()) {
                        Some(Use::Mapped { mapping }) => {
                            library.add_mapped(&p, *mapping).and_then(|new| {
                                if new != id {
                                    library.remove(&id)?;
                                }
                                Ok(())
                            })
                        }
                        _ => {
                            self.path = p.display().to_string();
                            if self.add(library, &p) {
                                library.remove(&id).map(|_| ())
                            } else {
                                Err(anyhow::anyhow!(
                                    "the file as it is now was not added, so the entry is kept as it was"
                                ))
                            }
                        }
                    },
                };
                match result {
                    Ok(()) => changed = true,
                    Err(e) => self.message = Some((Tone::Warn, format!("{e:#}"))),
                }
            }
        });
        changed
    }

    fn mapping_steps(&mut self, ui: &mut Ui, library: &mut DataLibrary) -> bool {
        let mut changed = false;
        let mut close = false;
        let Some(flow) = self.flow.as_mut() else {
            return false;
        };
        card(ui, |ui| {
            ui.horizontal(|ui| {
                section(ui, "A table the app has not seen before");
                crate::help::button(ui, crate::help::Help::Mapping);
            });
            ui.label(mono(flow.file.display().to_string()));
            ui.label(muted(format!(
                "This is {}, with {} rows, in no layout the app knows. If it holds measurements of how much a compound changed a gene, say how to read it below. If it is something else, keep it as held.",
                flow.looked_like, flow.profile.rows
            )));

            ui.add_space(space::S2);
            section(ui, "1. What it contains");
            egui::Grid::new("data_profile")
                .striped(true)
                .show(ui, |ui| {
                    for h in ["Column", "Holds", "Filled", "Different values", "Examples"] {
                        ui.label(muted(h));
                    }
                    ui.end_row();
                    for c in &flow.profile.columns {
                        ui.label(mono(c.name.clone()));
                        ui.label(match (c.kind, c.range) {
                            (dr_run::table::ColumnKind::Number, Some((lo, hi))) => {
                                format!("numbers, {lo} to {hi}")
                            }
                            (dr_run::table::ColumnKind::Number, None) => "numbers".into(),
                            (dr_run::table::ColumnKind::Text, _) => "text".into(),
                            (dr_run::table::ColumnKind::Mixed, _) => "numbers and text".into(),
                            (dr_run::table::ColumnKind::Empty, _) => "nothing".into(),
                        });
                        ui.label(c.filled.to_string());
                        ui.label(c.distinct.to_string());
                        ui.label(muted(c.examples.join(" | ")));
                        ui.end_row();
                    }
                });

            ui.add_space(space::S2);
            ask_a_model(ui, flow, self.reader.as_ref());

            ui.add_space(space::S2);
            section(ui, "2. How to read it");
            let columns = flow.table.columns.clone();
            let d = &mut flow.draft;
            column_choice(
                ui,
                "Compound",
                "The column that names the compound",
                &columns,
                &mut d.compound,
                false,
            );
            ui.horizontal(|ui| {
                column_choice(
                    ui,
                    "Gene",
                    "The column that names the gene",
                    &columns,
                    &mut d.gene,
                    false,
                );
                ui.radio_value(&mut d.gene_naming, GeneNaming::Symbol, "as a symbol")
                    .on_hover_text("For example CDKL2");
                ui.radio_value(
                    &mut d.gene_naming,
                    GeneNaming::NcbiGeneId,
                    "as an NCBI gene id",
                )
                .on_hover_text("For example 8999");
            });
            ui.horizontal(|ui| {
                column_choice(
                    ui,
                    "Effect",
                    "The column that holds how much the gene changed",
                    &columns,
                    &mut d.effect,
                    false,
                );
                ui.radio_value(
                    &mut d.effect_unit,
                    EffectUnit::Log2FoldChange,
                    "log2 fold change",
                )
                .on_hover_text("Zero means no change; 1 means doubled");
                ui.radio_value(&mut d.effect_unit, EffectUnit::FoldChange, "fold change")
                    .on_hover_text("A ratio: 1 means no change; 2 means doubled");
            });
            ui.label(muted("Only a fold change or its log2. A z-score, rank, p-value or enrichment score is not an effect size."));
            column_choice(
                ui,
                "Adjusted p-value",
                "The column that holds the adjusted p-value, if there is one",
                &columns,
                &mut d.padj,
                true,
            );

            ui.add_space(space::S2);
            ui.label(
                RichText::new("What the file does not say").family(crate::theme::sans_medium()),
            );
            ui.label(muted(
                "These apply to every row and are recorded as stated by you.",
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label("What was measured");
                for (label, m) in MEASURANDS {
                    if ui
                        .radio(d.measurand.as_ref() == Some(&m), label)
                        .on_hover_text("What the numbers in the effect column measure")
                        .clicked()
                    {
                        d.measurand = Some(m);
                    }
                }
            });
            if d.measurand == Some(Measurand::Unspecified) {
                ui.label(muted(
                    "Not stated: the rows are kept and cannot fill Slot 2.",
                ));
            }
            text_row(
                ui,
                "Cells or tissue measured",
                "For example: iPSC-derived neurons",
                &mut d.cell_model,
            );
            ui.horizontal_wrapped(|ui| {
                ui.label("Which tissue that is");
                for t in Tissue::ALL {
                    let mut on = d.tissues.contains(&t);
                    if ui
                        .checkbox(&mut on, t.label())
                        .on_hover_text(
                            "The tissue these cells stand for; leave all unticked if none",
                        )
                        .changed()
                    {
                        if on {
                            d.tissues.push(t);
                        } else {
                            d.tissues.retain(|x| *x != t);
                        }
                    }
                }
            });
            text_row(
                ui,
                "Dose",
                "For example: 10 uM. Leave empty if it varies or is unknown",
                &mut d.dose,
            );
            text_row(ui, "Time", "For example: 24 h", &mut d.timepoint);
            text_row(
                ui,
                "How a report should cite it",
                "For example: Unpublished screen, this lab, 2026",
                &mut d.citation,
            );
            ui.add_space(space::S2);
            section(ui, "3. Check");
            let draft = flow.draft.mapping(&flow.table);
            // A check stands only for the statements it was made with.
            let still_checked = match (&draft, &flow.checked) {
                (Ok(now), Some((then, _))) => {
                    Mapping {
                        as_of: then.as_of,
                        ..now.clone()
                    } == *then
                }
                _ => false,
            };
            if !still_checked {
                flow.checked = None;
            }
            if let Err(missing) = &draft {
                ui.label(muted(missing.clone()));
            }
            if widgets::secondary(ui, draft.is_ok(), "Read the table this way")
                .on_hover_text("Read every row through these choices and show what came out")
                .clicked()
                && let Ok(mapping) = draft
            {
                let result = std::fs::read(&flow.file)
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| {
                        apply(&flow.table, &mapping, &ContentHash::of_bytes(&bytes))
                            .map_err(|e| e.to_string())
                    });
                flow.checked = Some((mapping, result));
            }
            let mut add = None;
            match &flow.checked {
                Some((mapping, Ok(applied))) => {
                    callout(ui, Tone::Good, |ui| {
                        ui.label(format!(
                            "{} of {} rows read. {} skipped.",
                            applied.library.entries.len(),
                            flow.table.rows.len(),
                            applied.skipped.len()
                        ));
                    });
                    ui.label(muted("Compare these with your file. Each is one row, as written and as a run will read it."));
                    for (entry, row) in applied.library.entries.iter().zip(&applied.rows).take(6) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(muted(format!("row {row}")));
                            ui.label(mono(flow.table.rows[row - 2].join(", ")));
                            ui.label(format!(
                                "read as: {} changed {} to {:.2}x",
                                entry.compound,
                                entry
                                    .target_ncbi_gene_id
                                    .map_or(entry.target_symbol.clone(), |id| format!("gene {id}")),
                                entry.log2_fold_change.exp2()
                            ));
                        });
                    }
                    if !applied.skipped.is_empty() {
                        ui.add_space(space::S1);
                        ui.label(muted("Rows not read, and why:"));
                        for s in applied.skipped.iter().take(12) {
                            ui.label(muted(format!("row {}: {}", s.row, s.reason)));
                        }
                        if applied.skipped.len() > 12 {
                            ui.label(muted(format!("and {} more", applied.skipped.len() - 12)));
                        }
                    }
                    ui.add_space(space::S2);
                    section(ui, "4. Add");
                    ui.label(muted("It is added on trial: runs that use it are marked until you end the trial."));
                    if widgets::primary(ui, true, "Add to library")
                        .on_hover_text("Add this table, read this way, to your data library")
                        .clicked()
                    {
                        add = Some(mapping.clone());
                    }
                }
                Some((_, Err(e))) => {
                    callout(ui, Tone::Warn, |ui| {
                        ui.label(format!("Nothing could be read this way: {e}"));
                    });
                }
                None => {}
            }
            if let Some(mapping) = add {
                match library.add_mapped(&flow.file, mapping) {
                    Ok(id) => {
                        let e = library.get(&id).expect("just added");
                        self.message = Some((
                            Tone::Good,
                            format!("Added {} on trial: {}.", e.name, e.summary),
                        ));
                        changed = true;
                        close = true;
                    }
                    Err(e) => self.message = Some((Tone::Warn, format!("{e:#}"))),
                }
            }

            ui.add_space(space::S3);
            ui.separator();
            ui.label(
                RichText::new("Or keep it without using it").family(crate::theme::sans_medium()),
            );
            ui.label(muted("For a file that is not compound measurements. It is listed in your library with your note, and no run reads it."));
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut flow.hold_note)
                        .desired_width(380.0)
                        .hint_text("what it is, in your words"),
                )
                .on_hover_text("A note on what this file is");
                if widgets::secondary(ui, !flow.hold_note.trim().is_empty(), "Keep as held")
                    .on_hover_text("List the file in the library without using it")
                    .clicked()
                {
                    match library.hold(
                        &flow.file,
                        flow.looked_like.clone(),
                        flow.hold_note.trim().to_string(),
                    ) {
                        Ok(_) => {
                            self.message =
                                Some((Tone::Neutral, "Kept as held. No run reads it.".into()));
                            changed = true;
                            close = true;
                        }
                        Err(e) => self.message = Some((Tone::Warn, format!("{e:#}"))),
                    }
                }
                if widgets::ghost(ui, true, "Cancel")
                    .on_hover_text("Close without adding the file")
                    .clicked()
                {
                    close = true;
                }
            });
        });
        if close {
            self.flow = None;
            self.path.clear();
        }
        changed
    }
}

enum Act {
    Relink(PathBuf),
    Readd(PathBuf),
    Accept,
    Remove,
}

/// The optional step between seeing a table and mapping it: show a model
/// the table, and put what it proposes into the form for the person to
/// check. Nothing is sent before the person has seen exactly what would be.
fn ask_a_model(ui: &mut Ui, flow: &mut AddFlow, reader: Option<&ReaderModel>) {
    if let Some(task) = flow.asking.as_mut()
        && let Some(answer) = task.take()
    {
        flow.asking = None;
        // A table the model says is not compound measurements fills nothing.
        if let Ok(p) = &answer
            && p.fits
        {
            flow.draft.take(p);
            flow.checked = None;
        }
        flow.proposal = Some(answer);
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Ask a model to propose this").family(crate::theme::sans_medium()));
        ui.label(muted("Optional"));
    });
    let tool = reader.filter(|r| r.provider.cli_binary().is_some());
    let Some(reader) = tool else {
        ui.label(muted("To use this, choose a model under Models that signs in through Claude Code or the Codex CLI. You can always fill in the form yourself."));
        return;
    };
    ui.label(muted(format!(
        "{reader} is shown a description of the table and proposes which column is which. It fills in the form below for you to check; it reads no row into a run and adds nothing."
    )));
    let idle = flow.asking.is_none();
    ui.horizontal(|ui| {
        if widgets::secondary(ui, idle, "Ask with sample rows")
            .on_hover_text("Show the model the columns and the first 20 rows")
            .clicked()
        {
            flow.preview = Some(Sharing::SampleRows);
        }
        if widgets::secondary(ui, idle, "Ask with column names only")
            .on_hover_text(
                "Show the model no cell value; for a file that may hold patient information",
            )
            .clicked()
        {
            flow.preview = Some(Sharing::NamesOnly);
        }
        if !idle {
            ui.spinner();
            ui.label(muted("Waiting for the model's answer."));
        }
    });
    if let Some(sharing) = flow.preview
        && let Some(why) = review::refusal(&flow.table, sharing)
    {
        flow.preview = None;
        flow.proposal = Some(Err(format!("nothing was sent, because {why}")));
    }
    if let Some(sharing) = flow.preview {
        let shown = review::message(&flow.table, &flow.profile, sharing);
        callout(ui, Tone::Neutral, |ui| {
            ui.label("This is everything the model will be shown. The file's name and location are not sent.");
        });
        egui::ScrollArea::vertical()
            .id_salt("data_ask_preview")
            .max_height(180.0)
            .show(ui, |ui| {
                ui.label(mono(shown));
            });
        ui.horizontal(|ui| {
            if widgets::primary(ui, true, "Send to the model").clicked() {
                let (reader, table, profile) =
                    (reader.clone(), flow.table.clone(), flow.profile.clone());
                flow.asking = Some(crate::bg::Task::spawn(ui.ctx(), move || async move {
                    review::propose(&reader, &table, &profile, sharing)
                        .await
                        .map_err(|e| e.to_string())
                }));
                flow.preview = None;
                flow.proposal = None;
            }
            if widgets::ghost(ui, true, "Do not send").clicked() {
                flow.preview = None;
            }
        });
    }
    match &flow.proposal {
        None => {}
        Some(Err(e)) => callout(ui, Tone::Warn, |ui| {
            ui.label(format!(
                "The model gave no usable answer: {e}. Fill in the form yourself, or ask again."
            ));
        }),
        Some(Ok(p)) => {
            let (tone, lead) = if p.fits {
                (
                    Tone::Neutral,
                    "The model's proposal is in the form below. Check every choice: it is recorded as proposed by the model and approved by you.",
                )
            } else {
                (
                    Tone::Warn,
                    "The model says this table is not compound measurements. Consider keeping it as held.",
                )
            };
            callout(ui, tone, |ui| {
                ui.label(lead);
            });
            ui.label(muted(format!("Its reason: {}", p.reason)));
            for (what, basis) in [
                ("What was measured", p.measurand.as_ref().map(|s| &s.basis)),
                ("Cells or tissue", p.cell_model.as_ref().map(|s| &s.basis)),
                ("Tissue", p.tissues.as_ref().map(|s| &s.basis)),
                ("Dose", p.dose.as_ref().map(|s| &s.basis)),
                ("Timepoint", p.timepoint.as_ref().map(|s| &s.basis)),
            ] {
                if let Some(basis) = basis {
                    ui.label(muted(format!(
                        "{what} rests on this text in the table: {basis}"
                    )));
                }
            }
            for d in &p.dropped {
                ui.label(muted(format!("Not used: {d}")));
            }
        }
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn text_row(ui: &mut Ui, label: &str, hint: &str, value: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(
            TextEdit::singleline(value)
                .desired_width(320.0)
                .hint_text(hint),
        )
        .on_hover_text(hint);
    });
}

fn column_choice(
    ui: &mut Ui,
    label: &str,
    tip: &str,
    columns: &[String],
    chosen: &mut Option<usize>,
    optional: bool,
) {
    ui.horizontal(|ui| {
        ui.label(label);
        let text = match chosen.and_then(|i| columns.get(i)) {
            Some(name) => name.clone(),
            None if optional => "none".into(),
            None => "choose a column".into(),
        };
        egui::ComboBox::from_id_salt(("data_column", label))
            .selected_text(text)
            .show_ui(ui, |ui| {
                if optional {
                    ui.selectable_value(chosen, None, "none");
                }
                for (i, name) in columns.iter().enumerate() {
                    ui.selectable_value(chosen, Some(i), name);
                }
            })
            .response
            .on_hover_text(tip);
    });
}
