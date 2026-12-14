//! Explicit, read-only views for the frozen canonical interface inventory.
//! Field selection stays in typed owners. These primitives cannot serialize an arbitrary DTO.
use serde_json::{json, Value};

pub(crate) const MAX_TEXT_BYTES: usize = 256;
const MAX_LIST_ITEMS: usize = 32;

pub fn text(value: &str) -> Option<Value> {
    (value.len() <= MAX_TEXT_BYTES).then(|| Value::String(value.to_owned()))
}

pub fn text_schema() -> Value {
    json!({"type": "string", "maxLength": MAX_TEXT_BYTES})
}

pub fn tag_schema(tag: &str) -> Value {
    json!({"type": "string", "maxLength": MAX_TEXT_BYTES, "const": tag})
}

pub fn count_schema() -> Value {
    json!({"type": "integer", "minimum": 0})
}

pub fn object_schema<'a>(fields: impl IntoIterator<Item = (&'a str, Value)>) -> Value {
    let fields = fields.into_iter();
    let field_count = fields.size_hint().0;
    let mut properties = serde_json::Map::with_capacity(field_count);
    let mut required = Vec::with_capacity(field_count);
    for (name, schema) in fields {
        properties.insert(name.to_owned(), schema);
        required.push(Value::String(name.to_owned()));
    }
    object_value([
        ("type", Value::String("object".to_owned())),
        ("properties", Value::Object(properties)),
        ("required", Value::Array(required)),
        ("additionalProperties", Value::Bool(false)),
    ])
}

pub fn json_summary_schema() -> Value {
    object_schema([
        (
            "kind",
            json!({"type": "string", "maxLength": 7,
            "enum": ["null", "boolean", "number", "string", "array", "object"]}),
        ),
        ("item_count", count_schema()),
        ("byte_count", count_schema()),
    ])
}

/// O(1) metadata only: never visits keys, nested values, defaults, examples, or error text.
pub fn json_summary(value: &Value) -> Value {
    let (kind, count, bytes) = match value {
        Value::Null => ("null", 0, 0),
        Value::Bool(_) => ("boolean", 0, 0),
        Value::Number(_) => ("number", 0, 0),
        Value::String(value) => ("string", 0, value.len()),
        Value::Array(value) => ("array", value.len(), 0),
        Value::Object(value) => ("object", value.len(), 0),
    };
    json!({"kind": kind, "item_count": count, "byte_count": bytes})
}

pub fn object_value<'a>(fields: impl IntoIterator<Item = (&'a str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

pub fn union_schema(variants: Vec<Value>) -> Value {
    object_value([("oneOf", Value::Array(variants))])
}

pub fn list_schema(item: Value) -> Value {
    object_value([
        ("type", Value::from("array")),
        ("maxItems", Value::from(MAX_LIST_ITEMS)),
        ("items", item),
    ])
}

pub fn list<T>(items: &[T], project: fn(&T) -> Option<Value>) -> Option<Value> {
    if items.len() > MAX_LIST_ITEMS {
        return None;
    }
    items
        .iter()
        .map(project)
        .collect::<Option<Vec<_>>>()
        .map(Value::Array)
}

pub fn count_summary_schema(name: &str) -> Value {
    object_schema([(name, count_schema())])
}

pub fn byte_count(value: &str) -> Value {
    object_value([("byte_count", Value::from(value.len()))])
}

pub fn item_count(len: usize) -> Value {
    object_value([("item_count", Value::from(len))])
}

pub fn optional_byte_count_schema() -> Value {
    json!({"anyOf": [count_summary_schema("byte_count"), {"type": "null"}]})
}

/// One ordered allowlist for schema and value. Only named fields are read; nested
/// objects require their own allowlist. No fallback to a DTO's Serialize impl.
#[macro_export]
macro_rules! managed_object_projection {
    ($dto:ident $fields:tt) => {
        impl $dto {
            fn managed_schema() -> ::serde_json::Value {
                $crate::managed_object_projection!(@schema $fields)
            }

            fn managed_value(&self) -> Option<::serde_json::Value> {
                Some($crate::managed_object_projection!(@value self, $fields))
            }
        }
    };
    (@schema { $($field:ident: $kind:tt),+ $(,)? }) => {
        $crate::extension_bus::managed_projection::object_schema([
            $((stringify!($field), $crate::managed_object_projection!(@schema $kind))),+
        ])
    };
    (@value $row:expr, { $($field:ident: $kind:tt),+ $(,)? }) => {
        $crate::extension_bus::managed_projection::object_value([
            $((stringify!($field), $crate::managed_object_projection!(@value $row.$field, $kind))),+
        ])
    };
    (@schema text) => { $crate::extension_bus::managed_projection::text_schema() };
    (@value $v:expr, text) => { $crate::extension_bus::managed_projection::text(&$v)? };
    (@schema byte_count) => {
        $crate::extension_bus::managed_projection::count_summary_schema("byte_count")
    };
    (@value $v:expr, byte_count) => { $crate::extension_bus::managed_projection::byte_count(&$v) };
    (@schema item_count) => {
        $crate::extension_bus::managed_projection::count_summary_schema("item_count")
    };
    (@value $v:expr, item_count) => { $crate::extension_bus::managed_projection::item_count($v.len()) };
    (@schema optional_byte_count) => {
        $crate::extension_bus::managed_projection::optional_byte_count_schema()
    };
    (@value $v:expr, optional_byte_count) => {
        $v.as_deref().map_or(
            ::serde_json::Value::Null,
            $crate::extension_bus::managed_projection::byte_count,
        )
    };
}
