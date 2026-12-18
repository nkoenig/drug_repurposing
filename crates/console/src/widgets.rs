//! Halyard's components (`Halyard Style & Theme.md` §4), drawn in egui.
//!
//! Badges are mono, uppercase pills that always carry a text label, because
//! colour is never the only signal. There is one primary button per view.

use crate::theme::{self, Palette, radius, space};
use dr_core::candidate::SlotState;
use egui::{
    Button, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Response, RichText, Stroke,
    Ui, Vec2, WidgetText,
};

/// The four states a badge can be in (`done → success`, `running → warning`,
/// `review → accent`, `blocked → danger`), plus neutral.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Good,
    Warn,
    Bad,
    Accent,
    Neutral,
}

impl Tone {
    fn colors(self, p: &Palette) -> (Color32, Color32) {
        match self {
            Tone::Good => (p.success, p.success_soft),
            Tone::Warn => (p.warning, p.warning_soft),
            Tone::Bad => (p.danger, p.danger_soft),
            Tone::Accent => (p.accent, p.accent_soft),
            Tone::Neutral => (p.fg_muted, p.surface3),
        }
    }
}

/// A status badge: mono, uppercase, pill, colour plus label.
pub fn badge(ui: &mut Ui, label: impl Into<String>, tone: Tone) -> Response {
    let p = Palette::current(ui.ctx());
    let (fg, bg) = tone.colors(&p);
    let text = label.into().to_uppercase();
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(radius::FULL))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(FontId::new(
                        10.5,
                        FontFamily::Name(theme::MONO_MEDIUM.into()),
                    ))
                    .color(fg),
            )
        })
        .response
}

/// A machine string: IDs, accessions, paths, timestamps. Mono is semantic in
/// Halyard and reserved for these.
pub fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).monospace()
}

/// Secondary text. egui's "weak" colour is set to Halyard's `fg-muted` in
/// [`theme::visuals`], so this follows the theme on screen.
pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).weak()
}

pub fn headline(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(30.0, theme::sans_semibold()))
            .color(Palette::current(ui.ctx()).fg),
    );
}

pub fn title(ui: &mut Ui, text: impl Into<String>) {
    ui.label(
        RichText::new(text.into())
            .font(FontId::new(16.0, theme::sans_medium()))
            .color(Palette::current(ui.ctx()).fg),
    );
}

/// A heading for one item of a list inside a card.
pub fn heading(ui: &mut Ui, text: impl Into<String>) {
    ui.label(
        RichText::new(text.into())
            .font(FontId::new(20.0, theme::sans_semibold()))
            .color(Palette::current(ui.ctx()).fg),
    );
}

/// A small uppercase section label.
pub fn section(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(FontId::new(12.0, theme::sans_medium()))
            .color(Palette::current(ui.ctx()).fg_muted),
    );
}

/// A card: surface, border, radius-lg, space-5 padding.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = Palette::current(ui.ctx());
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(radius::LG))
        .inner_margin(Margin::same(space::S5 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A callout with a coloured left edge, for a statement the reader must not
/// miss (a scope note, a limit, a refusal).
pub fn callout(ui: &mut Ui, tone: Tone, add: impl FnOnce(&mut Ui)) {
    let p = Palette::current(ui.ctx());
    let (edge, soft) = tone.colors(&p);
    Frame::new()
        .fill(soft)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(radius::MD))
        .inner_margin(Margin {
            left: 14,
            right: 12,
            top: 10,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Drawn once the content is laid out: before that the only
            // height known is everything left on the page.
            let slot = ui.painter().add(egui::Shape::Noop);
            add(ui);
            let r = ui.min_rect();
            let x = r.left() - 10.0;
            ui.painter().set(
                slot,
                egui::Shape::line_segment(
                    [
                        egui::pos2(x, r.top() - 6.0),
                        egui::pos2(x, r.bottom() + 6.0),
                    ],
                    Stroke::new(3.0, edge),
                ),
            );
        });
}

fn button(text: &str, fill: Color32, fg: Color32, stroke: Stroke) -> Button<'static> {
    Button::new(
        RichText::new(text.to_string())
            .family(theme::sans_medium())
            .color(fg),
    )
    .fill(fill)
    .stroke(stroke)
    .corner_radius(CornerRadius::same(radius::MD))
    .min_size(Vec2::new(0.0, 36.0))
}

/// The one primary action of a view: accent fill, on-accent text.
pub fn primary(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let p = Palette::current(ui.ctx());
    ui.add_enabled(
        enabled,
        button(text, p.accent_bg, p.on_accent, Stroke::NONE),
    )
}

pub fn secondary(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let p = Palette::current(ui.ctx());
    ui.add_enabled(
        enabled,
        button(text, p.surface2, p.fg, Stroke::new(1.0, p.border_strong)),
    )
}

pub fn ghost(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let p = Palette::current(ui.ctx());
    ui.add_enabled(
        enabled,
        button(text, Color32::TRANSPARENT, p.fg_muted, Stroke::NONE),
    )
}

pub fn danger(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let p = Palette::current(ui.ctx());
    ui.add_enabled(enabled, button(text, p.danger_soft, p.danger, Stroke::NONE))
}

/// A two-state switch, with both states named either side of it.
///
/// `name` is what the control is called, and it does not change with the
/// state: it is the tooltip on every part of it, what a screen reader
/// announces, and what a test asks for. Write it as the question the switch
/// answers, not as a heading.
/// Both option texts are drawn, the chosen one in full strength and the
/// other muted, because the switch alone would make the reader guess which
/// end means what -- the same reason a badge always carries its word.
///
/// Returns the switch's own response, which `.changed()` answers for a click
/// on the switch **or** on either word.
pub fn toggle(ui: &mut Ui, on: &mut bool, name: &str, off_text: &str, on_text: &str) -> Response {
    let p = Palette::current(ui.ctx());
    let mut clicked = false;
    let mut switch = None;
    ui.horizontal(|ui| {
        let word = |ui: &mut Ui, text: &str, active: bool| {
            let t = if active {
                RichText::new(text).family(theme::sans_medium())
            } else {
                muted(text)
            };
            ui.add(egui::Label::new(t).sense(egui::Sense::click()))
                .on_hover_text(name)
                .clicked()
        };
        clicked |= word(ui, off_text, !*on);

        let (rect, mut response) =
            ui.allocate_exact_size(Vec2::new(40.0, 22.0), egui::Sense::click());
        clicked |= response.clicked();
        if clicked {
            *on = !*on;
            response.mark_changed();
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, name)
        });
        if ui.is_rect_visible(rect) {
            let how_far = ui.ctx().animate_bool_responsive(response.id, *on);
            let track = if *on { p.accent_bg } else { p.surface3 };
            ui.painter().rect(
                rect,
                CornerRadius::same(radius::FULL),
                track,
                Stroke::new(1.0, p.border_strong),
                egui::StrokeKind::Inside,
            );
            let r = rect.height() / 2.0 - 3.0;
            let x = egui::lerp((rect.left() + r + 3.0)..=(rect.right() - r - 3.0), how_far);
            let knob = if *on { p.on_accent } else { p.fg_muted };
            ui.painter()
                .circle(egui::pos2(x, rect.center().y), r, knob, Stroke::NONE);
        }
        clicked |= word(ui, on_text, *on);
        if clicked && !response.changed() {
            *on = !*on;
            response.mark_changed();
        }
        switch = Some(response);
    });
    switch.expect("the switch is always allocated")
}

/// One slot of the four-slot contract, as a numbered chip.
///
/// Three states and three looks, because a check that ran and failed is not a
/// blank (`D-037`): filled is solid green, unfilled is a dashed outline,
/// filled-but-failed is red. The match has no wildcard, so a fourth state
/// will not compile until it has a look of its own.
pub fn slot_chip(ui: &mut Ui, number: u8, state: &SlotState) -> Response {
    let p = Palette::current(ui.ctx());
    let (fg, bg, stroke, word) = match state {
        SlotState::Filled => (
            p.success,
            p.success_soft,
            Stroke::new(1.0, p.success),
            "filled",
        ),
        SlotState::Unfilled => (
            p.fg_muted,
            Color32::TRANSPARENT,
            Stroke::new(1.0, p.border_strong),
            "unfilled",
        ),
        SlotState::FilledButFailed { .. } => (
            p.danger,
            p.danger_soft,
            Stroke::new(1.0, p.danger),
            "failed",
        ),
    };
    let r = Frame::new()
        .fill(bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(radius::SM))
        .inner_margin(Margin::symmetric(6, 0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("{number}"))
                    .font(FontId::new(
                        11.0,
                        FontFamily::Name(theme::MONO_MEDIUM.into()),
                    ))
                    .color(fg),
            )
        })
        .response;
    let why = match state {
        SlotState::FilledButFailed { failure } => format!("Slot {number}: failed ({failure:?})"),
        _ => format!("Slot {number}: {word}"),
    };
    r.on_hover_text(why)
}

/// The four chips for one candidate, in slot order.
pub fn slot_row(ui: &mut Ui, slots: &dr_core::candidate::SlotReport) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        slot_chip(ui, 1, &slots.target_justification);
        slot_chip(ui, 2, &slots.compound_to_target);
        slot_chip(ui, 3, &slots.tissue_context);
        slot_chip(ui, 4, &slots.safety_direction);
    });
}

/// A label/value line, label muted, left-aligned in a fixed-width column.
pub fn kv(ui: &mut Ui, label: &str, value: impl Into<WidgetText>) {
    ui.horizontal_top(|ui| {
        let p = Palette::current(ui.ctx());
        ui.allocate_ui_with_layout(
            Vec2::new(150.0, 18.0),
            egui::Layout::left_to_right(egui::Align::Min),
            |ui| {
                ui.set_min_width(150.0);
                ui.label(RichText::new(label).color(p.fg_muted));
            },
        );
        ui.add(egui::Label::new(value).wrap());
    });
}

/// A copy button: copies `text` and says it did.
pub fn copy_button(ui: &mut Ui, text: &str) {
    let id = egui::Id::unique(("copied", text));
    let copied = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if secondary(ui, true, if copied { "Copied" } else { "Copy" })
        .on_hover_text("Copy to the clipboard")
        .clicked()
    {
        ui.ctx().copy_text(text.to_string());
        ui.ctx().data_mut(|d| d.insert_temp(id, true));
    }
}
