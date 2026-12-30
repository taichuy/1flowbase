use super::*;

#[test]
fn tool_images_match_in_closed_history_and_ordered_suffix() {
    let id = "calltask_00000000000000000000000000000001_photo";
    let url = "data:image/png;base64,YWJj";
    let image = json!({"type":"input_image","image_url":url,"detail":"high"});
    let block = json!({"type":"image_url","image_url":{"url":url,"detail":"high"}});
    for (output, text, blocks) in [
        (json!([image]), "", json!([block])),
        (
            json!([{"type":"input_text","text":"A"},image,image,{"type":"input_text","text":"B"}]),
            "A\nB",
            json!([{"type":"text","text":"A"},block,block,{"type":"text","text":"B"}]),
        ),
    ] {
        let item = json!({"type":"function_call_output","call_id":id,"output":output});
        let input = json!([{"role":"user","content":"look"},
            {"type":"function_call","call_id":id,"name":"photo","arguments":"{}"},item,
            {"role":"user","content":"next"}]);
        let mapped = responses_input_to_native_run_input(&input, 0, false).unwrap();
        let expected =
            json!({"role":"tool","tool_call_id":id,"content":text,"content_blocks":blocks});
        assert_eq!(mapped.query, "next");
        assert_eq!(mapped.history[2], expected);
        assert_eq!(continuation_messages(&[item]).unwrap(), vec![expected]);
    }
}

#[test]
fn ordered_output_keeps_plain_json_and_rejects_missing_image_url() {
    let item = |output: Value| json!({"type":"function_call_output","call_id":"a","output":output});
    for value in [
        json!({"text":"data"}),
        json!([{"text":"data"}]),
        json!("[{\"type\":\"input_image\"}]"),
    ] {
        let message = &continuation_messages(&[item(value.clone())]).unwrap()[0];
        assert_eq!(
            message["content"],
            value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string())
        );
        assert!(message.get("content_blocks").is_none());
    }
    assert!(continuation_messages(&[item(json!([{"type":"input_image"}]))]).is_err());
}
