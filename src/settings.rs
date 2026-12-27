//! The settings window, run as its own process with `typev --settings`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, Layout, Rect, RichText, Role, Sense, Vec2, WidgetInfo, pos2, vec2,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use windows::core::HSTRING;

use crate::apps::{self, RunningApp};
use crate::config::{self, Config};
use crate::engine::{Method, ToneStyle};
use crate::hotkey::Hotkey;
use crate::icon::{self, Look};
use crate::language::Language;
use crate::update::{self, Release};
use crate::{app_icon, tray, widgets};

/// Also how typev finds this window, whatever language it is in.
fn title(lang: Language) -> &'static str {
    lang.tr("typev settings", "Cài đặt typev")
}

pub fn find_window() -> Option<HWND> {
    [Language::English, Language::Vietnamese]
        .into_iter()
        .find_map(|l| unsafe { FindWindowW(None, &HSTRING::from(title(l))) }.ok())
}

const REFRESH: Duration = Duration::from_millis(1000);
const ROW: f32 = 48.0;
const PICTURE: f32 = 28.0;

pub fn run() -> eframe::Result {
    let settings = Settings::new();
    let icon = egui::IconData {
        rgba: icon::rgba(Look::Vietnamese),
        width: icon::SIZE as u32,
        height: icon::SIZE as u32,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([500.0, 640.0])
            .with_min_inner_size([420.0, 440.0])
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        title(settings.config.language),
        options,
        Box::new(|cc| {
            widgets::install(&cc.egui_ctx);
            Ok(Box::new(settings))
        }),
    )
}

struct Settings {
    path: PathBuf,
    config: Config,
    running: Vec<RunningApp>,
    /// Icons by lowercase program name; `None` when an app has none.
    icons: HashMap<String, Option<egui::TextureHandle>>,
    refreshed: Instant,
    /// The "Add an app" dialog is open.
    adding: bool,
    search: String,
    error: Option<String>,
    update: Update,
    /// The language of the window title.
    shown_language: Language,
}

/// What the "Updates" card is doing.
enum Update {
    Idle,
    Checking(Receiver<Result<Option<Release>, String>>),
    UpToDate,
    Available(Release),
    /// The installer closes this window when it starts.
    Installing(Receiver<Result<(), String>>),
    Failed(String),
}

/// Runs slow work on a thread and wakes the window when it is done.
fn in_background<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (sender, receiver) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = sender.send(work());
        ctx.request_repaint();
    });
    receiver
}

/// `Game.exe` is shown as `Game`.
fn display_name(exe: &str) -> &str {
    match exe.len().checked_sub(4).and_then(|at| exe.split_at_checked(at)) {
        Some((name, end)) if !name.is_empty() && end.eq_ignore_ascii_case(".exe") => name,
        _ => exe,
    }
}

impl Settings {
    fn new() -> Self {
        let mut s = Self {
            path: config::path(),
            config: Config::default(),
            running: Vec::new(),
            icons: HashMap::new(),
            refreshed: Instant::now(),
            adding: false,
            search: String::new(),
            error: None,
            update: Update::Idle,
            shown_language: Language::default(),
        };
        s.refresh();
        s.shown_language = s.config.language;
        s
    }

    /// Picks up changes made from the tray, and newly started apps.
    fn refresh(&mut self) {
        match config::load(&self.path) {
            Ok(config) => self.config = config,
            Err(e) => {
                let what =
                    self.config.language.tr("Could not read settings", "Không thể đọc cài đặt");
                self.error = Some(format!("{what}: {e}"));
            }
        }
        self.running = apps::running();
        self.refreshed = Instant::now();
    }

    fn load_icons(&mut self, ctx: &egui::Context) {
        for app in &self.running {
            self.icons.entry(app.exe.to_lowercase()).or_insert_with(|| {
                let p = app_icon::load(&app.path)?;
                let image = egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba);
                Some(ctx.load_texture(&app.exe, image, egui::TextureOptions::LINEAR))
            });
        }
    }

    fn icon(&self, exe: &str) -> Option<&egui::TextureHandle> {
        self.icons.get(&exe.to_lowercase())?.as_ref()
    }

    fn save(&mut self, change: impl FnOnce(&mut Config)) {
        match config::update(&self.path, change) {
            Ok(config) => {
                self.config = config;
                self.error = None;
                tray::notify_reload();
            }
            Err(e) => {
                let what =
                    self.config.language.tr("Could not save settings", "Không thể lưu cài đặt");
                self.error = Some(format!("{what}: {e}"));
            }
        }
    }

    fn typing(&mut self, ui: &mut egui::Ui) {
        let mut new = self.config.clone();
        let lang = new.language;
        widgets::card(ui, |ui| {
            // Apps the user has switched keep their own state.
            let detail = if new.remember_apps {
                lang.tr("Default for new apps", "Mặc định cho ứng dụng mới")
            } else {
                ""
            };
            let name = lang.tr("Vietnamese typing", "Gõ tiếng Việt");
            widgets::setting(ui, name, detail, |ui| {
                widgets::toggle(ui, &mut new.vietnamese, name);
            });
            widgets::divider(ui);
            let name = lang.tr("Hotkey", "Phím tắt");
            let detail = lang.tr("Turn Vietnamese typing on or off", "Bật/tắt gõ tiếng Việt");
            widgets::setting(ui, name, detail, |ui| {
                let options = Hotkey::ALL.map(|h| match h {
                    Hotkey::Off => (h, lang.tr("None", "Không")),
                    _ => (h, h.label()),
                });
                widgets::dropdown(ui, name, &mut new.hotkey, &options);
            });
            widgets::divider(ui);
            let name = lang.tr("Remember for each app", "Ghi nhớ theo ứng dụng");
            let detail = lang.tr(
                "Save on/off separately for each app",
                "Lưu trạng thái bật/tắt cho từng ứng dụng",
            );
            widgets::setting(ui, name, detail, |ui| {
                widgets::toggle(ui, &mut new.remember_apps, name);
            });
            widgets::divider(ui);
            let example = match new.method {
                Method::Telex => "tieengs Vieetj → tiếng Việt",
                Method::Vni => "tie6ng1 Vie6t5 → tiếng Việt",
            };
            let name = lang.tr("Typing method", "Kiểu gõ");
            widgets::setting(ui, name, example, |ui| {
                let options = [(Method::Telex, "Telex"), (Method::Vni, "VNI")];
                widgets::selector(ui, name, &mut new.method, &options);
            });
            widgets::divider(ui);
            let name = lang.tr("Tone placement", "Kiểu đặt dấu");
            widgets::setting(ui, name, "", |ui| {
                let options = [(ToneStyle::Traditional, "hòa"), (ToneStyle::Modern, "hoà")];
                widgets::selector(ui, name, &mut new.tone_style, &options);
            });
        });
        if new != self.config {
            self.save(|c| {
                c.vietnamese = new.vietnamese;
                c.method = new.method;
                c.tone_style = new.tone_style;
                c.hotkey = new.hotkey;
                if c.remember_apps != new.remember_apps {
                    c.set_remember_apps(new.remember_apps);
                }
            });
        }
    }

    fn off_list(&mut self, ui: &mut egui::Ui) {
        let p = widgets::palette(ui);
        let lang = self.config.language;
        let mut remove = None;
        widgets::card(ui, |ui| {
            let name = lang.tr("Excluded apps", "Ứng dụng loại trừ");
            let detail = lang.tr("typev is off in these apps", "typev tắt trong các ứng dụng này");
            widgets::setting(ui, name, detail, |ui| {
                if widgets::button(ui, lang.tr("Add app", "Thêm ứng dụng"), true).clicked() {
                    self.adding = true;
                    self.search.clear();
                }
            });
            widgets::divider(ui);
            ui.spacing_mut().item_spacing.y = 0.0;
            if self.config.off_apps.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(20.0);
                    ui.label(
                        RichText::new(lang.tr("No apps", "Chưa có ứng dụng nào")).color(p.weak),
                    );
                    ui.add_space(12.0);
                });
            }
            for exe in &self.config.off_apps {
                let (rect, row) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                row.widget_info(|| WidgetInfo::labeled(Role::Label, true, exe));
                self.draw_app(ui, rect, exe, exe, 40.0);
                let at = pos2(rect.right() - 16.0, rect.center().y);
                let button = Rect::from_center_size(at, Vec2::splat(30.0));
                let id = ui.scope_id().with(("remove", exe));
                let name = format!("{} {exe}", lang.tr("Remove", "Xóa"));
                if widgets::close_button(ui, button, id, &name).clicked() {
                    remove = Some(exe.clone());
                }
            }
        });
        if let Some(exe) = remove {
            self.save(|c| c.set_off(&exe, false));
        }
    }

    fn updates(&mut self, ui: &mut egui::Ui) {
        let next = match &self.update {
            Update::Checking(result) => result.try_recv().ok().map(|r| match r {
                Ok(Some(release)) => Update::Available(release),
                Ok(None) => Update::UpToDate,
                Err(e) => Update::Failed(e),
            }),
            Update::Installing(result) => {
                result.try_recv().ok().and_then(|r| r.err()).map(Update::Failed)
            }
            _ => None,
        };
        if let Some(next) = next {
            self.update = next;
        }

        let lang = self.config.language;
        let mut new_language = lang;
        let mut auto = self.config.auto_update;
        widgets::card(ui, |ui| {
            // In both languages, for someone who cannot read the current one.
            let detail = lang.tr("Ngôn ngữ", "Language");
            widgets::setting(ui, lang.tr("Language", "Ngôn ngữ"), detail, |ui| {
                let options =
                    [(Language::English, "English"), (Language::Vietnamese, "Tiếng Việt")];
                widgets::selector(ui, "Language", &mut new_language, &options);
            });
            widgets::divider(ui);
            let version =
                &format!("{} {}", lang.tr("Version", "Phiên bản"), env!("CARGO_PKG_VERSION"));
            if !update::is_installed() {
                let detail =
                    lang.tr("Automatic updates are not available", "Không hỗ trợ tự động cập nhật");
                widgets::setting(ui, version, detail, |_| {});
                return;
            }
            let name = lang.tr("Automatic updates", "Tự động cập nhật");
            widgets::setting(ui, name, "", |ui| {
                widgets::toggle(ui, &mut auto, name);
            });
            widgets::divider(ui);
            let detail = match &self.update {
                Update::Idle => String::new(),
                Update::Checking(_) => {
                    lang.tr("Checking for updates…", "Đang kiểm tra cập nhật…").to_owned()
                }
                Update::UpToDate => lang.tr("Up to date", "Đã là phiên bản mới nhất").to_owned(),
                Update::Available(r) => lang.tr(
                    format!("Version {} is available", r.version),
                    format!("Đã có phiên bản {}", r.version),
                ),
                Update::Installing(_) => lang.tr("Installing…", "Đang cài đặt…").to_owned(),
                Update::Failed(e) => format!(
                    "{}: {}",
                    lang.tr("Update failed", "Cập nhật thất bại"),
                    update::explain(e, lang)
                ),
            };
            widgets::setting(ui, version, &detail, |ui| match &self.update {
                Update::Checking(_) | Update::Installing(_) => {
                    ui.spinner();
                }
                Update::Available(release) => {
                    if widgets::button(ui, lang.tr("Update", "Cập nhật"), true).clicked() {
                        let release = release.clone();
                        self.update = Update::Installing(in_background(ui.ctx(), move || {
                            update::install(&update::download(&release)?)
                        }));
                    }
                }
                _ => {
                    if widgets::button(ui, lang.tr("Check for updates", "Kiểm tra cập nhật"), false)
                        .clicked()
                    {
                        self.update = Update::Checking(in_background(ui.ctx(), update::check));
                    }
                }
            });
        });
        if auto != self.config.auto_update {
            self.save(|c| c.auto_update = auto);
        }
        if new_language != lang {
            self.save(|c| c.language = new_language);
        }
    }

    /// Icon, name and one line of detail, leaving `reserve` free on the right.
    fn draw_app(&self, ui: &egui::Ui, rect: Rect, exe: &str, detail: &str, reserve: f32) {
        let p = widgets::palette(ui);
        let center = pos2(rect.left() + PICTURE / 2.0, rect.center().y);
        let picture = Rect::from_center_size(center, Vec2::splat(PICTURE));
        widgets::app_picture(ui, picture, self.icon(exe), exe);
        let x = picture.right() + 12.0;
        let width = rect.right() - reserve - x;
        let y = rect.center().y;
        widgets::line(ui, x, y - 9.0, width, display_name(exe), widgets::semibold(14.0), p.text);
        widgets::line(ui, x, y + 9.0, width, detail, egui::FontId::proportional(12.5), p.weak);
    }

    fn add_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.config.language;
        let window = ctx.content_rect().size();
        let p = if ctx.theme() == egui::Theme::Dark { 150 } else { 90 };
        let frame = egui::Frame::new().corner_radius(14).inner_margin(20);
        let mut add = None;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("add-app"))
            .backdrop_color(Color32::from_black_alpha(p))
            .frame(frame.fill(ctx.global_style().visuals.window_fill))
            .show(ctx, |ui| {
                ui.set_width((window.x - 88.0).min(400.0));
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(lang.tr("Add app", "Thêm ứng dụng"))
                            .font(widgets::semibold(18.0)),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                        let id = ui.scope_id().with("close");
                        close =
                            widgets::close_button(ui, rect, id, lang.tr("Close", "Đóng")).clicked();
                    });
                });
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text(lang.tr("Search", "Tìm kiếm"))
                        .margin(egui::Margin::symmetric(12, 9))
                        .desired_width(f32::INFINITY),
                );
                // Ready to type as soon as the dialog opens.
                if ui.memory(|m| m.focused().is_none()) {
                    search.request_focus();
                }
                ui.add_space(4.0);
                let height = (window.y - 270.0).clamp(ROW * 2.0, ROW * 7.0);
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| add = self.running_apps(ui));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.set_min_height(34.0);
                    let weak = widgets::palette(ui).weak;
                    ui.label(RichText::new(lang.tr("Other app", "Ứng dụng khác")).color(weak));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, lang.tr("Browse…", "Chọn tệp…"), false).clicked()
                            && let Some(file) = rfd::FileDialog::new()
                                .add_filter(lang.tr("Programs", "Chương trình"), &["exe"])
                                .pick_file()
                        {
                            add = file.file_name().map(|n| n.to_string_lossy().into_owned());
                        }
                    });
                });
            });
        if let Some(exe) = add {
            self.save(|c| c.set_off(&exe, true));
            close = true;
        }
        if close || modal.should_close() {
            self.adding = false;
        }
    }

    /// Rows to pick from; returns the one clicked.
    fn running_apps(&self, ui: &mut egui::Ui) -> Option<String> {
        let p = widgets::palette(ui);
        let lang = self.config.language;
        let search = self.search.trim().to_lowercase();
        let mut picked = None;
        let mut empty = true;
        ui.spacing_mut().item_spacing.y = 0.0;
        for app in &self.running {
            let hit = app.exe.to_lowercase().contains(&search)
                || app.title.to_lowercase().contains(&search);
            if !hit || self.config.is_off(&app.exe) {
                continue;
            }
            empty = false;
            let (rect, row) =
                ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
            let name = format!("{} {}", lang.tr("Add", "Thêm"), app.exe);
            row.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
            if row.hovered() || row.has_focus() {
                ui.painter().rect_filled(rect, 8, p.control);
            }
            self.draw_app(ui, rect.shrink2(vec2(10.0, 0.0)), &app.exe, &app.title, 0.0);
            if row.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                picked = Some(app.exe.clone());
            }
        }
        if empty {
            ui.vertical_centered(|ui| {
                ui.add_space(28.0);
                let text = lang.tr("No apps found", "Không tìm thấy ứng dụng");
                ui.label(RichText::new(text).color(p.weak));
            });
        }
        picked
    }
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.refreshed.elapsed() >= REFRESH {
            self.refresh();
        }
        self.load_icons(ui.ctx());
        if self.config.language != self.shown_language {
            self.shown_language = self.config.language;
            let title = title(self.shown_language).to_owned();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        ui.ctx().request_repaint_after(REFRESH);
        let background = egui::Frame::new().fill(widgets::palette(ui).background);
        egui::CentralPanel::default().frame(background).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                egui::Frame::new().inner_margin(20).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    if let Some(error) = &self.error {
                        let color = widgets::palette(ui).danger;
                        widgets::card(ui, |ui| ui.label(RichText::new(error).color(color)));
                    }
                    self.typing(ui);
                    self.off_list(ui);
                    self.updates(ui);
                });
            });
        });
        if self.adding {
            let ctx = ui.ctx().clone();
            self.add_dialog(&ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::display_name;

    #[test]
    fn hides_the_exe_ending() {
        assert_eq!(display_name("Game.EXE"), "Game");
        assert_eq!(display_name(".exe"), ".exe");
        assert_eq!(display_name("trò"), "trò");
    }
}
