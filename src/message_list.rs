//! Resident-window renderer adapted from mjgil/egui-infinite-scroll 91ff042.
//! Unfetched history never contributes estimated pixel space.
use crate::{message, message::RenderHooks, traits::MessageView};
use eframe::egui::{self, Rect, pos2, vec2};
use std::{
    collections::{HashMap, VecDeque},
    hash::{Hash, Hasher},
    ops::Range,
};
use tmc::MarkdownCache;
mod geometry;
#[cfg(test)]
mod geometry_tests;
mod paging;
mod scrollbar;
use geometry::{Geometry, Row};
pub use paging::{CAP, INITIAL, PAGE, bounded_range, latest_range, tail_range};
use paging::{next_range, target_range};

const SCROLLBAR_WIDTH: f32 = 12.0;

#[derive(Default)]
struct Layout {
    signature: Option<u64>,
    height: f32,
    markdown: MarkdownCache,
    transcript: message::TranscriptCache,
}
#[derive(Clone, Copy)]
struct Seek {
    index: usize,
    within: f32,
    scrollbar_fraction: f32,
}
struct View {
    geometry: Geometry,
    layouts: HashMap<u64, Layout>,
    offset: f32,
    viewport: f32,
    range: Range<usize>,
    total: usize,
    seek: Option<Seek>,
    scrollbar: scrollbar::Scrollbar,
    fresh: bool,
}
impl Default for View {
    fn default() -> Self {
        Self {
            geometry: Geometry::new(vec![], 0.0),
            layouts: HashMap::new(),
            offset: 0.0,
            viewport: 0.0,
            range: 0..0,
            total: 0,
            seek: None,
            scrollbar: Default::default(),
            fresh: true,
        }
    }
}
#[derive(Default)]
pub struct Views {
    views: HashMap<(String, String), View>,
    order: VecDeque<(String, String)>,
}
impl Views {
    pub fn saved_range(&self, provider: &str, id: &str) -> Option<Range<usize>> {
        self.views
            .get(&(provider.into(), id.into()))
            .map(|view| view.range.clone())
            .filter(|r| !r.is_empty())
    }
    pub fn anchor_index(&self, provider: &str, id: &str) -> Option<usize> {
        let view = self.views.get(&(provider.into(), id.into()))?;
        view.geometry
            .anchor(view.offset)
            .map(|a| (a.id as usize).min(view.range.end.saturating_sub(1)))
    }
    /// A page is usable when it covers the current demand or the saved anchor.
    pub fn page_covers_view(
        &self,
        provider: &str,
        id: &str,
        loaded: Range<usize>,
        total: usize,
        wanted: Option<&Range<usize>>,
    ) -> bool {
        wanted.map_or_else(
            || {
                self.anchor_index(provider, id)
                    .is_none_or(|index| index >= total || loaded.contains(&index))
            },
            |range| loaded.start <= range.start.min(total) && loaded.end >= range.end.min(total),
        )
    }

    fn get(&mut self, key: (String, String)) -> &mut View {
        self.order.retain(|k| *k != key);
        self.order.push_back(key.clone());
        while self.order.len() > 10 {
            self.views.remove(&self.order.pop_front().unwrap());
        }
        self.views.entry(key).or_default()
    }
}
fn signature(
    message: &dyn MessageView,
    previous: Option<&dyn MessageView>,
    width: f32,
    live: bool,
    ui: &egui::Ui,
) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    message.content().hash(&mut hash);
    message.is_user().hash(&mut hash);
    message.timestamp().hash(&mut hash);
    message.command().hash(&mut hash);
    message.retrieved_memory().hash(&mut hash);
    previous.and_then(|m| m.retrieved_memory()).hash(&mut hash);
    width.to_bits().hash(&mut hash);
    live.hash(&mut hash);
    for style in [
        egui::TextStyle::Body,
        egui::TextStyle::Monospace,
        egui::TextStyle::Button,
        egui::TextStyle::Small,
        egui::TextStyle::Heading,
    ] {
        ui.text_style_height(&style).to_bits().hash(&mut hash);
    }
    ui.ctx().pixels_per_point().to_bits().hash(&mut hash);
    ui.visuals().dark_mode.hash(&mut hash);
    hash.finish()
}
fn position(view: &View, total: usize) -> (f32, f32) {
    let logical = |offset| {
        view.geometry.anchor(offset).map_or(0.0, |a| {
            let row = view.geometry.rows.iter().find(|r| r.id == a.id).unwrap();
            (a.id as f32 + (a.within / row.height).clamp(0.0, 1.0)).min(total as f32)
        })
    };
    let start = logical(view.offset);
    let span = (logical(view.offset + view.viewport) - start).max(1.0);
    let at_end =
        view.range.end == total && view.offset >= view.geometry.max_offset(view.viewport) - 1.0;
    (
        if at_end {
            1.0
        } else {
            (start / (total as f32 - span).max(1.0)).clamp(0.0, 1.0)
        },
        span,
    )
}

/// A borrowed message used to adapt a host's storage type without cloning its contents.
pub struct MessageData<'a> {
    pub content: &'a str,
    pub is_user: bool,
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub command: Option<&'a str>,
    pub retrieved_memory: Option<&'a str>,
}

impl MessageData<'_> {
    fn from_view(message: &impl MessageView) -> MessageData<'_> {
        MessageData {
            content: message.content(),
            is_user: message.is_user(),
            timestamp: message.timestamp(),
            command: message.command(),
            retrieved_memory: message.retrieved_memory(),
        }
    }
}

impl MessageView for MessageData<'_> {
    fn content(&self) -> &str {
        self.content
    }
    fn is_user(&self) -> bool {
        self.is_user
    }
    fn timestamp(&self) -> chrono::DateTime<chrono::Utc> {
        self.timestamp
    }
    fn command(&self) -> Option<&str> {
        self.command
    }
    fn retrieved_memory(&self) -> Option<&str> {
        self.retrieved_memory
    }
}

/// Borrowed messages and the location of those messages in a conversation.
pub struct Conversation<'a, M> {
    pub provider: &'a str,
    pub id: &'a str,
    pub messages: &'a [M],
    pub message_view: fn(&M) -> MessageData<'_>,
    pub start: usize,
    pub total: usize,
    pub paged: bool,
    pub processing: bool,
}

#[derive(Default)]
pub struct ViewOptions {
    pub reset_measurements: bool,
    pub scroll_override: Option<f32>,
    pub capture: bool,
    pub hooks: RenderHooks,
}

pub struct PageRender {
    pub wanted: Option<Range<usize>>,
    pub offset: f32,
    pub at_bottom: bool,
    pub row_width: f32,
    pub row_heights: Vec<f32>,
    pub range: Range<usize>,
    pub snapshot: Option<MessageAreaSnapshot>,
}

/// Render a resident page and return the next range the host should fetch.
pub fn render_page<M>(
    ui: &mut egui::Ui,
    views: &mut Views,
    conversation: Conversation<'_, M>,
    options: ViewOptions,
    copy_feedback: &mut HashMap<i64, std::time::Instant>,
) -> Option<PageRender> {
    let Conversation {
        provider,
        id,
        messages,
        message_view,
        start,
        total,
        paged,
        processing,
    } = conversation;
    let height = (ui.available_height() - 80.0).max(1.0);
    let width = ui.available_width();
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::new("chat-screen-size"), vec2(width, height)));
    if messages.is_empty() && total > 0 {
        // A loading window has no rows and must preserve the saved anchor.
        render_empty_message_area(ui, id);
        return None;
    }
    let view = views.get((provider.into(), id.into()));
    let was_at_window_bottom = view.offset >= view.geometry.max_offset(view.viewport) - 1.0;
    let was_following_tail = view.range.end == view.total && was_at_window_bottom;
    let mut range = if paged {
        let end = start.saturating_add(messages.len());
        let tail = tail_range(start, total);
        // A live row can extend a full saved window. Keep the tail when the
        // reader's anchor survives the shift, otherwise keep the old window.
        if end == total
            && view
                .geometry
                .anchor(view.offset)
                .is_none_or(|anchor| anchor.id >= tail.start as u64)
        {
            tail
        } else {
            bounded_range(start..end, total)
        }
    } else if view.range.is_empty() || view.range.start >= total {
        latest_range(total)
    } else if view.range.end >= total.saturating_sub(1) && was_at_window_bottom {
        tail_range(view.range.start, total)
    } else {
        bounded_range(view.range.clone(), total)
    };
    let held = ui.input(|i| i.pointer.any_down());
    let gap = ui.text_style_height(&egui::TextStyle::Body) * 2.0;
    let fully_loaded = range.start == 0 && range.end == total;
    let (fraction, span) = if fully_loaded {
        // When all rows are measured, a thumb position has one stable pixel
        // meaning. Recomputing a visible message span while dragging feeds
        // varying row heights back into the target and can reverse scrolling.
        let maximum = view.geometry.max_offset(height);
        (
            if maximum > 0.0 {
                (view.offset / maximum).clamp(0.0, 1.0)
            } else {
                0.0
            },
            0.0,
        )
    } else {
        position(view, total)
    };
    let visible_fraction = if fully_loaded {
        height / view.geometry.total().max(height)
    } else {
        // Unloaded rows have no speculative pixel height.
        0.0
    };
    let track = Rect::from_min_size(
        pos2(
            ui.cursor().left() + width - SCROLLBAR_WIDTH,
            ui.cursor().top(),
        ),
        vec2(SCROLLBAR_WIDTH, height),
    );
    // A requested page may arrive several frames after the pointer is released.
    // Keep the thumb at the destination until the new geometry is on screen.
    let shown_fraction = view.seek.map_or(fraction, |seek| seek.scrollbar_fraction);
    let target = view
        .scrollbar
        .show(ui, track, shown_fraction, visible_fraction)
        .or_else(|| {
            if ui.ctx().wants_keyboard_input() {
                return None;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Home)) {
                Some(0.0)
            } else if ui.input(|i| i.key_pressed(egui::Key::End)) {
                Some(1.0)
            } else {
                None
            }
        });
    let mut pixel_target = None;
    if let Some(fraction) = target {
        if fully_loaded {
            pixel_target = Some(fraction);
            view.seek = None;
        } else {
            let target = if fraction >= 1.0 {
                total.saturating_sub(1) as f32
            } else {
                fraction * (total as f32 - span).max(0.0)
            };
            view.seek = Some(Seek {
                index: (target.floor() as usize).min(total.saturating_sub(1)),
                within: if fraction >= 1.0 { 1.0 } else { target.fract() },
                scrollbar_fraction: fraction,
            });
        }
    }
    let mut demand = view.seek.map(|seek| target_range(seek.index, total));
    if !paged {
        if let Some(wanted) = demand.take() {
            range = wanted;
        }
    }
    if options.reset_measurements {
        view.layouts.clear();
    }
    view.layouts
        .retain(|index, _| range.contains(&(*index as usize)) || *index == total as u64);
    let row_width = width.max(1.0);
    let mut rows = Vec::new();
    for index in range.clone() {
        let local = index - start;
        let message = message_view(&messages[local]);
        let previous = local
            .checked_sub(1)
            .and_then(|p| messages.get(p))
            .map(message_view);
        let live = processing && index + 1 == total;
        let key = egui::Id::new((
            &id,
            index,
            message.timestamp().timestamp_micros(),
            row_width.to_bits(),
            ui.text_style_height(&egui::TextStyle::Body).to_bits(),
            ui.ctx().pixels_per_point().to_bits(),
            ui.visuals().dark_mode,
        ));
        let previous = previous.as_ref().map(|message| message as &dyn MessageView);
        let signature = signature(&message, previous, row_width, live, ui);
        let layout = view.layouts.entry(index as u64).or_default();
        if !processing {
            if was_following_tail {
                if layout.transcript.collapse_preserved_expansion(key) {
                    layout.signature = None;
                }
            } else {
                // Preserve a reader's position only until they return to the
                // tail. A manual header toggle owns its expansion afterward.
                layout.transcript.preserve_live_expansion(key);
            }
        }
        if layout.signature != Some(signature) {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(row_width, f32::MAX / 4.0));
            let mut measure = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("measure", key))
                    .max_rect(rect)
                    .invisible(),
            );
            measure.set_clip_rect(rect);
            let rendered = message::render_message_in_viewport(
                &mut measure,
                &message,
                previous,
                &mut layout.markdown,
                copy_feedback,
                &mut layout.transcript,
                key,
                live,
                &options.hooks,
            );
            layout.height = rendered.rect.height().max(1.0);
            layout.signature = Some(signature);
        }
        rows.push(Row {
            id: index as u64,
            height: layout.height,
        });
    }
    if processing && range.end == total {
        let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(row_width, 10000.0));
        let mut measure = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("measure-spinner")
                .max_rect(rect)
                .invisible(),
        );
        message::render_processing_indicator(&mut measure);
        rows.push(Row {
            id: total as u64,
            height: measure.min_rect().height().max(1.0),
        });
    }
    let geometry = Geometry::new(rows, gap);
    // Reaching the final page is not the same as having followed the actual
    // conversation tail. Preserve the anchor when paging into that last window.
    let following = view.fresh || (view.range.end == view.total && range.end == total);
    let mut correction = if view.fresh {
        Some(geometry.max_offset(height))
    } else if view.geometry.rows != geometry.rows || view.viewport != height {
        Some(
            view.geometry
                .reconcile(&geometry, view.offset, view.viewport, height, following),
        )
    } else {
        None
    };
    if let Some(fraction) = pixel_target {
        correction = Some(fraction * geometry.max_offset(height));
    }
    if let Some(Seek {
        index: target,
        within,
        ..
    }) = view
        .seek
        .filter(|seek| range.contains(&seek.index) || total == 0)
    {
        correction = Some(if target + 1 >= total && within >= 1.0 {
            geometry.max_offset(height)
        } else {
            geometry
                .rows
                .iter()
                .position(|r| r.id == target as u64)
                .map_or(0.0, |i| geometry.top(i) + within * geometry.rows[i].height)
                .clamp(0.0, geometry.max_offset(height))
        });
        view.seek = None;
        demand = None;
    }
    if let Some(offset) = options.scroll_override {
        correction = Some(offset.clamp(0.0, geometry.max_offset(height)));
    }
    if !ui.ctx().wants_keyboard_input() {
        if ui.input(|i| i.key_pressed(egui::Key::PageUp)) {
            correction = Some((view.offset - height * 0.8).max(0.0));
        }
        if ui.input(|i| i.key_pressed(egui::Key::PageDown)) {
            correction = Some((view.offset + height * 0.8).min(geometry.max_offset(height)));
        }
    }
    view.geometry = geometry;
    view.range = range.clone();
    view.total = total;
    view.fresh = false;
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("standard-infinite", &id))
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .max_height(height)
        .animated(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(y) = correction {
        area = area.vertical_scroll_offset(y);
    }
    let mut viewport = Rect::NOTHING;
    let mut rendered_rows = HashMap::new();
    let mut visible = 0..0;
    let awaiting_seek = view.seek.is_some();
    let output = area.show_viewport(ui, |ui, vp| {
        viewport = vp;
        ui.set_min_size(vec2(width, view.geometry.total()));
        if awaiting_seek {
            // Preserve the resident geometry and scroll state, but don't paint
            // the previous page under the thumb's newly requested position.
            return;
        }
        let origin = ui.min_rect().min;
        visible = view.geometry.visible(vp.top(), vp.height(), 200.0);
        for i in visible.clone() {
            let row = &view.geometry.rows[i];
            let rect = Rect::from_min_size(
                pos2(origin.x, origin.y + view.geometry.top(i)),
                vec2(row_width, f32::MAX / 4.0),
            );
            let mut child =
                ui.new_child(egui::UiBuilder::new().id_salt((&id, row.id)).max_rect(rect));
            child.set_clip_rect(ui.clip_rect());
            if row.id == total as u64 {
                message::render_processing_indicator(&mut child);
                continue;
            }
            let index = row.id as usize;
            let local = index - start;
            let msg = message_view(&messages[local]);
            let previous = local
                .checked_sub(1)
                .and_then(|p| messages.get(p))
                .map(message_view);
            let key = egui::Id::new((
                &id,
                index,
                msg.timestamp().timestamp_micros(),
                row_width.to_bits(),
                ui.text_style_height(&egui::TextStyle::Body).to_bits(),
                ui.ctx().pixels_per_point().to_bits(),
                ui.visuals().dark_mode,
            ));
            let previous = previous.as_ref().map(|message| message as &dyn MessageView);
            let layout = view.layouts.get_mut(&row.id).unwrap();
            let painted = message::render_message_in_viewport(
                &mut child,
                &msg,
                previous,
                &mut layout.markdown,
                copy_feedback,
                &mut layout.transcript,
                key,
                processing && index + 1 == total,
                &options.hooks,
            );
            ui.painter().hline(
                origin.x..=origin.x + width,
                painted.rect.bottom(),
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
            if (painted.rect.height() - layout.height).abs() > 0.1 {
                layout.signature = None;
                ui.ctx()
                    .request_discard("remeasure changed message widgets before presentation");
            }
            rendered_rows.insert(index, painted.rect);
        }
    });
    if awaiting_seek {
        let mut loading_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("pending-scroll-page")
                .max_rect(output.inner_rect)
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        loading_ui.set_clip_rect(ui.clip_rect().intersect(output.inner_rect));
        loading_ui.add_space(12.0);
        loading_ui.spinner();
        loading_ui.label("Loading messages…");
    }
    view.scrollbar.paint(ui);
    view.offset = output.state.offset.y;
    view.viewport = output.inner_rect.height();
    let at_bottom =
        range.end == total && view.offset >= view.geometry.max_offset(view.viewport) - 1.0;
    // Protect measured visible rows. Applying the replacement restores the
    // scroll anchor through Geometry::reconcile above.
    if demand.is_none() && !held && !range.is_empty() {
        let threshold = height * 1.5;
        let visible = view.geometry.visible(view.offset, view.viewport, 0.0);
        let mut protected = range.start + visible.start.min(range.len())
            ..range.start + visible.end.min(range.len());
        if let Some(anchor) = view.geometry.anchor(view.offset) {
            let index = (anchor.id as usize).min(range.end - 1);
            protected.start = protected.start.min(index);
            protected.end = protected.end.max(index + 1);
        }
        demand = next_range(
            &range,
            total,
            protected,
            view.offset < threshold,
            view.geometry.max_offset(height) - view.offset < threshold,
        );
    }
    let wanted = if paged {
        demand
    } else {
        if let Some(range) = demand {
            view.range = range;
            ui.ctx().request_repaint();
        }
        None
    };
    let snapshot = options.capture.then(|| {
        let message_rows = range
            .clone()
            .enumerate()
            .map(|(i, index)| {
                let msg = message_view(&messages[index - start]);
                let rect = rendered_rows.get(&index).copied();
                MessageRowSnapshot {
                    index,
                    is_user: msg.is_user(),
                    timestamp_ms: msg.timestamp().timestamp_millis(),
                    content_len: msg.content().len(),
                    rendered: rect.is_some(),
                    message_rect: rect,
                    command_rect: None,
                    has_command: msg.command().is_some(),
                    content_preview: Some(msg.content().chars().take(96).collect()),
                    command_preview: msg.command().map(|s| s.chars().take(96).collect()),
                    raw_height: view.geometry.rows[i].height,
                    height: view.geometry.rows[i].height,
                    top: view.geometry.top(i),
                    bottom: view.geometry.top(i) + view.geometry.rows[i].height,
                }
            })
            .collect();
        let right = rendered_rows
            .values()
            .map(|r| r.right())
            .fold(output.inner_rect.left(), f32::max);
        MessageAreaSnapshot {
            available_width: width,
            available_height: height,
            scroll_inner_rect: output.inner_rect,
            scroll_content_size: output.content_size,
            viewport_rect: viewport,
            message_count: total,
            row_heights_width: row_width,
            row_total_height: view.geometry.total(),
            visible_range: (
                range.start + visible.start.min(range.len()),
                range.start + visible.end.min(range.len()),
            ),
            message_group_min_width: row_width,
            claude_content_width_max: row_width,
            message_rows,
            max_rendered_right: right,
            max_rendered_overflow: (right - output.inner_rect.right()).max(0.0),
        }
    });
    Some(PageRender {
        wanted,
        offset: view.offset,
        at_bottom,
        row_width,
        row_heights: view.geometry.rows.iter().map(|row| row.height).collect(),
        range,
        snapshot,
    })
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    #[test]
    fn layout_lru_retains_only_ten_conversations() {
        let mut views = Views::default();
        for i in 0..10 {
            views.get(("codex".into(), i.to_string())).range = 0..48;
        }
        views.get(("codex".into(), "0".into()));
        views.get(("codex".into(), "10".into()));
        assert_eq!(views.views.len(), 10);
        assert!(views.saved_range("codex", "0").is_some());
        assert!(views.saved_range("codex", "1").is_none());
    }
}

#[derive(Clone)]
pub struct MessageAreaSnapshot {
    pub available_width: f32,
    pub available_height: f32,
    pub scroll_inner_rect: egui::Rect,
    pub scroll_content_size: egui::Vec2,
    pub viewport_rect: egui::Rect,
    pub message_count: usize,
    pub row_heights_width: f32,
    pub row_total_height: f32,
    pub visible_range: (usize, usize),
    pub message_group_min_width: f32,
    pub claude_content_width_max: f32,
    pub message_rows: Vec<MessageRowSnapshot>,
    pub max_rendered_right: f32,
    pub max_rendered_overflow: f32,
}

#[derive(Clone)]
pub struct MessageRowSnapshot {
    pub index: usize,
    pub is_user: bool,
    pub timestamp_ms: i64,
    pub content_len: usize,
    pub rendered: bool,
    pub message_rect: Option<egui::Rect>,
    pub command_rect: Option<egui::Rect>,
    pub has_command: bool,
    pub content_preview: Option<String>,
    pub command_preview: Option<String>,
    pub raw_height: f32,
    pub height: f32,
    pub top: f32,
    pub bottom: f32,
}

pub struct MessageListState {
    pub row_heights: Vec<f32>,
    pub scroll_offset: f32,
    pub scroll_offset_session_id: Option<String>,
    pub scroll_offset_override: Option<f32>,
    pub height_cache_scan: bool,
    views: Views,
}

impl MessageListState {
    pub fn new() -> Self {
        Self {
            row_heights: Vec::new(),
            scroll_offset: 0.0,
            scroll_offset_session_id: None,
            scroll_offset_override: None,
            height_cache_scan: false,
            views: Views::default(),
        }
    }
}

impl Default for MessageListState {
    fn default() -> Self {
        Self::new()
    }
}

/// Render a fully available conversation through the same pager.
pub fn render_message_area(
    ui: &mut egui::Ui,
    session: &std::sync::Arc<dyn crate::SessionView>,
    processing: &dyn crate::ProcessingState,
    _markdown_cache: &mut MarkdownCache,
    copy: &mut message::CopyFeedback,
    state: &mut MessageListState,
) {
    let messages = session.messages();
    if state.scroll_offset_session_id.as_deref() != Some(session.id()) {
        state.row_heights.clear();
        state.scroll_offset_session_id = Some(session.id().to_owned());
    }
    state.row_heights.resize(messages.len(), 140.0);
    let options = ViewOptions {
        reset_measurements: std::mem::take(&mut state.height_cache_scan),
        scroll_override: state.scroll_offset_override.take(),
        ..ViewOptions::default()
    };
    if let Some(page) = render_page(
        ui,
        &mut state.views,
        Conversation {
            provider: "",
            id: session.id(),
            messages: &messages,
            message_view: MessageData::from_view,
            start: 0,
            total: messages.len(),
            paged: messages.len() <= CAP,
            processing: processing.is_processing(),
        },
        options,
        &mut copy.feedback,
    ) {
        state.scroll_offset = page.offset;
        let measured = &page.row_heights[..page.range.len()];
        state.row_heights[page.range].copy_from_slice(measured);
    }
}

pub fn render_empty_message_area(ui: &mut egui::Ui, session_id: &str) {
    egui::ScrollArea::vertical()
        .id_salt(session_id)
        .auto_shrink([false, false])
        .max_height((ui.available_height() - 80.0).max(1.0))
        .show(ui, |_| {});
}
