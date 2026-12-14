use crate::openapi_interface::json_contract::{self, JsonApiInput, JsonApiOutput};
use std::sync::Arc;

use control_plane::mcp_management::McpListItemsQuery;
use interface_runtime::{InterfaceContract, UserPrincipal};
use serde_json::Value;

use super::*;
use crate::routes::console_interface::{
    self, ConsoleInterfaceDeclaration, ConsoleInterfaceFuture, ConsoleInterfacePort,
    ConsoleInterfaceTargetError,
};

#[derive(serde::Serialize)]
#[serde(untagged)]
pub(crate) enum McpCatalogInput {
    Catalog,
    #[serde(serialize_with = "json_contract::query_with_nulls")]
    Interfaces(McpInterfaceCatalogQuery),
    #[serde(serialize_with = "json_contract::query")]
    InterfacesPage(McpInterfaceCapabilitiesPageQuery),
    #[serde(serialize_with = "serialize_interface_path")]
    Interface(String),
    #[serde(serialize_with = "json_contract::query_with_nulls")]
    List(McpListQuery),
    Export,
}

fn serialize_interface_path<S: serde::Serializer>(
    id: &str,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    json_contract::path(&serde_json::json!({"interface_id": id}), serializer)
}

impl InterfaceContract for McpCatalogInput {
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::union_schema(vec![
            managed_page::query_schema("InterfacesPage", "offset", "limit"),
            managed_page::variant_schema("Interface", [("interface_id", mp::text_schema())]),
            mp::object_schema([("variant", mp::tag_schema("Catalog"))]),
            mp::object_schema([
                ("variant", mp::tag_schema("Interfaces")),
                (
                    "0",
                    mp::object_schema([(
                        "bindable_only",
                        serde_json::json!({"anyOf": [serde_json::json!({"type":"boolean"}), {"type":"null"}]}),
                    )]),
                ),
            ]),
            mp::object_schema([
                ("variant", mp::tag_schema("List")),
                (
                    "0",
                    mp::object_schema([
                        (
                            "instance_id",
                            serde_json::json!({"anyOf": [mp::text_schema(), {"type":"null"}]}),
                        ),
                        (
                            "path",
                            serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]}),
                        ),
                        (
                            "keywords",
                            serde_json::json!({"anyOf": [mp::object_schema([("item_count",mp::count_schema())]), {"type":"null"}]}),
                        ),
                        (
                            "depth",
                            serde_json::json!({"anyOf": [serde_json::json!({"type":"integer"}), {"type":"null"}]}),
                        ),
                        (
                            "path_regex",
                            serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]}),
                        ),
                        (
                            "limit",
                            serde_json::json!({"anyOf": [serde_json::json!({"type":"integer"}), {"type":"null"}]}),
                        ),
                    ]),
                ),
            ]),
            mp::object_schema([("variant", mp::tag_schema("Export"))]),
        ]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(match self {
            Self::InterfacesPage(query) => managed_page::query(
                "InterfacesPage",
                ("offset", query.offset),
                ("limit", query.limit),
                query.q.as_deref(),
            ),
            Self::Interface(id) => {
                managed_page::project("Interface", [("interface_id", mp::text(id)?)])
            }

            Self::Catalog => {
                mp::object_value([("variant", serde_json::Value::String("Catalog".to_owned()))])
            }
            Self::Interfaces(_field_0) => mp::object_value([
                (
                    "variant",
                    serde_json::Value::String("Interfaces".to_owned()),
                ),
                (
                    "0",
                    mp::object_value([(
                        "bindable_only",
                        match (_field_0).bindable_only.as_ref() {
                            Some(item) => serde_json::Value::Bool(*(item)),
                            None => serde_json::Value::Null,
                        },
                    )]),
                ),
            ]),
            Self::List(_field_0) => mp::object_value([
                ("variant", serde_json::Value::String("List".to_owned())),
                (
                    "0",
                    mp::object_value([
                        (
                            "instance_id",
                            match (_field_0).instance_id.as_ref() {
                                Some(item) => mp::text(item)?,
                                None => serde_json::Value::Null,
                            },
                        ),
                        (
                            "path",
                            match (_field_0).path.as_ref() {
                                Some(item) => mp::object_value([(
                                    "byte_count",
                                    serde_json::json!((item).len()),
                                )]),
                                None => serde_json::Value::Null,
                            },
                        ),
                        (
                            "keywords",
                            match (_field_0).keywords.as_ref() {
                                Some(item) => mp::object_value([(
                                    "item_count",
                                    serde_json::json!((item).len()),
                                )]),
                                None => serde_json::Value::Null,
                            },
                        ),
                        (
                            "depth",
                            match (_field_0).depth.as_ref() {
                                Some(item) => serde_json::json!(*(item)),
                                None => serde_json::Value::Null,
                            },
                        ),
                        (
                            "path_regex",
                            match (_field_0).path_regex.as_ref() {
                                Some(item) => mp::object_value([(
                                    "byte_count",
                                    serde_json::json!((item).len()),
                                )]),
                                None => serde_json::Value::Null,
                            },
                        ),
                        (
                            "limit",
                            match (_field_0).limit.as_ref() {
                                Some(item) => serde_json::json!(*(item)),
                                None => serde_json::Value::Null,
                            },
                        ),
                    ]),
                ),
            ]),
            Self::Export => {
                mp::object_value([("variant", serde_json::Value::String("Export".to_owned()))])
            }
        })
    }

    const CONTRACT_ID: &'static str = "console-mcp-catalog-input";
    const CONTRACT_VERSION: &'static str = "1";
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub(crate) enum McpCatalogOutput {
    Catalog(McpCatalogResponse),
    Interfaces(Vec<McpInterfaceCatalogEntryResponse>),
    InterfacesPage(McpInterfaceCapabilityPageResponse),
    Interface(Box<McpInterfaceCatalogEntryResponse>),
    List(Vec<McpListItemSummaryResponse>),
    Export(McpExportPackageResponse),
}

fn collections_schema(tag: &str) -> Value {
    use crate::extension_bus::managed_projection as mp;
    let bytes = || mp::count_summary_schema("byte_count");
    let nullable = |schema: Value| serde_json::json!({"anyOf": [schema, {"type":"null"}]});
    let source = || {
        nullable(mp::object_schema([
            ("organization", bytes()),
            ("bundle_id", mp::text_schema()),
            ("bundle_version", mp::text_schema()),
        ]))
    };
    let instances = mp::object_schema([
        ("id", mp::text_schema()),
        ("workspace_id", mp::text_schema()),
        ("instance_id", mp::text_schema()),
        ("name", bytes()),
        ("description_short", mp::optional_byte_count_schema()),
        ("status", mp::text_schema()),
        ("default_entry_path", bytes()),
        ("webmcp_exposure", bytes()),
        ("managed_by", source()),
        ("created_by", bytes()),
        ("updated_by", bytes()),
        ("created_at", mp::text_schema()),
        ("updated_at", mp::text_schema()),
        (
            "llm_tool_registration",
            mp::object_schema([
                ("prefix", bytes()),
                ("tools", mp::count_summary_schema("item_count")),
            ]),
        ),
    ]);
    let groups = mp::object_schema([
        ("id", mp::text_schema()),
        ("instance_record_id", mp::text_schema()),
        ("path", bytes()),
        ("display_name", bytes()),
        ("description_short", mp::optional_byte_count_schema()),
        ("enabled", serde_json::json!({"type":"boolean"})),
        ("sort_order", serde_json::json!({"type":"integer"})),
    ]);
    let tools = mp::object_schema([
        ("id", mp::text_schema()),
        ("workspace_id", mp::text_schema()),
        ("tool_id", mp::text_schema()),
        ("name", bytes()),
        ("short_description", bytes()),
        ("full_description", bytes()),
        (
            "execution_target",
            mp::union_schema(vec![
                mp::object_schema([
                    ("variant", mp::tag_schema("InterfaceWrapper")),
                    ("interface_id", mp::text_schema()),
                ]),
                mp::object_schema([
                    ("variant", mp::tag_schema("McpProxy")),
                    ("upstream_connection_id", mp::text_schema()),
                    ("remote_tool_name", bytes()),
                    ("source_schema_hash", bytes()),
                ]),
                mp::object_schema([
                    ("variant", mp::tag_schema("AssistantClient")),
                    ("capability_code", mp::text_schema()),
                ]),
            ]),
        ),
        ("operation", mp::text_schema()),
        ("parameter_schema", mp::json_summary_schema()),
        ("result_schema", mp::json_summary_schema()),
        ("input_mapping", mp::json_summary_schema()),
        ("output_mapping", mp::json_summary_schema()),
        ("permission_code", nullable(mp::text_schema())),
        ("risk_level", bytes()),
        ("des_id", mp::text_schema()),
        ("des_id_required", serde_json::json!({"type":"boolean"})),
        ("status", mp::text_schema()),
        (
            "availability_status",
            mp::union_schema(vec![
                mp::object_schema([("variant", mp::tag_schema("Available"))]),
                mp::object_schema([("variant", mp::tag_schema("InterfaceMissing"))]),
                mp::object_schema([("variant", mp::tag_schema("UpstreamDisabled"))]),
                mp::object_schema([("variant", mp::tag_schema("CredentialsMissing"))]),
                mp::object_schema([("variant", mp::tag_schema("UpstreamToolMissing"))]),
                mp::object_schema([("variant", mp::tag_schema("MappingInvalid"))]),
            ]),
        ),
        ("availability_reason", mp::optional_byte_count_schema()),
        ("revision", serde_json::json!({"type":"integer"})),
        ("managed_by", source()),
    ]);
    let bindings = mp::object_schema([
        ("id", mp::text_schema()),
        ("instance_record_id", mp::text_schema()),
        ("tool_record_id", mp::text_schema()),
        ("group_path", bytes()),
        ("tool_id", mp::text_schema()),
        ("display_alias", mp::optional_byte_count_schema()),
        ("visible", serde_json::json!({"type":"boolean"})),
        ("sort_order", serde_json::json!({"type":"integer"})),
    ]);
    let discovery_policies = mp::object_schema([
        ("id", mp::text_schema()),
        ("workspace_id", mp::text_schema()),
        ("instance_record_id", mp::text_schema()),
        ("instance_id", mp::text_schema()),
        ("list_default_limit", serde_json::json!({"type":"integer"})),
        ("list_max_depth", serde_json::json!({"type":"integer"})),
        ("list_regex_enabled", serde_json::json!({"type":"boolean"})),
        (
            "list_regex_max_length",
            serde_json::json!({"type":"integer"}),
        ),
        ("list_return_fields", mp::json_summary_schema()),
    ]);
    managed_page::variant_schema(
        tag,
        [
            ("instances", mp::list_schema(instances)),
            ("groups", mp::list_schema(groups)),
            ("tools", mp::list_schema(tools)),
            ("bindings", mp::list_schema(bindings)),
            ("discovery_policies", mp::list_schema(discovery_policies)),
        ],
    )
}

fn project_collections(
    tag: &str,
    instances: &[McpInstanceResponse],
    groups: &[McpGroupResponse],
    tools: &[McpToolResponse],
    bindings: &[McpToolBindingResponse],
    discovery_policies: &[McpInstanceDiscoveryPolicyResponse],
) -> Option<Value> {
    use crate::extension_bus::managed_projection as mp;
    use McpToolAvailabilityStatusDto as Status;
    use McpToolExecutionTargetDto as Target;

    fn optional_bytes(value: Option<&str>) -> Value {
        value.map_or(Value::Null, mp::byte_count)
    }

    fn source(value: Option<&McpManagedBundleSourceResponse>) -> Option<Value> {
        Some(match value {
            Some(s) => mp::object_value([
                ("organization", mp::byte_count(&s.organization)),
                ("bundle_id", mp::text(&s.bundle_id)?),
                ("bundle_version", mp::text(&s.bundle_version)?),
            ]),
            None => Value::Null,
        })
    }

    fn target(value: &Target) -> Option<Value> {
        Some(match value {
            Target::InterfaceWrapper { interface_id } => mp::object_value([
                ("variant", Value::from("InterfaceWrapper")),
                ("interface_id", mp::text(interface_id)?),
            ]),
            Target::McpProxy {
                upstream_connection_id,
                remote_tool_name,
                source_schema_hash,
            } => mp::object_value([
                ("variant", Value::from("McpProxy")),
                ("upstream_connection_id", mp::text(upstream_connection_id)?),
                ("remote_tool_name", mp::byte_count(remote_tool_name)),
                ("source_schema_hash", mp::byte_count(source_schema_hash)),
            ]),
            Target::AssistantClient { capability_code } => mp::object_value([
                ("variant", Value::from("AssistantClient")),
                ("capability_code", mp::text(capability_code)?),
            ]),
        })
    }

    fn availability(status: Status) -> Value {
        let variant = match status {
            Status::Available => "Available",
            Status::InterfaceMissing => "InterfaceMissing",
            Status::UpstreamDisabled => "UpstreamDisabled",
            Status::CredentialsMissing => "CredentialsMissing",
            Status::UpstreamToolMissing => "UpstreamToolMissing",
            Status::MappingInvalid => "MappingInvalid",
        };
        mp::object_value([("variant", Value::from(variant))])
    }

    let instances = mp::list(instances, |row| {
        Some(mp::object_value([
            ("id", mp::text(&row.id)?),
            ("workspace_id", mp::text(&row.workspace_id)?),
            ("instance_id", mp::text(&row.instance_id)?),
            ("name", mp::byte_count(&row.name)),
            (
                "description_short",
                optional_bytes(row.description_short.as_deref()),
            ),
            ("status", mp::text(&row.status)?),
            (
                "default_entry_path",
                mp::byte_count(&row.default_entry_path),
            ),
            ("webmcp_exposure", mp::byte_count(&row.webmcp_exposure)),
            ("managed_by", source(row.managed_by.as_ref())?),
            ("created_by", mp::byte_count(&row.created_by)),
            ("updated_by", mp::byte_count(&row.updated_by)),
            ("created_at", mp::text(&row.created_at)?),
            ("updated_at", mp::text(&row.updated_at)?),
            (
                "llm_tool_registration",
                mp::object_value([
                    ("prefix", mp::byte_count(&row.llm_tool_registration.prefix)),
                    (
                        "tools",
                        mp::item_count(row.llm_tool_registration.tools.len()),
                    ),
                ]),
            ),
        ]))
    })?;
    let groups = mp::list(groups, |row| {
        Some(mp::object_value([
            ("id", mp::text(&row.id)?),
            ("instance_record_id", mp::text(&row.instance_record_id)?),
            ("path", mp::byte_count(&row.path)),
            ("display_name", mp::byte_count(&row.display_name)),
            (
                "description_short",
                optional_bytes(row.description_short.as_deref()),
            ),
            ("enabled", Value::from(row.enabled)),
            ("sort_order", Value::from(row.sort_order)),
        ]))
    })?;
    let tools = mp::list(tools, |row| {
        Some(mp::object_value([
            ("id", mp::text(&row.id)?),
            ("workspace_id", mp::text(&row.workspace_id)?),
            ("tool_id", mp::text(&row.tool_id)?),
            ("name", mp::byte_count(&row.name)),
            ("short_description", mp::byte_count(&row.short_description)),
            ("full_description", mp::byte_count(&row.full_description)),
            ("execution_target", target(&row.execution_target)?),
            ("operation", mp::text(&row.operation)?),
            ("parameter_schema", mp::json_summary(&row.parameter_schema)),
            ("result_schema", mp::json_summary(&row.result_schema)),
            ("input_mapping", mp::json_summary(&row.input_mapping)),
            ("output_mapping", mp::json_summary(&row.output_mapping)),
            (
                "permission_code",
                match row.permission_code.as_deref() {
                    Some(code) => mp::text(code)?,
                    None => Value::Null,
                },
            ),
            ("risk_level", mp::byte_count(&row.risk_level)),
            ("des_id", mp::text(&row.des_id)?),
            ("des_id_required", Value::from(row.des_id_required)),
            ("status", mp::text(&row.status)?),
            ("availability_status", availability(row.availability_status)),
            (
                "availability_reason",
                optional_bytes(row.availability_reason.as_deref()),
            ),
            ("revision", Value::from(row.revision)),
            ("managed_by", source(row.managed_by.as_ref())?),
        ]))
    })?;
    let bindings = mp::list(bindings, |row| {
        Some(mp::object_value([
            ("id", mp::text(&row.id)?),
            ("instance_record_id", mp::text(&row.instance_record_id)?),
            ("tool_record_id", mp::text(&row.tool_record_id)?),
            ("group_path", mp::byte_count(&row.group_path)),
            ("tool_id", mp::text(&row.tool_id)?),
            (
                "display_alias",
                optional_bytes(row.display_alias.as_deref()),
            ),
            ("visible", Value::from(row.visible)),
            ("sort_order", Value::from(row.sort_order)),
        ]))
    })?;
    let discovery_policies = mp::list(discovery_policies, |row| {
        Some(mp::object_value([
            ("id", mp::text(&row.id)?),
            ("workspace_id", mp::text(&row.workspace_id)?),
            ("instance_record_id", mp::text(&row.instance_record_id)?),
            ("instance_id", mp::text(&row.instance_id)?),
            ("list_default_limit", Value::from(row.list_default_limit)),
            ("list_max_depth", Value::from(row.list_max_depth)),
            ("list_regex_enabled", Value::from(row.list_regex_enabled)),
            (
                "list_regex_max_length",
                Value::from(row.list_regex_max_length),
            ),
            (
                "list_return_fields",
                mp::json_summary(&row.list_return_fields),
            ),
        ]))
    })?;
    Some(managed_page::project(
        tag,
        [
            ("instances", instances),
            ("groups", groups),
            ("tools", tools),
            ("bindings", bindings),
            ("discovery_policies", discovery_policies),
        ],
    ))
}

impl InterfaceContract for McpCatalogOutput {
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::union_schema(vec![
            managed_page::count_schema(
                "InterfacesPage",
                ["item_count", "total", "offset", "limit"],
            ),
            managed_page::variant_schema("Interface", [("interface_id", mp::text_schema())]),
            collections_schema("Catalog"),
            mp::object_schema([
                ("variant", mp::tag_schema("Interfaces")),
                (
                    "0",
                    serde_json::json!({"type":"array","maxItems":32,"items":mp::object_schema([("interface_id",mp::text_schema()), ("method",mp::text_schema()), ("path",mp::object_schema([("byte_count",mp::count_schema())])), ("name",mp::object_schema([("byte_count",mp::count_schema())])), ("short_description",mp::object_schema([("byte_count",mp::count_schema())])), ("parameter_descriptors",serde_json::json!({"type":"array","maxItems":32,"items":mp::object_schema([("name",mp::object_schema([("byte_count",mp::count_schema())])), ("field_type",mp::text_schema()), ("parameter_type",mp::text_schema()), ("description",serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]})), ("required",serde_json::json!({"type":"boolean"})), ("schema",mp::json_summary_schema())])})), ("parameter_schema",mp::json_summary_schema()), ("result_schema",mp::json_summary_schema()), ("permission_code",serde_json::json!({"anyOf": [mp::text_schema(), {"type":"null"}]})), ("security",mp::json_summary_schema()), ("risk_level",mp::object_schema([("byte_count",mp::count_schema())])), ("bindable",serde_json::json!({"type":"boolean"})), ("disabled_reason",serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]}))])}),
                ),
            ]),
            mp::object_schema([
                ("variant", mp::tag_schema("List")),
                (
                    "0",
                    serde_json::json!({"type":"array","maxItems":32,"items":mp::object_schema([("id",serde_json::json!({"anyOf": [mp::text_schema(), {"type":"null"}]})), ("item_kind",serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]})), ("path",serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]})), ("name",serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]})), ("description_short",serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]})), ("children_count",serde_json::json!({"anyOf": [serde_json::json!({"type":"integer"}), {"type":"null"}]})), ("risk_level",serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]}))])}),
                ),
            ]),
            collections_schema("Export"),
        ]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(match self {
            Self::InterfacesPage(page) => managed_page::project(
                "InterfacesPage",
                [
                    ("item_count", serde_json::json!(page.items.len())),
                    ("total", serde_json::json!(page.total)),
                    ("offset", serde_json::json!(page.offset)),
                    ("limit", serde_json::json!(page.limit)),
                ],
            ),
            Self::Interface(entry) => managed_page::project(
                "Interface",
                [("interface_id", mp::text(&entry.interface_id)?)],
            ),

            Self::Catalog(data) => project_collections(
                "Catalog",
                &data.instances,
                &data.groups,
                &data.tools,
                &data.bindings,
                &data.discovery_policies,
            )?,
            Self::Interfaces(_field_0) => mp::object_value([
                (
                    "variant",
                    serde_json::Value::String("Interfaces".to_owned()),
                ),
                ("0", {
                    if (_field_0).len() > 32 {
                        return None;
                    }
                    serde_json::Value::Array(
                        (_field_0)
                            .iter()
                            .map(|item| {
                                Some(mp::object_value([
                                    ("interface_id", mp::text(&(item).interface_id)?),
                                    ("method", mp::text(&(item).method)?),
                                    (
                                        "path",
                                        mp::object_value([(
                                            "byte_count",
                                            serde_json::json!((item).path.len()),
                                        )]),
                                    ),
                                    (
                                        "name",
                                        mp::object_value([(
                                            "byte_count",
                                            serde_json::json!((item).name.len()),
                                        )]),
                                    ),
                                    (
                                        "short_description",
                                        mp::object_value([(
                                            "byte_count",
                                            serde_json::json!((item).short_description.len()),
                                        )]),
                                    ),
                                    ("parameter_descriptors", {
                                        if (item).parameter_descriptors.len() > 32 {
                                            return None;
                                        }
                                        serde_json::Value::Array(
                                            (item)
                                                .parameter_descriptors
                                                .iter()
                                                .map(|item| {
                                                    Some(mp::object_value([
                                                        (
                                                            "name",
                                                            mp::object_value([(
                                                                "byte_count",
                                                                serde_json::json!((item)
                                                                    .name
                                                                    .len()),
                                                            )]),
                                                        ),
                                                        (
                                                            "field_type",
                                                            mp::text(&(item).field_type)?,
                                                        ),
                                                        (
                                                            "parameter_type",
                                                            mp::text(&(item).parameter_type)?,
                                                        ),
                                                        (
                                                            "description",
                                                            match (item).description.as_ref() {
                                                                Some(item) => mp::object_value([(
                                                                    "byte_count",
                                                                    serde_json::json!((item).len()),
                                                                )]),
                                                                None => serde_json::Value::Null,
                                                            },
                                                        ),
                                                        (
                                                            "required",
                                                            serde_json::Value::Bool(
                                                                (item).required,
                                                            ),
                                                        ),
                                                        (
                                                            "schema",
                                                            mp::json_summary(&(item).schema),
                                                        ),
                                                    ]))
                                                })
                                                .collect::<Option<Vec<_>>>()?,
                                        )
                                    }),
                                    (
                                        "parameter_schema",
                                        mp::json_summary(&(item).parameter_schema),
                                    ),
                                    ("result_schema", mp::json_summary(&(item).result_schema)),
                                    (
                                        "permission_code",
                                        match (item).permission_code.as_ref() {
                                            Some(item) => mp::text(item)?,
                                            None => serde_json::Value::Null,
                                        },
                                    ),
                                    ("security", mp::json_summary(&(item).security)),
                                    (
                                        "risk_level",
                                        mp::object_value([(
                                            "byte_count",
                                            serde_json::json!((item).risk_level.len()),
                                        )]),
                                    ),
                                    ("bindable", serde_json::Value::Bool((item).bindable)),
                                    (
                                        "disabled_reason",
                                        match (item).disabled_reason.as_ref() {
                                            Some(item) => mp::object_value([(
                                                "byte_count",
                                                serde_json::json!((item).len()),
                                            )]),
                                            None => serde_json::Value::Null,
                                        },
                                    ),
                                ]))
                            })
                            .collect::<Option<Vec<_>>>()?,
                    )
                }),
            ]),
            Self::List(_field_0) => mp::object_value([
                ("variant", serde_json::Value::String("List".to_owned())),
                ("0", {
                    if (_field_0).len() > 32 {
                        return None;
                    }
                    serde_json::Value::Array(
                        (_field_0)
                            .iter()
                            .map(|item| {
                                Some(mp::object_value([
                                    (
                                        "id",
                                        match (item).id.as_ref() {
                                            Some(item) => mp::text(item)?,
                                            None => serde_json::Value::Null,
                                        },
                                    ),
                                    (
                                        "item_kind",
                                        match (item).item_kind.as_ref() {
                                            Some(item) => mp::object_value([(
                                                "byte_count",
                                                serde_json::json!((item).len()),
                                            )]),
                                            None => serde_json::Value::Null,
                                        },
                                    ),
                                    (
                                        "path",
                                        match (item).path.as_ref() {
                                            Some(item) => mp::object_value([(
                                                "byte_count",
                                                serde_json::json!((item).len()),
                                            )]),
                                            None => serde_json::Value::Null,
                                        },
                                    ),
                                    (
                                        "name",
                                        match (item).name.as_ref() {
                                            Some(item) => mp::object_value([(
                                                "byte_count",
                                                serde_json::json!((item).len()),
                                            )]),
                                            None => serde_json::Value::Null,
                                        },
                                    ),
                                    (
                                        "description_short",
                                        match (item).description_short.as_ref() {
                                            Some(item) => mp::object_value([(
                                                "byte_count",
                                                serde_json::json!((item).len()),
                                            )]),
                                            None => serde_json::Value::Null,
                                        },
                                    ),
                                    (
                                        "children_count",
                                        match (item).children_count.as_ref() {
                                            Some(item) => serde_json::json!(*(item)),
                                            None => serde_json::Value::Null,
                                        },
                                    ),
                                    (
                                        "risk_level",
                                        match (item).risk_level.as_ref() {
                                            Some(item) => mp::object_value([(
                                                "byte_count",
                                                serde_json::json!((item).len()),
                                            )]),
                                            None => serde_json::Value::Null,
                                        },
                                    ),
                                ]))
                            })
                            .collect::<Option<Vec<_>>>()?,
                    )
                }),
            ]),
            Self::Export(data) => project_collections(
                "Export",
                &data.instances,
                &data.groups,
                &data.tools,
                &data.bindings,
                &data.discovery_policies,
            )?,
        })
    }

    const CONTRACT_ID: &'static str = "console-mcp-catalog-output";
    const CONTRACT_VERSION: &'static str = "1";
}

struct McpCatalogAdapter(interface_catalog::McpInterfaceCatalogDependencies);

impl McpCatalogAdapter {
    async fn execute_inner(
        &self,
        principal: &UserPrincipal,
        input: McpCatalogInput,
    ) -> Result<McpCatalogOutput, ApiError> {
        let actor = principal.actor();
        let service = McpManagementService::new(self.0.store.for_actor(actor.clone()));
        match input {
            McpCatalogInput::Catalog => {
                let snapshot = service.read_catalog_for_actor(actor).await?;
                let operations =
                    interface_catalog::mcp_interface_operation_map_with(&self.0, actor).await?;
                Ok(McpCatalogOutput::Catalog(to_catalog_response(
                    snapshot,
                    &operations,
                )?))
            }
            McpCatalogInput::Interfaces(query) => {
                service
                    .authorize_interface_catalog_view(actor.user_id)
                    .await?;
                let mut entries =
                    interface_catalog::mcp_interface_catalog_entries_with(&self.0, actor).await?;
                if query.bindable_only.unwrap_or(false) {
                    entries.retain(|entry| entry.bindable);
                }
                Ok(McpCatalogOutput::Interfaces(
                    entries.into_iter().map(to_interface_response).collect(),
                ))
            }
            McpCatalogInput::InterfacesPage(query) => {
                service
                    .authorize_interface_catalog_view(actor.user_id)
                    .await?;
                let entries = interface_catalog::mcp_interface_index_with(&self.0, actor).await?;
                Ok(McpCatalogOutput::InterfacesPage(interface_page(
                    entries, query,
                )))
            }
            McpCatalogInput::Interface(interface_id) => {
                service
                    .authorize_interface_catalog_view(actor.user_id)
                    .await?;
                let entry =
                    interface_catalog::mcp_interface_detail_with(&self.0, actor, &interface_id)
                        .await?;
                Ok(McpCatalogOutput::Interface(Box::new(
                    to_interface_response(entry),
                )))
            }
            McpCatalogInput::List(query) => {
                let items = service
                    .list_items_for_actor(
                        actor,
                        McpListItemsQuery {
                            instance_id: query.instance_id.as_deref(),
                            path: query.path.as_deref(),
                            path_regex: query.path_regex.as_deref(),
                            keywords: query.keywords.as_deref(),
                            depth: query.depth,
                            limit: query.limit,
                        },
                    )
                    .await?;
                let instance_id = query.instance_id.as_deref().ok_or(
                    control_plane::errors::ControlPlaneError::InvalidInput("instance_id"),
                )?;
                let discovery_policy = service
                    .get_instance_discovery_policy_for_actor(actor, instance_id)
                    .await?;
                let return_fields = list_response_field_set(&discovery_policy.list_return_fields)?;
                Ok(McpCatalogOutput::List(
                    items
                        .into_iter()
                        .map(|item| to_list_item_response(item, &return_fields))
                        .collect(),
                ))
            }
            McpCatalogInput::Export => {
                let export = service.export_catalog_for_actor(actor).await?;
                let operations =
                    interface_catalog::mcp_interface_operation_map_with(&self.0, actor).await?;
                Ok(McpCatalogOutput::Export(to_export_response(
                    export,
                    &operations,
                )?))
            }
        }
    }
}

fn interface_page(
    entries: Vec<crate::openapi_interface::OpenApiCapabilityIndexEntry>,
    query: McpInterfaceCapabilitiesPageQuery,
) -> McpInterfaceCapabilityPageResponse {
    let offset = query.offset.unwrap_or(0);
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let needle = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase);
    let filtered = entries
        .into_iter()
        .filter(|entry| {
            (!query.bindable_only.unwrap_or(false) || entry.bindable)
                && query
                    .method
                    .as_deref()
                    .is_none_or(|method| entry.method.eq_ignore_ascii_case(method.trim()))
                && needle.as_ref().is_none_or(|needle| {
                    [
                        &entry.interface_id,
                        &entry.method,
                        &entry.path,
                        &entry.name,
                        &entry.short_description,
                    ]
                    .into_iter()
                    .any(|field| field.to_lowercase().contains(needle))
                        || format!("{} {}", entry.method, entry.path)
                            .to_lowercase()
                            .contains(needle)
                })
        })
        .collect::<Vec<_>>();
    let total = filtered.len();
    let items: Vec<_> = filtered
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|entry| McpInterfaceCapabilitySummaryResponse {
            permission_code: interface_catalog::operation_permission_code(
                &entry.method,
                &entry.path,
            ),
            interface_id: entry.interface_id,
            method: entry.method,
            path: entry.path,
            name: entry.name,
            short_description: entry.short_description,
            risk_level: entry.risk_level.to_owned(),
            bindable: entry.bindable,
            disabled_reason: entry.disabled_reason.map(str::to_owned),
        })
        .collect();
    let end = offset + items.len();
    McpInterfaceCapabilityPageResponse {
        items,
        total,
        offset,
        limit,
        has_more: end < total,
        next_offset: (end < total).then_some(end),
    }
}

impl ConsoleInterfacePort<McpCatalogInput, McpCatalogOutput> for McpCatalogAdapter {
    fn execute<'a>(
        &'a self,
        principal: &'a UserPrincipal,
        input: McpCatalogInput,
    ) -> ConsoleInterfaceFuture<'a, McpCatalogOutput> {
        Box::pin(async move {
            self.execute_inner(principal, input)
                .await
                .map_err(ConsoleInterfaceTargetError)
        })
    }
}

const DECLARATIONS: &[ConsoleInterfaceDeclaration] = &[
    ConsoleInterfaceDeclaration {
        interface_id: "mcp.catalog.view",
        binding_id: "http.console.mcp.catalog.get.v1",
        method: "GET",
        path: "/api/console/mcp/catalog",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "mcp.catalog.view",
        binding_id: "http.console.mcp.interfaces.get.v1",
        method: "GET",
        path: "/api/console/mcp/interface-capabilities",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "mcp.catalog.view",
        binding_id: "http.console.mcp.interfaces.page.get.v1",
        method: "GET",
        path: "/api/console/mcp/interface-capabilities/page",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "mcp.catalog.view",
        binding_id: "http.console.mcp.interfaces.detail.get.v1",
        method: "GET",
        path: "/api/console/mcp/interface-capabilities/:interface_id",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "mcp.catalog.view",
        binding_id: "http.console.mcp.list.get.v1",
        method: "GET",
        path: "/api/console/mcp/list",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "mcp.catalog.export",
        binding_id: "http.console.mcp.export.get.v1",
        method: "GET",
        path: "/api/console/mcp/export",
        mutating: false,
    },
];

pub fn compile_registry(
    dependencies: interface_catalog::McpInterfaceCatalogDependencies,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    console_interface::compile_registry(
        "api-server.console-mcp-catalog",
        "graph:console-mcp-catalog-v1",
        DECLARATIONS,
        Arc::new(McpCatalogAdapter(dependencies)),
    )
}

impl JsonApiInput for McpCatalogInput {}
impl JsonApiOutput for McpCatalogOutput {}

#[cfg(test)]
use serde_json::json;

#[cfg(test)]
use crate::openapi_interface::contract::{ApiInput, ApiOperationContext, ApiOutput};

#[cfg(test)]
#[path = "interface_catalog_routes/_tests/event_projection.rs"]
mod event_tests;

#[cfg(test)]
#[path = "interface_catalog_routes/_tests/managed_projection.rs"]
mod managed_projection_tests;
