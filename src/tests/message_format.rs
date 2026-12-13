fn is_standalone_json_message(content: &str) -> bool {
    let trimmed = content.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return false;
    }
    serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
}

use super::{escape_underscores_in_tool_names, format_standalone_json_message};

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
}

#[test]
fn escape_underscores_in_tool_names_basic() {
    let input = "mcp__bash__run";
    let escaped = escape_underscores_in_tool_names(input);
    assert_eq!(escaped, "mcp\\_\\_bash\\_\\_run");
}

#[test]
fn escape_underscores_preserves_single_underscores() {
    let input = "some_variable_name";
    let escaped = escape_underscores_in_tool_names(input);
    assert_eq!(escaped, "some_variable_name");
}
