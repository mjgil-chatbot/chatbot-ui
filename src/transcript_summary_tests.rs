use super::*;

#[test]
fn assessment_indented_list_fence_literals_do_not_capture_later_tools() {
    let tool = "[Nov 6 07:54pm] gpt-6.1-sol | Bash `pwd`";
    let content = format!("{tool}\nExample:\n\n    - ```text\n    literal\n\n{tool}\nFinal");
    assert_eq!(
        split_standard_transcript_and_markdown(&content)
            .unwrap()
            .markdown_body,
        "Final"
    );
}

#[test]
fn assessment_nested_list_examples_keep_their_markdown_and_allow_later_activity() {
    let tool = "[Nov 6 07:54pm] gpt-6.1-sol | Bash `pwd`";
    for example in [
        "- An example:\n  [Nov 6 07:54pm] example output\n",
        "- ```text\n  [Nov 6 07:54pm] example output\n  ```\n",
        "1. ~~~~text\n   ● [00:52:45] Execute example\n   ~~~~\n",
    ] {
        let body = format!("Examples:\n\n{example}\nDone");
        let split = split_standard_transcript_and_markdown(&format!("{tool}\n{body}")).unwrap();
        assert_eq!(split.markdown_body, body);
        let resumed = format!("{tool}\n{body}\n{tool}\nFinal");
        assert_eq!(
            split_standard_transcript_and_markdown(&resumed)
                .unwrap()
                .markdown_body,
            "Final"
        );
    }
}

#[test]
fn assessment_bulleted_links_and_indented_examples_are_not_activity() {
    for content in [
        "• [documentation](https://example.com)",
        "● [documentation](https://example.com)",
        "    [Nov 6 07:54pm] an indented example",
        "\t[Nov 6 07:54pm] another example",
    ] {
        assert!(!crate::message::transcript::supports(content), "{content}");
    }
}

#[test]
fn assessment_leading_blank_lines_do_not_change_transcript_detection() {
    let tools = "\n\n[Nov 6 07:54pm] gpt-6.1-sol | Bash `pwd`";
    let split =
        split_standard_transcript_and_markdown(&format!("{tools}\n\nFinal answer")).unwrap();
    assert_eq!(split.transcript, tools);
    assert_eq!(split.markdown_body, "Final answer");
}

#[test]
fn assessment_numeric_table_rows_are_not_model_labels() {
    assert!(!is_standard_markdown_transcript_line("2026 | 42"));
    assert_eq!(
        split_standard_transcript_and_markdown("2026 | 42\n--- | ---\n2025 | 12"),
        None
    );
}

#[test]
fn assessment_invalid_timestamps_are_not_transcript_rows() {
    for line in [
        "[abc 6 07:54pm] text",
        "[Nov 99 07:54pm] text",
        "[Nov 6 27:54pm] text",
        "[Nov 6 07:99pm] text",
        "[Nov 6 07:54zz] text",
    ] {
        assert!(!is_standard_markdown_transcript_line(line), "{line}");
    }
}

#[test]
fn assessment_tool_result_backticks_do_not_consume_final_answer() {
    let tools = "[Nov 6 07:54pm] gpt-6.1-sol | Bash `pwd` | output contains an unmatched `";
    let split = split_standard_transcript_and_markdown(&format!("{tools}\nFinal answer"))
        .expect("tool result text cannot open a multiline argument");
    assert_eq!(split.markdown_body, "Final answer");
}

#[test]
fn assessment_indented_timestamp_examples_stay_in_final_markdown() {
    let tools = "[Nov 6 07:54pm] gpt-6.1-sol | Bash `pwd`";
    let answer = "An example:\n\n    [Nov 6 07:54pm] example output\n\nDone";
    let split = split_standard_transcript_and_markdown(&format!("{tools}\n{answer}")).unwrap();
    assert_eq!(split.markdown_body, answer);
}

#[test]
fn installer_output_stays_in_transcript_before_final_commit_link() {
    let content = crate::message::MULTILINE_TOOL_TRANSCRIPT_FIXTURE;
    let (tools, answer) = content.split_once("\nRebuilt, verified").unwrap();
    let split = split_standard_transcript_and_markdown(content).unwrap();
    assert_eq!(split.transcript, tools);
    assert_eq!(split.markdown_body, format!("Rebuilt, verified{answer}"));
}

#[test]
fn final_answer_fenced_transcript_examples_stay_in_markdown() {
    let tools = "[Nov 6 07:54pm] gpt-6.1-sol | Bash `pwd`";
    for fence in ["```", "~~~~"] {
        let answer =
            format!("Final answer\n\n{fence}text\n[Nov 6 07:54pm] example output\n{fence}\nDone");
        let split = split_standard_transcript_and_markdown(&format!("{tools}\n{answer}")).unwrap();
        assert_eq!(split.transcript, tools);
        assert_eq!(split.markdown_body, answer);
    }
}

#[test]
fn ordinary_markdown_with_a_timestamped_example_has_no_transcript_prefix() {
    assert_eq!(
        split_standard_transcript_and_markdown(
            "An example transcript follows:\n[Nov 6 07:54pm] example output\nDone"
        ),
        None
    );
}

pub(super) const TOOLS: &str = "[Oct 29 09:27am] gpt-6.1-sol agent started\n[Oct 29 09:27am] gpt-6.1-sol | run test project_path=`/workspace` | command=`bash -c set -euo pipefail\nset ...`\n[Oct 29 09:27am] gpt-6.1-sol | run test project_path=`/workspace` | command=`bash -c set -euo pipefail\nset ...` | test succeeded in 1.60s\n[Oct 29 09:28am] gpt-6.1-sol | Bash `tail -12 docs/evidence`";

#[test]
fn multiline_tool_summaries_stay_before_the_final_answer() {
    let answer = "Implemented and verified.\n\n```rust\nlet result = 42;\n```";
    let content = format!("{TOOLS}\n\n{answer}");
    let split = split_standard_transcript_and_markdown(&content).unwrap();
    assert_eq!(split.transcript, TOOLS);
    assert_eq!(split.markdown_body, answer);
    assert_eq!(split.line_count, TOOLS.lines().count());
}

#[test]
fn multiline_tool_only_content_has_no_final_answer() {
    assert_eq!(split_standard_transcript_and_markdown(TOOLS), None);
}

#[test]
fn multiline_arguments_with_blank_lines_and_fences_stay_in_tools() {
    let tools =
        "[Oct 29 09:27am] gpt-6.1-sol | Bash `python3 - <<'PY'\n\n```rust\nprint(42)\n```\nPY`";
    let content = format!("{tools}\n\nFinal answer");
    let split = split_standard_transcript_and_markdown(&content).unwrap();
    assert_eq!(split.transcript, tools);
    assert_eq!(split.markdown_body, "Final answer");
}

#[test]
fn narrative_backticks_do_not_consume_the_final_answer() {
    let content = "[Oct 29 09:27am] I will inspect `the file.\n\nFinal answer";
    assert_eq!(
        split_standard_transcript_and_markdown(content)
            .unwrap()
            .markdown_body,
        "Final answer"
    );
}

#[test]
fn a_new_activity_row_recovers_a_truncated_multiline_argument() {
    let tools =
        "[Oct 29 09:27am] gpt-6.1-sol | Bash `truncated\n[Oct 29 09:28am] gpt-6.1-sol | Bash `pwd`";
    assert_eq!(
        split_standard_transcript_and_markdown(&format!("{tools}\n\nFinal answer"))
            .unwrap()
            .markdown_body,
        "Final answer"
    );
}

#[test]
fn multiline_arguments_preserve_hard_breaks_and_the_final_markdown() {
    let content = format!("{TOOLS}\n\nFinal *answer*");
    let result = hard_break_standard_transcript_lines(&content);
    assert!(
        result
            .lines()
            .take(TOOLS.lines().count())
            .all(|line| line.ends_with("  "))
    );
    assert!(result.contains("set ...`  "));
    assert!(result.ends_with("\n\nFinal *answer*"));
}

#[test]
fn agy_short_gemini_labels_are_recognized_as_standard_transcript_rows() {
    for label in [
        "G-Hydro-High",
        "G-Hydro-XHigh",
        "G-Hydro-Med",
        "G-Neon-High",
        "G-Carbon-Med",
        "G-Orch-Neon",
        "G-Orch",
    ] {
        assert!(
            is_standard_markdown_transcript_line(&format!("{label} | Bash `pwd`")),
            "expected transcript line recognition for {label}"
        );
        let tools = format!("[Dec 4 11:16am] {label} | Bash `python3 - <<'PY'\n\nprint(1)\nPY`");
        let split = split_standard_transcript_and_markdown(&format!("{tools}\n\nDone")).unwrap();
        assert_eq!(split.transcript, tools, "{label}");
        assert_eq!(split.markdown_body, "Done", "{label}");
    }
}
