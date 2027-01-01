use super::*;

// Invert the legacy join only at recorded UTF-8 boundaries. Leading empty
// blocks added no separator. A changed projection must never be sliced blindly.
pub(super) fn restore_text_blocks(message: &mut Value, lengths: &[usize]) {
    let Some(text) = message["content"].as_str() else {
        return;
    };
    let mut rest = text;
    let blocks = lengths
        .iter()
        .map(|&len| {
            if rest.len() != text.len() {
                rest = rest.strip_prefix('\n')?;
            }
            let (part, tail) = rest.split_at_checked(len)?;
            rest = tail;
            Some(json!({"type":"text","text":part}))
        })
        .collect::<Option<Vec<_>>>();
    let Some(blocks) = blocks.filter(|b| b.len() > 1 && rest.is_empty()) else {
        return;
    };
    if let Some(Value::Array(existing)) = message.get_mut("content_blocks") {
        // Inline reasoning precedes the legacy assistant text projection.
        existing.retain(|block| block["type"] != "text");
        existing.extend(blocks);
    } else {
        message["content_blocks"] = Value::Array(blocks);
    }
}

fn direct_query_slot(node: &CompiledNode, target: &str) -> Option<usize> {
    let binding = node.bindings.get("prompt_messages")?;
    if binding.kind != "prompt_messages" {
        return None;
    }
    binding.raw_value.as_array()?.iter().position(|entry| {
        entry["role"].as_str().unwrap_or("user") == "user"
            && entry["content"]["value"]
                .as_str()
                .and_then(|value| value.strip_prefix("{{")?.strip_suffix("}}"))
                .is_some_and(|selector| selector.trim() == target)
    })
}

pub(super) fn restore_history(history: &mut [Value]) -> Result<Option<Value>, Value> {
    for message in history.iter_mut() {
        if let Some(bytes) = message
            .as_object_mut()
            .and_then(|m| m.remove("__text_bytes"))
        {
            let lengths = serde_json::from_value::<Vec<usize>>(bytes)
                .map_err(|_| json!({"error_code":"invalid_text_boundaries"}))?;
            restore_text_blocks(message, &lengths);
        }
    }
    Ok(history
        .last_mut()
        .and_then(Value::as_object_mut)
        .and_then(|message| message.remove("__derived_query_target")))
}

pub(super) fn apply(
    node: &CompiledNode,
    prompts: &mut Vec<Value>,
    derived_query: Option<Value>,
    direct_query_text: Option<&(String, Vec<usize>)>,
) {
    if let Some(Value::String(target)) = derived_query {
        // A direct query slot is already represented by the admitted ordered blocks.
        // Consume one slot by binding origin, never by comparing rendered content.
        if let Some(index) = direct_query_slot(node, &target) {
            if prompts
                .get(index)
                .is_some_and(|message| message["role"] == "user")
            {
                prompts.remove(index);
            }
        }
    } else if let Some((target, lengths)) = direct_query_text {
        if let Some(message) = direct_query_slot(node, target)
            .and_then(|index| prompts.get_mut(index))
            .filter(|m| m["role"] == "user")
        {
            restore_text_blocks(message, lengths);
        }
    }
}
