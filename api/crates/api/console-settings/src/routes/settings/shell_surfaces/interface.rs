use super::*;
use crate::extension_bus::managed_projection as mp;
use crate::{
    console_surface_registry::{ConsoleSurfaceRegistry, RegisteredShellSurface},
    openapi_interface::{
        contract::{to_value, ApiOperationContext, ApiOutput},
        json_contract::JsonApiInput,
    },
    routes::console_interface::{
        ConsoleInterfaceDeclaration, ConsoleInterfaceFuture, ConsoleInterfacePort,
        ConsoleInterfaceTargetError,
    },
};
use control_plane::errors::ControlPlaneError;
use domain::{event_center::ApiEventUnavailableReason, ActorContext};
use interface_runtime::{InterfaceContract, UserPrincipal};
use serde_json::{json, Value};
use storage_durable_postgres::MainDurableStore;

pub(super) const LIST: &str = "http.console.shell-surfaces.list.get.v1";
pub(super) const DOCUMENT: &str = "http.console.shell-surfaces.document.get.v1";
pub(super) const ASSET: &str = "http.console.shell-surfaces.module-asset.get.v1";
pub(super) const TARGET: &str = "http.console.shell-surfaces.template-target.get.v1";
const DECLARATIONS: &[ConsoleInterfaceDeclaration] = &[
    ConsoleInterfaceDeclaration {
        interface_id: "console.shell_surfaces.template_target",
        binding_id: TARGET,
        method: "GET",
        path: "/api/console/shell-surfaces/template-target",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "console.shell_surfaces.list",
        binding_id: LIST,
        method: "GET",
        path: "/api/console/shell-surfaces",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "console.shell_surfaces.document",
        binding_id: DOCUMENT,
        method: "GET",
        path: "/api/console/shell-surfaces/document",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "console.shell_surfaces.module_asset",
        binding_id: ASSET,
        method: "GET",
        path: "/api/console/shell-surfaces/module-asset",
        mutating: false,
    },
];
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Input {
    List {},
    Document(DocumentQuery),
    Asset(AssetQuery),
    TemplateTarget(TemplateTargetQuery),
}
impl InterfaceContract for Input {
    fn managed_projection_schema() -> Option<Value> {
        Some(mp::union_schema(vec![
            mp::object_schema([("variant", mp::tag_schema("TemplateTarget"))]),
            mp::object_schema([("variant", mp::tag_schema("List"))]),
            mp::object_schema([
                ("variant", mp::tag_schema("Document")),
                ("surface_id", mp::text_schema()),
            ]),
            mp::object_schema([
                ("variant", mp::tag_schema("Asset")),
                ("surface_id", mp::text_schema()),
                ("plugin_version", mp::text_schema()),
                ("sha256", mp::text_schema()),
            ]),
        ]))
    }
    fn project_for_managed_hook(&self) -> Option<Value> {
        Some(match self {
            Self::List {} => mp::object_value([("variant", json!("List"))]),
            Self::Document(q) => mp::object_value([
                ("variant", json!("Document")),
                ("surface_id", mp::text(&q.surface_id)?),
            ]),
            Self::TemplateTarget(_) => mp::object_value([("variant", json!("TemplateTarget"))]),
            Self::Asset(q) => mp::object_value([
                ("variant", json!("Asset")),
                ("surface_id", mp::text(&q.surface_id)?),
                ("plugin_version", mp::text(&q.plugin_version)?),
                ("sha256", mp::text(&q.sha256)?),
            ]),
        })
    }
    const CONTRACT_ID: &'static str = "console-shell-surfaces-input";
    const CONTRACT_VERSION: &'static str = "1";
}
impl JsonApiInput for Input {
    const LOCATION: crate::openapi_interface::json_contract::JsonInputLocation =
        crate::openapi_interface::json_contract::JsonInputLocation::Query;
}
pub(super) enum Output {
    List(ShellSurfaceList),
    TemplateTarget(TemplateTarget),
    Document(Box<ShellSurfaceDocument>),
    Asset { media_type: String, bytes: Vec<u8> },
}
impl InterfaceContract for Output {
    fn managed_projection_schema() -> Option<Value> {
        Some(mp::union_schema(vec![
            mp::object_schema([("variant", mp::tag_schema("TemplateTarget"))]),
            mp::object_schema([
                ("variant", mp::tag_schema("List")),
                ("item_count", mp::count_schema()),
            ]),
            mp::object_schema([
                ("variant", mp::tag_schema("Document")),
                ("source_sha256", mp::text_schema()),
                ("module_count", mp::count_schema()),
            ]),
            mp::object_schema([
                ("variant", mp::tag_schema("Asset")),
                ("byte_count", mp::count_schema()),
            ]),
        ]))
    }
    fn project_for_managed_hook(&self) -> Option<Value> {
        Some(match self {
            Self::List(v) => mp::object_value([
                ("variant", json!("List")),
                ("item_count", json!(v.items.len())),
            ]),
            Self::Document(v) => mp::object_value([
                ("variant", json!("Document")),
                ("source_sha256", mp::text(&v.summary.source_sha256)?),
                ("module_count", json!(v.code_modules.len())),
            ]),
            Self::TemplateTarget(_) => mp::object_value([("variant", json!("TemplateTarget"))]),
            Self::Asset { bytes, .. } => mp::object_value([
                ("variant", json!("Asset")),
                ("byte_count", json!(bytes.len())),
            ]),
        })
    }
    const CONTRACT_ID: &'static str = "console-shell-surfaces-output";
    const CONTRACT_VERSION: &'static str = "1";
}
impl ApiOutput for Output {
    fn document_output_unavailable(op: &ApiOperationContext) -> Option<ApiEventUnavailableReason> {
        (op.interface_id == "console.shell_surfaces.module_asset")
            .then_some(ApiEventUnavailableReason::BinaryResponse)
    }
    fn project_document_output(
        &self,
        _: &ApiOperationContext,
    ) -> Result<serde_json::Value, Arc<str>> {
        match self {
            Self::List(v) => to_value(v),
            Self::TemplateTarget(v) => to_value(v),
            Self::Document(v) => to_value(v.as_ref()),
            Self::Asset { .. } => Err("binary-response".into()),
        }
    }
}
struct Adapter {
    store: MainDurableStore,
    surfaces: Arc<ConsoleSurfaceRegistry>,
}
impl From<&RegisteredShellSurface> for ShellSurfaceSummary {
    fn from(s: &RegisteredShellSurface) -> Self {
        Self {
            surface_id: s.surface_id.clone(),
            plugin_code: s.plugin_code.clone(),
            plugin_version: s.plugin_version.clone(),
            contribution_code: s.contribution_code.clone(),
            slot: s.slot.clone(),
            title: s.title.clone(),
            title_zh: s.title_zh.clone(),
            menu_entry: s.menu_entry.as_ref().map(|m| ShellSurfaceMenuEntry {
                slot: m.slot.clone(),
                label: m.label.clone(),
                label_zh: m.label_zh.clone(),
                icon: m.icon.clone(),
            }),
            source_sha256: s.source_sha256.clone(),
        }
    }
}
impl Adapter {
    async fn find(
        &self,
        actor: &ActorContext,
        id: &str,
    ) -> Result<&RegisteredShellSurface, ApiError> {
        let missing = ControlPlaneError::NotFound("shell_surface");
        if let Some(s) = self
            .surfaces
            .shell_surfaces()
            .iter()
            .find(|s| s.surface_id == id)
        {
            if s.is_available_to(&self.store, actor).await? {
                return Ok(s);
            }
        }
        Err(missing.into())
    }
    async fn run(&self, actor: &ActorContext, input: Input) -> Result<Output, ApiError> {
        match input {
            Input::TemplateTarget(q) => Ok(Output::TemplateTarget(
                template_target::resolve(self.store.for_actor(actor.clone()), actor, q).await?,
            )),
            Input::List {} => {
                let mut items = Vec::new();
                for s in self.surfaces.shell_surfaces() {
                    if s.is_available_to(&self.store, actor).await? {
                        items.push(s.into())
                    }
                }
                Ok(Output::List(ShellSurfaceList { items }))
            }
            Input::Document(q) => {
                let s = self.find(actor, &q.surface_id).await?;
                Ok(Output::Document(Box::new(ShellSurfaceDocument {
                    summary: s.into(),
                    source: s.source.clone(),
                    language: s.language.clone(),
                    code_modules: s.code_modules.clone(),
                })))
            }
            Input::Asset(q) => {
                let s = self.find(actor, &q.surface_id).await?;
                if s.plugin_version != q.plugin_version {
                    return Err(
                        ControlPlaneError::Conflict("native_plugin_version_mismatch").into(),
                    );
                }
                let asset = s
                    .code_modules
                    .iter()
                    .flat_map(|m| &m.assets)
                    .find(|a| a.sha256 == q.sha256)
                    .ok_or(ControlPlaneError::NotFound("shell_surface_module_asset"))?
                    .clone();
                let root = s.package_root.clone();
                let media_type = asset.media_type.clone();
                let bytes = tokio::task::spawn_blocking(move || {
                    plugin_framework::load_frontend_module_asset(&root, &asset)
                })
                .await?
                .map_err(|_| ControlPlaneError::Conflict("shell_surface_module_asset_integrity"))?;
                Ok(Output::Asset { media_type, bytes })
            }
        }
    }
}
impl ConsoleInterfacePort<Input, Output> for Adapter {
    fn execute<'a>(
        &'a self,
        principal: &'a UserPrincipal,
        input: Input,
    ) -> ConsoleInterfaceFuture<'a, Output> {
        Box::pin(async move {
            self.run(principal.actor(), input)
                .await
                .map_err(ConsoleInterfaceTargetError)
        })
    }
}
pub fn compile_registry(
    store: MainDurableStore,
    surfaces: Arc<ConsoleSurfaceRegistry>,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    console_interface::compile_registry(
        "api-server.console-shell-surfaces",
        "graph:console-shell-surfaces-v1",
        DECLARATIONS,
        Arc::new(Adapter { store, surfaces }),
    )
}
