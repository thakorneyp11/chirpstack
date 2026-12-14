use chirpstack_api::api;
use chirpstack_api::api::tenant_service_server::TenantService;
use http::request::Parts;
use rmcp::{
    ErrorData,
    handler::server::{tool::Extension, wrapper::Parameters},
    model::CallToolResult,
    tool, tool_router,
};

use super::super::server::{ChirpStackMcp, auth_request, to_result};
use super::{IdArgs, ListArgs};
use crate::api::auth::validator::RequestValidator;
use crate::api::tenant::Tenant;

#[tool_router(router = tenant_router, vis = "pub(crate)")]
impl ChirpStackMcp {
    #[tool(
        description = "List the tenants the API token has access to. Requires an admin API key or a user token.",
        annotations(read_only_hint = true)
    )]
    async fn list_tenants(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<ListArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::ListTenantsRequest {
                limit: self.limit(args.limit),
                offset: args.offset.unwrap_or_default(),
                search: args.search.unwrap_or_default(),
                user_id: "".into(),
            },
        )?;
        to_result(Tenant::new(RequestValidator::new()).list(req).await)
    }

    #[tool(
        description = "Get a tenant by its ID.",
        annotations(read_only_hint = true)
    )]
    async fn get_tenant(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<IdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(&parts, api::GetTenantRequest { id: args.id })?;
        to_result(Tenant::new(RequestValidator::new()).get(req).await)
    }
}
