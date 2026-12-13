//! Floating scrollbar for measured pixels or global resident-window navigation.
use egui::{Rect, Sense, Ui, pos2};

#[derive(Default)]
pub struct Scrollbar {
    grab: Option<f32>,
    target: Option<f32>,
    paint: Vec<egui::Shape>,
    thumb: Option<(Rect, f32)>,
}

impl Scrollbar {
    /// Returns a new absolute fraction only when the user changes the target.
    /// Holding still never re-seeks when paging changes resident geometry.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        track: Rect,
        fraction: f32,
        visible_fraction: f32,
    ) -> Option<f32> {
        if visible_fraction >= 1.0 {
            self.grab = None;
            self.target = None;
            self.thumb = None;
            self.paint.clear();
            return None;
        }
        let thumb_height = (track.height() * visible_fraction)
            .max(18.0)
            .min(track.height());
        let travel = (track.height() - thumb_height).max(1.0);
        let top = track.top() + fraction.clamp(0.0, 1.0) * travel;
        let response = ui.interact(
            track,
            ui.id().with("global-scrollbar"),
            // Track drags explicitly below. An egui drag target underneath a
            // click-only Copy button can otherwise steal that button's press.
            Sense::click(),
        );
        let mut changed = None;
        let down = response.is_pointer_button_down_on()
            || (self.grab.is_some() && ui.input(|i| i.pointer.primary_down()));
        // A final move and release can arrive in a single egui frame. Apply
        // that endpoint before releasing capture, even outside the track.
        let released = self.grab.is_some() && ui.input(|i| i.pointer.any_released());
        if down || released || response.drag_stopped() || response.clicked() {
            if let Some(pointer) = ui
                .input(|i| i.pointer.interact_pos())
                .or_else(|| response.interact_pointer_pos())
            {
                if self.grab.is_none() {
                    let on_thumb = pointer.y >= top && pointer.y <= top + thumb_height;
                    self.grab = Some(if on_thumb {
                        pointer.y - top
                    } else {
                        thumb_height / 2.0
                    });
                    self.target = on_thumb.then_some(fraction);
                }
                let target =
                    ((pointer.y - track.top() - self.grab.unwrap()) / travel).clamp(0.0, 1.0);
                if self
                    .target
                    .is_none_or(|old| (old - target).abs() > 0.000001)
                {
                    self.target = Some(target);
                    changed = Some(target);
                }
            }
        }
        let shown = self.target.unwrap_or(fraction);
        if !down {
            self.grab = None;
            self.target = None;
        }
        let y = track.top() + shown.clamp(0.0, 1.0) * travel;
        self.thumb = Some((
            Rect::from_min_max(pos2(track.left(), y), pos2(track.right(), y + thumb_height)),
            shown,
        ));
        // Animate only the painted width. The hit area and item coordinates
        // stay fixed, including while dragging outside the scrollbar.
        let interacting = ui.rect_contains_pointer(track) || down || self.grab.is_some();
        let expansion = ui
            .ctx()
            .animate_bool_responsive(response.id.with("bar-hover"), interacting);
        let style = ui.spacing().scroll;
        let width =
            egui::lerp(style.floating_width..=style.bar_width, expansion).clamp(1.0, track.width());
        let right = track.right() - style.bar_outer_margin;
        let bar = Rect::from_min_max(
            pos2(right - width, track.top()),
            pos2(right, track.bottom()),
        );
        let visuals = if down {
            &ui.visuals().widgets.active
        } else if interacting {
            &ui.visuals().widgets.hovered
        } else {
            &ui.visuals().widgets.inactive
        };
        self.paint.clear();
        self.paint.push(egui::Shape::rect_filled(
            bar,
            visuals.rounding,
            ui.visuals().extreme_bg_color.gamma_multiply(egui::lerp(
                style.dormant_background_opacity..=style.interact_background_opacity,
                expansion,
            )),
        ));
        self.paint.push(egui::Shape::rect_filled(
            Rect::from_min_max(pos2(bar.left(), y), pos2(bar.right(), y + thumb_height)),
            visuals.rounding,
            if style.foreground_color {
                visuals.fg_stroke.color
            } else {
                visuals.bg_fill
            },
        ));
        changed
    }

    /// Float above the full-width message widgets without changing their
    /// padding or reordering pointer handling relative to their controls.
    pub fn paint(&mut self, ui: &Ui) {
        // Only the thumb gets drag priority, registered above message
        // controls. The remaining track is click-only beneath those controls.
        if let Some((rect, fraction)) = self.thumb.take() {
            let response = ui.interact(
                rect,
                ui.id().with("global-scrollbar-thumb"),
                Sense::click_and_drag(),
            );
            if self.grab.is_none() && response.is_pointer_button_down_on() {
                if let Some(origin) =
                    ui.input(|i| i.pointer.press_origin().or(i.pointer.interact_pos()))
                {
                    self.grab = Some((origin.y - rect.top()).clamp(0.0, rect.height()));
                    self.target = Some(fraction);
                }
            }
        }
        ui.painter().extend(self.paint.drain(..));
    }
}
