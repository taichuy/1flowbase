use super::*;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Default, PartialEq, Eq)]
pub(super) struct CompiledTapPredicate {
    pub(super) subscribers: BTreeMap<Uuid, Policy>,
    pub(super) epochs: BTreeMap<Uuid, u64>,
}
impl From<ProtocolTapSubscription> for Policy {
    fn from(s: ProtocolTapSubscription) -> Self {
        Self {
            protocols: s.protocols,
            mode: s.mode,
            keys: s.route_keys.iter().map(|k| canonical(k)).collect(),
            debug: s.capture_payload,
            exclude_self: s.exclude_self,
        }
    }
}
impl CompiledTapPredicate {
    fn eligible(&self, mcp: bool, target: Option<Uuid>) -> impl Iterator<Item = (Uuid, &Policy)> {
        self.subscribers
            .iter()
            .filter(move |(id, p)| p.accepts_type(mcp) && !(p.exclude_self && Some(**id) == target))
            .map(|(id, p)| (*id, p))
    }
    // Network MCP refines its tool identity only after the decoder runs.
    pub(super) fn capture(&self, mcp: bool, key: &str, target: Option<Uuid>) -> Option<bool> {
        self.eligible(mcp, target)
            .filter(|(_, p)| mcp || p.matches(key))
            .map(|(_, p)| p.debug)
            .max()
    }
    pub(super) fn recipients<'a>(
        &'a self,
        row: &Value,
        target: Option<Uuid>,
    ) -> impl Iterator<Item = (Uuid, bool)> + 'a {
        let mcp = row["request_type"] == "mcp";
        let path = row["path"].as_str().unwrap_or_default().to_owned();
        let key = if mcp {
            let mut key = format!("MCP {}", row["mcp_method"].as_str().unwrap_or("unknown"));
            if let Some(tool) = row["mcp_tool"].as_str() {
                key.push(' ');
                key.push_str(tool);
            }
            key
        } else {
            format!(
                "{} {}",
                row["method"].as_str().unwrap_or_default(),
                row["route_template"].as_str().unwrap_or("<unmatched>")
            )
        };
        self.eligible(mcp, target)
            .filter(move |(_, p)| {
                if mcp {
                    p.matches_mcp(&path, &key)
                } else {
                    p.matches(&key)
                }
            })
            .map(|(id, p)| (id, p.debug))
    }
}
