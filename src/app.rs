use std::path::{Path, PathBuf};
use std::{fs, io};

use eframe::egui::{
    self, Color32, ColorImage, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke, Vec2,
    ViewportCommand,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::crosshair::{Color, Crosshair, Preset, clear, max, min};
use crate::overlay::{self, Overlay, keys};
use crate::{Settings, max_scale, title};

pub const green: Color = [0, 255, 0, 255];

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Pencil,
    Fill,
}

pub struct App {
    settings: Settings,
    shown: Settings,
    saved: Settings,
    overlay: Overlay,

    tool: Tool,
    color: Color,
    mirror_x: bool,
    mirror_y: bool,
    last_cell: Option<(usize, usize)>,
    undos: Vec<Crosshair>,
    redos: Vec<Crosshair>,
    texture: egui::TextureHandle,

    dir: PathBuf,
    library: Vec<String>,
    name: String,
    error: Option<String>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let settings = cc
            .storage
            .and_then(|storage| eframe::get_value::<Settings>(storage, eframe::APP_KEY))
            .filter(Settings::is_valid)
            .unwrap_or_default();
        let RawWindowHandle::Win32(window) = cc.window_handle()?.as_raw() else {
            return Err("expected a Win32 window".into());
        };
        let overlay = Overlay::start(settings.clone(), cc.egui_ctx.clone(), window.hwnd.get())?;
        let texture = cc.egui_ctx.load_texture(
            "canvas",
            canvas_image(&settings.crosshair),
            egui::TextureOptions::NEAREST,
        );
        let dir = eframe::storage_dir(title)
            .ok_or("could not find the app data folder")?
            .join("crosshairs");
        fs::create_dir_all(&dir)?;

        let mut app = Self {
            shown: settings.clone(),
            saved: settings.clone(),
            settings,
            overlay,
            tool: Tool::Pencil,
            color: green,
            mirror_x: false,
            mirror_y: false,
            last_cell: None,
            undos: Vec::new(),
            redos: Vec::new(),
            texture,
            dir,
            library: Vec::new(),
            name: String::new(),
            error: None,
        };
        app.reload_library()?;
        Ok(app)
    }

    fn push_undo(&mut self) {
        if self.undos.len() == 100 {
            self.undos.remove(0);
        }
        self.undos.push(self.settings.crosshair.clone());
        self.redos.clear();
    }

    fn replace_crosshair(&mut self, crosshair: Crosshair) {
        self.push_undo();
        self.settings.crosshair = crosshair;
    }

    fn undo(&mut self) {
        if let Some(previous) = self.undos.pop() {
            let current = std::mem::replace(&mut self.settings.crosshair, previous);
            self.redos.push(current);
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redos.pop() {
            let current = std::mem::replace(&mut self.settings.crosshair, next);
            self.undos.push(current);
        }
    }

    fn reload_library(&mut self) -> io::Result<()> {
        self.library.clear();
        for entry in fs::read_dir(&self.dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|extension| extension == "png")
                && let Some(name) = path.file_stem()
            {
                self.library.push(name.to_string_lossy().into_owned());
            }
        }
        self.library.sort();
        Ok(())
    }

    fn library_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.png"))
    }

    fn report<T, E: std::fmt::Display>(&mut self, outcome: Result<T, E>) -> Option<T> {
        match outcome {
            Ok(value) => {
                self.error = None;
                Some(value)
            }
            Err(error) => {
                self.error = Some(error.to_string());
                None
            }
        }
    }

    fn load(&mut self, path: &Path) {
        if let Some(crosshair) = self.report(Crosshair::load_png(path)) {
            self.replace_crosshair(crosshair);
            self.settings.last_opened = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned());
        }
    }

    fn handle_shortcuts(&mut self, ui: &egui::Ui) {
        // Text fields have their own undo.
        if ui.ctx().memory(|memory| memory.focused().is_some()) {
            return;
        }
        // Plain Ctrl+Z also matches Ctrl+Shift+Z, so check redo first.
        let redo = ui.input_mut(|input| {
            input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || input.consume_key(Modifiers::COMMAND, Key::Y)
        });
        if redo {
            self.redo();
        } else if ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::Z)) {
            self.undo();
        }
    }

    fn drawing_controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("Draw");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tool, Tool::Pencil, "Pencil");
            ui.selectable_value(&mut self.tool, Tool::Fill, "Fill");
        });
        ui.weak("Left click draws, right click erases");
        ui.horizontal(|ui| {
            ui.label("Color");
            ui.color_edit_button_srgba_unmultiplied(&mut self.color);
        });
        ui.horizontal(|ui| {
            ui.label("Mirror");
            ui.checkbox(&mut self.mirror_x, "left/right");
            ui.checkbox(&mut self.mirror_y, "top/bottom");
        });
        ui.horizontal(|ui| {
            let undo = ui.add_enabled(!self.undos.is_empty(), egui::Button::new("Undo"));
            if undo.clicked() {
                self.undo();
            }
            let redo = ui.add_enabled(!self.redos.is_empty(), egui::Button::new("Redo"));
            if redo.clicked() {
                self.redo();
            }
            if ui.button("Clear").clicked() {
                self.replace_crosshair(Crosshair::empty(self.settings.crosshair.size()));
            }
        });

        let mut size = self.settings.crosshair.size();
        ui.horizontal(|ui| {
            ui.label("Resolution");
            // Typing 64 over 32 would otherwise crop the drawing to 8 at the first digit.
            let field = egui::DragValue::new(&mut size)
                .range(min..=max)
                .update_while_editing(false);
            ui.add(field);
            for n in [16, 32, 64, 128] {
                if ui.small_button(n.to_string()).clicked() {
                    size = n;
                }
            }
        });
        if size != self.settings.crosshair.size() {
            self.replace_crosshair(self.settings.crosshair.resized(size));
        }
    }

    fn preset_controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("Presets");
        ui.horizontal_wrapped(|ui| {
            for preset in Preset::all {
                if ui.button(preset.name()).clicked() {
                    let size = self.settings.crosshair.size();
                    self.replace_crosshair(Crosshair::from_preset(preset, size, self.color));
                }
            }
        });
    }

    fn overlay_controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("Overlay");
        let mut visible = self.overlay.visible();
        if ui.checkbox(&mut visible, "Show crosshair").changed() {
            self.overlay.set_visible(visible);
        }
        if self.overlay.hotkey_ok {
            ui.weak(format!("Toggle with {keys}"));
        } else {
            ui.weak(format!("{keys} is already used by another app"));
        }
        ui.add(egui::Slider::new(&mut self.settings.scale, 1..=max_scale).text("scale"));
        ui.horizontal(|ui| {
            ui.label("Offset");
            let range = -2000..=2000;
            let x = egui::DragValue::new(&mut self.settings.offset_x).range(range.clone());
            ui.add(x.prefix("x "));
            let y = egui::DragValue::new(&mut self.settings.offset_y).range(range);
            ui.add(y.prefix("y "));
            if ui.button("Center").clicked() {
                self.settings.offset_x = 0;
                self.settings.offset_y = 0;
            }
        });

        let monitors = overlay::monitors();
        let selected = overlay::find_monitor(&monitors, self.settings.monitor.as_deref());
        let label = selected.map(|monitor| monitor.label()).unwrap_or_default();
        egui::ComboBox::from_label("monitor")
            .selected_text(label)
            .show_ui(ui, |ui| {
                for monitor in &monitors {
                    let choice = Some(monitor.name.clone());
                    ui.selectable_value(&mut self.settings.monitor, choice, monitor.label());
                }
            });

        ui.add_enabled_ui(self.overlay.tray_ok, |ui| {
            if ui.button("Hide to tray").clicked() {
                self.overlay.hide_editor();
            }
            ui.checkbox(
                &mut self.settings.close_to_tray,
                "Hide to tray when I close the window",
            );
        });
    }

    fn library_controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("Saved");
        if let Some(name) = &self.settings.last_opened {
            ui.weak(format!("Last opened: {name}"));
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .hint_text("name")
                    .desired_width(120.0),
            );
            let name = self.name.trim().to_owned();
            let valid = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'));
            let label = if self.library.contains(&name) {
                "Overwrite"
            } else {
                "Save"
            };
            if ui.add_enabled(valid, egui::Button::new(label)).clicked() {
                let saved = self.settings.crosshair.save_png(&self.library_path(&name));
                if self.report(saved).is_some() {
                    let reloaded = self.reload_library();
                    self.report(reloaded);
                }
            }
        });

        let mut to_load = None;
        let mut to_delete = None;
        for name in &self.library {
            ui.horizontal(|ui| {
                if ui.button(name).clicked() {
                    to_load = Some(name.clone());
                }
                if ui.small_button("Delete").clicked() {
                    to_delete = Some(name.clone());
                }
            });
        }
        if let Some(name) = to_load {
            self.load(&self.library_path(&name));
            self.name = name;
        }
        if let Some(name) = to_delete {
            let deleted = fs::remove_file(self.library_path(&name));
            if self.report(deleted).is_some() {
                self.library.retain(|saved| *saved != name);
            }
        }

        ui.horizontal(|ui| {
            let dialog = || rfd::FileDialog::new().add_filter("PNG image", &["png"]);
            if ui.button("Import PNG").clicked()
                && let Some(path) = dialog().pick_file()
            {
                self.load(&path);
            }
            if ui.button("Export PNG").clicked()
                && let Some(path) = dialog().set_file_name("crosshair.png").save_file()
            {
                let exported = self.settings.crosshair.save_png(&path);
                self.report(exported);
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_size();
        let side = available.x.min(available.y);
        let (response, painter) = ui.allocate_painter(Vec2::splat(side), Sense::click_and_drag());
        let canvas = response.rect;
        let cell_size = side / self.settings.crosshair.size() as f32;

        let held = |button| {
            response.is_pointer_button_down_on()
                && ui.input(|input| input.pointer.button_down(button))
        };
        // Really quick clicks are over before we ever see the button held.
        let pressed = |button| held(button) || response.clicked_by(button);
        let drawing = pressed(PointerButton::Primary);
        if (drawing || pressed(PointerButton::Secondary))
            && let Some(position) = response.interact_pointer_pos()
        {
            let last = self.settings.crosshair.size() - 1;
            let offset = (position - canvas.min) / cell_size;
            let cell = (
                (offset.x.max(0.0) as usize).min(last),
                (offset.y.max(0.0) as usize).min(last),
            );
            let color = if drawing { self.color } else { clear };
            self.apply_tool(cell, color);
        }
        if !held(PointerButton::Primary) && !held(PointerButton::Secondary) {
            self.last_cell = None;
        }

        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        let texture = self.texture.id();
        painter.image(texture, canvas, uv, Color32::WHITE);

        let size = self.settings.crosshair.size();
        if cell_size >= 6.0 {
            let grid = Stroke::new(1.0, Color32::from_white_alpha(20));
            for line in 0..=size {
                let position = line as f32 * cell_size;
                painter.vline(canvas.left() + position, canvas.y_range(), grid);
                painter.hline(canvas.x_range(), canvas.top() + position, grid);
            }
        }
        let guide = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 60));
        painter.vline(canvas.center().x, canvas.y_range(), guide);
        painter.hline(canvas.x_range(), canvas.center().y, guide);
    }

    fn apply_tool(&mut self, cell: (usize, usize), color: Color) {
        let first = self.last_cell.is_none();
        if first {
            self.push_undo();
        }
        let from = self.last_cell.replace(cell).unwrap_or(cell);
        match self.tool {
            Tool::Pencil => self.draw_line(from, cell, color),
            Tool::Fill if first => {
                for (x, y) in self.mirrored(cell) {
                    self.settings.crosshair.fill(x, y, color);
                }
            }
            Tool::Fill => {}
        }
    }

    // Fast strokes skip pixels, so draw a line from the last one.
    fn draw_line(&mut self, from: (usize, usize), to: (usize, usize), color: Color) {
        let start = Vec2::new(from.0 as f32, from.1 as f32);
        let delta = Vec2::new(to.0 as f32, to.1 as f32) - start;
        let steps = delta.abs().max_elem().max(1.0) as usize;
        for step in 0..=steps {
            let point = start + delta * (step as f32 / steps as f32);
            let cell = (point.x.round() as usize, point.y.round() as usize);
            for (x, y) in self.mirrored(cell) {
                self.settings.crosshair.set(x, y, color);
            }
        }
    }

    fn mirrored(&self, (x, y): (usize, usize)) -> [(usize, usize); 4] {
        let last = self.settings.crosshair.size() - 1;
        let other_x = if self.mirror_x { last - x } else { x };
        let other_y = if self.mirror_y { last - y } else { y };
        [(x, y), (other_x, y), (x, other_y), (other_x, other_y)]
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let closing = ui.input(|input| input.viewport().close_requested());
        let close_to_tray = self.settings.close_to_tray && self.overlay.tray_ok;
        if closing && close_to_tray && !self.overlay.quitting() {
            ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
            self.overlay.hide_editor();
        }

        self.handle_shortcuts(ui);

        egui::Panel::left("controls")
            .resizable(false)
            .exact_size(300.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.drawing_controls(ui);
                    ui.separator();
                    self.preset_controls(ui);
                    ui.separator();
                    self.overlay_controls(ui);
                    ui.separator();
                    self.library_controls(ui);
                });
            });
        egui::CentralPanel::default().show(ui, |ui| self.canvas(ui));

        if self.settings != self.shown {
            self.texture.set(
                canvas_image(&self.settings.crosshair),
                egui::TextureOptions::NEAREST,
            );
            self.overlay.update(self.settings.clone());
            self.shown = self.settings.clone();
            ui.ctx().request_repaint();
        }

        // Wait for the mouse button so a long stroke doesn't write on every frame.
        let mouse_down = ui.input(|input| input.pointer.any_down());
        if self.settings != self.saved
            && !mouse_down
            && let Some(storage) = frame.storage_mut()
        {
            self.save(storage);
            storage.flush();
            self.saved = self.settings.clone();
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, &self.settings);
    }
}

fn canvas_image(crosshair: &Crosshair) -> ColorImage {
    let size = crosshair.size();
    let mut rgb = Vec::with_capacity(size * size * 3);
    for y in 0..size {
        for x in 0..size {
            let [r, g, b, a] = crosshair.get(x, y);
            // Checkerboard, so you can tell which pixels are see-through.
            let backdrop: u32 = if (x + y) % 2 == 0 { 45 } else { 55 };
            for channel in [r, g, b] {
                let blended = channel as u32 * a as u32 + backdrop * (255 - a as u32);
                rgb.push((blended / 255) as u8);
            }
        }
    }
    ColorImage::from_rgb([size, size], &rgb)
}
