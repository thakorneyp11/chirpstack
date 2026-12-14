use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use chirpstack_api::api;
use chirpstack_api::api::device_service_server::DeviceService;
use http::request::Parts;
use rmcp::{
    ErrorData,
    handler::server::{tool::Extension, wrapper::Parameters},
    model::CallToolResult,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::Deserialize;

use super::super::server::{ChirpStackMcp, auth_request, error_result, json_to_proto, to_result};
use super::DevEuiArgs;
use crate::api::auth::validator::RequestValidator;
use crate::api::device::Device;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EnqueueArgs {
    /// Device EUI (EUI64, HEX encoded, e.g. "0102030405060708").
    pub dev_eui: String,
    /// FPort (1 - 223).
    pub f_port: u32,
    /// Request a confirmed downlink.
    pub confirmed: Option<bool>,
    /// Payload, HEX encoded. Provide exactly one of data_hex, data_base64 or object.
    pub data_hex: Option<String>,
    /// Payload, Base64 encoded. Provide exactly one of data_hex, data_base64 or object.
    pub data_base64: Option<String>,
    /// Payload as JSON object, encoded by the payload codec of the device-profile. Provide
    /// exactly one of data_hex, data_base64 or object.
    pub object: Option<serde_json::Map<String, serde_json::Value>>,
}

#[tool_router(router = write_router, vis = "pub(crate)")]
impl ChirpStackMcp {
    #[tool(
        description = "Enqueue a downlink payload for a device. The downlink is sent at the next opportunity (e.g. after the next uplink of a Class A device).",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false
        )
    )]
    async fn enqueue_device_downlink(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<EnqueueArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        if !(1..=223).contains(&args.f_port) {
            return Ok(error_result("f_port must be between 1 and 223"));
        }

        let (data, object) = match (args.data_hex, args.data_base64, args.object) {
            (Some(v), None, None) => match hex::decode(v) {
                Ok(v) => (v, None),
                Err(e) => return Ok(error_result(format!("invalid data_hex: {}", e))),
            },
            (None, Some(v), None) => match BASE64.decode(v) {
                Ok(v) => (v, None),
                Err(e) => return Ok(error_result(format!("invalid data_base64: {}", e))),
            },
            (None, None, Some(v)) => {
                match json_to_proto::<prost_types::Struct>(serde_json::Value::Object(v)) {
                    Ok(v) => (vec![], Some(v)),
                    Err(e) => return Ok(error_result(format!("invalid object: {}", e))),
                }
            }
            _ => {
                return Ok(error_result(
                    "provide exactly one of data_hex, data_base64 or object",
                ));
            }
        };

        let req = auth_request(
            &parts,
            api::EnqueueDeviceQueueItemRequest {
                queue_item: Some(api::DeviceQueueItem {
                    dev_eui: args.dev_eui,
                    confirmed: args.confirmed.unwrap_or_default(),
                    f_port: args.f_port,
                    data,
                    object,
                    ..Default::default()
                }),
                flush_queue: false,
            },
        )?;
        to_result(Device::new(RequestValidator::new()).enqueue(req).await)
    }

    #[tool(
        description = "Flush (delete) all the downlink queue items of a device.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn flush_device_queue(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(args): Parameters<DevEuiArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = auth_request(
            &parts,
            api::FlushDeviceQueueRequest {
                dev_eui: args.dev_eui,
            },
        )?;
        to_result(Device::new(RequestValidator::new()).flush_queue(req).await)
    }
}
