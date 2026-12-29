use super::*;
use serde_json::json;

#[test]
fn mapped_paths_skip_unrelated_values_and_preserve_exact_strings() {
    // Out-of-range numbers in skipped subtrees must not be decoded as Value.
    let body = br#"{"node":{"ignored":1e999,"a/b":{"0":"q\u0000\\u0000"}},
        "__native_model_prompt_context":{"messages":[{"content":"\u0000"}]},
        "node.a/b.0":"wrong", "__native_model_prompt_context.messages":[]}"#;
    assert_eq!(
        decode(body, "node.a/b.0").unwrap(),
        Some((vec![json!({"content":"\0"})], "q\0\\u0000".into()))
    );
}

#[test]
fn mapped_paths_distinguish_missing_from_wrong_types() {
    assert_eq!(decode(br#"{"node":{}}"#, "node.query").unwrap(), None);
    assert_eq!(
        decode(br#"{"node":{"query":""}}"#, "node.query").unwrap(),
        Some((vec![], String::new()))
    );
    assert!(decode(br#"{"node":{"query":null}}"#, "node.query").is_err());
    assert!(decode(
        br#"{"node":{"query":"q"},"__native_model_prompt_context":{"messages":null}}"#,
        "node.query"
    )
    .is_err());
}

#[test]
fn intermediate_non_objects_follow_json_path_semantics() {
    assert_eq!(decode(br#"{"node":null}"#, "node.query").unwrap(), None);
    assert_eq!(
        decode(br#"{"node":[{"q":"a"},{"q":"b"}]}"#, "node.-1.q").unwrap(),
        Some((vec![], "b".into()))
    );
}
