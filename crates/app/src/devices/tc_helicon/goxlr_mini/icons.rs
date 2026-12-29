//! Line icons of the inputs and outputs, on the 18×18 grid and with the
//! stroke of `ui_kit`'s.

use eframe::egui::{Color32, Painter, Rect, Stroke, StrokeKind, Vec2, pos2};

pub fn paint(painter: &Painter, rect: Rect, key: &str, color: Color32) {
    let s = rect.width() / 18.0;
    let at = |x: f32, y: f32| rect.min + Vec2::new(x * s, y * s);
    let stroke = Stroke::new(1.5 * s.max(1.0), color);
    let line = |points: &[(f32, f32)]| {
        painter.line(points.iter().map(|(x, y)| at(*x, *y)).collect(), stroke);
    };
    let boxed = |x0: f32, y0: f32, x1: f32, y1: f32, round: f32| {
        let r = Rect::from_min_max(at(x0, y0), at(x1, y1));
        painter.rect_stroke(r, round * s, stroke, StrokeKind::Middle);
    };
    let dot = |x: f32, y: f32, r: f32| {
        painter.circle_filled(at(x, y), r * s, color);
    };
    // An arc around (x, y), in degrees clockwise from the right.
    let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| {
        let points = (0..=16).map(|i| {
            let a = (from + (to - from) * i as f32 / 16.0).to_radians();
            pos2(x + r * a.cos(), y + r * a.sin())
        });
        line(&points.map(|p| (p.x, p.y)).collect::<Vec<_>>());
    };
    match key {
        "Microphone" | "Dynamic" => {
            boxed(6.5, 1.8, 11.5, 10.2, 2.5);
            arc(9.0, 8.0, 5.0, 0.0, 180.0);
            line(&[(9.0, 13.0), (9.0, 16.2)]);
            line(&[(6.0, 16.2), (12.0, 16.2)]);
        }
        "Condenser" => {
            boxed(5.0, 1.8, 13.0, 11.5, 3.5);
            line(&[(5.0, 6.8), (13.0, 6.8)]);
            line(&[(9.0, 11.5), (9.0, 16.2)]);
            line(&[(6.0, 16.2), (12.0, 16.2)]);
        }
        "Chat" | "ChatMic" => {
            boxed(2.0, 3.0, 16.0, 12.5, 2.5);
            line(&[(5.5, 12.5), (5.5, 15.8), (9.0, 12.5)]);
            if key == "Chat" {
                for x in [5.8, 9.0, 12.2] {
                    dot(x, 7.8, 0.95);
                }
            } else {
                line(&[(6.2, 6.8), (6.2, 8.8)]);
                line(&[(9.0, 5.6), (9.0, 10.0)]);
                line(&[(11.8, 6.8), (11.8, 8.8)]);
            }
        }
        "Music" => {
            line(&[(6.8, 13.6), (6.8, 3.6), (14.4, 2.2), (14.4, 12.0)]);
            dot(5.0, 13.8, 2.1);
            dot(12.6, 12.2, 2.1);
        }
        "Game" => {
            boxed(1.6, 5.0, 16.4, 13.6, 4.2);
            line(&[(4.0, 9.3), (7.4, 9.3)]);
            line(&[(5.7, 7.6), (5.7, 11.0)]);
            dot(11.2, 10.4, 1.0);
            dot(13.4, 8.2, 1.0);
        }
        "Console" => {
            boxed(1.8, 6.0, 16.2, 12.4, 1.4);
            line(&[(4.4, 9.2), (9.6, 9.2)]);
            dot(13.2, 9.2, 1.0);
            line(&[(4.4, 14.8), (13.6, 14.8)]);
        }
        "LineIn" | "Jack" => {
            boxed(6.2, 8.6, 11.8, 14.0, 1.2);
            line(&[(9.0, 14.0), (9.0, 16.6)]);
            line(&[(7.7, 8.6), (7.7, 3.4), (9.0, 1.6), (10.3, 3.4), (10.3, 8.6)]);
            line(&[(7.7, 5.6), (10.3, 5.6)]);
        }
        "System" => {
            boxed(1.8, 3.0, 16.2, 12.0, 1.4);
            line(&[(9.0, 12.0), (9.0, 15.4)]);
            line(&[(5.8, 15.4), (12.2, 15.4)]);
        }
        "Samples" => {
            for (x, half) in [(2.6, 1.6), (5.8, 4.4), (9.0, 6.6), (12.2, 3.6), (15.4, 1.8)] {
                line(&[(x, 9.0 - half), (x, 9.0 + half)]);
            }
        }
        "Headphones" => {
            arc(9.0, 9.4, 6.8, 180.0, 360.0);
            boxed(1.8, 9.6, 5.0, 15.2, 1.2);
            boxed(13.0, 9.6, 16.2, 15.2, 1.2);
        }
        "BroadcastMix" | "StreamMix2" => {
            dot(9.0, 9.0, 1.7);
            for r in [4.2, 7.0] {
                arc(9.0, 9.0, r, -48.0, 48.0);
                arc(9.0, 9.0, r, 132.0, 228.0);
            }
        }
        "Sampler" => {
            for (x, y) in [(2.2, 2.2), (10.2, 2.2), (2.2, 10.2)] {
                boxed(x, y, x + 5.6, y + 5.6, 1.4);
            }
            let r = Rect::from_min_max(at(10.2, 10.2), at(15.8, 15.8));
            painter.rect_filled(r.expand(0.75 * s), 1.6 * s, color);
        }
        // Line Out: a loudspeaker.
        _ => {
            boxed(4.0, 1.8, 14.0, 16.2, 1.8);
            dot(9.0, 5.2, 1.1);
            painter.circle_stroke(at(9.0, 11.0), 2.9 * s, stroke);
        }
    }
}
