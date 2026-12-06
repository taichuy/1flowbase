//! Managed authentication verifies external identities. Host owns credentials, identity
//! binding, registration transactions and sessions; worker config is passed separately.
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ContributionId, PluginFormFieldSchema};

pub const AUTHENTICATION_POINT: &str = "1flowbase.authentication.provider";
pub const AUTHENTICATION_PERMISSION: &str = "authentication.exchange";
pub const AUTHENTICATION_CONTRACT_V1: &str = "1";

/// What an explicit click on a public authentication entry does. Missing declarations
/// render the provider UI; discovery or mounting never starts authentication.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthenticationEntryAction {
    #[default]
    RenderUi,
    ExternalLogin,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationProviderDescriptor {
    pub auth_type: String,
    pub display_name: String,
    #[serde(default)]
    pub entry_action: AuthenticationEntryAction,
    pub config_schema: Vec<PluginFormFieldSchema>,
    pub default_public_ui_block: String,
    pub public_variable_keys: Vec<String>,
    pub contribution_id: ContributionId,
}

impl AuthenticationProviderDescriptor {
    pub fn validate(&self) -> Result<(), String> {
        let segments = self.auth_type.split('/').collect::<Vec<_>>();
        if segments.len() > 2
            || segments.iter().any(|segment| {
                segment.is_empty()
                    || matches!(*segment, "." | "..")
                    || !segment.bytes().all(|byte| {
                        byte.is_ascii_lowercase()
                            || byte.is_ascii_digit()
                            || matches!(byte, b'.' | b'-' | b'_')
                    })
            })
            || self.auth_type == "password-local"
            || self.display_name.trim().is_empty()
            || self.default_public_ui_block.trim().is_empty()
        {
            return Err("authentication provider requires an external auth_type, display_name and public UI block".into());
        }
        let mut fields = std::collections::BTreeSet::new();
        for field in &self.config_schema {
            if field.key.trim().is_empty()
                || field.label.trim().is_empty()
                || !fields.insert(&field.key)
            {
                return Err("authentication config requires unique labeled fields".into());
            }
        }
        let mut public_keys = std::collections::BTreeSet::new();
        for key in &self.public_variable_keys {
            let normalized = key.to_ascii_lowercase();
            let field = self.config_schema.iter().find(|field| field.key == *key);
            if key.trim().is_empty()
                || normalized.contains("secret")
                || normalized.contains("password")
                || !public_keys.insert(key)
                || field.is_none_or(|field| {
                    field.field_type.eq_ignore_ascii_case("secret")
                        || field.field_type.eq_ignore_ascii_case("password")
                        || field
                            .control
                            .as_deref()
                            .is_some_and(|control| control.eq_ignore_ascii_case("password"))
                })
            {
                return Err("authentication public variable keys must be unique declared non-secret fields and cannot expose secrets or passwords".into());
            }
        }
        Ok(())
    }
}

pub const AUTHENTICATION_PLUGIN_COOKIE_PREFIX: &str = "flowbase_ext_auth_";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationCookie {
    pub name: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_age_seconds: Option<i64>,
    #[serde(default)]
    pub secure: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationRequest {
    pub login_entry_id: String,
    pub method: String,
    pub action: String,
    #[serde(default)]
    pub query: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub cookies: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_base64: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum AuthenticationResponse {
    Redirect {
        location: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        set_cookies: Vec<AuthenticationCookie>,
    },
    Json {
        status: u16,
        body: Value,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        set_cookies: Vec<AuthenticationCookie>,
    },
}
