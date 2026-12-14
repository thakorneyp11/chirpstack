use chirpstack_api::api;
use chirpstack_api::api::gateway_service_server::GatewayService;
use chirpstack_api::api::internal_service_server::InternalService;
use chrono::Duration;
use http::request::Parts;
use rmcp::{
    ErrorData,
    handler::server::{tool::Extension, wrapper::Parameters},
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;

use super::super::server::{ChirpStackMcp, auth_request, time_range, to_result};
use super::{Aggregation, GatewayIdArgs, TenantListArgs};
use crate::api::auth::validator::RequestValidator;
use crate::api::gateway::Gateway;
use crate::api::internal::Internal;
use crate::config;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GatewayMetricsArgs {
    /// Gateway ID (EUI64, HEX encoded, e.g. "0102030405060708").
    pub gateway_id: String,
    /// Start of the interval (RFC3339). Defaults to 24 hours before end.
    pub start: Option<String>,
    /// End of the interval (RFC3339). Defaults to now.
    pub end: Option<String>,
    /// Aggregation interval. Defaults to HOUR.
    pub aggregation: Option<Aggregation>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GatewayDutyCycleArgs {
    /// Gateway ID (EUI64, HEX encoded, e.g. "0102030405060708").
    pub gateway_id: String,
    /// Start of the interval (RFC3339). Defaults to 1 hour before end.
    pub start: Option<String>,
    /// End of the interval (RFC3339). Defaults to now.
    pub end: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GatewaysSummaryArgs {
    /// Tenant ID (UUID). When omitted, the summary covers all tenants (admin only).
    pub tenant_id: Option<String>,
}

#[tool_router(router = gateway_router, vis = "pub(crate)")]
impl ChirpStackMcp {
    #[tool(
        description = "List the gateways of a tenant, with their state (online / offline / never seen) and last-seen time.",
        annotations(read_only_hint = true)
    )]
    async fn list_gateways(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<TenantListArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::ListGatewaysRequest {
                limit: self.limit(args.limit),
                offset: args.offset.unwrap_or_default(),
                search: args.search.unwrap_or_default(),
                tenant_id: args.tenant_id,
                ..Default::default()
            },
        )?;
        to_result(Gateway::new(RequestValidator::new()).list(req).await)
    }

    #[tool(
        description = "Get a gateway by its ID, including its location, metadata and last-seen time.",
        annotations(read_only_hint = true)
    )]
    async fn get_gateway(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<GatewayIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::GetGatewayRequest {
                gateway_id: args.gateway_id,
            },
        )?;
        to_result(Gateway::new(RequestValidator::new()).get(req).await)
    }

    #[tool(
        description = "Get the metrics of a gateway over a time interval: received / transmitted packets, per frequency and data-rate, and TX ack status.",
        annotations(read_only_hint = true)
    )]
    async fn get_gateway_metrics(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<GatewayMetricsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let (start, end) = match time_range(
            args.start.as_deref(),
            args.end.as_deref(),
            Duration::try_hours(24).unwrap(),
        ) {
            Ok(v) => v,
            Err(e) => return Ok(e),
        };
        let aggregation: chirpstack_api::common::Aggregation =
            args.aggregation.unwrap_or_default().into();

        let req = auth_request(
            &parts,
            api::GetGatewayMetricsRequest {
                gateway_id: args.gateway_id,
                start: Some(start),
                end: Some(end),
                aggregation: aggregation.into(),
            },
        )?;
        to_result(Gateway::new(RequestValidator::new()).get_metrics(req).await)
    }

    #[tool(
        description = "Get the duty-cycle metrics of a gateway over a time interval (per minute).",
        annotations(read_only_hint = true)
    )]
    async fn get_gateway_duty_cycle_metrics(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<GatewayDutyCycleArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let (start, end) = match time_range(
            args.start.as_deref(),
            args.end.as_deref(),
            Duration::try_hours(1).unwrap(),
        ) {
            Ok(v) => v,
            Err(e) => return Ok(e),
        };

        let req = auth_request(
            &parts,
            api::GetGatewayDutyCycleMetricsRequest {
                gateway_id: args.gateway_id,
                start: Some(start),
                end: Some(end),
            },
        )?;
        to_result(
            Gateway::new(RequestValidator::new())
                .get_duty_cycle_metrics(req)
                .await,
        )
    }

    #[tool(
        description = "Get a summary of the gateways of a tenant: online / offline / never-seen counts.",
        annotations(read_only_hint = true)
    )]
    async fn get_gateways_summary(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<GatewaysSummaryArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::GetGatewaysSummaryRequest {
                tenant_id: args.tenant_id.unwrap_or_default(),
            },
        )?;
        to_result(
            Internal::new(RequestValidator::new(), config::get().api.secret.clone())
                .get_gateways_summary(req)
                .await,
        )
    }
}
