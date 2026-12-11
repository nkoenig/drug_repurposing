//! Halyard's design tokens, applied to egui.
//!
//! Every colour, radius and type size here is a value from
//! `kitefold-labs/halyard/design/halyard-design/tokens.json` (the source of
//! truth that project names) and nowhere else in this crate is a colour
//! written as a literal. Dark is the default theme, as it is in Halyard; the
//! light palette darkens cyan to its AA-safe value.
//!
//! The fonts are Halyard's own bundled Space Grotesk (UI) and JetBrains Mono
//! (machine strings), decoded from its WOFF2 files. Those files are one
//! variable font per family, so the weights Halyard uses (400/500/600) are
//! set on the font's `wght` axis rather than shipped as separate files.

use egui::epaint::text::{FontTweak, VariationCoords};
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke,
    TextStyle, Theme, Vec2, Visuals,
};
use std::sync::Arc;

const SPACE_GROTESK: &[u8] = include_bytes!("../assets/fonts/SpaceGrotesk-Variable.ttf");
const JETBRAINS_MONO: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Variable.ttf");

/// The font families this app draws with. `Sans` is egui's proportional
/// family, at weight 400.
pub const SANS_MEDIUM: &str = "halyard-sans-500";
pub const SANS_SEMIBOLD: &str = "halyard-sans-600";
pub const MONO_MEDIUM: &str = "halyard-mono-500";

pub fn sans_medium() -> FontFamily {
    FontFamily::Name(SANS_MEDIUM.into())
}
pub fn sans_semibold() -> FontFamily {
    FontFamily::Name(SANS_SEMIBOLD.into())
}

/// Halyard's semantic colour roles for one theme (`tokens.json` → `color`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub surface3: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub fg: Color32,
    pub fg_muted: Color32,
    pub fg_dim: Color32,
    /// Text, icons and links.
    pub accent: Color32,
    /// Accent used as a fill (primary buttons).
    pub accent_bg: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// `rgba(r,g,b,a)` from the token file, premultiplied as egui stores it.
fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (a * 255.0).round() as u8)
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            bg: hex(0x0a0b0d),
            surface: hex(0x101216),
            surface2: hex(0x15181d),
            surface3: hex(0x1b1f25),
            border: rgba(255, 255, 255, 0.09),
            border_strong: rgba(255, 255, 255, 0.16),
            fg: hex(0xe9ebee),
            fg_muted: hex(0x878e96),
            fg_dim: hex(0x545b63),
            accent: hex(0x26d2ee),
            accent_bg: hex(0x26d2ee),
            accent_hover: hex(0x3ed9f1),
            accent_soft: rgba(38, 210, 238, 0.12),
            on_accent: hex(0x06222a),
            success: hex(0x34d399),
            success_soft: rgba(52, 211, 153, 0.13),
            warning: hex(0xfbbf24),
            warning_soft: rgba(251, 191, 36, 0.13),
            danger: hex(0xf87171),
            danger_soft: rgba(248, 113, 113, 0.13),
        }
    }

    pub fn light() -> Self {
        Self {
            bg: hex(0xfbfbf9),
            surface: hex(0xffffff),
            surface2: hex(0xf4f4f1),
            surface3: hex(0xececea),
            border: rgba(0, 0, 0, 0.09),
            border_strong: rgba(0, 0, 0, 0.18),
            fg: hex(0x16181c),
            fg_muted: hex(0x5d646c),
            fg_dim: hex(0x9aa0a7),
            accent: hex(0x0c8fa8),
            accent_bg: hex(0x16b8d6),
            accent_hover: hex(0x0c9cb8),
            accent_soft: rgba(12, 156, 184, 0.10),
            on_accent: hex(0x06222a),
            success: hex(0x0c9f6e),
            success_soft: rgba(12, 159, 110, 0.11),
            warning: hex(0xb87503),
            warning_soft: rgba(184, 117, 3, 0.11),
            danger: hex(0xdc4d63),
            danger_soft: rgba(220, 77, 99, 0.10),
        }
    }

    pub fn of(theme: Theme) -> Self {
        match theme {
            Theme::Dark => Self::dark(),
            Theme::Light => Self::light(),
        }
    }

    /// The palette of the theme `ui` is drawn in.
    pub fn current(ctx: &egui::Context) -> Self {
        Self::of(ctx.theme())
    }
}

/// `tokens.json` → `radius` (web): sm 4 · md 6 · lg 8 · xl 12.
pub mod radius {
    pub const SM: u8 = 4;
    pub const MD: u8 = 6;
    pub const LG: u8 = 8;
    pub const XL: u8 = 12;
    pub const FULL: u8 = 255;
}

/// `tokens.json` → `space`, the 4px grid.
pub mod space {
    pub const S1: f32 = 4.0;
    pub const S2: f32 = 8.0;
    pub const S3: f32 = 12.0;
    pub const S4: f32 = 16.0;
    pub const S5: f32 = 20.0;
    pub const S6: f32 = 24.0;
    pub const S8: f32 = 32.0;
}

/// Halyard's type scale (`tokens.json` → `type`), as egui text styles.
pub mod text {
    pub const HEADLINE: &str = "headline";
    pub const TITLE: &str = "title";
    pub const LABEL: &str = "label";
}

fn weight(font: &'static [u8], wght: f32) -> Arc<FontData> {
    Arc::new(FontData::from_static(font).tweak(FontTweak {
        coords: VariationCoords::new([(b"wght", wght)]),
        ..FontTweak::default()
    }))
}

/// Halyard's fonts, with egui's own fonts kept behind them so a glyph the
/// Latin subset lacks (arrows, symbols) still draws.
pub fn fonts() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let fallbacks_sans = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let fallbacks_mono = defs
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    defs.font_data
        .insert("SpaceGrotesk-400".into(), weight(SPACE_GROTESK, 400.0));
    defs.font_data
        .insert("SpaceGrotesk-500".into(), weight(SPACE_GROTESK, 500.0));
    defs.font_data
        .insert("SpaceGrotesk-600".into(), weight(SPACE_GROTESK, 600.0));
    defs.font_data
        .insert("JetBrainsMono-400".into(), weight(JETBRAINS_MONO, 400.0));
    defs.font_data
        .insert("JetBrainsMono-500".into(), weight(JETBRAINS_MONO, 500.0));
    let with = |first: &str, rest: &[String]| {
        let mut v = vec![first.to_string()];
        v.extend(rest.iter().cloned());
        v
    };
    defs.families.insert(
        FontFamily::Proportional,
        with("SpaceGrotesk-400", &fallbacks_sans),
    );
    defs.families.insert(
        FontFamily::Name(SANS_MEDIUM.into()),
        with("SpaceGrotesk-500", &fallbacks_sans),
    );
    defs.families.insert(
        FontFamily::Name(SANS_SEMIBOLD.into()),
        with("SpaceGrotesk-600", &fallbacks_sans),
    );
    defs.families.insert(
        FontFamily::Monospace,
        with("JetBrainsMono-400", &fallbacks_mono),
    );
    defs.families.insert(
        FontFamily::Name(MONO_MEDIUM.into()),
        with("JetBrainsMono-500", &fallbacks_mono),
    );
    defs
}

/// egui visuals built from one Halyard palette.
pub fn visuals(theme: Theme) -> Visuals {
    let p = Palette::of(theme);
    let mut v = match theme {
        Theme::Dark => Visuals::dark(),
        Theme::Light => Visuals::light(),
    };
    v.override_text_color = Some(p.fg);
    v.weak_text_color = Some(p.fg_muted);
    v.hyperlink_color = p.accent;
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0, p.border_strong);
    v.window_corner_radius = CornerRadius::same(radius::LG);
    v.menu_corner_radius = CornerRadius::same(radius::MD);
    v.window_shadow = Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(match theme {
            Theme::Dark => 115,
            Theme::Light => 23,
        }),
    };
    v.popup_shadow = v.window_shadow;
    v.faint_bg_color = p.surface2;
    v.extreme_bg_color = p.bg;
    v.text_edit_bg_color = Some(p.bg);
    v.code.bg_color = p.surface3;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0, p.accent);

    let radius = CornerRadius::same(radius::MD);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.fg);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = p.surface2;
    w.inactive.weak_bg_fill = p.surface2;
    w.inactive.bg_stroke = Stroke::new(1.0, p.border_strong);
    w.inactive.fg_stroke = Stroke::new(1.0, p.fg);
    w.inactive.corner_radius = radius;

    w.hovered.bg_fill = p.surface3;
    w.hovered.weak_bg_fill = p.surface3;
    w.hovered.bg_stroke = Stroke::new(1.0, p.border_strong);
    w.hovered.fg_stroke = Stroke::new(1.0, p.fg);
    w.hovered.corner_radius = radius;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = p.surface3;
    w.active.weak_bg_fill = p.surface3;
    // Halyard's focus ring: accent, 2px.
    w.active.bg_stroke = Stroke::new(2.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.0, p.fg);
    w.active.corner_radius = radius;
    w.active.expansion = 0.0;

    w.open.bg_fill = p.surface3;
    w.open.weak_bg_fill = p.surface3;
    w.open.bg_stroke = Stroke::new(1.0, p.border_strong);
    w.open.fg_stroke = Stroke::new(1.0, p.fg);
    w.open.corner_radius = radius;
    v
}

/// Install Halyard's fonts, type scale, spacing and both themes.
pub fn install(ctx: &egui::Context, theme: impl Into<egui::ThemePreference>) {
    ctx.set_fonts(fonts());
    for t in [Theme::Dark, Theme::Light] {
        ctx.set_visuals_of(t, visuals(t));
        ctx.style_mut_of(t, |style| {
            use FontFamily::{Monospace, Proportional};
            style.text_styles = [
                (TextStyle::Small, FontId::new(12.0, Proportional)),
                (TextStyle::Body, FontId::new(14.0, Proportional)),
                (TextStyle::Button, FontId::new(14.0, sans_medium())),
                (TextStyle::Monospace, FontId::new(12.0, Monospace)),
                (TextStyle::Heading, FontId::new(24.0, sans_semibold())),
                (
                    TextStyle::Name(text::HEADLINE.into()),
                    FontId::new(30.0, sans_semibold()),
                ),
                (
                    TextStyle::Name(text::TITLE.into()),
                    FontId::new(16.0, sans_medium()),
                ),
                (
                    TextStyle::Name(text::LABEL.into()),
                    FontId::new(12.0, sans_medium()),
                ),
            ]
            .into();
            style.spacing.item_spacing = Vec2::new(space::S2, space::S2);
            style.spacing.button_padding = Vec2::new(space::S4, space::S2);
            // Halyard's minimum web hit target is 36px; 32 here plus padding
            // is the height of its base button.
            style.spacing.interact_size = Vec2::new(36.0, 32.0);
            style.spacing.window_margin = Margin::same(space::S5 as i8);
            style.spacing.menu_margin = Margin::same(space::S2 as i8);
            style.spacing.text_edit_width = 320.0;
        });
    }
    ctx.set_theme(theme);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spot checks against `tokens.json`, so an edit here that drifts from
    /// Halyard's source of truth fails rather than ships.
    #[test]
    fn the_palettes_are_halyards_tokens() {
        let d = Palette::dark();
        assert_eq!(d.bg, Color32::from_rgb(0x0a, 0x0b, 0x0d));
        assert_eq!(d.accent, Color32::from_rgb(0x26, 0xd2, 0xee));
        assert_eq!(d.on_accent, Color32::from_rgb(0x06, 0x22, 0x2a));
        assert_eq!(d.danger, Color32::from_rgb(0xf8, 0x71, 0x71));
        let l = Palette::light();
        assert_eq!(l.bg, Color32::from_rgb(0xfb, 0xfb, 0xf9));
        // Cyan darkens on light so accent text stays AA on white.
        assert_eq!(l.accent, Color32::from_rgb(0x0c, 0x8f, 0xa8));
        assert_eq!(l.accent_bg, Color32::from_rgb(0x16, 0xb8, 0xd6));
        assert_eq!(l.success, Color32::from_rgb(0x0c, 0x9f, 0x6e));
    }

    #[test]
    fn the_bundled_fonts_are_variable_and_carry_a_weight_axis() {
        for (name, bytes) in [
            ("Space Grotesk", SPACE_GROTESK),
            ("JetBrains Mono", JETBRAINS_MONO),
        ] {
            let axes = FontData::from_static(bytes).variation_axes();
            assert!(
                axes.iter().any(|a| a.tag == *b"wght"),
                "{name} must be the variable font, or every weight draws the same"
            );
        }
    }
}
