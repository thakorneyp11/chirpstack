use std::collections::VecDeque;

use chirpstack_api::api;
use chirpstack_api::api::internal_service_server::InternalService;
use chirpstack_api::tonic::{Response, Status};
use futures::{Stream, StreamExt};
use http::request::Parts;
use rmcp::{
    ErrorData,
    handler::server::{tool::Extension, wrapper::Parameters},
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;
use tokio::time::{Duration, Instant, timeout_at};

use super::super::server::{ChirpStackMcp, auth_request, json_result, status_result};
use crate::api::auth::validator::RequestValidator;
use crate::api::internal::Internal;
use crate::config;

const DEFAULT_WAIT: u64 = 2;
const MAX_WAIT: u64 = 30;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeviceLogArgs {
    /// Device EUI (EUI64, HEX encoded, e.g. "0102030405060708").
    pub dev_eui: String,
    /// Max. number of (most recent) items to return.
    pub limit: Option<u32>,
    /// Seconds to collect items for (default 2, max 30). The stored history is returned
    /// immediately; a longer wait also captures new items as they arrive.
    pub wait_seconds: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GatewayLogArgs {
    /// Gateway ID (EUI64, HEX encoded, e.g. "0102030405060708").
    pub gateway_id: String,
    /// Max. number of (most recent) items to return.
    pub limit: Option<u32>,
    /// Seconds to collect items for (default 2, max 30). The stored history is returned
    /// immediately; a longer wait also captures new items as they arrive.
    pub wait_seconds: Option<u64>,
}

#[tool_router(router = stream_router, vis = "pub(crate)")]
impl ChirpStackMcp {
    #[tool(
        description = "Get the recent events of a device (uplinks with decoded payloads, joins, acks, txacks, status, location and log events), oldest first. Only the recent history kept by the server is available.",
        annotations(read_only_hint = true)
    )]
    async fn get_recent_device_events(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<DeviceLogArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::StreamDeviceEventsRequest {
                dev_eui: args.dev_eui,
            },
        )?;
        let res = internal().stream_device_events(req).await;
        collect(res, self.limit(args.limit), args.wait_seconds).await
    }

    #[tool(
        description = "Get the recent LoRaWAN frames (uplink and downlink, with PHYPayload and radio metadata) of a device, oldest first. Only the recent history kept by the server is available.",
        annotations(read_only_hint = true)
    )]
    async fn get_recent_device_frames(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<DeviceLogArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::StreamDeviceFramesRequest {
                dev_eui: args.dev_eui,
            },
        )?;
        let res = internal().stream_device_frames(req).await;
        collect(res, self.limit(args.limit), args.wait_seconds).await
    }

    #[tool(
        description = "Get the recent LoRaWAN frames (uplink and downlink) received or sent by a gateway, oldest first. Only the recent history kept by the server is available.",
        annotations(read_only_hint = true)
    )]
    async fn get_recent_gateway_frames(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<GatewayLogArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::StreamGatewayFramesRequest {
                gateway_id: args.gateway_id,
            },
        )?;
        let res = internal().stream_gateway_frames(req).await;
        collect(res, self.limit(args.limit), args.wait_seconds).await
    }
}

fn internal() -> Internal {
    Internal::new(RequestValidator::new(), config::get().api.secret.clone())
}

/// Collects the items of a log stream for the given wait period, keeping the most recent
/// `limit` items. The stream (and its Redis reader) stops when it is dropped.
async fn collect<S>(
    res: Result<Response<S>, Status>,
    limit: u32,
    wait_seconds: Option<u64>,
) -> Result<CallToolResult, ErrorData>
where
    S: Stream<Item = Result<api::LogItem, Status>> + Unpin,
{
    let mut stream = match res {
        Ok(v) => v.into_inner(),
        Err(e) => return Ok(status_result(&e)),
    };

    let wait = wait_seconds.unwrap_or(DEFAULT_WAIT).clamp(1, MAX_WAIT);
    let deadline = Instant::now() + Duration::from_secs(wait);
    let limit = limit as usize;
    let mut items: VecDeque<api::LogItem> = VecDeque::with_capacity(limit);

    loop {
        match timeout_at(deadline, stream.next()).await {
            Ok(Some(Ok(item))) => {
                if items.len() == limit {
                    items.pop_front();
                }
                items.push_back(item);
            }
            Ok(Some(Err(e))) => return Ok(status_result(&e)),
            // Stream ended or wait period elapsed.
            Ok(None) | Err(_) => break,
        }
    }

    let items: Vec<serde_json::Value> = items.into_iter().map(log_item_json).collect();
    Ok(json_result(serde_json::json!({ "items": items })))
}

/// Returns the LogItem as JSON, with its body (a JSON string) inlined as JSON.
fn log_item_json(item: api::LogItem) -> serde_json::Value {
    let body = serde_json::from_str::<serde_json::Value>(&item.body)
        .unwrap_or_else(|_| serde_json::Value::String(item.body.clone()));

    serde_json::json!({
        "id": item.id,
        "time": item.time.map(|t| {
            chrono::DateTime::from_timestamp(t.seconds, t.nanos as u32)
                .map(|t| t.to_rfc3339())
                .unwrap_or_default()
        }),
        "type": item.description,
        "properties": item.properties,
        "body": body,
    })
}
