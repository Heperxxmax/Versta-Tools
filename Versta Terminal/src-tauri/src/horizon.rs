use crate::appearance::ELEVATED;
use chrono::{Local, Timelike};
use eframe::egui::{self, Color32};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Period {
    Morning,
    Day,
    Evening,
    Night,
}

impl Period {
    fn at(hour: u32) -> Self {
        match hour {
            6..=10 => Self::Morning,
            11..=16 => Self::Day,
            17..=21 => Self::Evening,
            _ => Self::Night,
        }
    }

    fn palette(self) -> Palette {
        match self {
            Self::Morning => Palette {
                sky: 0x8c86bc,
                glow: 0xffb198,
                light: 0xffedc4,
                center: (-42., 28.),
                radius: 16.,
                hills: [0xbd7d88, 0x885775, 0x563e60, 0x30273e],
            },
            Self::Day => Palette {
                sky: 0x468cd2,
                glow: 0xa2e0ed,
                light: 0xfff7ce,
                center: (0., 16.),
                radius: 11.,
                hills: [0x568eaa, 0x376b88, 0x28516b, 0x1d3249],
            },
            Self::Evening => Palette {
                sky: 0x7c424b,
                glow: 0xffa464,
                light: 0xffde9e,
                center: (0., 32.),
                radius: 19.,
                hills: [0xa75a46, 0x69393e, 0x3c2633, 0x231b25],
            },
            Self::Night => Palette {
                sky: 0x252650,
                glow: 0x6563b0,
                light: 0xe9eaff,
                center: (32., 16.),
                radius: 11.,
                hills: [0x414477, 0x333462, 0x232543, 0x181a2e],
            },
        }
    }
}

struct Palette {
    sky: u32,
    glow: u32,
    light: u32,
    center: (f32, f32),
    radius: f32,
    hills: [u32; 4],
}

pub struct Horizon {
    texture: egui::TextureHandle,
    previous: Option<(egui::TextureHandle, Instant)>,
    period: Period,
    next_check: Instant,
}

impl Horizon {
    fn clock(ctx: &egui::Context) -> (Period, Instant) {
        let local = Local::now();
        // Recheck local time every minute to follow clock and timezone changes.
        let delay = Duration::from_secs(u64::from(60 - local.second()));
        ctx.request_repaint_after(delay);
        (Period::at(local.hour()), Instant::now() + delay)
    }

    pub fn new(ctx: &egui::Context) -> Self {
        let (period, next_check) = Self::clock(ctx);
        let texture = ctx.load_texture("Horizon", panorama(period), egui::TextureOptions::LINEAR);
        Self {
            texture,
            previous: None,
            period,
            next_check,
        }
    }

    pub fn paint(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let uv = egui::Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.));
        let mut opacity = 1.;
        if let Some((old, start)) = &self.previous {
            if start.elapsed() < Duration::from_secs(1) {
                ui.painter().image(old.id(), rect, uv, Color32::WHITE);
                opacity = crate::appearance::ease_out(start.elapsed().as_secs_f32());
                ui.ctx().request_repaint();
            } else {
                self.previous = None;
            }
        }
        ui.painter().image(
            self.texture.id(),
            rect,
            uv,
            Color32::WHITE.gamma_multiply(opacity),
        );
    }

    pub fn update(&mut self, ctx: &egui::Context) {
        if let Some(wait) = self.next_check.checked_duration_since(Instant::now()) {
            ctx.request_repaint_after(wait);
            return;
        }
        let (period, next_check) = Self::clock(ctx);
        self.next_check = next_check;
        if self.period != period {
            let next = ctx.load_texture("Horizon", panorama(period), egui::TextureOptions::LINEAR);
            self.previous = Some((std::mem::replace(&mut self.texture, next), Instant::now()));
            self.period = period;
        }
    }
}

fn rgb(hex: u32) -> Color32 {
    let [_, r, g, b] = hex.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

// Two samples per point, fixed aspect ratio even when resizing the window.
fn panorama(period: Period) -> egui::ColorImage {
    let p = period.palette();
    let mut rgba = vec![0; 1536 * 108 * 4];
    let mut seed = 41_u32;
    for col in 0..1536 {
        let x = col as f32 * 0.5 - 480.;
        let fade = (1. - (x.abs() / 285.).min(1.0)).max(0.);
        // Blend the edges into the live acrylic background.
        let edge = (fade * 2.5).min(1.);
        let alpha = (255. * edge * edge * (3. - 2. * edge)).round() as u8;
        let glow = fade * fade;
        let sky = ELEVATED.lerp_to_gamma(rgb(p.sky), glow);
        let hills = p.hills.map(|tint| ELEVATED.lerp_to_gamma(rgb(tint), fade));
        let heights = [
            26. + 8. * (x / 38.).cos() + 3. * (x / 15.).sin(),
            31. + 11. * (x / 74. + 0.9).cos(),
            37. + 8. * (x / 48. - 0.8).cos(),
            44. + 6. * (x / 61. + 1.6).cos(),
        ];
        for row in 0..108 {
            let y = row as f32 * 0.5;
            let mut color = sky.lerp_to_gamma(rgb(p.glow), glow * (0.32 + y / 58.).min(1.));
            let (dx, dy) = (x - p.center.0, y - p.center.1);
            let night = period == Period::Night;
            if night && fade > 0.24 && seed % 1151 == 0 {
                color = color.lerp_to_gamma(rgb(p.light), fade);
            }
            if dx * dx + dy * dy < p.radius * p.radius
                && !(night && (dx - 5.).powi(2) + (dy + 4.).powi(2) < 100.)
            {
                color = rgb(p.light);
            }
            for i in 0..4 {
                if y >= heights[i] {
                    color = hills[i];
                }
            }
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = ((seed >> 24) as f32 / 255. - 0.5) * 15. * fade;
            let offset = (row * 1536 + col) * 4;
            let channels = [color.r(), color.g(), color.b()].map(|c| (c as f32 + noise) as u8);
            rgba[offset..offset + 3].copy_from_slice(&channels);
            rgba[offset + 3] = alpha;
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([1536, 108], &rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn periods_cover_local_day() {
        use Period::*;
        for (start, end, expected) in [
            (0, 6, Night),
            (6, 11, Morning),
            (11, 17, Day),
            (17, 22, Evening),
            (22, 24, Night),
        ] {
            for hour in start..end {
                assert_eq!(Period::at(hour), expected);
            }
        }
    }
}
