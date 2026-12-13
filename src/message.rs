//! Message rendering UI components
//!
//! This module handles rendering individual chat messages, including
//! markdown formatting for assistant responses and copy functionality.

use eframe::egui;
use std::collections::HashMap;
use std::time::Instant;

use crate::traits::MessageView;
use crate::transcript_summary::split_standard_transcript_and_markdown;
use tmc::{MarkdownCache, MarkdownFence, MarkdownRenderOptions};

/// Optional host hooks for runtime normalization and diagnostics.
#[derive(Clone, Copy, Default)]
pub struct RenderHooks {
    pub repair_transcript: Option<fn(&str) -> Option<String>>,
    pub trace_message: Option<fn(&dyn MessageView, bool)>,
    pub record_markdown_timing: Option<fn(&str, &str, f32, std::time::Duration)>,
}

const CHAT_MARKDOWN_OPTIONS: MarkdownRenderOptions<'static> = MarkdownRenderOptions {
    default_code_language: Some("sh"),
    code_language_overrides: &[("text", "sh"), ("txt", "sh")],
};

fn render_markdown(ui: &mut egui::Ui, cache: &mut MarkdownCache, content: &str, id_salt: &str) {
    tmc::render_markdown_with_options(ui, cache, content, id_salt, &CHAT_MARKDOWN_OPTIONS);
}

pub struct CopyFeedback {
    pub feedback: HashMap<i64, Instant>,
}

impl CopyFeedback {
    pub fn new() -> Self {
        Self {
            feedback: HashMap::new(),
        }
    }

    pub fn get_and_cleanup(&mut self, msg_id: i64) -> bool {
        match self.feedback.get(&msg_id) {
            Some(t) if t.elapsed().as_secs_f32() < 2.0 => true,
            Some(_) => {
                self.feedback.remove(&msg_id);
                false
            }
            None => false,
        }
    }

    pub fn set(&mut self, msg_id: i64) {
        self.feedback.insert(msg_id, Instant::now());
    }
}

impl Default for CopyFeedback {
    fn default() -> Self {
        Self::new()
    }
}

/// Render one message using the same transcript renderer as the paged view.
pub fn render_message(
    ui: &mut egui::Ui,
    message: &std::sync::Arc<dyn MessageView>,
    markdown: &mut MarkdownCache,
    copy: &mut CopyFeedback,
) -> egui::Rect {
    let key = ui
        .next_auto_id()
        .with(message.timestamp().timestamp_micros());
    render_message_in_viewport(
        ui,
        message.as_ref(),
        None,
        markdown,
        &mut copy.feedback,
        &mut TranscriptCache::default(),
        key,
        false,
        &RenderHooks::default(),
    )
    .rect
}

mod stream_text;
use stream_text::{
    base_markdown_content, clean_terminal_content, normalized_markdown_content,
    sanitized_stream_markdown_content, should_render_as_plaintext_stream,
    split_transcript_and_markdown,
};

pub(crate) mod transcript;
pub(crate) use transcript::TranscriptCache;

pub(crate) struct RenderedMessage {
    pub(crate) rect: egui::Rect,
}

#[cfg(any(test, feature = "test-support"))]
pub const MULTILINE_TOOL_TRANSCRIPT_FIXTURE: &str =
    include_str!("../tests/fixtures/multiline_installer_transcript.md");

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    pub static TEST_RENDER_INPUTS: std::cell::RefCell<Option<Vec<(String, bool)>>> = const { std::cell::RefCell::new(None) };
    pub static TEST_CONTENT_BYTES_LAID_OUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static TEST_MESSAGE_RENDER_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Render a single chat message.
///
/// The message group fills the available width.  Markdown content inside
/// Assistant responses are rendered through `render_markdown`, which uses a
/// hard-clipping child UI so code blocks / tables can never push the
/// layout wider.
pub(crate) fn render_message_in_viewport(
    ui: &mut egui::Ui,
    message: &dyn MessageView,
    previous_message: Option<&dyn MessageView>,
    markdown_cache: &mut MarkdownCache,
    copy_feedback: &mut HashMap<i64, Instant>,
    transcripts: &mut TranscriptCache,
    key: egui::Id,
    live: bool,
    hooks: &RenderHooks,
) -> RenderedMessage {
    if let Some(trace) = hooks.trace_message.filter(|_| ui.is_visible()) {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        message.content().hash(&mut hash);
        live.hash(&mut hash);
        let signature = hash.finish();
        let changed = ui.ctx().data_mut(|data| {
            let id = key.with("renderer-input-trace");
            let changed = data.get_temp::<u64>(id) != Some(signature);
            data.insert_temp(id, signature);
            changed
        });
        if changed {
            trace(message, live);
        }
    }
    #[cfg(any(test, feature = "test-support"))]
    if ui.is_visible() {
        TEST_RENDER_INPUTS.with(|inputs| {
            if let Some(inputs) = inputs.borrow_mut().as_mut() {
                inputs.push((message.content().to_owned(), live));
            }
        });
    }
    let clean_content = clean_terminal_content(message.content());
    let repaired_content = if !live && !message.is_user() {
        hooks
            .repair_transcript
            .and_then(|repair| repair(&clean_content))
    } else {
        None
    };
    let display_content =
        base_markdown_content(repaired_content.as_deref().unwrap_or(&clean_content));
    if !message.is_user() && transcript::supports(display_content.as_ref()) {
        transcripts.prepare(ui, key, display_content.as_ref(), live, 0.0);
    }
    #[cfg(any(test, feature = "test-support"))]
    TEST_MESSAGE_RENDER_COUNT.with(|count| count.set(count.get() + 1));
    let response = message_group(ui, |ui| {
        // IMPORTANT: measure available_width() INSIDE the group callback.
        // The Frame::group() already subtracted its inner_margin (6px each
        // side = 12px total) from the parent’s available rect to produce
        // this child UI’s max_rect.  Using the outer width here would
        // expand the inner UI beyond what the frame can contain, causing
        // the group’s outer rect to overflow.
        let inner_w = ui.available_width();
        ui.set_width(inner_w);
        ui.set_min_width(inner_w);
        ui.set_max_width(inner_w);

        ui.horizontal(|ui| {
            if message.is_user() {
                ui.label("🧑 You:");
            } else {
                ui.label("🤖 Assistant:");
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Copy button with feedback
                let msg_id = message.timestamp().timestamp_millis();
                let show_checkmark = match copy_feedback.get(&msg_id) {
                    Some(t) if t.elapsed().as_secs_f32() < 2.0 => true,
                    Some(_) => {
                        copy_feedback.remove(&msg_id);
                        false
                    }
                    None => false,
                };

                let button_text = if show_checkmark {
                    "✓ Copied"
                } else {
                    "📋 Copy"
                };
                if ui.small_button(button_text).clicked() {
                    let content = repaired_content.as_deref().unwrap_or(message.content());
                    ui.ctx().copy_text(content.to_owned());
                    copy_feedback.insert(msg_id, std::time::Instant::now());
                }
                ui.label(
                    message
                        .timestamp()
                        .with_timezone(&chrono::Local)
                        .format("%b %-d %I:%M%P")
                        .to_string(),
                );
            });
        });

        ui.separator();

        if message.is_user() {
            // User messages: plain text with color
            let color = egui::Color32::from_rgb(70, 130, 180);
            ui.add(
                egui::Label::new(egui::RichText::new(message.content()).color(color))
                    .wrap_mode(egui::TextWrapMode::Wrap),
            );
        } else {
            if let Some(retrieved_memory) =
                assistant_retrieved_memory_preview(message, previous_message)
            {
                render_retrieved_memory_summary(
                    ui,
                    markdown_cache,
                    message,
                    inner_w,
                    retrieved_memory,
                    hooks,
                );
                ui.add_space(6.0);
            }

            if transcript::supports(display_content.as_ref()) {
                transcripts.render(ui, key, message, markdown_cache, hooks);
                return;
            }
            let base_content = &display_content;

            if let Some(split) = split_standard_transcript_and_markdown(base_content.as_ref()) {
                render_collapsed_transcript_summary(
                    ui,
                    markdown_cache,
                    message,
                    inner_w,
                    &split,
                    hooks,
                );
                ui.add_space(6.0);
                render_assistant_markdown(
                    ui,
                    markdown_cache,
                    message,
                    inner_w,
                    &split.markdown_body,
                    hooks,
                );
            } else if let Some(split_stream) = split_transcript_and_markdown(base_content.as_ref())
            {
                if let Some(preamble) = split_stream.plaintext_preamble.as_deref() {
                    render_plaintext_stream(ui, preamble);
                    if split_stream.markdown_body.is_some() {
                        ui.add_space(6.0);
                    }
                }
                if let Some(markdown_body) = split_stream.markdown_body.as_deref() {
                    render_assistant_markdown(
                        ui,
                        markdown_cache,
                        message,
                        inner_w,
                        markdown_body,
                        hooks,
                    );
                }
            } else if should_render_as_plaintext_stream(base_content.as_ref()) {
                render_plaintext_stream(ui, base_content.as_ref());
            } else if let Some(sanitized_stream_markdown) =
                sanitized_stream_markdown_content(base_content.as_ref())
            {
                render_assistant_markdown(
                    ui,
                    markdown_cache,
                    message,
                    inner_w,
                    &sanitized_stream_markdown,
                    hooks,
                );
            } else {
                let normalized = normalized_markdown_content(base_content.as_ref());
                render_assistant_markdown(
                    ui,
                    markdown_cache,
                    message,
                    inner_w,
                    normalized.as_ref(),
                    hooks,
                );
            }
        }
    });
    RenderedMessage {
        rect: response.response.rect,
    }
}

// Keep message padding; the list paints dividers across the full scroll area.
fn message_group<R>(
    ui: &mut egui::Ui,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::group(ui.style())
        .stroke(egui::Stroke::NONE)
        .show(ui, contents)
}

fn assistant_retrieved_memory_preview<'a>(
    message: &dyn MessageView,
    previous_message: Option<&'a dyn MessageView>,
) -> Option<&'a str> {
    (!message.is_user())
        .then_some(previous_message)
        .flatten()
        .filter(|previous| previous.is_user())
        .and_then(|previous| previous.retrieved_memory())
        .filter(|retrieved_memory| !retrieved_memory.trim().is_empty())
}

fn render_plaintext_stream(ui: &mut egui::Ui, content: &str) {
    for block in prepare_plaintext_render_blocks(content) {
        match block {
            PlaintextRenderBlock::Text(text) => render_plaintext_block(ui, &text),
            PlaintextRenderBlock::Code { language, code } => {
                if render_highlighted_code_block(ui, Some(&language), &code) {
                    ui.ctx()
                        .copy_text(code.strip_suffix('\n').unwrap_or(&code).to_owned());
                }
            }
        }
    }
}

fn render_assistant_markdown(
    ui: &mut egui::Ui,
    markdown_cache: &mut MarkdownCache,
    message: &dyn MessageView,
    inner_w: f32,
    markdown_content: &str,
    hooks: &RenderHooks,
) {
    #[cfg(any(test, feature = "test-support"))]
    TEST_CONTENT_BYTES_LAID_OUT.with(|count| count.set(count.get() + markdown_content.len()));
    let width_key = inner_w.round().max(0.0) as i64;
    let id_salt = format!(
        "msg_{}_w{}_len{}",
        message.timestamp().timestamp_millis(),
        width_key,
        markdown_content.len()
    );
    let escaped = format_standalone_json_message(markdown_content)
        .map(|json| format!("```json\n{json}\n```"))
        .unwrap_or_else(|| escape_underscores_in_tool_names(markdown_content));
    let start = hooks.record_markdown_timing.map(|_| Instant::now());
    render_markdown(ui, markdown_cache, &escaped, &id_salt);
    if let Some((record, start)) = hooks.record_markdown_timing.zip(start) {
        record(&id_salt, &escaped, inner_w, start.elapsed());
    }
}

fn tool_activity_header(
    ui: &egui::Ui,
    label: impl Into<egui::WidgetText>,
) -> egui::CollapsingHeader {
    // A default collapsing header grows the message column to fit its title.
    // Wrap the title before allocation so the Markdown below sees the original width.
    let spacing = ui.spacing();
    let width = (ui.available_width() - spacing.indent - spacing.button_padding.x).max(0.0);
    let label = label.into().into_galley(
        ui,
        Some(egui::TextWrapMode::Wrap),
        width,
        egui::TextStyle::Button,
    );
    egui::CollapsingHeader::new(label)
}

fn render_collapsed_transcript_summary(
    ui: &mut egui::Ui,
    markdown_cache: &mut MarkdownCache,
    message: &dyn MessageView,
    inner_w: f32,
    transcript: &crate::transcript_summary::StandardTranscriptSplit,
    hooks: &RenderHooks,
) {
    let line_label = if transcript.line_count == 1 {
        "1 line".to_string()
    } else {
        format!("{} lines", transcript.line_count)
    };
    tool_activity_header(
        ui,
        format!("Tool calls and intermediate responses ({line_label})"),
    )
    .id_salt((
        "intermediate-activity",
        message.timestamp().timestamp_millis(),
    ))
    .default_open(false)
    .show(ui, |ui| {
        let normalized = normalized_markdown_content(&transcript.transcript);
        render_assistant_markdown(
            ui,
            markdown_cache,
            message,
            inner_w,
            normalized.as_ref(),
            hooks,
        );
    });
}

fn render_retrieved_memory_summary(
    ui: &mut egui::Ui,
    markdown_cache: &mut MarkdownCache,
    message: &dyn MessageView,
    inner_w: f32,
    retrieved_memory: &str,
    hooks: &RenderHooks,
) {
    let item_label = retrieved_memory_item_label(retrieved_memory);
    egui::CollapsingHeader::new(format!("Retrieved memory ({item_label})"))
        .id_salt(("retrieved-memory", message.timestamp().timestamp_millis()))
        .default_open(false)
        .show(ui, |ui| {
            render_assistant_markdown(
                ui,
                markdown_cache,
                message,
                inner_w,
                retrieved_memory,
                hooks,
            );
        });
}

fn retrieved_memory_item_label(retrieved_memory: &str) -> String {
    let item_count = retrieved_memory
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .count();
    if item_count == 1 {
        "1 item".to_string()
    } else {
        format!("{item_count} items")
    }
}

fn render_plaintext_block(ui: &mut egui::Ui, text: &str) {
    if text.is_empty() {
        return;
    }
    for line in plaintext_lines_for_render(text) {
        #[cfg(any(test, feature = "test-support"))]
        TEST_CONTENT_BYTES_LAID_OUT.with(|count| count.set(count.get() + line.len()));
        if line.is_empty() {
            ui.add_space(4.0);
            continue;
        }
        let monospace = egui::RichText::new(line).monospace();
        ui.add(egui::Label::new(monospace).wrap_mode(egui::TextWrapMode::Wrap));
    }
}

/// Return whether copying was requested so virtualized callers can copy the full fence.
fn render_highlighted_code_block(ui: &mut egui::Ui, language: Option<&str>, code: &str) -> bool {
    let language = normalize_code_language(language);
    let copy_id = ui.next_auto_id().with("code-copy");
    egui::Frame::none()
        .fill(ui.visuals().faint_bg_color)
        .inner_margin(egui::Margin::symmetric(8.0, 6.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let corner = ui.max_rect().right_top();
            #[cfg(any(test, feature = "test-support"))]
            TEST_CONTENT_BYTES_LAID_OUT.with(|count| {
                count.set(count.get() + code.split('\n').map(str::len).sum::<usize>());
            });
            tmc::egui::render_wrapped_code(ui, language, code);
            // Overlay the control without adding height to virtualized code chunks.
            let mut controls = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("code-copy-control")
                    .max_rect(egui::Rect::from_min_size(
                        corner - egui::vec2(20.0, 0.0),
                        egui::vec2(20.0, ui.text_style_height(&egui::TextStyle::Monospace)),
                    )),
            );
            let copied = ui.data(|data| data.get_temp::<bool>(copy_id).unwrap_or(false));
            let button = controls
                .add(
                    egui::Button::new(if copied { "✔" } else { "🗐" })
                        .small()
                        .frame(false),
                )
                .on_hover_text("Copy code");
            if button.clicked() {
                ui.data_mut(|data| data.insert_temp(copy_id, true));
            } else if copied && !button.hovered() {
                ui.data_mut(|data| data.insert_temp(copy_id, false));
            }
            button.clicked()
        })
        .inner
}

fn normalize_code_language(language: Option<&str>) -> &str {
    match language.map(str::trim).filter(|lang| !lang.is_empty()) {
        Some("text" | "txt") | None => "sh",
        Some(lang) => lang,
    }
}

enum PlaintextBlock {
    Text(String),
    Code {
        language: Option<String>,
        code: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PlaintextRenderBlock {
    Text(String),
    Code { language: String, code: String },
}

impl PlaintextBlock {
    fn parse(content: &str) -> Vec<Self> {
        let mut blocks = Vec::new();
        let mut text = String::new();
        let mut fence: Option<MarkdownFence> = None;
        let mut code = String::new();
        let mut language = None;

        for line in content.split_inclusive('\n') {
            let opening = MarkdownFence::opening(line);
            if fence.is_some_and(|open| open.closes(line)) || (fence.is_none() && opening.is_some())
            {
                if fence.is_some() {
                    blocks.push(Self::Code {
                        language: language.take(),
                        code: std::mem::take(&mut code),
                    });
                    fence = None;
                } else {
                    if !text.is_empty() {
                        blocks.push(Self::Text(std::mem::take(&mut text)));
                    }
                    let (delimiter, lang) = opening.unwrap();
                    language = (!lang.is_empty()).then(|| lang.to_string());
                    fence = Some(delimiter);
                }
                continue;
            }

            if fence.is_some() {
                code.push_str(line);
            } else {
                text.push_str(line);
            }
        }

        if fence.is_some() {
            blocks.push(Self::Code { language, code });
        }

        if !text.is_empty() {
            blocks.push(Self::Text(text));
        }

        blocks
    }
}

fn prepare_plaintext_render_blocks(content: &str) -> Vec<PlaintextRenderBlock> {
    let sanitized = clean_terminal_content(content);
    let display = if sanitized.is_empty() {
        content
    } else {
        &sanitized
    };

    PlaintextBlock::parse(display)
        .into_iter()
        .map(|block| match block {
            PlaintextBlock::Text(text) => PlaintextRenderBlock::Text(text),
            PlaintextBlock::Code { language, code } => PlaintextRenderBlock::Code {
                language: normalize_code_language(language.as_deref()).to_string(),
                code,
            },
        })
        .collect()
}

fn plaintext_lines_for_render(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines
}

/// Render the processing indicator
pub fn render_processing_indicator(ui: &mut egui::Ui) {
    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.label("🤖 Assistant:");
            ui.spinner();
            ui.label("Thinking...");
        });
    });
}

#[cfg_attr(not(test), allow(dead_code))]
fn is_standalone_json_message(content: &str) -> bool {
    let trimmed = content.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return false;
    }

    serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
}

fn format_standalone_json_message(content: &str) -> Option<String> {
    let trimmed = content.trim();
    let parsed = serde_json::from_str::<serde_json::Value>(trimmed).ok()?;
    serde_json::to_string_pretty(&parsed).ok()
}

/// Escape double underscores to prevent them being parsed as markdown emphasis.
///
/// Tool names like `mcp__bash__run` contain `__` separators which get interpreted
/// as emphasis markers (__bash__) when rendered as markdown.
fn escape_underscores_in_tool_names(content: &str) -> String {
    if !content.contains("mcp__") {
        return content.to_owned();
    }
    tmc::egui::map_markdown_prose(content, |text| {
        let mut result = String::new();
        let mut copied = 0;
        for (start, _) in text.match_indices("mcp__") {
            if text[..start]
                .rsplit(char::is_whitespace)
                .next()
                .is_some_and(|prefix| prefix.contains(['/', '\\', '@']))
            {
                continue;
            }
            if start < copied
                || text[..start]
                    .chars()
                    .next_back()
                    .is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
            {
                continue;
            }
            let end = text[start..]
                .find(|ch: char| !ch.is_alphanumeric() && !matches!(ch, '_' | '-' | '.'))
                .map_or(text.len(), |length| start + length);
            result.push_str(&text[copied..start]);
            result.push_str(&text[start..end].replace("__", "\\_\\_"));
            copied = end;
        }
        if copied == 0 {
            return None;
        }
        result.push_str(&text[copied..]);
        Some(result)
    })
    .into_owned()
}

pub fn strip_ansi_sequences(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let bytes = content.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == 0x1b {
            i += 1;
            if i >= bytes.len() {
                break;
            }

            match bytes[i] {
                b'[' => {
                    i += 1;
                    while i < bytes.len() {
                        let byte = bytes[i];
                        i += 1;
                        if (0x40..=0x7e).contains(&byte) {
                            break;
                        }
                    }
                }
                b']' => {
                    i += 1;
                    while i < bytes.len() {
                        let byte = bytes[i];
                        i += 1;
                        if byte == 0x07 {
                            break;
                        }
                        if byte == 0x1b && i < bytes.len() && bytes[i] == b'\\' {
                            i += 1;
                            break;
                        }
                    }
                }
                _ => {
                    // Unknown ASCII escape commands occupy one byte. A
                    // Unicode character is ordinary text after an orphan ESC;
                    // leave its leading byte for the character decoder.
                    if bytes[i].is_ascii() {
                        i += 1;
                    }
                }
            }
            continue;
        }

        if let Some(ch) = content[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    out
}

#[cfg(test)]
#[path = "message_tests.rs"]
mod tests;
