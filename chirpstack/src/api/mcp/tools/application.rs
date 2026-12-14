use chirpstack_api::api;
use chirpstack_api::api::application_service_server::ApplicationService;
use http::request::Parts;
use rmcp::{
    ErrorData,
    handler::server::{tool::Extension, wrapper::Parameters},
    model::CallToolResult,
    tool, tool_router,
};

use super::super::server::{ChirpStackMcp, auth_request, to_result};
use super::{IdArgs, TenantListArgs};
use crate::api::application::Application;
use crate::api::auth::validator::RequestValidator;

#[tool_router(router = application_router, vis = "pub(crate)")]
impl ChirpStackMcp {
    #[tool(
        description = "List the applications of a tenant.",
        annotations(read_only_hint = true)
    )]
    async fn list_applications(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<TenantListArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::ListApplicationsRequest {
                limit: self.limit(args.limit),
                offset: args.offset.unwrap_or_default(),
                search: args.search.unwrap_or_default(),
                tenant_id: args.tenant_id,
            },
        )?;
        to_result(Application::new(RequestValidator::new()).list(req).await)
    }

    #[tool(
        description = "Get an application by its ID.",
        annotations(read_only_hint = true)
    )]
    async fn get_application(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<IdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(&parts, api::GetApplicationRequest { id: args.id })?;
        to_result(Application::new(RequestValidator::new()).get(req).await)
    }

    #[tool(
        description = "List the device tags (keys and values) used by the devices of an application. Useful to discover the tag filters accepted by list_devices.",
        annotations(read_only_hint = true)
    )]
    async fn list_application_device_tags(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<IdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::ListApplicationDeviceTagsRequest {
                application_id: args.id,
            },
        )?;
        to_result(
            Application::new(RequestValidator::new())
                .list_device_tags(req)
                .await,
        )
    }
}
