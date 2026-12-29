use super::chat_task_query;
use serde_json::json;

#[test]
fn chat_uses_only_the_trailing_user_group_and_preserves_original_text() {
    let input = json!({"node-start":{"history":[
        {"role":"user","content":"older question"},
        {"role":"assistant","content":"older answer"},
        {"role":"user","content":"question 7"},
        {"role":"user","content":"extra context"}
    ],"query":"client addition"}});
    assert_eq!(
        chat_task_query(&input, "client addition").as_deref(),
        Some("question 7\nextra context\nclient addition")
    );
    assert_eq!(chat_task_query(&input, "different prompt"), None);
}

#[test]
fn only_a_rich_final_user_can_mirror_the_query() {
    let text = "  用户\0\\u0000\n";
    let mut input = json!({"query":text,"history":[
        {"role":"user","content":text},
        {"role":"user","content":text,"content_blocks":[{"type":"image"}]}
    ]});
    assert_eq!(
        chat_task_query(&input, text),
        Some(format!("{text}\n{text}"))
    );
    input["history"][1]
        .as_object_mut()
        .unwrap()
        .remove("content_blocks");
    assert_eq!(
        chat_task_query(&input, text),
        Some(format!("{text}\n{text}\n{text}"))
    );
}

#[test]
fn chat_does_not_search_past_a_boundary_or_merge_history_copies() {
    for boundary in [
        json!({"role":"assistant"}),
        json!({"role":"tool"}),
        json!({}),
    ] {
        let input = json!({"start":{"query":"now","history":[
            {"role":"user","content":"before"},boundary
        ]},"__native_model_prompt_context":{"messages":[{"role":"user","content":"other"}]}});
        assert_eq!(chat_task_query(&input, "now"), None);
    }
}
