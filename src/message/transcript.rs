//! Incremental layout of tool activity inside a single assistant message.
//! Only visible text/code blocks create galleys; stable prefix measurements
//! survive appended chunks, conversation switches and preview/full handoff.
use std::collections::{HashMap, VecDeque};
use std::ops::Range;

use eframe::egui;

use super::*;
use crate::transcript_summary::StandardTranscriptPrefix;

const MAX_BLOCK_BYTES: usize = 2048;
const MAX_BLOCK_LINES: usize = 16;
const OVERSCAN: f32 = 160.0;
const MAX_LAYOUTS: usize = 8;
const MAX_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_SIZING_BLOCKS: usize = 16;

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_RENDERED_BLOCKS: std::cell::RefCell<Vec<Range<usize>>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Activity,
    Markdown,
    Code(String),
}

#[derive(Clone)]
struct Fence {
    marker: u8,
    length: usize,
    language: String,
    code_start: usize,
}

struct Block {
    bytes: Range<usize>,
    kind: Kind,
    fence_before: Option<Fence>,
    transcript_before: StandardTranscriptPrefix,
    activity_end_before: usize,
    height: f32,
    measured: bool,
}

#[derive(Default)]
struct Document {
    source: String,
    blocks: Vec<Block>,
    live: bool,
    expanded: bool,
    preserved_live_expansion: bool,
    reset_header: bool,
    body_start: usize,
    outer_padding: Option<f32>,
    parsed_bytes: usize,
    metrics: Option<(u32, u32)>,
    whole_markdown: bool,
}

#[derive(Default)]
pub(crate) struct TranscriptCache {
    docs: HashMap<egui::Id, Document>,
    order: VecDeque<egui::Id>,
}

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod assessment_tests;

pub(crate) fn supports(content: &str) -> bool {
    let first = content
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    StandardTranscriptPrefix::default().consume(first)
}

// References can cross paragraphs and code fences. Nested containers also own
// their fences. Keep those documents intact for the Markdown parser; standalone
// top-level code and activity can still use bounded viewport chunks.
fn markdown_needs_shared_context(body: &str) -> bool {
    body.lines().any(|line| {
        let trimmed = line.trim_start();
        (trimmed.starts_with('[') && trimmed.contains("]:"))
            || trimmed.starts_with('>')
            || ["- ", "* ", "+ "]
                .iter()
                .any(|prefix| trimmed.starts_with(prefix))
            || trimmed
                .trim_start_matches(|ch: char| ch.is_ascii_digit())
                .starts_with(". ")
    })
}

impl Document {
    fn update(&mut self, content: &str, width: f32, line_height: f32) {
        self.parsed_bytes = 0;
        let metrics = (width.to_bits(), line_height.to_bits());
        let metrics_changed = self.metrics != Some(metrics);
        self.metrics = Some(metrics);
        if self.source == content {
            if metrics_changed {
                self.estimate_heights(0, width, line_height);
            }
            return;
        }
        let common = if content.starts_with(&self.source) {
            self.source.len()
        } else {
            self.source
                .bytes()
                .zip(content.bytes())
                .take_while(|(a, b)| a == b)
                .count()
        };
        let mut keep = self
            .blocks
            .partition_point(|block| block.bytes.end <= common)
            .saturating_sub(1);
        // A size-limited block can begin inside an activity row. Restart at
        // that physical line's beginning so its timestamp and inline argument
        // state are available when reclassifying appended or corrected text.
        while keep > 0
            && self.blocks.get(keep).is_some_and(|block| {
                block.bytes.start > 0 && content.as_bytes()[block.bytes.start - 1] != b'\n'
            })
        {
            keep -= 1;
        }
        // Scan only the changed tail for a resumed activity row. An earlier
        // unprefixed output line is provisional body text until that row
        // arrives; reclassify that region without rebuilding the stable prefix.
        let scan_start = self.blocks.get(keep).map_or(0, |block| block.bytes.start);
        let mut prefix = self
            .blocks
            .get(keep)
            .map_or_else(StandardTranscriptPrefix::default, |block| {
                block.transcript_before
            });
        let mut body_start = self
            .blocks
            .get(keep)
            .map_or(0, |block| block.activity_end_before);
        let mut offset = scan_start;
        for line in content[scan_start..].split_inclusive('\n') {
            offset += line.len();
            if prefix.consume(line) {
                body_start = offset;
            }
        }
        let whole_markdown = markdown_needs_shared_context(&content[body_start..]);
        let restart_boundary = self.body_start.min(body_start);
        if (body_start != self.body_start || whole_markdown != self.whole_markdown)
            && restart_boundary < scan_start
        {
            // Include the preceding row: a fence at the former body boundary
            // has no block of its own, and its cached code state is now stale.
            keep = self
                .blocks
                .partition_point(|block| block.bytes.end <= restart_boundary)
                .saturating_sub(1);
            while keep > 0 && content.as_bytes()[self.blocks[keep].bytes.start - 1] != b'\n' {
                keep -= 1;
            }
        }
        self.whole_markdown = whole_markdown;
        let (start, mut fence, mut transcript, mut activity_end) = self
            .blocks
            .get(keep)
            .map(|block| {
                (
                    block.bytes.start,
                    block.fence_before.clone(),
                    block.transcript_before,
                    block.activity_end_before,
                )
            })
            .unwrap_or((0, None, StandardTranscriptPrefix::default(), 0));
        self.body_start = body_start;
        self.blocks.truncate(keep);
        self.source.truncate(start);
        self.source.push_str(&content[start..]);
        self.parsed_bytes = content.len() - start;
        let mut cursor = start;
        let mut current: Option<Block> = None;
        let mut lines = 0usize;
        for line in content[start..].split_inclusive('\n') {
            let transcript_before = transcript;
            let activity_end_before = activity_end;
            if transcript.consume(line) {
                activity_end = cursor + line.len();
            }
            let activity = cursor < self.body_start;
            let opening = tmc::MarkdownFence::opening(line);
            let closes = fence.as_ref().is_some_and(|open: &Fence| {
                tmc::MarkdownFence {
                    marker: open.marker,
                    length: open.length,
                }
                .closes(line)
            });
            if !activity && !whole_markdown && opening.is_some() && (fence.is_none() || closes) {
                if let Some(block) = current.take() {
                    self.blocks.push(block);
                }
                if closes {
                    let open = fence.as_ref().unwrap();
                    if cursor == open.code_start {
                        self.blocks.push(Block {
                            bytes: cursor..cursor,
                            kind: Kind::Code(open.language.clone()),
                            fence_before: fence.clone(),
                            transcript_before,
                            activity_end_before,
                            height: 0.0,
                            measured: false,
                        });
                    }
                    fence = None;
                } else {
                    let (delimiter, info) = opening.unwrap();
                    fence = Some(Fence {
                        marker: delimiter.marker,
                        length: delimiter.length,
                        code_start: cursor + line.len(),
                        language: info.split_whitespace().next().unwrap_or("").to_string(),
                    });
                }
                cursor += line.len();
                lines = 0;
                continue;
            }
            let kind = if whole_markdown && !activity {
                Kind::Markdown
            } else if let Some(fence) = &fence {
                Kind::Code(fence.language.clone())
            } else if activity {
                Kind::Activity
            } else {
                Kind::Markdown
            };
            let mut offset = 0;
            while offset < line.len() {
                let mut end = if kind == Kind::Markdown {
                    line.len()
                } else {
                    (offset + MAX_BLOCK_BYTES).min(line.len())
                };
                while !line.is_char_boundary(end) {
                    end -= 1;
                }
                let bytes = cursor + offset..cursor + end;
                let split = current.as_ref().is_some_and(|block| {
                    block.kind != kind
                        || (kind != Kind::Markdown
                            && (bytes.end - block.bytes.start > MAX_BLOCK_BYTES
                                || lines >= MAX_BLOCK_LINES))
                        || matches!(kind, Kind::Activity)
                });
                if split {
                    self.blocks.push(current.take().unwrap());
                    lines = 0;
                }
                if let Some(block) = current.as_mut() {
                    block.bytes.end = bytes.end;
                } else {
                    current = Some(Block {
                        bytes,
                        kind: kind.clone(),
                        fence_before: fence.clone(),
                        transcript_before,
                        activity_end_before,
                        height: 0.0,
                        measured: false,
                    });
                }
                lines += 1;
                offset = end;
            }
            cursor += line.len();
        }
        if let Some(block) = current {
            self.blocks.push(block);
        }
        self.estimate_heights(if metrics_changed { 0 } else { keep }, width, line_height);
    }

    fn estimate_heights(&mut self, start: usize, width: f32, line_height: f32) {
        for block in &mut self.blocks[start..] {
            block.measured = false;
            let text = &self.source[block.bytes.clone()];
            let chars_per_line = (width / (line_height * 0.55)).max(1.0);
            let rows = text
                .lines()
                .map(|line| {
                    (line.chars().count() as f32 / chars_per_line)
                        .ceil()
                        .max(1.0)
                })
                .sum::<f32>();
            block.height = if text.trim().is_empty() {
                4.0
            } else {
                rows * (line_height + 3.0)
                    + if matches!(block.kind, Kind::Code(_)) {
                        16.0
                    } else {
                        4.0
                    }
            };
        }
    }

    fn split(&self) -> usize {
        self.blocks
            .partition_point(|block| block.bytes.end <= self.body_start)
    }

    /// Resolve the full fence only on a copy click; layout still uses bounded chunks.
    fn code_text(&self, block_index: usize) -> &str {
        let fence = self.blocks[block_index]
            .fence_before
            .as_ref()
            .expect("code chunk has an opening fence");
        let end = self.blocks[block_index..]
            .iter()
            .take_while(|block| {
                block
                    .fence_before
                    .as_ref()
                    .is_some_and(|other| other.code_start == fence.code_start)
            })
            .last()
            .unwrap()
            .bytes
            .end;
        let code = &self.source[fence.code_start..end];
        code.strip_suffix("\r\n")
            .or_else(|| code.strip_suffix('\n'))
            .unwrap_or(code)
    }
    fn visible_height(&self) -> f32 {
        let start = if !self.live && !self.expanded {
            self.split()
        } else {
            0
        };
        self.blocks[start..].iter().map(|block| block.height).sum()
    }
}

impl TranscriptCache {
    pub(crate) fn preserve_live_expansion(&mut self, key: egui::Id) {
        if let Some(doc) = self.docs.get_mut(&key).filter(|doc| doc.live) {
            doc.expanded = true;
            doc.preserved_live_expansion = true;
        }
    }

    pub(crate) fn collapse_preserved_expansion(&mut self, key: egui::Id) -> bool {
        let Some(doc) = self
            .docs
            .get_mut(&key)
            .filter(|doc| doc.preserved_live_expansion)
        else {
            return false;
        };
        doc.preserved_live_expansion = false;
        doc.expanded = false;
        // The visible header has its own persisted egui state, separate from
        // invisible measurement. Reset both when leaving preserved live output.
        doc.reset_header = true;
        true
    }

    pub(crate) fn prepare(
        &mut self,
        ui: &egui::Ui,
        key: egui::Id,
        content: &str,
        live: bool,
        saved_height: f32,
    ) -> f32 {
        let fresh = !self.docs.contains_key(&key);
        self.order.retain(|id| *id != key);
        self.order.push_back(key);
        let doc = self.docs.entry(key).or_default();
        // Completion must use the same collapsed-tool layout as a reopened
        // conversation. Remembering that it once streamed kept stale geometry
        // until a width change or cache eviction.
        doc.live = live;
        let line_height = ui.text_style_height(&egui::TextStyle::Monospace);
        doc.update(content, (ui.available_width() - 12.0).max(1.0), line_height);
        // Reuse the persisted overall height as a starting scale until rows
        // entering this viewport refine it. Never measure offscreen blocks.
        if fresh && saved_height > 2000.0 && doc.visible_height() > 0.0 {
            let scale = ((saved_height - 64.0).max(1.0) / doc.visible_height()).clamp(0.25, 4.0);
            for block in &mut doc.blocks {
                block.height *= scale;
            }
        }
        let height = doc.visible_height() + doc.outer_padding.unwrap_or(64.0);
        while self.docs.len() > 1
            && (self.docs.len() > MAX_LAYOUTS
                || self
                    .docs
                    .values()
                    .map(|doc| doc.source.len())
                    .sum::<usize>()
                    > MAX_CACHE_BYTES)
        {
            let oldest = self.order.pop_front().unwrap();
            self.docs.remove(&oldest);
        }
        height
    }

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        key: egui::Id,
        message: &dyn MessageView,
        markdown: &mut MarkdownCache,
        hooks: &RenderHooks,
    ) -> f32 {
        let doc = self.docs.get_mut(&key).expect("prepared transcript layout");
        let split = doc.split();
        let mut before = 0.0;
        if !doc.live && split > 0 {
            let sizing = !ui.is_visible();
            let animation_time = ui.ctx().style().animation_time;
            ui.ctx().style_mut(|s| s.animation_time = 0.0);
            let response = tool_activity_header(ui, "Tool calls and intermediate responses")
                .id_salt(key)
                .default_open(doc.expanded)
                // Invisible sizing has a separate egui widget id. Follow the
                // visible header's state instead of its own persisted toggle.
                .open((sizing || doc.reset_header).then_some(doc.expanded))
                .show(ui, |ui| {
                    render_region(ui, doc, 0..split, key, message, markdown, hooks)
                });
            ui.ctx().style_mut(|s| s.animation_time = animation_time);
            if !sizing {
                doc.expanded = response.body_returned.is_some();
                doc.reset_header = false;
                if response.header_response.clicked() {
                    doc.preserved_live_expansion = false;
                }
            }
            before += response.body_returned.unwrap_or(0.0);
            before += render_region(
                ui,
                doc,
                split..doc.blocks.len(),
                key,
                message,
                markdown,
                hooks,
            );
        } else {
            before += render_region(ui, doc, 0..doc.blocks.len(), key, message, markdown, hooks);
        }
        before
    }
}

fn render_region(
    ui: &mut egui::Ui,
    doc: &mut Document,
    range: Range<usize>,
    key: egui::Id,
    message: &dyn MessageView,
    markdown: &mut MarkdownCache,
    hooks: &RenderHooks,
) -> f32 {
    // Small documents can be sized exactly before scrolling. Large live
    // transcripts use cached estimates until each block enters the viewport.
    if !ui.is_visible() && range.len() > MAX_SIZING_BLOCKS {
        ui.add_space(doc.blocks[range].iter().map(|block| block.height).sum());
        return 0.0;
    }
    let origin = ui.cursor().top();
    let mut prefix = vec![0.0];
    for block in &doc.blocks[range.clone()] {
        prefix.push(prefix.last().unwrap() + block.height);
    }
    let clip = ui.clip_rect();
    let low = if ui.is_visible() {
        (clip.min.y - origin - OVERSCAN).max(0.0)
    } else {
        0.0
    };
    let high = if ui.is_visible() {
        (clip.max.y - origin + OVERSCAN).max(0.0)
    } else {
        f32::INFINITY
    };
    let start = prefix
        .partition_point(|y| *y < low)
        .saturating_sub(1)
        .min(range.len());
    let end = prefix
        .partition_point(|y| *y < high)
        .min(range.len())
        .max(start);
    ui.add_space(prefix[start]);
    let mut before = 0.0;
    for local in start..end {
        let block_index = range.start + local;
        let block = &mut doc.blocks[block_index];
        if !ui.is_visible() && block.measured {
            ui.add_space(block.height);
            continue;
        }
        let row_start = ui.cursor().top();
        #[cfg(test)]
        TEST_RENDERED_BLOCKS.with(|blocks| blocks.borrow_mut().push(block.bytes.clone()));
        let text = &doc.source[block.bytes.clone()];
        let mut copy_clicked = false;
        ui.push_id((key, block.bytes.start), |ui| match &block.kind {
            Kind::Activity => super::render_plaintext_block(ui, text.trim_end_matches('\n')),
            Kind::Code(language) => {
                copy_clicked = super::render_highlighted_code_block(
                    ui,
                    Some(language),
                    text.trim_end_matches('\n'),
                );
            }
            Kind::Markdown if text.trim().is_empty() => ui.add_space(4.0),
            Kind::Markdown => super::render_assistant_markdown(
                ui,
                markdown,
                message,
                ui.available_width(),
                text,
                hooks,
            ),
        });
        let measured = (ui.cursor().top() - row_start).max(1.0);
        if origin + prefix[local + 1] <= clip.min.y {
            before += measured - block.height;
        }
        block.height = measured;
        block.measured = true;
        if copy_clicked {
            ui.ctx().copy_text(doc.code_text(block_index).to_owned());
        }
    }
    ui.add_space((prefix.last().unwrap() - prefix[end]).max(0.0));
    before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appending_tool_output_reindexes_only_a_bounded_tail_and_keeps_prefix_heights() {
        let mut doc = Document::default();
        let mut content = "[Oct 16 01:28pm] GPT-5.4 | Bash `pwd`\n".repeat(1000);
        doc.update(&content, 600.0, 14.0);
        doc.blocks[0].height = 123.0;
        content.push_str("[Oct 16 01:28pm] GPT-5.4 | Read `new.rs`\n");
        doc.update(&content, 600.0, 14.0);
        assert!(
            doc.parsed_bytes < 4096,
            "must not reparse the entire accumulated stream"
        );
        assert_eq!(doc.blocks[0].height, 123.0);
        doc.update(&content, 600.0, 14.0);
        assert_eq!(doc.parsed_bytes, 0);
        let revised = content.replace("new.rs", "old.rs");
        doc.update(&revised, 600.0, 14.0);
        assert_eq!(
            doc.source, revised,
            "same-length corrections must invalidate changed blocks"
        );
        assert_eq!(doc.blocks[0].height, 123.0);
    }

    #[test]
    fn code_chunks_keep_language_and_unicode_across_partial_appends() {
        let mut doc = Document::default();
        let mut content = format!(
            "[Oct 16 01:28pm] GPT-5.4 | Bash `cat`\n```rust\n{}",
            "let 猫 = 42;\n".repeat(1000)
        );
        doc.update(&content, 600.0, 14.0);
        assert!(
            doc.blocks
                .iter()
                .all(|block| block.bytes.len() <= MAX_BLOCK_BYTES)
        );
        assert_eq!(
            doc.code_text(1),
            "let 猫 = 42;\n".repeat(1000).strip_suffix('\n').unwrap()
        );
        content.push_str("let tail = 1;\n```\n\n## Done\nComplete");
        doc.update(&content, 600.0, 14.0);
        assert!(doc.parsed_bytes < 4096);
        assert!(
            doc.blocks
                .iter()
                .any(|block| block.kind == Kind::Code("rust".into())
                    && content[block.bytes.clone()].contains("tail"))
        );
        assert!(matches!(doc.blocks.last().unwrap().kind, Kind::Markdown));
        let last_code = doc
            .blocks
            .iter()
            .rposition(|block| matches!(block.kind, Kind::Code(_)))
            .unwrap();
        let expected = format!("{}let tail = 1;", "let 猫 = 42;\n".repeat(1000));
        assert_eq!(doc.code_text(1), expected);
        assert_eq!(doc.code_text(last_code), expected);
    }
}

#[cfg(test)]
mod fence_regressions {
    use super::*;

    #[test]
    fn nested_shorter_fences_and_other_delimiters_remain_code_after_append() {
        let mut doc = Document::default();
        let mut content = "[Oct 16 01:28pm] GPT-5.4 | Bash `cat`\n````markdown\n~~~rust\nlet 猫 = 1;\n~~~\n```text\n".to_string();
        doc.update(&content, 600.0, 14.0);
        content.push_str("nested\n```\n````\nFinal paragraph");
        doc.update(&content, 600.0, 14.0);
        for block in doc.blocks.iter().skip(1).take(doc.blocks.len() - 2) {
            assert!(block.kind == Kind::Code("markdown".into()));
        }
        let code = doc
            .blocks
            .iter()
            .filter(|block| matches!(block.kind, Kind::Code(_)))
            .map(|block| &content[block.bytes.clone()])
            .collect::<String>();
        assert!(code.contains("~~~rust") && code.contains("```text") && code.contains("nested"));
        assert!(matches!(doc.blocks.last().unwrap().kind, Kind::Markdown));
    }
}

#[cfg(test)]
mod multiline_regressions {
    use super::*;

    #[test]
    fn resumed_activity_reclassifies_fenced_output_without_reparsing_stable_tools() {
        let mut content = "[Nov 6 07:54pm] gpt-6.1-sol | Bash `pwd`\n".repeat(1000);
        let mut doc = Document::default();
        doc.update(&content, 600.0, 14.0);
        doc.blocks[0].height = 123.0;
        content.push_str("```text\ninstaller output\n```\n");
        doc.update(&content, 600.0, 14.0);
        content.push_str("[Nov 6 07:54pm] gpt-6.1-sol | Bash `done`\n");
        let expected = content.len();
        content.push_str("Final answer");
        doc.update(&content, 600.0, 14.0);
        assert_eq!(doc.body_start, expected);
        assert!(
            doc.blocks[..doc.split()]
                .iter()
                .all(|b| b.kind == Kind::Activity)
        );
        assert_eq!(doc.blocks[doc.split()].bytes.start, expected);
        assert!(doc.parsed_bytes < 4096);
        assert_eq!(doc.blocks[0].height, 123.0);
    }

    #[test]
    fn installer_output_keeps_final_markdown_separate_when_streamed_and_reloaded() {
        let content = crate::message::MULTILINE_TOOL_TRANSCRIPT_FIXTURE;
        let expected = content.find("Rebuilt, verified").unwrap();
        let mut streamed = Document::default();
        for end in (1..=content.len()).filter(|end| content.is_char_boundary(*end)) {
            streamed.update(&content[..end], 600.0, 14.0);
        }
        let mut loaded = Document::default();
        loaded.update(content, 600.0, 14.0);
        for doc in [&streamed, &loaded] {
            assert_eq!(doc.body_start, expected);
            assert!(
                doc.blocks[..doc.split()]
                    .iter()
                    .all(|b| b.kind == Kind::Activity)
            );
            let body = &doc.blocks[doc.split()..];
            assert!(body.iter().all(|b| b.kind == Kind::Markdown));
            assert_eq!(body[0].bytes.start, expected);
        }
    }

    #[test]
    fn multiline_tool_boundaries_survive_every_stream_chunk_and_reload() {
        let tools = "[Oct 29 09:27am] gpt-6.1-sol | run test command=`bash -c set -euo pipefail\nset ...`\n[Oct 29 09:28am] gpt-6.1-sol | Bash `tail -12 docs/evidence`\n";
        let content = format!("{tools}\nFinal answer\n\n```rust\nlet 猫 = 42;\n```");
        let expected = tools.len();
        let mut streamed = Document::default();
        for end in (1..=content.len()).filter(|end| content.is_char_boundary(*end)) {
            streamed.update(&content[..end], 600.0, 14.0);
        }
        assert_eq!(streamed.body_start, expected);
        let mut loaded = Document::default();
        loaded.update(&content, 600.0, 14.0);
        assert_eq!(loaded.body_start, expected);
        assert_eq!(streamed.split(), loaded.split());
        assert!(
            loaded.blocks[..loaded.split()]
                .iter()
                .all(|block| block.kind == Kind::Activity)
        );
        assert!(
            loaded.blocks[loaded.split()..]
                .iter()
                .any(|block| matches!(block.kind, Kind::Code(_)))
        );
    }
}

#[cfg(test)]
mod long_activity_regressions {
    use super::*;

    #[test]
    fn multiline_tool_arguments_keep_their_boundary_across_size_limited_blocks() {
        let mut doc = Document::default();
        let tools = format!(
            "[Oct 29 09:27am] gpt-6.1-sol | Bash `{}\nset ...`\n",
            "long argument ".repeat(400)
        );
        let mut content = tools.clone();
        doc.update(&content, 600.0, 14.0);
        content.push_str("\nFinal answer");
        doc.update(&content, 600.0, 14.0);
        assert_eq!(doc.body_start, tools.len());
        assert!(
            doc.blocks[..doc.split()]
                .iter()
                .all(|block| block.kind == Kind::Activity)
        );
    }
}
