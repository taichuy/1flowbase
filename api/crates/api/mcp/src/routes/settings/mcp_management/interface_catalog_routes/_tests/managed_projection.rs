use super::*;

const FIELDS: [&str; 5] = [
    "instances",
    "groups",
    "tools",
    "bindings",
    "discovery_policies",
];
const SECRET: &str = "密钥🔐";

fn catalog_pair(
    [instances, groups, tools, bindings, policies]: [usize; 5],
) -> (McpCatalogOutput, McpCatalogOutput) {
    let source = || McpManagedBundleSourceResponse {
        organization: SECRET.into(),
        bundle_id: "bundle".into(),
        bundle_version: "v1".into(),
    };
    let make = || McpCatalogResponse {
        instances: (0..instances)
            .map(|i| McpInstanceResponse {
                id: i.to_string(),
                workspace_id: "w".into(),
                instance_id: "i".into(),
                name: SECRET.repeat(100),
                description_short: None,
                status: "enabled".into(),
                default_entry_path: SECRET.into(),
                webmcp_exposure: "disabled".into(),
                managed_by: Some(source()),
                created_by: SECRET.into(),
                updated_by: SECRET.into(),
                created_at: "t".into(),
                updated_at: "t".into(),
                group_count: 1,
                tool_count: 1,
                llm_tool_registration: McpLlmToolRegistrationResponse {
                    prefix: SECRET.into(),
                    tools: vec![McpLlmToolNameResponse {
                        operation: SECRET.into(),
                        name: SECRET.into(),
                    }],
                },
            })
            .collect(),
        groups: (0..groups)
            .map(|i| McpGroupResponse {
                id: i.to_string(),
                instance_record_id: "i".into(),
                path: SECRET.into(),
                display_name: SECRET.into(),
                description_short: Some(SECRET.into()),
                enabled: true,
                sort_order: -1,
            })
            .collect(),
        tools: (0..tools)
            .map(|i| McpToolResponse {
                id: i.to_string(),
                workspace_id: "w".into(),
                tool_id: "tool".into(),
                name: SECRET.into(),
                short_description: SECRET.into(),
                full_description: SECRET.into(),
                execution_target: match i % 3 {
                    0 => McpToolExecutionTargetDto::InterfaceWrapper {
                        interface_id: "界".into(),
                    },
                    1 => McpToolExecutionTargetDto::McpProxy {
                        upstream_connection_id: "up".into(),
                        remote_tool_name: SECRET.into(),
                        source_schema_hash: SECRET.into(),
                    },
                    _ => McpToolExecutionTargetDto::AssistantClient {
                        capability_code: "cap".into(),
                    },
                },
                operation: "GET".into(),
                parameter_schema: json!({"key":SECRET}),
                result_schema: json!(null),
                input_mapping: json!([SECRET]),
                output_mapping: json!(SECRET),
                max_inline_chars: Some(4),
                response_fields: Some(vec![SECRET.into()]),
                permission_code: (i != 0).then(|| "é".repeat(128)),
                risk_level: "low".into(),
                des_id: "d".into(),
                des_id_required: true,
                status: "enabled".into(),
                availability_status: McpToolAvailabilityStatusDto::Available,
                availability_reason: (i != 0).then(|| SECRET.into()),
                revision: 2,
                managed_by: (i != 0).then(source),
            })
            .collect(),
        bindings: (0..bindings)
            .map(|i| McpToolBindingResponse {
                id: i.to_string(),
                instance_record_id: "i".into(),
                tool_record_id: "t".into(),
                group_path: SECRET.into(),
                tool_id: "tool".into(),
                display_alias: None,
                visible: true,
                sort_order: -1,
            })
            .collect(),
        discovery_policies: (0..policies)
            .map(|i| McpInstanceDiscoveryPolicyResponse {
                id: i.to_string(),
                workspace_id: "w".into(),
                instance_record_id: "i".into(),
                instance_id: "i".into(),
                list_default_limit: 5,
                list_max_depth: 2,
                list_regex_enabled: true,
                list_regex_max_length: 12,
                list_return_fields: json!([SECRET]),
            })
            .collect(),
    };
    let other = make();
    (
        McpCatalogOutput::Catalog(make()),
        McpCatalogOutput::Export(McpExportPackageResponse {
            instances: other.instances,
            groups: other.groups,
            tools: other.tools,
            bindings: other.bindings,
            discovery_policies: other.discovery_policies,
        }),
    )
}

#[test]
fn catalog_and_export_bound_each_list_independently() {
    let schema = McpCatalogOutput::managed_projection_schema().unwrap();
    let variants = schema["oneOf"].as_array().unwrap();
    let payload = |i: usize| &variants[i]["properties"]["0"];
    assert_eq!(payload(2), payload(5));
    assert_eq!(payload(2)["required"], json!(FIELDS));
    for (index, key) in FIELDS.into_iter().enumerate() {
        assert_eq!(payload(2)["properties"][key]["maxItems"], 32);
        for n in [0, 1, 32, 33] {
            let mut sizes = [1; 5];
            sizes[index] = n;
            let (catalog, export) = catalog_pair(sizes);
            let a = catalog.project_for_managed_hook();
            let b = export.project_for_managed_hook();
            if n == 33 {
                assert!(a.is_none() && b.is_none(), "{key}");
                continue;
            }
            let (a, b) = (a.unwrap(), b.unwrap());
            assert_eq!(a["variant"], "Catalog");
            assert_eq!(b["variant"], "Export");
            assert_eq!(a["0"], b["0"]);
            let rows = a["0"][key].as_array().unwrap();
            assert_eq!(rows.len(), n);
            for (i, row) in rows.iter().enumerate() {
                assert_eq!(row["id"], i.to_string());
            }
        }
    }
}

#[test]
fn catalog_and_export_summarize_sensitive_fields_and_refuse_oversized_text() {
    let (mut catalog, mut export) = catalog_pair([1, 1, 3, 1, 1]);
    for output in [&mut catalog, &mut export] {
        let projected = output.project_for_managed_hook().unwrap();
        assert!(!projected.to_string().contains(SECRET));
        let data = &projected["0"];
        assert_eq!(
            data["instances"][0]["name"],
            json!({"byte_count":SECRET.len()*100})
        );
        assert_eq!(
            data["instances"][0]["llm_tool_registration"]["tools"],
            json!({"item_count":1})
        );
        let tools = &data["tools"];
        for key in ["permission_code", "managed_by", "availability_reason"] {
            assert_eq!(tools[0].get(key), Some(&Value::Null));
            assert!(!tools[1][key].is_null());
        }
        assert!(
            tools[0].get("response_fields").is_none() && tools[0].get("max_inline_chars").is_none()
        );
        assert_eq!(
            tools[0]["execution_target"],
            json!({"variant":"InterfaceWrapper","interface_id":"界"})
        );
        assert_eq!(
            tools[1]["execution_target"],
            json!({"variant":"McpProxy","upstream_connection_id":"up","remote_tool_name":{"byte_count":10},"source_schema_hash":{"byte_count":10}})
        );
        assert_eq!(
            tools[2]["execution_target"],
            json!({"variant":"AssistantClient","capability_code":"cap"})
        );
        for (key, kind, count, bytes) in [
            ("parameter_schema", "object", 1, 0),
            ("result_schema", "null", 0, 0),
            ("input_mapping", "array", 1, 0),
            ("output_mapping", "string", 0, 10),
        ] {
            assert_eq!(
                tools[0][key],
                json!({"kind":kind,"item_count":count,"byte_count":bytes})
            );
        }
        assert_eq!(
            data["discovery_policies"][0]["list_return_fields"],
            tools[0]["input_mapping"]
        );
        let rows = match output {
            McpCatalogOutput::Catalog(c) => &mut c.tools,
            McpCatalogOutput::Export(e) => &mut e.tools,
            _ => unreachable!(),
        };
        rows[2].permission_code.as_mut().unwrap().push('!');
        assert!(output.project_for_managed_hook().is_none());
    }
}
