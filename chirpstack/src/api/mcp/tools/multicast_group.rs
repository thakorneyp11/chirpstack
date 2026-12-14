use chirpstack_api::api;
use chirpstack_api::api::multicast_group_service_server::MulticastGroupService;
use http::request::Parts;
use rmcp::{
    ErrorData,
    handler::server::{tool::Extension, wrapper::Parameters},
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;

use super::super::server::{ChirpStackMcp, auth_request, to_result};
use super::IdArgs;
use crate::api::auth::validator::RequestValidator;
use crate::api::multicast::MulticastGroup;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListMulticastGroupsArgs {
    /// Application ID (UUID).
    pub application_id: String,
    /// Max. number of items to return (capped by the server).
    pub limit: Option<u32>,
    /// Offset in the result-set (for pagination).
    pub offset: Option<u32>,
    /// Search query (matched against the name).
    pub search: Option<String>,
}

#[tool_router(router = multicast_group_router, vis = "pub(crate)")]
impl ChirpStackMcp {
    #[tool(
        description = "List the multicast-groups of an application.",
        annotations(read_only_hint = true)
    )]
    async fn list_multicast_groups(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<ListMulticastGroupsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::ListMulticastGroupsRequest {
                limit: self.limit(args.limit),
                offset: args.offset.unwrap_or_default(),
                search: args.search.unwrap_or_default(),
                application_id: args.application_id,
                ..Default::default()
            },
        )?;
        to_result(MulticastGroup::new(RequestValidator::new()).list(req).await)
    }

    #[tool(
        description = "Get a multicast-group by its ID.",
        annotations(read_only_hint = true)
    )]
    async fn get_multicast_group(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<IdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(&parts, api::GetMulticastGroupRequest { id: args.id })?;
        to_result(MulticastGroup::new(RequestValidator::new()).get(req).await)
    }
}
