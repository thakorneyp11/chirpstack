use std::collections::HashMap;

use chirpstack_api::api;
use chirpstack_api::api::device_service_server::DeviceService;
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
use super::{Aggregation, DevEuiArgs};
use crate::api::auth::validator::RequestValidator;
use crate::api::device::Device;
use crate::api::internal::Internal;
use crate::config;

#[derive(Debug, Default, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeviceOrderBy {
    #[default]
    Name,
    DevEui,
    LastSeenAt,
    DeviceProfileName,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListDevicesArgs {
    /// Application ID (UUID).
    pub application_id: String,
    /// Max. number of items to return (capped by the server).
    pub limit: Option<u32>,
    /// Offset in the result-set (for pagination).
    pub offset: Option<u32>,
    /// Search query (matched against the name or DevEUI).
    pub search: Option<String>,
    /// Only return devices having all of these tags (key / value).
    pub tags: Option<HashMap<String, String>>,
    /// Only return devices using this device-profile ID (UUID).
    pub device_profile_id: Option<String>,
    /// Order by. Defaults to NAME.
    pub order_by: Option<DeviceOrderBy>,
    /// Order descending.
    pub order_by_desc: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeviceMetricsArgs {
    /// Device EUI (EUI64, HEX encoded, e.g. "0102030405060708").
    pub dev_eui: String,
    /// Start of the interval (RFC3339). Defaults to 24 hours before end.
    pub start: Option<String>,
    /// End of the interval (RFC3339). Defaults to now.
    pub end: Option<String>,
    /// Aggregation interval. Defaults to HOUR.
    pub aggregation: Option<Aggregation>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DevicesSummaryArgs {
    /// Tenant ID (UUID). When omitted, the summary covers all tenants (admin only).
    pub tenant_id: Option<String>,
}

#[tool_router(router = device_router, vis = "pub(crate)")]
impl ChirpStackMcp {
    #[tool(
        description = "List the devices of an application, with their last-seen time, battery and margin status.",
        annotations(read_only_hint = true)
    )]
    async fn list_devices(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<ListDevicesArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let order_by = match args.order_by.unwrap_or_default() {
            DeviceOrderBy::Name => api::list_devices_request::OrderBy::Name,
            DeviceOrderBy::DevEui => api::list_devices_request::OrderBy::DevEui,
            DeviceOrderBy::LastSeenAt => api::list_devices_request::OrderBy::LastSeenAt,
            DeviceOrderBy::DeviceProfileName => {
                api::list_devices_request::OrderBy::DeviceProfileName
            }
        };

        let req = auth_request(
            &parts,
            api::ListDevicesRequest {
                limit: self.limit(args.limit),
                offset: args.offset.unwrap_or_default(),
                search: args.search.unwrap_or_default(),
                application_id: args.application_id,
                tags: args.tags.unwrap_or_default(),
                device_profile_id: args.device_profile_id.unwrap_or_default(),
                order_by: order_by.into(),
                order_by_desc: args.order_by_desc.unwrap_or_default(),
                ..Default::default()
            },
        )?;
        to_result(Device::new(RequestValidator::new()).list(req).await)
    }

    #[tool(
        description = "Get a device by its DevEUI, including its status (battery, margin), last-seen time, tags and variables.",
        annotations(read_only_hint = true)
    )]
    async fn get_device(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<DevEuiArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::GetDeviceRequest {
                dev_eui: args.dev_eui,
            },
        )?;
        to_result(Device::new(RequestValidator::new()).get(req).await)
    }

    #[tool(
        description = "Get the application metrics of a device, as defined by the measurements of its device-profile (e.g. temperature), over a time interval.",
        annotations(read_only_hint = true)
    )]
    async fn get_device_metrics(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<DeviceMetricsArgs>,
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
            api::GetDeviceMetricsRequest {
                dev_eui: args.dev_eui,
                start: Some(start),
                end: Some(end),
                aggregation: aggregation.into(),
            },
        )?;
        to_result(Device::new(RequestValidator::new()).get_metrics(req).await)
    }

    #[tool(
        description = "Get the link metrics of a device over a time interval: received packets, gateway RSSI and SNR, packets per frequency and data-rate, and errors.",
        annotations(read_only_hint = true)
    )]
    async fn get_device_link_metrics(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<DeviceMetricsArgs>,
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
            api::GetDeviceLinkMetricsRequest {
                dev_eui: args.dev_eui,
                start: Some(start),
                end: Some(end),
                aggregation: aggregation.into(),
            },
        )?;
        to_result(
            Device::new(RequestValidator::new())
                .get_link_metrics(req)
                .await,
        )
    }

    #[tool(
        description = "Get the downlink queue items of a device.",
        annotations(read_only_hint = true)
    )]
    async fn get_device_queue(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<DevEuiArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::GetDeviceQueueItemsRequest {
                dev_eui: args.dev_eui,
                count_only: false,
            },
        )?;
        to_result(Device::new(RequestValidator::new()).get_queue(req).await)
    }

    #[tool(
        description = "Get a summary of the devices of a tenant: active / inactive / never-seen counts and the data-rate distribution.",
        annotations(read_only_hint = true)
    )]
    async fn get_devices_summary(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<DevicesSummaryArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::GetDevicesSummaryRequest {
                tenant_id: args.tenant_id.unwrap_or_default(),
            },
        )?;
        to_result(
            Internal::new(RequestValidator::new(), config::get().api.secret.clone())
                .get_devices_summary(req)
                .await,
        )
    }
}
