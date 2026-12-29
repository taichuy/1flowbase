//! One bounded lifecycle exchange for every registered canonical business interface.
//! A schema describes an explicitly safe projection, never permission to serialize a raw DTO.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::Arc};
use thiserror::Error;

use crate::extension_bus::{HookPhase, ManagedExecutionIdentity};
use std::num::NonZeroU64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManagedHookTerminal {
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
    Rejected,
}

/// Supplied by the trusted invocation adapter, frozen once for the invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedHookInvocation {
    pub invocation_id: String,
    pub registry_fingerprint: String,
    pub graph_fingerprint: String,
    pub authority_revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedHookHostContext {
    pub invocation: ManagedHookInvocation,
    pub execution_identity: ManagedExecutionIdentity,
    pub generation: NonZeroU64,
    pub deadline_unix_ms: i64,
    pub actor_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum ManagedHookOutcome {
    Continue,
    Deny { classification: String },
    Observed,
    Failed { classification: String },
}

impl<'de> Deserialize<'de> for ManagedHookOutcome {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Internally tagged unit variants may discard their remaining map. Empty struct
        // variants force serde to validate every key without changing the public enum or wire.
        #[derive(Deserialize)]
        #[serde(tag = "decision", rename_all = "snake_case", deny_unknown_fields)]
        enum StrictOutcome {
            Continue {},
            Deny { classification: String },
            Observed {},
            Failed { classification: String },
        }
        Ok(match StrictOutcome::deserialize(deserializer)? {
            StrictOutcome::Continue {} => Self::Continue,
            StrictOutcome::Deny { classification } => Self::Deny { classification },
            StrictOutcome::Observed {} => Self::Observed,
            StrictOutcome::Failed { classification } => Self::Failed { classification },
        })
    }
}

pub const MANAGED_INTERFACE_PROTOCOL_V1: &str = "1flowbase.managed-interface/v1";
pub const MANAGED_INTERFACE_MAX_FRAME_BYTES: usize = 65_536;
pub const MANAGED_INTERFACE_MAX_SCHEMA_BYTES: usize = 32_768;
pub const MANAGED_INTERFACE_MAX_DEPTH: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("managed interface contract violation: {0}")]
pub struct ManagedInterfaceContractError(pub String);

type ContractResult<T = ()> = Result<T, ManagedInterfaceContractError>;

/// JSON Schema using a closed, bounded vocabulary; validation delegates to the standard engine.
/// References and unknown keywords are rejected before compilation, so no remote resolution occurs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedProjectionContract {
    pub contract_id: String,
    pub contract_version: String,
    pub schema: Value,
}

impl ManagedProjectionContract {
    pub fn compile(&self) -> ContractResult<CompiledManagedProjection> {
        self.compile_with_schema_budget(MANAGED_INTERFACE_MAX_SCHEMA_BYTES)
    }

    /// Host registration only; legacy wire and event consumers retain `compile()`.
    pub fn compile_for_registration(&self) -> ContractResult<CompiledManagedProjection> {
        self.compile_with_schema_budget(crate::MANAGED_INTERFACE_MAX_REGISTRATION_SCHEMA_BYTES)
    }

    fn compile_with_schema_budget(
        &self,
        schema_limit: usize,
    ) -> ContractResult<CompiledManagedProjection> {
        compile_projection(
            &self.contract_id,
            &self.contract_version,
            &self.schema,
            schema_limit,
            None,
        )
    }
}

/// A single registration batch owns this index. Published contracts share only
/// immutable validation programs, while identity and references remain per contract.
#[derive(Default)]
pub struct ManagedProjectionCompiler {
    validators: BTreeMap<Vec<u8>, Arc<jsonschema::Validator>>,
}

impl ManagedProjectionCompiler {
    pub fn compile_for_registration(
        &mut self,
        contract_id: &str,
        contract_version: &str,
        schema: &Value,
    ) -> ContractResult<CompiledManagedProjection> {
        compile_projection(
            contract_id,
            contract_version,
            schema,
            crate::MANAGED_INTERFACE_MAX_REGISTRATION_SCHEMA_BYTES,
            Some(&mut self.validators),
        )
    }
}

fn compile_projection(
    contract_id: &str,
    contract_version: &str,
    schema: &Value,
    schema_limit: usize,
    validators: Option<&mut BTreeMap<Vec<u8>, Arc<jsonschema::Validator>>>,
) -> ContractResult<CompiledManagedProjection> {
    if !identity(contract_id) || !identity(contract_version) {
        return Err(ManagedInterfaceContractError(
            "invalid projection identity".into(),
        ));
    }
    let schema_bytes =
        serde_json::to_vec(schema).map_err(|_| schema_violation("$", "serialization failed"))?;
    if schema_bytes.len() > schema_limit {
        return Err(schema_violation(
            "$",
            &format!(
                "serialized_bytes actual={} limit={schema_limit}",
                schema_bytes.len()
            ),
        ));
    }
    validate_schema_shape(schema, 0, "$")?;
    // Full original bytes are the key: no collision assumption or order mutation.
    // A hit already passed the identical Draft202012 compilation, with the same
    // options. Identity, budget and shape above are checked even on every hit.
    let build = || {
        jsonschema::options()
            .with_draft(jsonschema::Draft::Draft202012)
            .build(schema)
            .map(Arc::new)
            .map_err(|_| schema_violation("$", "draft202012 compilation failed"))
    };
    let validator = match validators {
        Some(validators) => match validators.get(&schema_bytes) {
            Some(validator) => validator.clone(),
            None => {
                let validator = build()?;
                validators.insert(schema_bytes, validator.clone());
                validator
            }
        },
        None => build()?,
    };
    let mut canonical = schema.clone();
    canonical.sort_all_objects();
    let fingerprint = format!(
        "sha256:{:x}",
        base16ct::HexDisplay(&Sha256::digest(
            serde_json::to_vec(&(contract_id, contract_version, canonical))
                .map_err(|_| invalid_schema())?
        ))
    );
    Ok(CompiledManagedProjection {
        validator,
        fingerprint,
        contract_id: contract_id.into(),
        contract_version: contract_version.into(),
    })
}

pub struct CompiledManagedProjection {
    contract_id: String,
    contract_version: String,
    validator: Arc<jsonschema::Validator>,
    fingerprint: String,
}

impl CompiledManagedProjection {
    pub fn reference(&self) -> crate::ManagedProjectionReference {
        crate::ManagedProjectionReference {
            contract_id: self.contract_id.clone(),
            contract_version: self.contract_version.clone(),
            schema_fingerprint: self.fingerprint.clone(),
        }
    }

    /// The frozen host validator is authoritative; references never grant access.
    pub fn validate_reference(
        &self,
        view: &crate::ManagedInterfaceReferenceView,
    ) -> ContractResult {
        if view.contract != self.reference() {
            return Err(ManagedInterfaceContractError(
                "projection reference mismatch".into(),
            ));
        }
        view.validate()?;
        self.validate(&view.value)
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn validate(&self, value: &Value) -> ContractResult {
        if !bounded_value(value, 0)
            || serde_json::to_vec(value)
                .map_err(|_| invalid_value())?
                .len()
                > MANAGED_INTERFACE_MAX_FRAME_BYTES
            || !self.validator.is_valid(value)
        {
            return Err(invalid_value());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedInterfaceView {
    pub contract: ManagedProjectionContract,
    pub value: Value,
}

impl ManagedInterfaceView {
    pub fn validate(&self) -> ContractResult {
        self.contract.compile()?.validate(&self.value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManagedInterfaceInput {
    Authorization { input: ManagedInterfaceView },
    Admission { input: ManagedInterfaceView },
    Before { input: ManagedInterfaceView },
    After { output: ManagedInterfaceView },
    Failure { classification: String },
    Completion { terminal: ManagedHookTerminal },
}

impl ManagedInterfaceInput {
    pub fn phase(&self) -> HookPhase {
        match self {
            Self::Authorization { .. } => HookPhase::Authorization,
            Self::Admission { .. } => HookPhase::Admission,
            Self::Before { .. } => HookPhase::Before,
            Self::After { .. } => HookPhase::After,
            Self::Failure { .. } => HookPhase::Failure,
            Self::Completion { .. } => HookPhase::Completion,
        }
    }

    pub fn validate(&self) -> ContractResult {
        match self {
            Self::Authorization { input } | Self::Admission { input } | Self::Before { input } => {
                input.validate()
            }
            Self::After { output } => output.validate(),
            Self::Failure { classification } if !classification_code(classification) => {
                Err(invalid_value())
            }
            Self::Failure { .. } | Self::Completion { .. } => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedInterfaceHostFrame {
    pub protocol: String,
    pub call_id: String,
    pub handler: String,
    pub interface_id: String,
    pub interface_version: String,
    pub context: ManagedHookHostContext,
    pub input: ManagedInterfaceInput,
}

impl ManagedInterfaceHostFrame {
    pub fn validate(&self) -> ContractResult {
        let invocation = &self.context.invocation;
        if self.protocol != MANAGED_INTERFACE_PROTOCOL_V1
            || [
                &self.call_id,
                &self.handler,
                &self.interface_id,
                &self.interface_version,
                &invocation.invocation_id,
                &invocation.registry_fingerprint,
                &invocation.graph_fingerprint,
            ]
            .iter()
            .any(|s| !identity(s))
            || invocation.authority_revision < 0
            || self.context.deadline_unix_ms <= 0
            || serde_json::to_vec(self).map_err(|_| invalid_value())?.len()
                > MANAGED_INTERFACE_MAX_FRAME_BYTES
        {
            return Err(ManagedInterfaceContractError(
                "invalid host context or frame budget".into(),
            ));
        }
        self.input.validate()
    }
}

/// The response has no actor, workspace, execution identity, patched input or replacement result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedInterfaceWorkerFrame {
    pub protocol: String,
    pub call_id: String,
    pub phase: HookPhase,
    pub outcome: ManagedHookOutcome,
}

impl ManagedInterfaceWorkerFrame {
    pub fn validate_for(&self, request: &ManagedInterfaceHostFrame) -> ContractResult {
        if self.protocol != MANAGED_INTERFACE_PROTOCOL_V1
            || self.call_id != request.call_id
            || self.phase != request.input.phase()
        {
            return Err(ManagedInterfaceContractError(
                "uncorrelated response".into(),
            ));
        }
        let veto_phase = matches!(self.phase, HookPhase::Authorization | HookPhase::Admission);
        let permitted = match &self.outcome {
            ManagedHookOutcome::Continue => veto_phase,
            ManagedHookOutcome::Deny { classification } => {
                veto_phase && classification_code(classification)
            }
            ManagedHookOutcome::Observed => !veto_phase,
            ManagedHookOutcome::Failed { classification } => classification_code(classification),
        };
        if !permitted {
            return Err(ManagedInterfaceContractError(
                "outcome is not permitted for this phase".into(),
            ));
        }
        Ok(())
    }
}

fn invalid_schema() -> ManagedInterfaceContractError {
    ManagedInterfaceContractError("schema must be closed and bounded".into())
}
fn invalid_value() -> ManagedInterfaceContractError {
    ManagedInterfaceContractError("projection violates schema or resource budget".into())
}
pub(crate) fn identity(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 512
}
pub(crate) fn classification_code(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}
pub(crate) fn bounded_value(value: &Value, depth: usize) -> bool {
    if depth > MANAGED_INTERFACE_MAX_DEPTH {
        return false;
    }
    match value {
        Value::Array(a) => a.len() <= 256 && a.iter().all(|v| bounded_value(v, depth + 1)),
        Value::Object(o) => {
            o.len() <= 128
                && o.iter()
                    .all(|(k, v)| k.len() <= 128 && bounded_value(v, depth + 1))
        }
        Value::String(s) => s.len() <= 16_384,
        _ => true,
    }
}
fn schema_violation(path: &str, rule: &str) -> ManagedInterfaceContractError {
    ManagedInterfaceContractError(format!("schema path={path}: {rule}"))
}

fn validate_schema_shape(schema: &Value, depth: usize, path: &str) -> ContractResult {
    if depth > MANAGED_INTERFACE_MAX_DEPTH {
        return Err(schema_violation(
            path,
            &format!("depth actual={depth} limit={MANAGED_INTERFACE_MAX_DEPTH}"),
        ));
    }
    let object = schema
        .as_object()
        .ok_or_else(|| schema_violation(path, "schema node must be an object"))?;
    const KEYS: &[&str] = &[
        "type",
        "properties",
        "required",
        "additionalProperties",
        "items",
        "maxItems",
        "minItems",
        "maxLength",
        "minLength",
        "enum",
        "const",
        "oneOf",
        "anyOf",
        "minimum",
        "maximum",
    ];
    if let Some(key) = object.keys().find(|k| !KEYS.contains(&k.as_str())) {
        return Err(schema_violation(path, &format!("unknown keyword={key}")));
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(branches) = object.get(key) {
            let branches = branches
                .as_array()
                .ok_or_else(|| schema_violation(path, "union branches must be an array"))?;
            if object.len() != 1 || branches.is_empty() || branches.len() > 128 {
                return Err(schema_violation(
                    path,
                    &format!(
                        "union keys actual={} limit=1; branches actual={} range=1..128",
                        object.len(),
                        branches.len()
                    ),
                ));
            }
            for (index, branch) in branches.iter().enumerate() {
                validate_schema_shape(branch, depth + 1, &format!("{path}/{key}/{index}"))?;
            }
            return Ok(());
        }
    }
    let kind = object
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| schema_violation(path, "type must be a string"))?;
    let applicable: &[&str] = match kind {
        "object" => &[
            "type",
            "properties",
            "required",
            "additionalProperties",
            "enum",
            "const",
        ],
        "array" => &["type", "items", "maxItems", "minItems", "enum", "const"],
        "string" => &["type", "maxLength", "minLength", "enum", "const"],
        "integer" | "number" => &["type", "minimum", "maximum", "enum", "const"],
        "null" | "boolean" => &["type", "enum", "const"],
        _ => return Err(schema_violation(path, "unsupported type")),
    };
    // Inapplicable applicators must not conceal unchecked references.
    if let Some(key) = object
        .keys()
        .find(|key| !applicable.contains(&key.as_str()))
    {
        return Err(schema_violation(
            path,
            &format!("inapplicable keyword={key} type={kind}"),
        ));
    }
    match kind {
        "object" => {
            if object.get("additionalProperties") != Some(&Value::Bool(false)) {
                return Err(schema_violation(path, "additionalProperties must be false"));
            }
            let properties = object
                .get("properties")
                .and_then(Value::as_object)
                .ok_or_else(|| schema_violation(path, "properties must be an object"))?;
            if properties.len() > 128 {
                return Err(schema_violation(
                    path,
                    &format!("properties actual={} limit=128", properties.len()),
                ));
            }
            for (name, child) in properties {
                if name.len() > 128 {
                    return Err(schema_violation(
                        path,
                        &format!("property name bytes actual={} limit=128", name.len()),
                    ));
                }
                let pointer = name.replace('~', "~0").replace('/', "~1");
                validate_schema_shape(child, depth + 1, &format!("{path}/properties/{pointer}"))?;
            }
        }
        "array" => {
            let maximum = object.get("maxItems").and_then(Value::as_u64);
            if !maximum.is_some_and(|n| n <= 256) {
                return Err(schema_violation(
                    path,
                    &format!("maxItems actual={maximum:?} limit=256 required=true"),
                ));
            }
            let items = object
                .get("items")
                .ok_or_else(|| schema_violation(path, "items is required"))?;
            validate_schema_shape(items, depth + 1, &format!("{path}/items"))?;
        }
        "string" => {
            let maximum = object.get("maxLength").and_then(Value::as_u64);
            if !maximum.is_some_and(|n| n <= 16_384) {
                return Err(schema_violation(
                    path,
                    &format!("maxLength actual={maximum:?} limit=16384 required=true"),
                ));
            }
        }
        "null" | "boolean" | "integer" | "number" => {}
        _ => return Err(schema_violation(path, "unsupported type")),
    }
    Ok(())
}

/// Stable canonical registration identity, shared by boot compiler, grant policy and Host admission.
pub fn managed_interface_hook_point_id(interface_id: &str, phase: HookPhase) -> String {
    let phase = match phase {
        HookPhase::Authorization => "authorization",
        HookPhase::Admission => "admission",
        HookPhase::Before => "before",
        HookPhase::After => "after",
        HookPhase::Failure => "failure",
        HookPhase::Completion => "completion",
    };
    format!("1flowbase.interface.{interface_id}.{phase}")
}

#[cfg(test)]
#[path = "../_tests/managed_contributions/schema_sharing_tests.rs"]
mod schema_sharing_tests;
