use anyhow::{anyhow, Result};
use serde::de::{
    value::SeqAccessDeserializer, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor,
};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

const PROMPT: &str = "__native_model_prompt_context";

pub(super) fn decode(body: &[u8], target: &str) -> Result<Option<(Vec<Value>, String)>> {
    let mut decoder = serde_json::Deserializer::from_slice(body);
    let path: Vec<_> = target.split('.').collect();
    let mut input = Paths {
        query: &path,
        messages: &[PROMPT, "messages"],
    }
    .deserialize(&mut decoder)?;
    decoder.end()?;
    let Some(query) = lookup(&mut input, &path) else {
        return Ok(None);
    };
    let Value::String(query) = query.take() else {
        return Err(anyhow!("expected string mapped Responses query"));
    };
    let messages = match input
        .get_mut(PROMPT)
        .and_then(|v| v.get_mut("messages"))
        .map(Value::take)
    {
        None => Vec::new(),
        Some(Value::Array(messages)) => messages,
        Some(_) => return Err(anyhow!("expected array of mapped Responses messages")),
    };
    Ok(Some((messages, query)))
}

fn lookup<'a>(mut value: &'a mut Value, path: &[&str]) -> Option<&'a mut Value> {
    for &key in path {
        value = match value {
            Value::Array(items) => {
                let index = key.trim_start().parse::<i32>().ok()?;
                let offset = if index < 0 {
                    items.len().checked_sub(index.unsigned_abs() as usize)?
                } else {
                    index as usize
                };
                items.get_mut(offset)?
            }
            _ => value.get_mut(key)?,
        };
    }
    Some(value)
}

// Native write_selector builds nested objects. Walk both selectors together so
// a second copy of the history under a mapped history_target is never allocated.
struct Paths<'a> {
    query: &'a [&'a str],
    messages: &'a [&'a str],
}

impl<'de> DeserializeSeed<'de> for Paths<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, decoder: D) -> Result<Value, D::Error> {
        decoder.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Paths<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a mapped input object")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
        let mut selected = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            let component = [key.as_str()];
            let query = self.query.strip_prefix(&component);
            let messages = self.messages.strip_prefix(&component);
            let value = match (query, messages) {
                (None, None) => {
                    map.next_value::<IgnoredAny>()?;
                    continue;
                }
                (Some([]), _) | (_, Some([])) => map.next_value()?,
                _ => map.next_value_seed(Paths {
                    query: query.unwrap_or_default(),
                    messages: messages.unwrap_or_default(),
                })?,
            };
            selected.insert(key, value);
        }
        Ok(Value::Object(selected))
    }

    // For non-object intermediates preserve #> semantics: arrays accept
    // signed indexes, while scalars have no children. Leaves decode above.
    fn visit_seq<S: SeqAccess<'de>>(self, seq: S) -> Result<Value, S::Error> {
        Value::deserialize(SeqAccessDeserializer::new(seq))
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E>(self, _: bool) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_str<E>(self, _: &str) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Value, E> {
        Ok(Value::Null)
    }
}

#[cfg(test)]
#[path = "_tests/responses_mapped_inputs.rs"]
mod tests;
