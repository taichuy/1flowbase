use crate::{app_state::ApiState, error_response::ApiError};
pub use api_host_kernel::generation_dispatch::*;
use std::sync::Arc;
pub(crate) trait GenerationDispatchAssembly {
    fn compile_router(
        &self,
        state: &Arc<ApiState>,
        registry: &interface_runtime::CompiledInterfaceRegistry,
        include_docs: bool,
        assembly: Option<
            crate::routes::console_route_assembly::ConsoleRouteAssembly<Arc<ApiState>>,
        >,
    ) -> Result<crate::CompiledRoutes, ApiError>;
    #[cfg_attr(test, api_test_selection::group(contracts))]
    #[cfg(test)]
    fn compile(state: &Arc<ApiState>) -> Result<Arc<GenerationDispatch>, ApiError>;
}
impl GenerationDispatchAssembly for GenerationDispatch {
    fn compile_router(
        &self,
        state: &Arc<ApiState>,
        registry: &interface_runtime::CompiledInterfaceRegistry,
        include_docs: bool,
        assembly: Option<
            crate::routes::console_route_assembly::ConsoleRouteAssembly<Arc<ApiState>>,
        >,
    ) -> Result<crate::CompiledRoutes, ApiError> {
        if self.is_ready()
            || state
                .extension_boot_snapshot
                .as_ref()
                .map(|boot| boot.generation_id())
                != Some(self.generation_id())
        {
            return Err(unavailable());
        }
        // Never wrap this internal router with serving_router: that would create O -> R -> O.
        let (router, routes) = match assembly {
            Some(assembly) => {
                let routes =
                    crate::console_router_with_assembly(state.clone(), include_docs, assembly);
                (routes.0.clone(), routes)
            }
            None => crate::console_router_for_registry(state.clone(), include_docs, Some(registry)),
        };
        self.publish_ready(
            crate::openapi_interface::console_router_callable_dispatch_port(router.clone()),
            Arc::new(
                crate::routes::mcp_protocol::virtual_ui::ConsoleRouterMcpInterfaceDispatchPort::new(
                    api_host_kernel::request_observation::workflow_router(router),
                ),
            ),
            Arc::new(crate::public_gateway_assembly::PublicRuntimeInvokerAdapter),
            Arc::new(crate::applications_assembly::RuntimeDebugMcpAdapter),
        )?;
        Ok(routes)
    }
    #[cfg_attr(test, api_test_selection::group(contracts))]
    #[cfg(test)]
    fn compile(state: &Arc<ApiState>) -> Result<Arc<Self>, ApiError> {
        let boot = state
            .extension_boot_snapshot
            .as_ref()
            .ok_or_else(unavailable)?;
        let registry = boot
            .interface_registry()
            .ok_or_else(unavailable)?
            .snapshot();
        let owner = Self::new(boot.generation_id());
        drop(owner.compile_router(state, &registry, true, None)?);
        Ok(owner)
    }
}
