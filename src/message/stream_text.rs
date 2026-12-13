//! Normalize streamed assistant text before choosing its renderer.

use std::borrow::Cow;
use tmc::MarkdownFence;

use super::{strip_ansi_sequences, transcript};
use crate::transcript_summary::hard_break_standard_transcript_lines;

pub(super) fn should_render_as_plaintext_stream(content: &str) -> bool {
    let sanitized = clean_terminal_content(content);
    sanitized
        .lines()
        .find(|line| !line.trim().is_empty())
        .is_some_and(is_transcript_status_line)
}

pub(super) fn split_transcript_and_markdown(content: &str) -> Option<StreamRenderSplit> {
    let sanitized = clean_terminal_content(content);
    if sanitized.is_empty() || !should_render_as_plaintext_stream(&sanitized) {
        return None;
    }

    let lines: Vec<&str> = sanitized.lines().collect();
    let last_transcript_idx = lines
        .iter()
        .rposition(|line| is_transcript_status_line(line.trim_start()))?;
    let body_lines = &lines[last_transcript_idx + 1..];
    if body_lines.is_empty() {
        return None;
    }

    let body = body_lines.join("\n");
    if !looks_like_markdown_body(&body) {
        return None;
    }

    let plaintext_preamble = (!lines[..=last_transcript_idx].is_empty())
        .then(|| lines[..=last_transcript_idx].join("\n"));
    Some(StreamRenderSplit {
        plaintext_preamble,
        markdown_body: Some(body),
    })
}

pub(super) fn sanitized_stream_markdown_content(content: &str) -> Option<String> {
    let sanitized = clean_terminal_content(content);
    if sanitized.is_empty() || sanitized == content {
        return None;
    }
    (!should_render_as_plaintext_stream(&sanitized)).then(|| sanitized.into_owned())
}

/// Terminal decoration is removable; Markdown indentation and blank lines are
/// content. The worker's flattened plaintext sanitizer is unsuitable here.
pub(super) fn clean_terminal_content(content: &str) -> Cow<'_, str> {
    if !content.contains(['\u{1b}', '\r']) {
        return Cow::Borrowed(content);
    }
    let stripped = strip_ansi_sequences(content).replace("\r\n", "\n");
    let mut fence: Option<MarkdownFence> = None;
    let cleaned = stripped
        .split(['\n', '\r'])
        .filter(|line| {
            if let Some(open) = fence {
                if open.closes(line) {
                    fence = None;
                }
                return true;
            }
            if let Some((open, _)) = MarkdownFence::opening(line) {
                fence = Some(open);
                return true;
            }
            if line.starts_with([' ', '\t']) {
                return true;
            }
            !(line.contains("Ctrl+C to interrupt")
                && line
                    .trim_start()
                    .chars()
                    .next()
                    .is_some_and(|ch| matches!(ch, '\u{2800}'..='\u{28ff}' | '\u{fffd}' | '□')))
        })
        .collect::<Vec<_>>()
        .join("\n");
    Cow::Owned(cleaned)
}

pub(super) fn base_markdown_content(content: &str) -> Cow<'_, str> {
    let trimmed = content.trim_start();
    let without_codex_prefix = if let Some(rest) = trimmed.strip_prefix("Codex: turn complete") {
        let rest = rest.trim_start_matches(['\r', '\n', ' ']);
        if rest.is_empty() { content } else { rest }
    } else {
        content
    };
    if !without_codex_prefix.contains("<think>") {
        return Cow::Borrowed(without_codex_prefix);
    }

    if let Some((preamble, separator, body)) =
        split_leading_transcript_preamble_for_render(without_codex_prefix)
    {
        if let Some(stripped_body) = strip_leading_think_block(body) {
            if stripped_body.is_empty() {
                return Cow::Owned(preamble.trim_end_matches(['\r', '\n']).to_string());
            }
            return Cow::Owned(format!("{preamble}{separator}{stripped_body}"));
        }
        return Cow::Borrowed(without_codex_prefix);
    }

    strip_leading_think_block(without_codex_prefix)
        .map(Cow::Owned)
        .unwrap_or_else(|| Cow::Borrowed(without_codex_prefix))
}

fn is_transcript_status_line(line: &str) -> bool {
    crate::transcript_summary::is_transcript_status_line(line)
}

fn looks_like_markdown_body(content: &str) -> bool {
    content.lines().any(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with('#')
            || trimmed.starts_with("```")
            || trimmed.starts_with("- ")
            || trimmed.starts_with("* ")
            || trimmed.starts_with("> ")
            || trimmed.starts_with("| ")
            || trimmed.starts_with("1. ")
            || trimmed.starts_with("2. ")
            || trimmed.starts_with("3. ")
    })
}

pub(super) struct StreamRenderSplit {
    pub(super) plaintext_preamble: Option<String>,
    pub(super) markdown_body: Option<String>,
}

pub(super) fn normalized_markdown_content(content: &str) -> Cow<'_, str> {
    let base = base_markdown_content(content);
    match hard_break_standard_transcript_lines(base.as_ref()) {
        Cow::Borrowed(_) => base,
        Cow::Owned(normalized) => Cow::Owned(normalized),
    }
}

fn split_leading_transcript_preamble_for_render(response: &str) -> Option<(&str, &str, &str)> {
    let mut preamble_end = 0usize;
    let mut prefix = crate::transcript_summary::StandardTranscriptPrefix::default();
    if !transcript::supports(response) {
        return None;
    }
    let mut offset = 0;
    for segment in response.split_inclusive('\n') {
        offset += segment.len();
        if prefix.consume(segment) {
            preamble_end = offset;
        }
    }

    if preamble_end == 0 || preamble_end >= response.len() {
        return None;
    }

    let mut body_start = preamble_end;
    while let Some(ch) = response[body_start..].chars().next() {
        if matches!(ch, '\n' | '\r') {
            body_start += ch.len_utf8();
        } else {
            break;
        }
    }

    if body_start >= response.len() {
        return None;
    }

    Some((
        &response[..preamble_end],
        &response[preamble_end..body_start],
        &response[body_start..],
    ))
}

fn strip_leading_think_block(content: &str) -> Option<String> {
    let trimmed = content.trim_start();
    let think_open = "<think>";
    let think_close = "</think>";
    if !trimmed.starts_with(think_open) {
        return None;
    }

    let Some(close_index) = trimmed.find(think_close) else {
        return Some(String::new());
    };
    let remainder =
        trimmed[close_index + think_close.len()..].trim_start_matches(['\r', '\n', ' ']);
    Some(remainder.to_string())
}
