use std::str::FromStr;

use axum::{Router, body::Body, routing::get};
use chirpstack_api::{integration, prost::Message};
use http::{Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

use super::*;
use crate::api::auth::claims::AuthClaim;
use crate::storage::{api_key, application, device, device_profile, device_queue, tenant, user};
use crate::{stream, test};
use lrwn::EUI64;

const SECRET: &str = "mcp-test-secret";

struct Fixture {
    tenant_a: tenant::Tenant,
    app_a: application::Application,
    dev_a: device::Device,
    app_b: application::Application,
    dev_b: device::Device,
}

async fn prepare() -> Fixture {
    let mut conf = (*config::get()).clone();
    conf.api.secret = SECRET.into();
    conf.monitoring.per_device_event_log_max_history = 10;
    config::set(conf);

    let tenant_a = tenant::test::create_tenant().await;
    let app_a = application::test::create_application(Some(tenant_a.id.into())).await;
    let dp_a = device_profile::test::create_device_profile(Some(tenant_a.id.into())).await;
    let dev_a = device::test::create_device(
        EUI64::from_str("0101010101010101").unwrap(),
        dp_a.id.into(),
        Some(app_a.id.into()),
    )
    .await;

    let tenant_b = tenant::test::create_tenant().await;
    let app_b = application::test::create_application(Some(tenant_b.id.into())).await;
    let dp_b = device_profile::test::create_device_profile(Some(tenant_b.id.into())).await;
    let dev_b = device::test::create_device(
        EUI64::from_str("0202020202020202").unwrap(),
        dp_b.id.into(),
        Some(app_b.id.into()),
    )
    .await;

    Fixture {
        tenant_a,
        app_a,
        dev_a,
        app_b,
        dev_b,
    }
}

fn mcp_conf(allow_writes: bool, max_list_limit: u32) -> config::ApiMcp {
    config::ApiMcp {
        enabled: true,
        allow_writes,
        max_list_limit,
        ..Default::default()
    }
}

async fn create_key(tenant_id: Option<Uuid>, is_read_only: bool) -> (Uuid, String) {
    let ak = api_key::create(api_key::ApiKey {
        name: "mcp".into(),
        is_admin: tenant_id.is_none(),
        tenant_id: tenant_id.map(|v| v.into()),
        is_read_only,
        ..Default::default()
    })
    .await
    .unwrap();
    let id: Uuid = ak.id.into();
    let token = AuthClaim::new_for_api_key(&id)
        .encode(SECRET.as_bytes())
        .unwrap();
    (id, token)
}

struct HttpResponse {
    status: StatusCode,
    headers: http::HeaderMap,
    body: Value,
}

async fn post(
    router: &Router,
    token: Option<&str>,
    origin: Option<&str>,
    body: Value,
) -> HttpResponse {
    let mut req = Request::builder()
        .method("POST")
        .uri(PATH)
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream");
    if let Some(token) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {}", token));
    }
    if let Some(origin) = origin {
        req = req.header(header::ORIGIN, origin);
    }

    let resp = router
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

    HttpResponse {
        status,
        headers,
        body,
    }
}

/// Calls a tool and returns the JSON-RPC response.
async fn call_tool(router: &Router, token: &str, name: &str, args: Value) -> Value {
    let resp = post(
        router,
        Some(token),
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": name, "arguments": args},
        }),
    )
    .await;
    assert_eq!(StatusCode::OK, resp.status, "{}", resp.body);
    resp.body
}

fn is_tool_error(resp: &Value) -> bool {
    resp["result"]["isError"] == json!(true)
}

fn structured(resp: &Value) -> &Value {
    assert!(!is_tool_error(resp), "unexpected tool error: {}", resp);
    &resp["result"]["structuredContent"]
}

async fn list_tool_names(router: &Router, token: &str) -> Vec<String> {
    let resp = post(
        router,
        Some(token),
        None,
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}}),
    )
    .await;
    assert_eq!(StatusCode::OK, resp.status);
    resp.body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn test_mcp_http_auth() {
    let _guard = test::prepare().await;
    let _f = prepare().await;
    let router = router(&mcp_conf(false, 100));
    let (_, admin_token) = create_key(None, false).await;

    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "1.0"},
        },
    });

    // No credentials: 401 with WWW-Authenticate, as required by the MCP authorization spec.
    let resp = post(&router, None, None, init.clone()).await;
    assert_eq!(StatusCode::UNAUTHORIZED, resp.status);
    assert!(
        resp.headers
            .get(header::WWW_AUTHENTICATE)
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("Bearer")
    );

    // Token signed with another secret.
    let id = Uuid::new_v4();
    let forged = AuthClaim::new_for_api_key(&id)
        .encode(b"other-secret")
        .unwrap();
    let resp = post(&router, Some(&forged), None, init.clone()).await;
    assert_eq!(StatusCode::UNAUTHORIZED, resp.status);

    // Expired user token.
    let mut claim = AuthClaim::new_for_user(&Uuid::new_v4());
    claim.exp =
        Some((chrono::Utc::now() - chrono::Duration::try_hours(1).unwrap()).timestamp() as usize);
    let expired = claim.encode(SECRET.as_bytes()).unwrap();
    let resp = post(&router, Some(&expired), None, init.clone()).await;
    assert_eq!(StatusCode::UNAUTHORIZED, resp.status);

    // Browser origin which is not allowed (DNS rebinding protection).
    let resp = post(
        &router,
        Some(&admin_token),
        Some("https://evil.example"),
        init.clone(),
    )
    .await;
    assert_eq!(StatusCode::FORBIDDEN, resp.status);

    // Valid key.
    let resp = post(&router, Some(&admin_token), None, init.clone()).await;
    assert_eq!(StatusCode::OK, resp.status);
    assert_eq!("chirpstack", resp.body["result"]["serverInfo"]["name"]);
}

#[tokio::test]
async fn test_mcp_merge_into() {
    let web = || Router::new().fallback(get(|| async { "fallback" }));
    let req = || {
        Request::builder()
            .method("POST")
            .uri(PATH)
            .header(header::HOST, "localhost")
            .body(Body::empty())
            .unwrap()
    };

    // Disabled: the route is not mounted, the request falls through.
    let mut conf = mcp_conf(false, 100);
    conf.enabled = false;
    let resp = merge_into(web(), &conf).oneshot(req()).await.unwrap();
    assert_eq!(StatusCode::METHOD_NOT_ALLOWED, resp.status());

    // Enabled: the request is handled (and rejected as unauthenticated).
    conf.enabled = true;
    let resp = merge_into(web(), &conf).oneshot(req()).await.unwrap();
    assert_eq!(StatusCode::UNAUTHORIZED, resp.status());
}

#[tokio::test]
async fn test_mcp_write_gating() {
    let _guard = test::prepare().await;
    let f = prepare().await;
    let (_, token) = create_key(Some(f.tenant_a.id.into()), false).await;
    let enqueue_args =
        json!({"dev_eui": f.dev_a.dev_eui.to_string(), "f_port": 10, "data_hex": "0102"});

    // Writes disabled: the write tools are neither listed nor callable.
    let router = router(&mcp_conf(false, 100));
    let names = list_tool_names(&router, &token).await;
    assert!(names.contains(&"get_device".to_string()));
    assert!(!names.contains(&"enqueue_device_downlink".to_string()));
    assert!(!names.contains(&"flush_device_queue".to_string()));

    let resp = call_tool(
        &router,
        &token,
        "enqueue_device_downlink",
        enqueue_args.clone(),
    )
    .await;
    assert!(
        resp["error"].is_object() || is_tool_error(&resp),
        "{}",
        resp
    );
    assert!(
        device_queue::get_for_dev_eui(&f.dev_a.dev_eui)
            .await
            .unwrap()
            .is_empty()
    );

    // Writes enabled.
    let router = super::router(&mcp_conf(true, 100));
    let names = list_tool_names(&router, &token).await;
    assert!(names.contains(&"enqueue_device_downlink".to_string()));
    assert!(names.contains(&"flush_device_queue".to_string()));

    let resp = call_tool(
        &router,
        &token,
        "enqueue_device_downlink",
        enqueue_args.clone(),
    )
    .await;
    assert!(structured(&resp)["id"].is_string());
    let queue = device_queue::get_for_dev_eui(&f.dev_a.dev_eui)
        .await
        .unwrap();
    assert_eq!(1, queue.len());
    assert_eq!(vec![1, 2], queue[0].data);
    assert_eq!(10, queue[0].f_port);

    // Exactly one payload must be given.
    let resp = call_tool(
        &router,
        &token,
        "enqueue_device_downlink",
        json!({"dev_eui": f.dev_a.dev_eui.to_string(), "f_port": 10, "data_hex": "01", "data_base64": "AQ=="}),
    )
    .await;
    assert!(is_tool_error(&resp));

    // A device of another tenant.
    let resp = call_tool(
        &router,
        &token,
        "enqueue_device_downlink",
        json!({"dev_eui": f.dev_b.dev_eui.to_string(), "f_port": 10, "data_hex": "01"}),
    )
    .await;
    assert!(is_tool_error(&resp));
    assert!(
        device_queue::get_for_dev_eui(&f.dev_b.dev_eui)
            .await
            .unwrap()
            .is_empty()
    );

    // A read-only key of the same tenant.
    let (_, ro_token) = create_key(Some(f.tenant_a.id.into()), true).await;
    let resp = call_tool(
        &router,
        &ro_token,
        "enqueue_device_downlink",
        enqueue_args.clone(),
    )
    .await;
    assert!(is_tool_error(&resp));
    let resp = call_tool(
        &router,
        &ro_token,
        "flush_device_queue",
        json!({"dev_eui": f.dev_a.dev_eui.to_string()}),
    )
    .await;
    assert!(is_tool_error(&resp));
    assert_eq!(
        1,
        device_queue::get_for_dev_eui(&f.dev_a.dev_eui)
            .await
            .unwrap()
            .len()
    );

    // Flush.
    let resp = call_tool(
        &router,
        &token,
        "flush_device_queue",
        json!({"dev_eui": f.dev_a.dev_eui.to_string()}),
    )
    .await;
    structured(&resp);
    assert!(
        device_queue::get_for_dev_eui(&f.dev_a.dev_eui)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn test_mcp_permissions() {
    let _guard = test::prepare().await;
    let f = prepare().await;
    let router = router(&mcp_conf(false, 100));
    let (key_id, token) = create_key(Some(f.tenant_a.id.into()), false).await;

    // Own device.
    let resp = call_tool(
        &router,
        &token,
        "get_device",
        json!({"dev_eui": f.dev_a.dev_eui.to_string()}),
    )
    .await;
    assert_eq!("0101010101010101", structured(&resp)["device"]["dev_eui"]);

    // Device of another tenant.
    let resp = call_tool(
        &router,
        &token,
        "get_device",
        json!({"dev_eui": f.dev_b.dev_eui.to_string()}),
    )
    .await;
    assert!(is_tool_error(&resp));
    assert!(
        resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("permission denied")
    );

    // Devices of an own and another tenant's application.
    let resp = call_tool(
        &router,
        &token,
        "list_devices",
        json!({"application_id": f.app_a.id.to_string()}),
    )
    .await;
    assert_eq!("1", structured(&resp)["total_count"].to_string());
    let resp = call_tool(
        &router,
        &token,
        "list_devices",
        json!({"application_id": f.app_b.id.to_string()}),
    )
    .await;
    assert!(is_tool_error(&resp));

    // Recent events of an own and another tenant's device.
    let up = integration::UplinkEvent {
        f_port: 1,
        ..Default::default()
    };
    stream::event::log_event_for_device("up", &f.dev_a.dev_eui.to_string(), &up.encode_to_vec())
        .await
        .unwrap();
    let resp = call_tool(
        &router,
        &token,
        "get_recent_device_events",
        json!({"dev_eui": f.dev_a.dev_eui.to_string(), "wait_seconds": 1}),
    )
    .await;
    let items = structured(&resp)["items"].as_array().unwrap();
    assert_eq!(1, items.len());
    assert_eq!("up", items[0]["type"]);
    assert_eq!(1, items[0]["body"]["fPort"]);
    let resp = call_tool(
        &router,
        &token,
        "get_recent_device_events",
        json!({"dev_eui": f.dev_b.dev_eui.to_string(), "wait_seconds": 1}),
    )
    .await;
    assert!(is_tool_error(&resp));

    // Link metrics (default time range).
    let resp = call_tool(
        &router,
        &token,
        "get_device_link_metrics",
        json!({"dev_eui": f.dev_a.dev_eui.to_string()}),
    )
    .await;
    assert!(structured(&resp)["rx_packets"].is_object());

    // Tenants can only be listed with an admin key.
    let resp = call_tool(&router, &token, "list_tenants", json!({})).await;
    assert!(is_tool_error(&resp));

    // A deleted API key is denied, although its token is still validly signed.
    api_key::delete(&key_id).await.unwrap();
    let resp = call_tool(
        &router,
        &token,
        "get_device",
        json!({"dev_eui": f.dev_a.dev_eui.to_string()}),
    )
    .await;
    assert!(is_tool_error(&resp));
}

#[tokio::test]
async fn test_mcp_user_permissions() {
    let _guard = test::prepare().await;
    let f = prepare().await;
    let router = router(&mcp_conf(false, 100));

    // A non-admin user, admin of tenant A only.
    let u = user::create(user::User {
        is_active: true,
        email: "user@example.com".into(),
        ..Default::default()
    })
    .await
    .unwrap();
    tenant::add_user(
        tenant::TenantUser {
            tenant_id: f.tenant_a.id,
            user_id: u.id,
            is_admin: true,
            ..Default::default()
        },
        &[],
        &[],
    )
    .await
    .unwrap();
    let token = AuthClaim::new_for_user(&u.id.into())
        .encode(SECRET.as_bytes())
        .unwrap();

    // Only tenant A is listed (the user filter of the API is applied).
    let resp = call_tool(&router, &token, "list_tenants", json!({})).await;
    let res = structured(&resp);
    assert_eq!("1", res["total_count"].to_string());
    assert_eq!(f.tenant_a.id.to_string(), res["result"][0]["id"]);

    let resp = call_tool(
        &router,
        &token,
        "get_application",
        json!({"id": f.app_a.id.to_string()}),
    )
    .await;
    assert_eq!(
        f.app_a.id.to_string(),
        structured(&resp)["application"]["id"]
    );
    let resp = call_tool(
        &router,
        &token,
        "get_application",
        json!({"id": f.app_b.id.to_string()}),
    )
    .await;
    assert!(is_tool_error(&resp));
}

#[tokio::test]
async fn test_mcp_list_limit() {
    let _guard = test::prepare().await;
    let f = prepare().await;
    let router = router(&mcp_conf(false, 2));
    let (_, token) = create_key(Some(f.tenant_a.id.into()), false).await;

    for eui in ["0303030303030303", "0404040404040404"] {
        device::test::create_device(
            EUI64::from_str(eui).unwrap(),
            f.dev_a.device_profile_id.into(),
            Some(f.app_a.id.into()),
        )
        .await;
    }

    let resp = call_tool(
        &router,
        &token,
        "list_devices",
        json!({"application_id": f.app_a.id.to_string(), "limit": 10000}),
    )
    .await;
    let res = structured(&resp);
    assert_eq!("3", res["total_count"].to_string());
    assert_eq!(2, res["result"].as_array().unwrap().len());
}
