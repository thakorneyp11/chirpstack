//! MCP tools. Every tool calls the corresponding gRPC service implementation with the AuthID
//! of the MCP request, so that the API validators are applied unchanged.

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

mod application;
mod device;
mod device_profile;
mod gateway;
mod multicast_group;
mod stream;
mod tenant;
mod write;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct IdArgs {
    /// ID (UUID).
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DevEuiArgs {
    /// Device EUI (EUI64, HEX encoded, e.g. "0102030405060708").
    pub dev_eui: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GatewayIdArgs {
    /// Gateway ID (EUI64, HEX encoded, e.g. "0102030405060708").
    pub gateway_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListArgs {
    /// Max. number of items to return (capped by the server).
    pub limit: Option<u32>,
    /// Offset in the result-set (for pagination).
    pub offset: Option<u32>,
    /// Search query (matched against the name).
    pub search: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TenantListArgs {
    /// Tenant ID (UUID).
    pub tenant_id: String,
    /// Max. number of items to return (capped by the server).
    pub limit: Option<u32>,
    /// Offset in the result-set (for pagination).
    pub offset: Option<u32>,
    /// Search query (matched against the name).
    pub search: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum Aggregation {
    Minute,
    #[default]
    Hour,
    Day,
    Month,
}

impl From<Aggregation> for chirpstack_api::common::Aggregation {
    fn from(a: Aggregation) -> Self {
        match a {
            Aggregation::Minute => chirpstack_api::common::Aggregation::Minute,
            Aggregation::Hour => chirpstack_api::common::Aggregation::Hour,
            Aggregation::Day => chirpstack_api::common::Aggregation::Day,
            Aggregation::Month => chirpstack_api::common::Aggregation::Month,
        }
    }
}
