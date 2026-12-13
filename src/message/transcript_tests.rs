use super::*;
use crate::test_support::TranscriptMessage as ChatMessage;

const TOOL: &str = "[Nov 6 07:54pm] gpt-6.1-sol | Bash `pwd`\n";

fn assert_same(actual: &Document, content: &str) {
    let mut expected = Document::default();
    expected.update(content, 600.0, 14.0);
    assert_eq!(
        actual.body_start, expected.body_start,
        "boundary for {content:?}"
    );
    let blocks = |doc: &Document| {
        doc.blocks
            .iter()
            .map(|b| (b.bytes.clone(), b.kind.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(blocks(actual), blocks(&expected), "blocks for {content:?}");
    assert_eq!(actual.source, content);
}

#[test]
fn assessment_streaming_and_every_truncation_match_reload() {
    let samples = [
        format!("{TOOL}\nFinal answer\n\n```rust\nlet 猫 = 1;\n```\nDone\n"),
        format!("{TOOL}```rust\n```\n```sh\necho x\n```\nDone"),
        format!(
            "{TOOL}\n{}\n[Nov 6 07:54pm] gpt-6.1-sol | Bash `done`\nFinal",
            "output\n".repeat(20)
        ),
        format!("{TOOL}````markdown\n```\nnested\n```\n````\nDone"),
        format!("{TOOL}{}\n```\n猫\n```", "長".repeat(1400)),
        format!("● [00:52:45] Execute pwd\noutput\n○ [00:52:46] Read README\n\nFinal"),
        format!(
            "{TOOL}[project][ref]\n\n```rust\nlet 猫 = 1;\n```\n\n[ref]: https://example.com\n"
        ),
        format!("{TOOL}Examples:\n\n- ```text\n  [Nov 6 07:54pm] example output\n  ```\n\nDone"),
    ];
    for content in samples {
        let boundaries: Vec<_> = (0..=content.len())
            .filter(|i| content.is_char_boundary(*i))
            .collect();
        let mut doc = Document::default();
        for &end in &boundaries {
            doc.update(&content[..end], 600.0, 14.0);
            assert_same(&doc, &content[..end]);
        }
        for &end in boundaries.iter().rev() {
            doc.update(&content[..end], 600.0, 14.0);
            assert_same(&doc, &content[..end]);
        }
    }
}

#[test]
fn assessment_status_rows_collapse_before_final_markdown() {
    for marker in ["●", "○", "◦", "•"] {
        let tools = format!(
            "{marker} [00:52:45] Execute [/bin/bash] pwd\noutput\n{marker} [00:52:46] Read README.md\n"
        );
        let mut doc = Document::default();
        doc.update(&format!("{tools}Final **answer**"), 600.0, 14.0);
        assert_eq!(doc.body_start, tools.len());
        assert!(
            doc.blocks[..doc.split()]
                .iter()
                .all(|b| b.kind == Kind::Activity)
        );
        assert_eq!(doc.blocks[doc.split()].kind, Kind::Markdown);
    }
}

#[test]
fn assessment_markdown_constructs_are_not_split_at_layout_limits() {
    let table = format!(
        "| Name | URL |\n| --- | --- |\n{}",
        "| project | [link](https://example.com) |\n".repeat(40)
    );
    let paragraph = format!("**{}**", "a ".repeat(1500));
    let reference = "[project][ref]\n\n[ref]: https://example.com\n".to_string();
    for body in [table, paragraph, reference] {
        let mut doc = Document::default();
        doc.update(&format!("{TOOL}{body}"), 600.0, 14.0);
        let blocks = &doc.blocks[doc.split()..];
        assert_eq!(
            blocks.len(),
            1,
            "a Markdown document must retain its parsing context"
        );
        assert_eq!(blocks[0].kind, Kind::Markdown);
        assert_eq!(&doc.source[blocks[0].bytes.clone()], body);
    }
}

#[test]
fn assessment_crlf_code_copy_preserves_contents_without_closing_carriage_return() {
    let mut doc = Document::default();
    doc.update(
        &format!("{TOOL}```rust\r\nlet 猫 = 1;\r\n```\r\n"),
        600.0,
        14.0,
    );
    assert_eq!(doc.code_text(1), "let 猫 = 1;");
}

#[test]
fn assessment_changed_width_invalidates_block_measurements() {
    let content = format!("{TOOL}{}", "long answer ".repeat(40));
    let mut doc = Document::default();
    doc.update(&content, 600.0, 14.0);
    let wide = doc.visible_height();
    for block in &mut doc.blocks {
        block.measured = true;
    }
    doc.update(&content, 180.0, 14.0);
    assert!(doc.visible_height() > wide);
    assert!(doc.blocks.iter().all(|b| !b.measured));
}

#[test]
fn assessment_empty_fenced_code_blocks_are_retained() {
    let mut doc = Document::default();
    doc.update(
        &format!("{TOOL}```rust\n```\n~~~sh\n~~~\nDone"),
        600.0,
        14.0,
    );
    let code = doc
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| matches!(b.kind, Kind::Code(_)))
        .map(|(i, _)| doc.code_text(i))
        .collect::<Vec<_>>();
    assert_eq!(code, vec!["", ""]);
}

#[test]
fn assessment_invisible_measurement_does_not_lay_out_offscreen_transcript() {
    let message = ChatMessage {
        content: TOOL.repeat(1000),
        is_user: false,
        timestamp: chrono::Utc::now(),
        command: None,
        retrieved_memory: None,
    };
    let mut markdown = MarkdownCache::default();
    let mut transcripts = TranscriptCache::default();
    let mut feedback = HashMap::new();
    let ctx = egui::Context::default();
    super::super::TEST_CONTENT_BYTES_LAID_OUT.with(|count| count.set(0));
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let mut measure = ui.new_child(egui::UiBuilder::new().invisible());
            super::super::render_message_in_viewport(
                &mut measure,
                &message,
                None,
                &mut markdown,
                &mut feedback,
                &mut transcripts,
                egui::Id::new("invisible-assessment"),
                true,
                &crate::message::RenderHooks::default(),
            );
        });
    });
    assert_eq!(
        super::super::TEST_CONTENT_BYTES_LAID_OUT.with(|count| count.get()),
        0
    );
}

#[test]
fn assessment_corrected_unicode_and_fences_match_reload() {
    let content = format!(
        "{TOOL}```rust\nlet 猫 = 1;\n```\nDone\n[Nov 6 07:55pm] gpt-6.1-sol | Bash `pwd`\nFinal"
    );
    for (start, ch) in content.char_indices() {
        let mut doc = Document::default();
        doc.update(&content, 600.0, 14.0);
        let mut edited = content.clone();
        edited.replace_range(start..start + ch.len_utf8(), "犬");
        doc.update(&edited, 600.0, 14.0);
        assert_same(&doc, &edited);
    }
}
