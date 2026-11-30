use std::path::Path;

use image::imageops::{self, FilterType};
use image::{ImageResult, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

pub const min: usize = 8;
pub const max: usize = 128;

pub type Color = [u8; 4];

pub const clear: Color = [0; 4];

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Crosshair {
    size: usize,
    pixels: Vec<Color>,
}

impl Crosshair {
    pub fn empty(size: usize) -> Self {
        Self {
            size,
            pixels: vec![clear; size * size],
        }
    }

    pub fn from_preset(preset: Preset, size: usize, color: Color) -> Self {
        let mut crosshair = Self::empty(size);
        let center = (size as f32 - 1.0) / 2.0;
        for y in 0..size {
            for x in 0..size {
                if preset.covers(x as f32 - center, y as f32 - center, size as f32) {
                    crosshair.set(x, y, color);
                }
            }
        }
        crosshair
    }

    pub fn load_png(path: &Path) -> ImageResult<Self> {
        let mut source = image::open(path)?.into_rgba8();
        let longest = source.width().max(source.height());
        if longest > max as u32 {
            let shrink = |side: u32| (side * max as u32 / longest).max(1);
            let (width, height) = (shrink(source.width()), shrink(source.height()));
            source = imageops::resize(&source, width, height, FilterType::Nearest);
        }

        let size = source.width().max(source.height()).max(min as u32);
        let mut canvas = RgbaImage::new(size, size);
        let left = (size - source.width()) / 2;
        let top = (size - source.height()) / 2;
        imageops::replace(&mut canvas, &source, left.into(), top.into());

        Ok(Self {
            size: size as usize,
            pixels: canvas.pixels().map(|pixel| pixel.0).collect(),
        })
    }

    pub fn save_png(&self, path: &Path) -> ImageResult<()> {
        let size = self.size as u32;
        RgbaImage::from_fn(size, size, |x, y| Rgba(self.get(x as usize, y as usize)))
            .save_with_format(path, image::ImageFormat::Png)
    }

    // Someone might have edited the config by hand.
    pub fn is_valid(&self) -> bool {
        (min..=max).contains(&self.size) && self.pixels.len() == self.size * self.size
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn get(&self, x: usize, y: usize) -> Color {
        self.pixels[y * self.size + x]
    }

    pub fn set(&mut self, x: usize, y: usize, color: Color) {
        self.pixels[y * self.size + x] = color;
    }

    // Keeps the drawing centered.
    pub fn resized(&self, size: usize) -> Self {
        let mut resized = Self::empty(size);
        let shift = (size as isize - self.size as isize) / 2;
        for y in 0..self.size {
            for x in 0..self.size {
                let (new_x, new_y) = (x as isize + shift, y as isize + shift);
                let bounds = 0..size as isize;
                if bounds.contains(&new_x) && bounds.contains(&new_y) {
                    resized.set(new_x as usize, new_y as usize, self.get(x, y));
                }
            }
        }
        resized
    }

    pub fn fill(&mut self, x: usize, y: usize, color: Color) {
        let replaced = self.get(x, y);
        if replaced == color {
            return;
        }

        let mut pending = vec![(x, y)];
        while let Some((x, y)) = pending.pop() {
            if self.get(x, y) != replaced {
                continue;
            }
            self.set(x, y, color);
            if x > 0 {
                pending.push((x - 1, y));
            }
            if y > 0 {
                pending.push((x, y - 1));
            }
            if x + 1 < self.size {
                pending.push((x + 1, y));
            }
            if y + 1 < self.size {
                pending.push((x, y + 1));
            }
        }
    }
}

#[derive(Clone, Copy)]
pub enum Preset {
    Cross,
    GapCross,
    Square4x4,
    Arrow,
    TShape,
    X,
    Square,
}

impl Preset {
    pub const all: [Preset; 7] = [
        Preset::Cross,
        Preset::GapCross,
        Preset::Square4x4,
        Preset::Arrow,
        Preset::TShape,
        Preset::X,
        Preset::Square,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Preset::Cross => "Cross",
            Preset::GapCross => "Gap cross",
            Preset::Square4x4 => "4x4 square",
            Preset::Arrow => "Arrow",
            Preset::TShape => "T-shape",
            Preset::X => "X",
            Preset::Square => "Square",
        }
    }

    // `dx` and `dy` count from the canvas center, y pointing down.
    fn covers(self, dx: f32, dy: f32, size: f32) -> bool {
        let half = (size / 24.0).max(1.0);
        let reach = size * 0.4;
        let (ax, ay) = (dx.abs(), dy.abs());

        let horizontal = ay < half && ax < reach;
        let vertical = ax < half && ay < reach;

        match self {
            Preset::Cross => horizontal || vertical,
            Preset::GapCross => (horizontal || vertical) && ax.max(ay) > reach * 0.35,
            // Odd canvases have no true center for this, so it leans one way.
            Preset::Square4x4 => {
                let middle = |offset: f32| offset > -2.0 && offset <= 2.0;
                middle(dx) && middle(dy)
            }
            // You aim with the tip, so that's what goes in the middle.
            Preset::Arrow => dy >= 0.0 && dy < reach && (ax - dy).abs() < half * 1.2,
            Preset::TShape => horizontal || (vertical && dy > 0.0),
            Preset::X => (ax - ay).abs() < half * 1.2 && ax.max(ay) < reach * 0.8,
            Preset::Square => (ax.max(ay) - (reach - half)).abs() < half * 0.7,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const red: Color = [255, 0, 0, 255];

    #[test]
    fn presets_draw_something_at_every_size() {
        for preset in Preset::all {
            for size in min..=max {
                let crosshair = Crosshair::from_preset(preset, size, red);
                assert!(crosshair.pixels.contains(&red), "{} {size}", preset.name());
            }
        }
    }

    #[test]
    fn presets_are_horizontally_symmetric() {
        for preset in Preset::all {
            for size in min..=max {
                if matches!(preset, Preset::Square4x4) && size % 2 == 1 {
                    continue;
                }
                let crosshair = Crosshair::from_preset(preset, size, red);
                for y in 0..size {
                    for x in 0..size {
                        let mirrored = crosshair.get(size - 1 - x, y);
                        assert_eq!(crosshair.get(x, y), mirrored, "{} {size}", preset.name());
                    }
                }
            }
        }
    }

    #[test]
    fn square_is_always_16_pixels() {
        for size in min..=max {
            let square = Crosshair::from_preset(Preset::Square4x4, size, red);
            assert_eq!(square.pixels.iter().filter(|&&p| p == red).count(), 16);
        }
    }

    #[test]
    fn growing_then_shrinking_keeps_the_drawing() {
        for (small, large) in [(16, 32), (16, 33), (17, 32), (17, 33)] {
            let original = Crosshair::from_preset(Preset::Arrow, small, red);
            assert!(original.resized(large).resized(small) == original);
        }
    }

    #[test]
    fn fill_stops_at_edges() {
        let mut crosshair = Crosshair::empty(8);
        for y in 0..8 {
            crosshair.set(4, y, red);
        }
        let blue = [0, 0, 255, 255];
        crosshair.fill(0, 0, blue);
        assert_eq!(crosshair.get(3, 7), blue);
        assert_eq!(crosshair.get(4, 0), red);
        assert_eq!(crosshair.get(5, 0), clear);
    }

    #[test]
    fn png_round_trip() {
        let path = std::env::temp_dir().join("opencrosshair_round_trip.png");
        let original = Crosshair::from_preset(Preset::Square, 32, [10, 200, 30, 128]);
        original.save_png(&path).unwrap();
        let loaded = Crosshair::load_png(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(loaded == original);
    }
}
