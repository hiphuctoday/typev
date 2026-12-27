//! Colors, fonts and the few custom controls of the settings window.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Theme, Ui, Vec2, WidgetInfo, pos2, vec2,
};

const SEMIBOLD: &str = "semibold";

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Color32,
    pub card: Color32,
    pub border: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    /// Fill of controls at rest.
    pub control: Color32,
    pub hover: Color32,
    /// The raised part of a selector.
    pub raised: Color32,
    pub danger: Color32,
}

const DARK: Palette = Palette {
    background: Color32::from_rgb(24, 24, 27),
    card: Color32::from_rgb(36, 36, 40),
    border: Color32::from_rgb(50, 50, 56),
    text: Color32::from_rgb(244, 244, 246),
    weak: Color32::from_rgb(164, 164, 174),
    accent: Color32::from_rgb(214, 48, 62),
    control: Color32::from_rgb(54, 54, 60),
    hover: Color32::from_rgb(66, 66, 73),
    raised: Color32::from_rgb(88, 88, 97),
    danger: Color32::from_rgb(255, 128, 134),
};

const LIGHT: Palette = Palette {
    background: Color32::from_rgb(244, 244, 247),
    card: Color32::WHITE,
    border: Color32::from_rgb(226, 226, 232),
    text: Color32::from_rgb(26, 26, 30),
    weak: Color32::from_rgb(98, 98, 108),
    accent: Color32::from_rgb(200, 30, 45),
    control: Color32::from_rgb(234, 234, 239),
    hover: Color32::from_rgb(222, 222, 229),
    raised: Color32::WHITE,
    danger: Color32::from_rgb(180, 20, 35),
};

fn palette_of(theme: Theme) -> Palette {
    match theme {
        Theme::Dark => DARK,
        Theme::Light => LIGHT,
    }
}

pub fn palette(ui: &Ui) -> Palette {
    palette_of(ui.ctx().theme())
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Windows' own fonts, which have every Vietnamese letter, and our colors.
pub fn install(ctx: &egui::Context) {
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_owned());
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mut add = |family: FontFamily, file: &str| {
        let mut names = fallback.clone();
        if let Ok(bytes) = std::fs::read(format!(r"{windows}\Fonts\{file}")) {
            fonts.font_data.insert(file.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            names.insert(0, file.to_owned());
        }
        fonts.families.insert(family, names);
    };
    add(FontFamily::Proportional, "segoeui.ttf");
    add(FontFamily::Name(SEMIBOLD.into()), "seguisb.ttf");
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::ThemePreference::System);
    for theme in [Theme::Dark, Theme::Light] {
        let p = palette_of(theme);
        ctx.style_mut_of(theme, |style| {
            for (text, font) in &mut style.text_styles {
                font.size = if *text == egui::TextStyle::Small { 12.0 } else { 14.0 };
            }
            style.spacing.item_spacing = vec2(8.0, 8.0);
            style.spacing.scroll = egui::style::ScrollStyle::floating();
            let v = &mut style.visuals;
            v.panel_fill = p.background;
            v.window_fill = p.card;
            v.override_text_color = Some(p.text);
            v.text_edit_bg_color = Some(p.control);
            v.selection.bg_fill = p.accent.gamma_multiply(0.45);
            v.selection.stroke = Stroke::new(1.5, p.accent);
            for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                w.corner_radius = CornerRadius::same(8);
                w.bg_stroke = Stroke::NONE;
            }
        });
    }
}

/// A rounded panel that spans the full width.
pub fn card<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    let p = palette(ui);
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(12)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui)
        })
        .inner
}

pub fn divider(ui: &mut Ui) {
    let color = palette(ui).border;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, color));
}

/// One line of text, cut off with "…" at `width`, centered on `y`.
pub fn line(ui: &Ui, x: f32, y: f32, width: f32, text: &str, font: FontId, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    let galley = ui.painter().layout_job(job);
    let top = y - galley.size().y / 2.0;
    ui.painter().galley(pos2(x, top), galley, color);
}

/// Name and an optional explanation on the left, a control on the right.
pub fn setting(ui: &mut Ui, title: &str, detail: &str, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(44.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            control(ui);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let weak = palette(ui).weak;
                if detail.is_empty() {
                    ui.add_space(12.0);
                }
                ui.label(egui::RichText::new(title).font(semibold(14.0)));
                if !detail.is_empty() {
                    ui.label(egui::RichText::new(detail).size(12.5).color(weak));
                }
            });
        });
    });
}

fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: u8) {
    if response.has_focus() {
        let stroke = Stroke::new(2.0, palette(ui).text);
        ui.painter().rect_stroke(rect.expand(2.0), radius + 2, stroke, StrokeKind::Outside);
    }
}

pub fn toggle(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let state = *on;
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, state, name));
    let p = palette(ui);
    let t = ui.ctx().animate_bool_responsive(response.id, state);
    let off = if response.hovered() { p.raised } else { p.hover };
    ui.painter().rect_filled(rect, 12, off.lerp_to_gamma(p.accent, t));
    if !state {
        ui.painter().rect_stroke(rect, 12, Stroke::new(1.0, p.weak), StrokeKind::Inside);
    }
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
    let knob = p.weak.lerp_to_gamma(Color32::WHITE, t);
    ui.painter().circle_filled(pos2(x, rect.center().y), 7.0 + t, knob);
    focus_ring(ui, &response, rect, 12);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Side-by-side choices with a sliding highlight.
pub fn selector<T: PartialEq + Copy>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    options: &[(T, &str)],
) {
    const PART: Vec2 = vec2(80.0, 28.0);
    const PAD: f32 = 3.0;
    let p = palette(ui);
    let size = vec2(PART.x * options.len() as f32, PART.y) + Vec2::splat(PAD * 2.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = ui.scope_id().with(name);
    let part = |i: f32| Rect::from_min_size(rect.min + vec2(PAD + PART.x * i, PAD), PART);
    let mut focused = None;
    for (i, (option, label)) in options.iter().enumerate() {
        let response = ui.interact(part(i as f32), id.with(i), Sense::click());
        if response.clicked() {
            *value = *option;
        }
        let selected = *value == *option;
        response.widget_info(|| {
            WidgetInfo::selected(Role::RadioButton, true, selected, format!("{name}: {label}"))
        });
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.has_focus() {
            focused = Some((response, part(i as f32)));
        }
    }
    let chosen = options.iter().position(|(o, _)| o == value).unwrap_or(0);
    let at = ui.ctx().animate_value_with_time(id, chosen as f32, 0.12);
    ui.painter().rect_filled(rect, 9, p.control);
    ui.painter().rect_filled(part(at), 7, p.raised);
    for (i, (_, label)) in options.iter().enumerate() {
        let (font, color) =
            if i == chosen { (semibold(13.5), p.text) } else { (regular(13.5), p.weak) };
        let center = part(i as f32).center();
        ui.painter().text(center, Align2::CENTER_CENTER, label, font, color);
    }
    if let Some((response, rect)) = focused {
        focus_ring(ui, &response, rect, 7);
    }
}

/// A list that opens on click, for more choices than fit side by side.
pub fn dropdown<T: PartialEq + Copy>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    options: &[(T, &str)],
) {
    let chosen = options.iter().find(|(o, _)| o == value).map_or("", |(_, label)| *label);
    ui.spacing_mut().button_padding = vec2(12.0, 8.0);
    let response = egui::ComboBox::from_id_salt(name)
        .width(130.0)
        .selected_text(egui::RichText::new(chosen).font(semibold(13.5)))
        .show_ui(ui, |ui| {
            for (option, label) in options {
                ui.selectable_value(value, *option, *label);
            }
        })
        .response;
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("{name}: {chosen}")));
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// A button; `primary` fills it with the accent color.
pub fn button(ui: &mut Ui, label: &str, primary: bool) -> Response {
    let p = palette(ui);
    let color = if primary { Color32::WHITE } else { p.text };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), semibold(13.5), color);
    let size = vec2(galley.size().x + 28.0, 34.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let fill = match (primary, response.hovered()) {
        (true, false) => p.accent,
        (true, true) => p.accent.lerp_to_gamma(Color32::BLACK, 0.12),
        (false, false) => p.control,
        (false, true) => p.hover,
    };
    ui.painter().rect_filled(rect, 8, fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    focus_ring(ui, &response, rect, 8);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A square button with an × drawn in it.
pub fn close_button(ui: &Ui, rect: Rect, id: egui::Id, name: &str) -> Response {
    let p = palette(ui);
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let active = response.hovered() || response.has_focus();
    if active {
        ui.painter().rect_filled(rect, 7, p.hover);
    }
    let stroke = Stroke::new(1.5, if active { p.text } else { p.weak });
    let r = Rect::from_center_size(rect.center(), Vec2::splat(9.0));
    ui.painter().line_segment([r.left_top(), r.right_bottom()], stroke);
    ui.painter().line_segment([r.right_top(), r.left_bottom()], stroke);
    focus_ring(ui, &response, rect, 7);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(name)
}

/// An app's icon, or its first letter when there is none.
pub fn app_picture(ui: &Ui, rect: Rect, texture: Option<&egui::TextureHandle>, name: &str) {
    if let Some(texture) = texture {
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(texture.id(), rect, whole, Color32::WHITE);
        return;
    }
    let p = palette(ui);
    let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    ui.painter().rect_filled(rect, 7, p.hover);
    let center = rect.center();
    ui.painter().text(center, Align2::CENTER_CENTER, letter, semibold(14.0), p.text);
}
