#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod agents;
mod app;
mod audio;
mod audio_input;
mod meter;
mod midi;
mod recording;
mod theme;
mod transport;

use app::CadenceApp;
use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Cadence Studio")
            .with_decorations(false)
            .with_icon(std::sync::Arc::new(cadence_icon()))
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1080.0, 680.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Cadence Studio",
        options,
        Box::new(|context| {
            theme::apply(&context.egui_ctx);
            Ok(Box::new(CadenceApp::new()))
        }),
    )
}

/// Generate the application/taskbar icon in safe Rust: Cadence's amber tile
/// and waveform, with no external image asset.
fn cadence_icon() -> egui::IconData {
    const SIZE: u32 = 64;
    const RADIUS: i32 = 14;
    let mut rgba = vec![0_u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = x as i32;
            let py = y as i32;
            let inside = if (px >= RADIUS && px < SIZE as i32 - RADIUS)
                || (py >= RADIUS && py < SIZE as i32 - RADIUS)
            {
                true
            } else {
                let cx = if px < RADIUS {
                    RADIUS
                } else {
                    SIZE as i32 - RADIUS - 1
                };
                let cy = if py < RADIUS {
                    RADIUS
                } else {
                    SIZE as i32 - RADIUS - 1
                };
                let dx = px - cx;
                let dy = py - cy;
                dx * dx + dy * dy <= RADIUS * RADIUS
            };
            if !inside {
                continue;
            }
            let index = ((y * SIZE + x) * 4) as usize;
            let shade = if y > 52 { 0.88 } else { 1.0 };
            rgba[index] = (240.0 * shade) as u8;
            rgba[index + 1] = (174.0 * shade) as u8;
            rgba[index + 2] = (74.0 * shade) as u8;
            rgba[index + 3] = 255;

            let waveform = [(16.0, 20.0), (27.0, 36.0), (38.0, 48.0), (49.0, 28.0)]
                .into_iter()
                .any(|(center_x, height)| {
                    let dx = (x as f32 + 0.5 - center_x).abs();
                    let dy = (y as f32 + 0.5 - 32.0).abs();
                    let cap = 3.0_f32;
                    let straight = (height * 0.5 - cap).max(0.0);
                    dx <= cap && (dy <= straight || dx * dx + (dy - straight).powi(2) <= cap * cap)
                });
            if waveform {
                rgba[index] = 35;
                rgba[index + 1] = 25;
                rgba[index + 2] = 12;
            }
        }
    }
    egui::IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_icon_has_rgba_pixels_and_a_visible_waveform() {
        let icon = cadence_icon();
        assert_eq!((icon.width, icon.height), (64, 64));
        assert_eq!(icon.rgba.len(), 64 * 64 * 4);
        assert!(icon.rgba.chunks_exact(4).any(|pixel| pixel[3] == 255));
        assert!(
            icon.rgba
                .chunks_exact(4)
                .any(|pixel| pixel[3] == 255 && pixel[0] == 35 && pixel[1] == 25)
        );
    }
}
