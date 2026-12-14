use chirpstack_api::api;
use chirpstack_api::api::device_profile_service_server::DeviceProfileService;
use http::request::Parts;
use rmcp::{
    ErrorData,
    handler::server::{tool::Extension, wrapper::Parameters},
    model::CallToolResult,
    tool, tool_router,
};

use super::super::server::{ChirpStackMcp, auth_request, to_result};
use super::{IdArgs, TenantListArgs};
use crate::api::auth::validator::RequestValidator;
use crate::api::device_profile::DeviceProfile;

#[tool_router(router = device_profile_router, vis = "pub(crate)")]
impl ChirpStackMcp {
    #[tool(
        description = "List the device-profiles of a tenant.",
        annotations(read_only_hint = true)
    )]
    async fn list_device_profiles(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<TenantListArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::ListDeviceProfilesRequest {
                limit: self.limit(args.limit),
                offset: args.offset.unwrap_or_default(),
                search: args.search.unwrap_or_default(),
                tenant_id: args.tenant_id,
                ..Default::default()
            },
        )?;
        to_result(DeviceProfile::new(RequestValidator::new()).list(req).await)
    }

    #[tool(
        description = "Get a device-profile by its ID, including its region, LoRaWAN settings and measurements.",
        annotations(read_only_hint = true)
    )]
    async fn get_device_profile(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<IdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(&parts, api::GetDeviceProfileRequest { id: args.id })?;
        to_result(DeviceProfile::new(RequestValidator::new()).get(req).await)
    }
}
