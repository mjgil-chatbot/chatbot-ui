use super::{
    PlaintextBlock, PlaintextRenderBlock, assistant_retrieved_memory_preview,
    base_markdown_content, escape_underscores_in_tool_names, format_standalone_json_message,
    is_standalone_json_message, normalize_code_language, normalized_markdown_content,
    plaintext_lines_for_render, prepare_plaintext_render_blocks, retrieved_memory_item_label,
    sanitized_stream_markdown_content, should_render_as_plaintext_stream,
    split_transcript_and_markdown,
};
use crate::test_support::TranscriptMessage as ChatMessage;
use chrono::Utc;

#[test]
fn assessment_malformed_terminal_escapes_preserve_unicode_without_panicking() {
    for content in ["\u{1b}猫", "answer \u{1b}🦀 end"] {
        let expected = content.replace('\u{1b}', "");
        assert_eq!(
            sanitized_stream_markdown_content(content).as_deref(),
            Some(expected.as_str())
        );
    }
}

#[test]
fn assessment_unfinished_think_blocks_do_not_leak_during_streaming() {
    assert_eq!(
        base_markdown_content("<think>private reasoning").as_ref(),
        ""
    );
    let tools = "[Nov 6 07:54pm] gpt-6.1-sol | Bash `pwd`\n";
    assert_eq!(
        base_markdown_content(&format!("{tools}\n<think>private reasoning")).as_ref(),
        tools.trim_end()
    );
}

#[test]
fn assessment_status_examples_inside_markdown_do_not_select_plaintext_rendering() {
    let content =
        "An example:\n\n```text\n● [00:52:45] Execute pwd\n```\n\n[docs](https://example.com)";
    assert!(!should_render_as_plaintext_stream(content));
    assert!(split_transcript_and_markdown(content).is_none());
}

#[test]
fn assessment_render_sanitization_preserves_markdown_whitespace() {
    let content = "Paragraph one.\n\nParagraph two.\n\n```python\nif True:\n    print('猫')\n\n    print('done')\n```";
    assert_eq!(sanitized_stream_markdown_content(content), None);
    let noisy = format!("\u{1b}[32m{content}\u{1b}[0m");
    assert_eq!(
        sanitized_stream_markdown_content(&noisy).as_deref(),
        Some(content)
    );
}

#[test]
fn assessment_terminal_cleanup_preserves_literal_spinner_instructions_in_code() {
    let content = "```text\nPress Ctrl+C to interrupt\n⠋ Analyzing 00s · Ctrl+C to interrupt\n```";
    assert_eq!(
        sanitized_stream_markdown_content(&format!("\u{1b}[32m{content}\u{1b}[0m")).as_deref(),
        Some(content)
    );
}

#[test]
fn assessment_tool_name_escaping_preserves_markdown_and_literal_code() {
    for content in [
        "__bold__ and mcp_bash_run",
        "`mcp__bash__run`",
        "```rust\nlet mcp__bash__run = 1;\n```",
        "[file](/tmp/mcp__bash__run.rs)",
        "[site](https://example.com/mcp__bash__run)",
        "<https://example.com/mcp__bash__run>",
        "https://example.com/mcp__bash__run",
    ] {
        assert_eq!(escape_underscores_in_tool_names(content), content);
    }
}

#[test]
fn assessment_plaintext_fences_keep_nested_delimiters_and_tilde_code() {
    let blocks = prepare_plaintext_render_blocks(
        "intro\n````markdown\n```rust\nlet x = 1;\n```\n````\n~~~sh\necho ok\n~~~\nend",
    );
    assert_eq!(
        blocks,
        vec![
            PlaintextRenderBlock::Text("intro\n".into()),
            PlaintextRenderBlock::Code {
                language: "markdown".into(),
                code: "```rust\nlet x = 1;\n```\n".into()
            },
            PlaintextRenderBlock::Code {
                language: "sh".into(),
                code: "echo ok\n".into()
            },
            PlaintextRenderBlock::Text("end".into()),
        ]
    );
}

#[test]
fn narrow_tool_activity_header_keeps_the_final_markdown_inside_the_message() {
    fn find_text<'a>(shape: &'a egui::Shape, needle: &str) -> Option<&'a egui::epaint::TextShape> {
        match shape {
            egui::Shape::Text(text) if text.galley.text().contains(needle) => Some(text),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find_text(shape, needle)),
            _ => None,
        }
    }

    let job_id = "0123456789abcdef0123456789abcdef";
    let message = ChatMessage {
        content: format!(
            "[Nov 6 07:54pm] MiniMax | Bash `pwd`\n\n**Job status:** `{job_id}` is running."
        ),
        is_user: false,
        timestamp: Utc::now(),
        command: None,
        retrieved_memory: None,
    };
    let mut markdown = super::MarkdownCache::default();
    let mut transcripts = super::TranscriptCache::default();
    let mut feedback = std::collections::HashMap::new();
    let mut right = 0.0_f32;
    let output = egui::Context::default().run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(220.0, 600.0),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                right = ui.max_rect().right();
                super::render_message_in_viewport(
                    ui,
                    &message,
                    None,
                    &mut markdown,
                    &mut feedback,
                    &mut transcripts,
                    egui::Id::new("narrow-tool-activity"),
                    false,
                    &crate::message::RenderHooks::default(),
                );
            });
        },
    );
    for needle in ["Tool calls and intermediate responses", job_id] {
        let (text, clip) = output
            .shapes
            .iter()
            .find_map(|shape| {
                find_text(&shape.shape, needle).map(|text| (text, shape.clip_rect.right()))
            })
            .expect("activity header and final answer must both render");
        assert!(text.galley.rows.len() > 1);
        for row in &text.galley.rows {
            assert!(
                text.pos.x + row.rect.right() <= right.min(clip) + 0.5,
                "row {:?} extends past the message",
                row.text(),
            );
        }
    }
}

fn code_copy_buttons(shapes: &[egui::epaint::ClippedShape]) -> Vec<egui::Pos2> {
    fn collect(shape: &egui::Shape, positions: &mut Vec<egui::Pos2>) {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == "🗐" => {
                positions.push(text.visual_bounding_rect().center());
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, positions);
                }
            }
            _ => {}
        }
    }
    let mut positions = Vec::new();
    for shape in shapes {
        collect(&shape.shape, &mut positions);
    }
    positions
}

fn click_code_copy_button(render: &mut impl FnMut(&mut egui::Ui), button_index: usize) -> String {
    let ctx = egui::Context::default();
    let mut frame = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 1000.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| render(ui));
            },
        )
    };
    let _ = frame(Vec::new());
    let output = frame(Vec::new());
    let buttons = code_copy_buttons(&output.shapes);
    let pos = *buttons
        .get(button_index)
        .expect("code block must have a visible copy button");
    let output = frame(vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        },
    ]);
    output.platform_output.copied_text
}

#[test]
fn plaintext_code_copy_button_copies_only_its_own_block() {
    let content =
        "intro\n```sh\necho first\n```\nbetween\n```rust\nlet 猫 = 42;\n  indented\n```\noutro";
    let copied = click_code_copy_button(&mut |ui| super::render_plaintext_stream(ui, content), 1);
    assert_eq!(copied, "let 猫 = 42;\n  indented");
}

#[test]
fn markdown_code_copy_button_copies_only_the_code() {
    let mut cache = super::MarkdownCache::default();
    let copied = click_code_copy_button(
        &mut |ui| {
            super::render_markdown(
                ui,
                &mut cache,
                "```rust\nlet 猫 = 42;\n```",
                "copy-markdown",
            );
        },
        0,
    );
    assert_eq!(copied, "let 猫 = 42;");
}

#[test]
fn transcript_code_copy_button_copies_the_whole_fence_across_layout_chunks() {
    let code = "    let 猫 = 42;\n".repeat(20);
    let message = ChatMessage {
        content: format!(
            "[Oct 16 01:28pm] GPT-5.4 | Bash `cat`\n```rust\n{code}```\n```rust\nother block\n```\nDone"
        ),
        is_user: false,
        timestamp: Utc::now(),
        command: None,
        retrieved_memory: None,
    };
    let mut markdown = super::MarkdownCache::default();
    let mut transcripts = super::TranscriptCache::default();
    let mut feedback = std::collections::HashMap::new();
    for button_index in 0..2 {
        let copied = click_code_copy_button(
            &mut |ui| {
                super::render_message_in_viewport(
                    ui,
                    &message,
                    None,
                    &mut markdown,
                    &mut feedback,
                    &mut transcripts,
                    egui::Id::new("copy-transcript"),
                    true,
                    &crate::message::RenderHooks::default(),
                );
            },
            button_index,
        );
        assert_eq!(copied, code.strip_suffix('\n').unwrap());
    }
}

#[test]
fn standalone_json_object_is_detected() {
    assert!(is_standalone_json_message("{\"ok\":true}"));
}

#[test]
fn markdown_wrapped_json_is_not_treated_as_raw_json() {
    assert!(!is_standalone_json_message("```json\n{\"ok\":true}\n```"));
}

#[test]
fn normal_markdown_message_is_not_treated_as_raw_json() {
    assert!(!is_standalone_json_message(
        "Here is `code` and **markdown**."
    ));
}

#[test]
fn standalone_json_is_pretty_printed() {
    let formatted = format_standalone_json_message("{\"z\":true,\"a\":[1,2]}")
        .expect("valid standalone JSON should be formatted");
    assert!(formatted.contains("\n  "));
    assert!(
        formatted.find("\"z\"").unwrap() < formatted.find("\"a\"").unwrap(),
        "pretty formatting should preserve the original key order"
    );
}

#[test]
fn escape_underscores_in_tool_names_basic() {
    assert_eq!(
        escape_underscores_in_tool_names("mcp__bash__run"),
        "mcp\\_\\_bash\\_\\_run"
    );
}

#[test]
fn escape_underscores_in_tool_names_multiple() {
    assert_eq!(
        escape_underscores_in_tool_names("mcp__bash__run and mcp__read__file"),
        "mcp\\_\\_bash\\_\\_run and mcp\\_\\_read\\_\\_file"
    );
}

#[test]
fn escape_underscores_preserves_single_underscores() {
    assert_eq!(
        escape_underscores_in_tool_names("some_variable_name"),
        "some_variable_name"
    );
}

#[test]
fn escape_underscores_no_change_without_double() {
    assert_eq!(
        escape_underscores_in_tool_names("Hello world"),
        "Hello world"
    );
}

#[test]
fn plaintext_stream_detection_handles_ansi_spinner_noise() {
    let input = "\u{1b}[2K⠋ Analyzing 00s · Ctrl+C to interrupt\rplain";
    assert!(!should_render_as_plaintext_stream(input));
    assert_eq!(
        sanitized_stream_markdown_content(input).as_deref(),
        Some("plain")
    );
}

#[test]
fn plaintext_block_parser_extracts_fenced_code() {
    let blocks = PlaintextBlock::parse("alpha\n```rust\nfn main() {}\n```\nomega\n");
    assert_eq!(blocks.len(), 3);
    match &blocks[1] {
        PlaintextBlock::Code { language, code } => {
            assert_eq!(language.as_deref(), Some("rust"));
            assert_eq!(code, "fn main() {}\n");
        }
        PlaintextBlock::Text(_) => panic!("expected code block"),
    }
}

#[test]
fn normalize_code_language_defaults_plaintext_to_shell() {
    assert_eq!(normalize_code_language(None), "sh");
    assert_eq!(normalize_code_language(Some("text")), "sh");
    assert_eq!(normalize_code_language(Some("rust")), "rust");
}

#[test]
fn prepare_plaintext_render_blocks_extracts_fenced_code_for_ui_path() {
    let blocks = prepare_plaintext_render_blocks("intro\n```rust\nfn main() {}\n```\noutro\n");
    assert_eq!(
        blocks,
        vec![
            PlaintextRenderBlock::Text("intro\n".to_string()),
            PlaintextRenderBlock::Code {
                language: "rust".to_string(),
                code: "fn main() {}\n".to_string(),
            },
            PlaintextRenderBlock::Text("outro\n".to_string()),
        ]
    );
}

#[test]
fn prepare_plaintext_render_blocks_normalizes_plaintext_code_language() {
    let blocks = prepare_plaintext_render_blocks("```text\nls -la\n```");
    assert_eq!(
        blocks,
        vec![PlaintextRenderBlock::Code {
            language: "sh".to_string(),
            code: "ls -la\n".to_string(),
        }]
    );
}

#[test]
fn assistant_retrieved_memory_preview_uses_previous_user_message() {
    let previous = ChatMessage {
        content: "question".to_string(),
        is_user: true,
        timestamp: Utc::now(),
        command: None,
        retrieved_memory: Some(
            "- [session=chat role=assistant time=2026-05-19T12:00:00Z] prior fix".to_string(),
        ),
    };
    let assistant = ChatMessage {
        content: "answer".to_string(),
        is_user: false,
        timestamp: Utc::now(),
        command: None,
        retrieved_memory: None,
    };

    assert_eq!(
        assistant_retrieved_memory_preview(&assistant, Some(&previous)),
        Some("- [session=chat role=assistant time=2026-05-19T12:00:00Z] prior fix")
    );
}

#[test]
fn retrieved_memory_item_label_counts_non_empty_lines() {
    assert_eq!(
        retrieved_memory_item_label("- first\n\n- second\n"),
        "2 items".to_string()
    );
}

#[test]
fn transcript_style_streams_stay_plaintext() {
    let input = "● [00:52:45] Execute [/bin/bash] ls -la crates/";
    assert!(should_render_as_plaintext_stream(input));
    assert!(sanitized_stream_markdown_content(input).is_none());
}

#[test]
fn transcript_preamble_with_markdown_body_splits_rendering() {
    let input = "● [00:52:45] Execute [/bin/bash] ls -la crates/\nAll done! Let me provide a summary.\n## Summary\n- item\n```rust\nfn main() {}\n```";
    let split = split_transcript_and_markdown(input).expect("expected mixed render split");
    assert_eq!(
        split.plaintext_preamble.as_deref(),
        Some("● [00:52:45] Execute [/bin/bash] ls -la crates/")
    );
    assert_eq!(
        split.markdown_body.as_deref(),
        Some("All done! Let me provide a summary.\n## Summary\n- item\n```rust\nfn main() {}\n```")
    );
}

#[test]
fn transcript_preamble_with_ascii_table_and_fenced_code_splits_rendering() {
    let input = "● [03:11:37] MUSE [Agent] Create a concise rollout plan\n● [03:11:39] Read README.md\nThe muse agent completed the task.\n+-------+--------+\n| Phase | Focus  |\n+-------+--------+\n```rust\nfn main() {}\n```";
    let split = split_transcript_and_markdown(input).expect("expected mixed render split");
    assert_eq!(
        split.plaintext_preamble.as_deref(),
        Some(
            "● [03:11:37] MUSE [Agent] Create a concise rollout plan\n● [03:11:39] Read README.md"
        )
    );
    assert_eq!(
        split.markdown_body.as_deref(),
        Some(
            "The muse agent completed the task.\n+-------+--------+\n| Phase | Focus  |\n+-------+--------+\n```rust\nfn main() {}\n```"
        )
    );
}

#[test]
fn prepare_plaintext_render_blocks_keeps_transcript_lines_outside_code_block() {
    let blocks = prepare_plaintext_render_blocks(
        "● [03:11:37] MUSE [Agent] Create a concise rollout plan\n+-------+--------+\n| Phase | Focus  |\n+-------+--------+\n```rust\nfn main() {}\n```",
    );
    assert_eq!(blocks.len(), 2);
    assert_eq!(
        blocks[0],
        PlaintextRenderBlock::Text(
            "● [03:11:37] MUSE [Agent] Create a concise rollout plan\n+-------+--------+\n| Phase | Focus  |\n+-------+--------+\n"
                .to_string()
        )
    );
    assert_eq!(
        blocks[1],
        PlaintextRenderBlock::Code {
            language: "rust".to_string(),
            code: "fn main() {}\n".to_string(),
        }
    );
}

#[test]
fn plaintext_lines_for_render_preserves_transcript_newlines() {
    assert_eq!(
        plaintext_lines_for_render(
            "● [03:11:37] Execute [/bin/bash] pwd\n● [03:11:39] Execute [/bin/bash] uname -a\n"
        ),
        vec![
            "● [03:11:37] Execute [/bin/bash] pwd",
            "● [03:11:39] Execute [/bin/bash] uname -a",
        ]
    );
}

#[test]
fn standard_tool_summary_markdown_uses_hard_breaks() {
    assert_eq!(
        normalized_markdown_content(
            "[May 19 12:02am] MM-2.7 agent started\n[May 19 12:02am] MM-2.7 | Bash `pwd`\n[May 19 12:02am] MM-2.7 | Bash `pwd` | /tmp"
        )
        .as_ref(),
        "[May 19 12:02am] MM-2.7 agent started  \n[May 19 12:02am] MM-2.7 | Bash `pwd`  \n[May 19 12:02am] MM-2.7 | Bash `pwd` | /tmp  "
    );
}

#[test]
fn standard_tool_summary_markdown_preserves_body_markdown() {
    assert_eq!(
        normalized_markdown_content(
            "[May 19 12:02am] GPT-5.4 agent started\n[May 19 12:02am] GPT-5.4 | Bash `pwd`\n\n## Summary\n- item"
        )
        .as_ref(),
        "[May 19 12:02am] GPT-5.4 agent started  \n[May 19 12:02am] GPT-5.4 | Bash `pwd`  \n\n## Summary\n- item"
    );
}

#[test]
fn timestamped_text_delta_markdown_uses_hard_breaks() {
    assert_eq!(
        normalized_markdown_content(
            "[May 19 01:28am] I'll abide by `AGENTS.md`.\n[May 19 01:28am] Then I'll inspect the relevant code paths.\n\n## Summary\n- item"
        )
        .as_ref(),
        "[May 19 01:28am] I'll abide by `AGENTS.md`.  \n[May 19 01:28am] Then I'll inspect the relevant code paths.  \n\n## Summary\n- item"
    );
}

#[test]
fn ordinary_pipe_markdown_is_unchanged() {
    assert_eq!(
        normalized_markdown_content("Summary | details\nNext line").as_ref(),
        "Summary | details\nNext line"
    );
}

#[test]
fn base_markdown_content_strips_leading_think_block() {
    assert_eq!(
        base_markdown_content(
            "<think>Need to inspect the code first.</think>\n\nVisible final answer"
        )
        .as_ref(),
        "Visible final answer"
    );
}

#[test]
fn normalized_markdown_content_strips_think_after_transcript_preamble() {
    assert_eq!(
        normalized_markdown_content(
            "[May 19 12:02am] MM-2.7 agent started\n\n<think>Need to inspect the code first.</think>\n\n## Summary\n- item"
        )
        .as_ref(),
        "[May 19 12:02am] MM-2.7 agent started  \n\n## Summary\n- item"
    );
}

#[test]
fn normalized_markdown_content_sanitizes_tool_transcript_sample() {
    let normalized = normalized_markdown_content(
        "[May 23 06:34pm] GPT-5.4 | ReadFile `sample.txt` | <!-- sample output --> sample_bootstrap wasm_loader\n\n## Summary\n- Preserve transcript wrapping",
    );

    assert!(normalized.contains(r"\<!-- sample output --\>"));
    assert!(normalized.contains(r"sample\_bootstrap"));
    assert!(normalized.contains(r"wasm\_loader"));
    assert!(normalized.contains("## Summary\n- Preserve transcript wrapping"));
}

#[test]
fn normalized_markdown_content_preserves_inline_code_inside_transcript_lines() {
    assert_eq!(
        normalized_markdown_content(
            "[May 23 06:34pm] GPT-5.4 | Bash `python -c \"print(alpha_beta < gamma)\"`\n\n## Summary\n- item"
        )
        .as_ref(),
        "[May 23 06:34pm] GPT-5.4 | Bash `python -c \"print(alpha_beta < gamma)\"`  \n\n## Summary\n- item"
    );
}

#[test]
fn normalized_markdown_content_escapes_emphasis_in_transcript_but_not_body() {
    assert_eq!(
        normalized_markdown_content(
            "[May 23 06:34pm] I saw *alpha* and __beta__ in the transcript.\n\n## Summary\n- keep **body markdown**"
        )
        .as_ref(),
        "[May 23 06:34pm] I saw \\*alpha\\* and \\_\\_beta\\_\\_ in the transcript.  \n\n## Summary\n- keep **body markdown**"
    );
}

#[test]
fn render_options_remap_text_and_txt_to_shell() {
    assert_eq!(
        super::CHAT_MARKDOWN_OPTIONS.default_code_language,
        Some("sh")
    );
    assert_eq!(
        super::CHAT_MARKDOWN_OPTIONS.code_language_overrides,
        &[("text", "sh"), ("txt", "sh")]
    );
}
