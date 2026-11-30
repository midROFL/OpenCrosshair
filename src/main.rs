#![allow(non_upper_case_globals)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod crosshair;
mod overlay;
mod tray;

use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::crosshair::{Crosshair, Preset};

const title: &str = "OpenCrosshair";
const max_scale: u32 = 16;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Settings {
    crosshair: Crosshair,
    scale: u32,
    offset_x: i32,
    offset_y: i32,
    monitor: Option<String>,
    #[serde(default)]
    last_opened: Option<String>,
    #[serde(default)]
    close_to_tray: bool,
}

impl Settings {
    fn is_valid(&self) -> bool {
        self.crosshair.is_valid() && (1..=max_scale).contains(&self.scale)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            crosshair: Crosshair::from_preset(Preset::GapCross, 32, app::green),
            scale: 1,
            offset_x: 0,
            offset_y: 0,
            monitor: None,
            last_opened: None,
            close_to_tray: false,
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([860.0, 640.0])
            .with_min_inner_size([640.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        title,
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)?))),
    )
}
