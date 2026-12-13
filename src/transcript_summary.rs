use std::borrow::Cow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StandardTranscriptSplit {
    pub transcript: String,
    pub markdown_body: String,
    pub line_count: usize,
}

pub(crate) fn split_standard_transcript_and_markdown(
    content: &str,
) -> Option<StandardTranscriptSplit> {
    let lines: Vec<&str> = content.split('\n').collect();
    let transcript_line_count = leading_standard_transcript_line_count(content);

    if transcript_line_count == 0 || transcript_line_count >= lines.len() {
        return None;
    }

    let markdown_body = lines[transcript_line_count..]
        .join("\n")
        .trim_start_matches(['\r', '\n'])
        .to_string();
    if markdown_body.trim().is_empty() {
        return None;
    }

    Some(StandardTranscriptSplit {
        transcript: lines[..transcript_line_count].join("\n"),
        markdown_body,
        line_count: transcript_line_count,
    })
}

pub(crate) fn hard_break_standard_transcript_lines(content: &str) -> Cow<'_, str> {
    let transcript_lines = leading_standard_transcript_line_count(content);

    if transcript_lines == 0 {
        return Cow::Borrowed(content);
    }

    let mut normalized = String::with_capacity(content.len() + transcript_lines * 6);
    for (index, line) in content.split('\n').enumerate() {
        if index > 0 {
            normalized.push('\n');
        }
        if index < transcript_lines {
            normalized.push_str(&escape_transcript_markdown_line(line));
        } else {
            normalized.push_str(line);
        }
        if index < transcript_lines {
            normalized.push_str("  ");
        }
    }
    Cow::Owned(normalized)
}

fn leading_standard_transcript_line_count(content: &str) -> usize {
    let mut prefix = StandardTranscriptPrefix::default();
    let mut lines = content
        .lines()
        .enumerate()
        .skip_while(|(_, line)| line.trim().is_empty());
    let Some((first, line)) = lines.next() else {
        return 0;
    };
    if !prefix.consume(line) {
        return 0;
    }
    lines
        .filter_map(|(index, line)| prefix.consume(line).then_some(index + 1))
        .last()
        .unwrap_or(first + 1)
}

/// Tracks inline tool arguments that continue beyond their timestamped row.
/// Narrative rows do not open arguments, so an unmatched prose backtick cannot
/// hide the final answer. A new activity row resets a truncated argument.
#[derive(Clone, Copy, Default)]
pub(crate) struct StandardTranscriptPrefix {
    argument_ticks: Option<usize>,
    body_fence: Option<(tmc::MarkdownFence, usize)>,
}

impl StandardTranscriptPrefix {
    pub(crate) fn consume(&mut self, line: &str) -> bool {
        let trimmed = line.trim_start();
        // Timestamped examples inside the final answer's code fences are body
        // text. Outside fences, later activity rows recover multiline output
        // whose continuation lines have no timestamp of their own.
        if let Some((fence, indent)) = self.body_fence {
            let unindented =
                if line.bytes().take(indent).all(|byte| byte == b' ') && line.len() >= indent {
                    &line[indent..]
                } else {
                    line
                };
            if fence.closes(unindented) {
                self.body_fence = None;
            }
            return false;
        }
        let indented_code = line.starts_with([' ', '\t']);
        if !indented_code
            && (is_standard_markdown_transcript_line(trimmed) || is_transcript_status_line(trimmed))
        {
            self.argument_ticks = None;
            let detail = strip_standard_transcript_timestamp_prefix(trimmed);
            if let Some((model, arguments)) = detail.split_once(" | ") {
                if looks_like_standard_model_label(model.trim()) {
                    self.scan_argument_ticks(arguments);
                }
            }
            return true;
        }
        if self.argument_ticks.is_some() {
            self.scan_argument_ticks(line);
            return true;
        }
        self.body_fence = body_fence_opening(line);
        false
    }

    fn scan_argument_ticks(&mut self, text: &str) {
        let mut bytes = text.bytes().peekable();
        while let Some(byte) = bytes.next() {
            if byte == b'\\' {
                bytes.next();
                continue;
            }
            // A result suffix is output, not another inline argument.
            if byte == b'|' && self.argument_ticks.is_none() {
                break;
            }
            if byte != b'`' {
                continue;
            }
            let mut length = 1;
            while bytes.peek() == Some(&b'`') {
                bytes.next();
                length += 1;
            }
            match self.argument_ticks {
                Some(open) if open == length => self.argument_ticks = None,
                None => self.argument_ticks = Some(length),
                _ => {}
            }
        }
    }
}

pub(crate) fn is_transcript_status_line(line: &str) -> bool {
    let Some(rest) = ["● [", "○ [", "◦ [", "• ["]
        .iter()
        .find_map(|prefix| line.strip_prefix(prefix))
    else {
        return false;
    };
    let Some((time, detail)) = rest.split_once("] ") else {
        return false;
    };
    let bytes = time.as_bytes();
    if bytes.len() != 8
        || detail.is_empty()
        || bytes[2] != b':'
        || bytes[5] != b':'
        || ![0, 1, 3, 4, 6, 7]
            .iter()
            .all(|i| bytes[*i].is_ascii_digit())
    {
        return false;
    }
    let number = |start| (bytes[start] - b'0') * 10 + bytes[start + 1] - b'0';
    number(0) <= 23 && number(3) <= 59 && number(6) <= 59
}

fn body_fence_opening(line: &str) -> Option<(tmc::MarkdownFence, usize)> {
    if line.starts_with("    ") || line.starts_with('\t') {
        return None;
    }
    if let Some((fence, _)) = tmc::MarkdownFence::opening(line) {
        return Some((fence, 0));
    }
    // Fenced examples can start on a list marker. Their continuation lines
    // carry the list indentation, including the closing fence.
    let mut rest = line.trim_start_matches(' ');
    loop {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let marker = if ["- ", "* ", "+ "]
            .iter()
            .any(|prefix| rest.starts_with(prefix))
        {
            2
        } else if digits > 0
            && matches!(rest.as_bytes().get(digits), Some(b'.' | b')'))
            && rest.as_bytes().get(digits + 1) == Some(&b' ')
        {
            digits + 2
        } else {
            return None;
        };
        rest = rest[marker..].trim_start_matches(' ');
        if let Some((fence, _)) = tmc::MarkdownFence::opening(rest) {
            return Some((fence, line.len() - rest.len()));
        }
    }
}

fn escape_transcript_markdown_line(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut escaped = String::with_capacity(line.len() + 8);
    let mut open_ticks: Option<usize> = None;
    let mut index = 0usize;

    while index < chars.len() {
        if chars[index] == '`' {
            let start = index;
            while index < chars.len() && chars[index] == '`' {
                escaped.push(chars[index]);
                index += 1;
            }
            let run_len = index - start;
            match open_ticks {
                Some(open_len) if open_len == run_len => open_ticks = None,
                None => open_ticks = Some(run_len),
                _ => {}
            }
            continue;
        }

        let ch = chars[index];
        if open_ticks.is_none() && matches!(ch, '\\' | '*' | '_' | '<' | '>') {
            escaped.push('\\');
        }
        escaped.push(ch);
        index += 1;
    }

    escaped
}

pub(crate) fn is_standard_markdown_transcript_line(line: &str) -> bool {
    let stripped = strip_standard_transcript_timestamp_prefix(line);
    if stripped.len() != line.len() {
        return !stripped.is_empty();
    }
    if let Some(model) = stripped.strip_suffix(" agent started") {
        return looks_like_standard_model_label(model.trim_end());
    }
    if let Some((model, _detail)) = stripped.split_once(" | ") {
        return looks_like_standard_model_label(model.trim());
    }
    false
}

fn strip_standard_transcript_timestamp_prefix(line: &str) -> &str {
    let bytes = line.as_bytes();
    if bytes.len() < 16 || bytes[0] != b'[' {
        return line;
    }
    if !bytes[1].is_ascii_alphabetic()
        || !bytes[2].is_ascii_alphabetic()
        || !bytes[3].is_ascii_alphabetic()
    {
        return line;
    }
    if bytes[4] != b' ' {
        return line;
    }
    let mut index = 5usize;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index == 5 || index + 9 > bytes.len() || bytes[index] != b' ' {
        return line;
    }
    if !bytes[index + 1].is_ascii_digit()
        || !bytes[index + 2].is_ascii_digit()
        || bytes[index + 3] != b':'
        || !bytes[index + 4].is_ascii_digit()
        || !bytes[index + 5].is_ascii_digit()
        || !bytes[index + 6].is_ascii_lowercase()
        || !bytes[index + 7].is_ascii_lowercase()
    {
        return line;
    }
    if bytes[index + 8] != b']' || index + 9 >= bytes.len() || bytes[index + 9] != b' ' {
        return line;
    }
    let month = &line[1..4];
    let day = line[5..index].parse::<u8>().unwrap_or(0);
    let hour = (bytes[index + 1] - b'0') * 10 + bytes[index + 2] - b'0';
    let minute = (bytes[index + 4] - b'0') * 10 + bytes[index + 5] - b'0';
    if ![
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .contains(&month)
        || !(1..=31).contains(&day)
        || !(1..=12).contains(&hour)
        || minute > 59
        || !matches!(&bytes[index + 6..index + 8], b"am" | b"pm")
    {
        return line;
    }
    &line[index + 10..]
}

fn looks_like_standard_model_label(label: &str) -> bool {
    if label.is_empty()
        || label.len() > 24
        || !label.chars().any(|ch| ch.is_ascii_alphabetic())
        || !label
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '.' | '-' | '+'))
    {
        return false;
    }

    let lower = label.to_ascii_lowercase();
    label.chars().any(|ch| ch.is_ascii_digit())
        || (label.starts_with("G-")
            && label[2..]
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_uppercase()))
        || [
            "gpt", "gemini", "sonnet", "haiku", "opus", "claude", "minimax", "kimi", "codex",
            "qwen", "deepseek", "mistral", "llama", "g-hydro", "g-neon", "g-carbon", "g-orch",
            "g-argon",
        ]
        .iter()
        .any(|token| lower.contains(token))
}

#[cfg(test)]
mod tests {
    use super::{
        StandardTranscriptSplit, hard_break_standard_transcript_lines,
        split_standard_transcript_and_markdown,
    };

    #[test]
    fn split_standard_transcript_and_markdown_extracts_leading_transcript() {
        assert_eq!(
            split_standard_transcript_and_markdown(
                "[May 19 01:28am] GPT-5.4 | Bash `pwd`\n[May 19 01:28am] GPT-5.4 | Bash `uname -a`\n\n## Summary\n- item"
            ),
            Some(StandardTranscriptSplit {
                transcript: "[May 19 01:28am] GPT-5.4 | Bash `pwd`\n[May 19 01:28am] GPT-5.4 | Bash `uname -a`".to_string(),
                markdown_body: "## Summary\n- item".to_string(),
                line_count: 2,
            })
        );
    }

    #[test]
    fn split_standard_transcript_and_markdown_keeps_tool_calls_and_text_deltas_together() {
        assert_eq!(
            split_standard_transcript_and_markdown(
                "[May 19 01:28am] GPT-5.4 agent started\n[May 19 01:28am] GPT-5.4 | Bash `sed -n '1,260p' src/snapshot.rs`\n[May 19 01:28am] I’ll inspect the architecture docs before editing.\n\n## Summary\n- fixed"
            ),
            Some(StandardTranscriptSplit {
                transcript: "[May 19 01:28am] GPT-5.4 agent started\n[May 19 01:28am] GPT-5.4 | Bash `sed -n '1,260p' src/snapshot.rs`\n[May 19 01:28am] I’ll inspect the architecture docs before editing.".to_string(),
                markdown_body: "## Summary\n- fixed".to_string(),
                line_count: 3,
            })
        );
    }

    #[test]
    fn split_standard_transcript_and_markdown_ignores_transcript_only_content() {
        assert_eq!(
            split_standard_transcript_and_markdown(
                "[May 19 01:28am] GPT-5.4 | Bash `pwd`\n[May 19 01:28am] GPT-5.4 | Bash `uname -a`"
            ),
            None
        );
    }

    #[test]
    fn hard_break_standard_transcript_lines_preserves_markdown_newlines() {
        assert_eq!(
            hard_break_standard_transcript_lines(
                "[May 19 12:02am] MM-2.7 agent started\n[May 19 12:02am] MM-2.7 | Bash `pwd`\n\n## Summary\n- item"
            )
            .as_ref(),
            "[May 19 12:02am] MM-2.7 agent started  \n[May 19 12:02am] MM-2.7 | Bash `pwd`  \n\n## Summary\n- item"
        );
    }

    #[test]
    fn hard_break_standard_transcript_lines_escapes_markdown_hazards_outside_code() {
        assert_eq!(
            hard_break_standard_transcript_lines(
                "[May 23 06:34pm] GPT-5.4 | Tool | <!-- SPDX-License-Identifier: MPL-2.0 -->\n[May 23 06:34pm] The runtime is missing wasm_loader helpers.\n\n## Summary\n- item"
            )
            .as_ref(),
            "[May 23 06:34pm] GPT-5.4 | Tool | \\<!-- SPDX-License-Identifier: MPL-2.0 --\\>  \n[May 23 06:34pm] The runtime is missing wasm\\_loader helpers.  \n\n## Summary\n- item"
        );
    }

    #[test]
    fn hard_break_standard_transcript_lines_preserves_inline_code_content() {
        assert_eq!(
            hard_break_standard_transcript_lines(
                "[May 23 06:34pm] GPT-5.4 | Bash `python -c \"print(alpha_beta < gamma)\"`\n\n## Summary\n- item"
            )
            .as_ref(),
            "[May 23 06:34pm] GPT-5.4 | Bash `python -c \"print(alpha_beta < gamma)\"`  \n\n## Summary\n- item"
        );
    }

    #[test]
    fn hard_break_standard_transcript_lines_escapes_emphasis_markers_in_narrative_rows() {
        assert_eq!(
            hard_break_standard_transcript_lines(
                "[May 23 06:34pm] I saw *alpha* and __beta__ in the raw output.\n\n## Summary\n- item"
            )
            .as_ref(),
            "[May 23 06:34pm] I saw \\*alpha\\* and \\_\\_beta\\_\\_ in the raw output.  \n\n## Summary\n- item"
        );
    }

    #[test]
    fn split_standard_transcript_and_markdown_accepts_generic_tool_rows() {
        assert_eq!(
            split_standard_transcript_and_markdown(
                "[May 23 06:34pm] GPT-5.4 | Tool | /workspace/bin/semble\n[May 23 06:34pm] GPT-5.4 | Tool | <!-- SPDX-License-Identifier: MPL-2.0 -->\n\n## Summary\n- item"
            ),
            Some(StandardTranscriptSplit {
                transcript: "[May 23 06:34pm] GPT-5.4 | Tool | /workspace/bin/semble\n[May 23 06:34pm] GPT-5.4 | Tool | <!-- SPDX-License-Identifier: MPL-2.0 -->".to_string(),
                markdown_body: "## Summary\n- item".to_string(),
                line_count: 2,
            })
        );
    }
}

#[cfg(test)]
#[path = "transcript_summary_tests.rs"]
mod multiline_tests;
