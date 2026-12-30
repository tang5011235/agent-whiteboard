use std::cell::Cell;

use egui::{Color32, CornerRadius, Stroke, Theme, ThemePreference, Visuals};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    #[default]
    Dark,
    System,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Light => "白天",
            ThemeMode::Dark => "黑夜",
            ThemeMode::System => "系统",
        }
    }

    fn preference(self) -> ThemePreference {
        match self {
            ThemeMode::Light => ThemePreference::Light,
            ThemeMode::Dark => ThemePreference::Dark,
            ThemeMode::System => ThemePreference::System,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub surface_2: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub primary: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub success: Color32,
    pub on_primary: Color32,
    pub grid_dot: Color32,
    pub edge: Color32,
    pub badge_text: Color32,
    pub selected_row_fill: Color32,
    pub envelope_fill: Color32,
    pub envelope_danger_fill: Color32,
    pub node_goal_fill: Color32,
    pub node_goal_stroke: Color32,
    pub node_constraint_fill: Color32,
    pub node_constraint_stroke: Color32,
    pub node_unresolved_fill: Color32,
    pub node_selected_fill: Color32,
    pub chip_danger_fill: Color32,
    pub chip_success_fill: Color32,
    pub ambiguity_resolved_fill: Color32,
    pub ambiguity_open_fill: Color32,
}

pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(14, 16, 20),
    surface: Color32::from_rgb(23, 26, 32),
    surface_2: Color32::from_rgb(31, 35, 44),
    border: Color32::from_rgb(45, 51, 63),
    text: Color32::from_rgb(232, 235, 242),
    muted: Color32::from_rgb(150, 160, 178),
    primary: Color32::from_rgb(122, 167, 255),
    danger: Color32::from_rgb(248, 113, 113),
    warning: Color32::from_rgb(251, 191, 36),
    success: Color32::from_rgb(74, 222, 128),
    on_primary: Color32::from_rgb(14, 16, 20),
    grid_dot: Color32::from_rgb(34, 38, 48),
    edge: Color32::from_rgb(120, 128, 145),
    badge_text: Color32::from_rgb(14, 16, 20),
    selected_row_fill: Color32::from_rgb(26, 34, 52),
    envelope_fill: Color32::from_rgba_unmultiplied_const(255, 255, 255, 6),
    envelope_danger_fill: Color32::from_rgba_unmultiplied_const(248, 113, 113, 10),
    node_goal_fill: Color32::from_rgb(24, 33, 54),
    node_goal_stroke: Color32::from_rgb(80, 105, 160),
    node_constraint_fill: Color32::from_rgb(46, 41, 27),
    node_constraint_stroke: Color32::from_rgb(120, 95, 35),
    node_unresolved_fill: Color32::from_rgb(52, 26, 29),
    node_selected_fill: Color32::from_rgb(30, 44, 74),
    chip_danger_fill: Color32::from_rgb(60, 26, 28),
    chip_success_fill: Color32::from_rgb(24, 52, 34),
    ambiguity_resolved_fill: Color32::from_rgb(22, 42, 31),
    ambiguity_open_fill: Color32::from_rgb(52, 28, 30),
};

pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(246, 247, 249),
    surface: Color32::from_rgb(255, 255, 255),
    surface_2: Color32::from_rgb(238, 241, 245),
    border: Color32::from_rgb(211, 216, 224),
    text: Color32::from_rgb(27, 31, 39),
    muted: Color32::from_rgb(95, 107, 125),
    primary: Color32::from_rgb(47, 111, 237),
    danger: Color32::from_rgb(220, 38, 38),
    warning: Color32::from_rgb(180, 83, 9),
    success: Color32::from_rgb(21, 128, 61),
    on_primary: Color32::from_rgb(255, 255, 255),
    grid_dot: Color32::from_rgb(220, 224, 231),
    edge: Color32::from_rgb(132, 142, 158),
    badge_text: Color32::from_rgb(255, 255, 255),
    selected_row_fill: Color32::from_rgb(226, 235, 252),
    envelope_fill: Color32::from_rgba_unmultiplied_const(15, 23, 42, 6),
    envelope_danger_fill: Color32::from_rgba_unmultiplied_const(220, 38, 38, 10),
    node_goal_fill: Color32::from_rgb(232, 240, 254),
    node_goal_stroke: Color32::from_rgb(123, 160, 220),
    node_constraint_fill: Color32::from_rgb(251, 243, 220),
    node_constraint_stroke: Color32::from_rgb(199, 165, 82),
    node_unresolved_fill: Color32::from_rgb(253, 232, 232),
    node_selected_fill: Color32::from_rgb(220, 232, 253),
    chip_danger_fill: Color32::from_rgb(252, 228, 228),
    chip_success_fill: Color32::from_rgb(223, 245, 229),
    ambiguity_resolved_fill: Color32::from_rgb(231, 245, 236),
    ambiguity_open_fill: Color32::from_rgb(252, 233, 234),
};

thread_local! {
    static ACTIVE_THEME: Cell<Theme> = const { Cell::new(Theme::Dark) };
}

pub fn palette() -> Palette {
    match ACTIVE_THEME.with(|slot| slot.get()) {
        Theme::Dark => DARK,
        Theme::Light => LIGHT,
    }
}

pub fn bg() -> Color32 {
    palette().bg
}

pub fn surface() -> Color32 {
    palette().surface
}

pub fn surface_2() -> Color32 {
    palette().surface_2
}

pub fn border() -> Color32 {
    palette().border
}

pub fn text() -> Color32 {
    palette().text
}

pub fn muted() -> Color32 {
    palette().muted
}

pub fn primary() -> Color32 {
    palette().primary
}

pub fn danger() -> Color32 {
    palette().danger
}

pub fn warning() -> Color32 {
    palette().warning
}

pub fn success() -> Color32 {
    palette().success
}

pub fn on_primary() -> Color32 {
    palette().on_primary
}

pub fn grid_dot() -> Color32 {
    palette().grid_dot
}

pub fn edge() -> Color32 {
    palette().edge
}

pub fn badge_text() -> Color32 {
    palette().badge_text
}

pub fn selected_row_fill() -> Color32 {
    palette().selected_row_fill
}

pub fn envelope_fill() -> Color32 {
    palette().envelope_fill
}

pub fn envelope_danger_fill() -> Color32 {
    palette().envelope_danger_fill
}

pub fn node_goal_fill() -> Color32 {
    palette().node_goal_fill
}

pub fn node_goal_stroke() -> Color32 {
    palette().node_goal_stroke
}

pub fn node_constraint_fill() -> Color32 {
    palette().node_constraint_fill
}

pub fn node_constraint_stroke() -> Color32 {
    palette().node_constraint_stroke
}

pub fn node_unresolved_fill() -> Color32 {
    palette().node_unresolved_fill
}

pub fn node_selected_fill() -> Color32 {
    palette().node_selected_fill
}

pub fn chip_danger_fill() -> Color32 {
    palette().chip_danger_fill
}

pub fn chip_success_fill() -> Color32 {
    palette().chip_success_fill
}

pub fn ambiguity_resolved_fill() -> Color32 {
    palette().ambiguity_resolved_fill
}

pub fn ambiguity_open_fill() -> Color32 {
    palette().ambiguity_open_fill
}

pub fn apply(ctx: &egui::Context, mode: ThemeMode) {
    ctx.set_theme(mode.preference());
    ctx.set_visuals_of(Theme::Dark, build_visuals(DARK, true));
    ctx.set_visuals_of(Theme::Light, build_visuals(LIGHT, false));

    for theme in [Theme::Dark, Theme::Light] {
        ctx.style_mut_of(theme, |style| {
            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
            style.spacing.button_padding = egui::vec2(10.0, 5.0);
        });
    }

    sync(ctx);
}

pub fn sync(ctx: &egui::Context) {
    let theme = ctx.theme();
    let changed = ACTIVE_THEME.with(|slot| {
        if slot.get() == theme {
            false
        } else {
            slot.set(theme);
            true
        }
    });
    if changed {
        ctx.request_repaint();
    }
}

fn build_visuals(pal: Palette, dark_mode: bool) -> Visuals {
    let mut visuals = if dark_mode {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.dark_mode = dark_mode;
    visuals.override_text_color = Some(pal.text);
    visuals.weak_text_color = Some(pal.muted);
    visuals.hyperlink_color = pal.primary;
    visuals.warn_fg_color = pal.warning;
    visuals.error_fg_color = pal.danger;

    visuals.panel_fill = pal.bg;
    visuals.window_fill = pal.surface;
    visuals.window_stroke = Stroke::new(1.0, pal.border);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.extreme_bg_color = pal.surface_2;
    visuals.faint_bg_color = pal.surface_2;
    visuals.text_edit_bg_color = Some(pal.surface_2);

    visuals.selection.bg_fill = pal.primary;
    visuals.selection.stroke = Stroke::new(1.0, pal.bg);

    let widgets = &mut visuals.widgets;

    widgets.noninteractive.bg_fill = pal.surface;
    widgets.noninteractive.weak_bg_fill = pal.surface;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.border);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, pal.text);
    widgets.noninteractive.corner_radius = CornerRadius::same(6);

    widgets.inactive.bg_fill = pal.surface_2;
    widgets.inactive.weak_bg_fill = pal.surface_2;
    widgets.inactive.bg_stroke = Stroke::new(1.0, pal.border);
    widgets.inactive.fg_stroke = Stroke::new(1.0, pal.text);
    widgets.inactive.corner_radius = CornerRadius::same(6);

    widgets.hovered.bg_fill = pal.surface_2;
    widgets.hovered.weak_bg_fill = pal.surface_2;
    widgets.hovered.bg_stroke = Stroke::new(1.0, pal.primary);
    widgets.hovered.fg_stroke = Stroke::new(1.5, pal.text);
    widgets.hovered.corner_radius = CornerRadius::same(6);

    widgets.active.bg_fill = pal.surface_2;
    widgets.active.weak_bg_fill = pal.surface_2;
    widgets.active.bg_stroke = Stroke::new(1.0, pal.primary);
    widgets.active.fg_stroke = Stroke::new(1.5, pal.text);
    widgets.active.corner_radius = CornerRadius::same(6);

    widgets.open.bg_fill = pal.surface;
    widgets.open.weak_bg_fill = pal.surface;
    widgets.open.bg_stroke = Stroke::new(1.0, pal.border);
    widgets.open.fg_stroke = Stroke::new(1.0, pal.text);
    widgets.open.corner_radius = CornerRadius::same(6);

    visuals
}
