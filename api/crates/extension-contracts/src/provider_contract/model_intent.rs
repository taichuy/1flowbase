use std::{collections::BTreeMap, num::NonZeroU64};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ProviderInvocationInput;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningMode {
    Adaptive,
    Enabled,
    Disabled,
}

/// One-way node/external input -> provider intent. Native wire keys are not outputs.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReasoningIntent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ReasoningMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_tokens: Option<NonZeroU64>,
}

impl ReasoningIntent {
    pub fn project(
        parameters: &mut BTreeMap<String, Value>,
        external: Option<&Value>,
    ) -> Result<(), &'static str> {
        let configured = parameters.get("reasoning");
        let explicit_effort = parameters.get("reasoning_effort");
        let source = configured.or(external).filter(|value| !value.is_null());
        if source.is_none() && explicit_effort.is_none() {
            return Ok(());
        }
        let mut intent = match source {
            Some(value) => serde_json::from_value::<Self>(value.clone())
                .map_err(|_| "invalid reasoning intent")?,
            None => Self::default(),
        };
        if let Some(value) = explicit_effort {
            let effort = value.as_str().ok_or("invalid reasoning_effort")?;
            // A node's explicit effort takes precedence over an inherited disable.
            if configured.is_none() && intent.mode == Some(ReasoningMode::Disabled) {
                intent.mode = Some(ReasoningMode::Enabled);
            }
            intent.effort = Some(effort.to_owned());
        }
        if let Some(effort) = intent.effort.as_deref() {
            if effort.is_empty() || effort.trim() != effort {
                return Err("invalid reasoning effort");
            }
            if effort == "none" {
                intent.mode = Some(ReasoningMode::Disabled);
            }
        }
        if intent.mode == Some(ReasoningMode::Disabled) {
            intent.effort = None;
            intent.budget_tokens = None;
        }
        let canonical = serde_json::to_value(intent).map_err(|_| "invalid reasoning intent")?;
        parameters.remove("reasoning_effort");
        parameters.insert("reasoning".into(), canonical);
        Ok(())
    }
}

/// Node preference is distinct from the host-observed ingress carrier.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportPreference {
    #[default]
    Inherit,
    ForceHttpSse,
    ForceWebsocket,
}

impl TransportPreference {
    fn read(parameters: &BTreeMap<String, Value>) -> Result<Option<Self>, &'static str> {
        if let Some(value) = parameters
            .get("transport_preference")
            .or_else(|| parameters.get("responses_transport_policy"))
        {
            return serde_json::from_value(value.clone())
                .map(Some)
                .map_err(|_| "invalid transport preference");
        }
        match parameters.get("use_responses_websocket") {
            Some(Value::Bool(true)) => Ok(Some(Self::ForceWebsocket)),
            Some(Value::Bool(false)) => Ok(Some(Self::Inherit)),
            Some(_) => Err("invalid transport preference"),
            None => Ok(None),
        }
    }

    pub fn project(parameters: &mut BTreeMap<String, Value>) -> Result<(), &'static str> {
        if let Some(preference) = Self::read(parameters)? {
            let canonical =
                serde_json::to_value(preference).map_err(|_| "invalid transport preference")?;
            parameters.remove("responses_transport_policy");
            parameters.remove("use_responses_websocket");
            parameters.insert("transport_preference".into(), canonical);
        }
        Ok(())
    }
}

impl ProviderInvocationInput {
    pub fn transport_preference(&self) -> Result<TransportPreference, &'static str> {
        Ok(TransportPreference::read(&self.model_parameters)?.unwrap_or_default())
    }
}
