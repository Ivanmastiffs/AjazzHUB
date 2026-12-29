//! The quick actions: a small window at the pointer, over everything, that
//! leaves the program in front where it is.

use super::act::Job;
use super::model::{Action, PANEL};
use super::worker::{Worker, pointer};
use crate::devices::elgato::stream_deck::pc;
use crate::theme::palette;
use eframe::egui::{self, Align2, FontId, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use i18n::tr;
use std::time::Duration;

const CELL: Vec2 = vec2(116.0, 66.0);
const GAP: f32 = 8.0;

#[derive(Default)]
pub struct Panel {
    /// Told Windows not to bring it in front.
    behind: bool,
    /// The button of the mouse was up since it opened.
    ready: bool,
}

/// The place in the panel of each cell of the 3×3 grid; none in the middle.
pub fn place(cell: usize) -> Option<usize> {
    match cell {
        4 => None,
        c if c < 4 => Some(c),
        c => Some(c - 1),
    }
}

impl Panel {
    pub fn show(&mut self, ctx: &egui::Context, worker: &Worker) {
        let (at, actions) = {
            let state = worker.shared.lock();
            let Some(at) = state.panel else {
                *self = Self::default();
                return;
            };
            (at, state.config.panel.clone())
        };
        let size = CELL * 3.0 + Vec2::splat(GAP * 4.0);
        let scale = ctx.pixels_per_point();
        let at = pos2(at[0] as f32, at[1] as f32) / scale;
        let title = tr("Azioni rapide di Cygnus", "Cygnus quick actions");
        let window = egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size(size)
            .with_position(at - size / 2.0)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_always_on_top();
        let mut done: Option<Option<Action>> = None;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("mx-panel"),
            window,
            |ui, _| {
                let p = palette(ui);
                let all = ui.max_rect();
                ui.painter().rect(
                    all,
                    0.0,
                    p.canvas,
                    Stroke::new(1.0, p.border),
                    StrokeKind::Inside,
                );
                for cell in 0..=PANEL {
                    let step =
                        vec2((cell % 3) as f32, (cell / 3) as f32) * (CELL + Vec2::splat(GAP));
                    let rect = Rect::from_min_size(all.min + Vec2::splat(GAP) + step, CELL);
                    let action = place(cell).and_then(|i| actions.get(i));
                    let empty = action.is_some_and(|a| *a == Action::Nothing);
                    if empty {
                        continue;
                    }
                    let words = action.map_or_else(|| "×".to_owned(), Action::summary);
                    let id = ui.scope_id().with(("quick", cell));
                    let response = ui.interact(rect, id, Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, words.as_str())
                    });
                    let fill = if response.hovered() {
                        p.accent_soft
                    } else {
                        p.surface
                    };
                    ui.painter().rect_filled(rect, 10.0, fill);
                    let ink = if action.is_some() {
                        p.text
                    } else {
                        p.text_muted
                    };
                    let font = FontId::proportional(if action.is_some() { 13.0 } else { 20.0 });
                    let mut job = egui::text::LayoutJob::simple(words, font, ink, CELL.x - 14.0);
                    job.halign = egui::Align::Center;
                    job.wrap.max_rows = 3;
                    let galley = ui.painter().layout_job(job);
                    let at = Align2::CENTER_CENTER.anchor_size(rect.center(), galley.size());
                    let at = pos2(rect.center().x, at.top());
                    ui.painter().galley(at, galley, ink);
                    if response.clicked() {
                        done = Some(action.cloned());
                    }
                }
                if ui.input(|i| i.viewport().close_requested()) {
                    done = Some(None);
                }
            },
        );
        if !self.behind {
            self.behind = pc::never_in_front(title);
        }
        // A click elsewhere closes it.
        let clicking = pc::is_down(0x01) || pc::is_down(0x02);
        self.ready |= !clicking;
        let away = pointer().is_some_and(|[x, y]| {
            let whole = Rect::from_center_size(at, size).expand(6.0);
            !whole.contains(pos2(x as f32, y as f32) / scale)
        });
        if done.is_none() && self.ready && clicking && away {
            done = Some(None);
        }
        if let Some(action) = done {
            worker.shared.lock().panel = None;
            if let Some(action) = action {
                let _ = worker.jobs.send(Job::Once(action));
            }
        }
        ctx.request_repaint_after(Duration::from_millis(30));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_a_cell() {
        let places: Vec<usize> = (0..=PANEL).filter_map(place).collect();
        assert_eq!(places, (0..PANEL).collect::<Vec<_>>());
    }
}
