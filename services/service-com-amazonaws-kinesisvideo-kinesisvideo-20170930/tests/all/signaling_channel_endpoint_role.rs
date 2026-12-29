// SPDX-License-Identifier: CC0-1.0

//! What `GetSignalingChannelEndpoint` resolves an endpoint FROM: the `Role` the request
//! names, beside its `Protocols`.
//!
//! RULE under test: the endpoint announced for a `ChannelProtocol` is the address this
//! emulator serves that protocol's signaling plane to the `Role` the request names. The
//! channels' WebSocket plane is a socket this process owns, and it is served at one address
//! per role — "a MASTER role results in this API generating an endpoint that a client can
//! use to communicate with any of the viewers on the channel. A VIEWER role results in this
//! API generating an endpoint that a client can use to communicate only with a MASTER"
//! (`smithy_query(query="doc", shape="GetSignalingChannelEndpoint")`) — so the two roles are
//! answered different `WSS` addresses, each of them a socket this process accepts
//! connections on and each stable for its role. The `HTTPS` and `WEBRTC` planes are served
//! at this process's one front door, which answers either role's calls (each of which names
//! its own client and channel in its body), so both roles are answered that one address.
//!
//! The rows span what the rule generalises over: both values of the modeled `ChannelRole`
//! enum, every value of the modeled `ChannelProtocol` enum — singly and together — and more
//! than one channel, since the plane's address is per role rather than per channel.

use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

/// The base URL this process is SERVED at: the address every endpoint this service
/// announces for a client to dial has to name.
const SERVED_BASE: &str = "https://127.0.0.1:9297";

/// That base's `host:port`, the authority an announced front-door endpoint carries under
/// the scheme its `ChannelProtocol` names.
const SERVED_AUTHORITY: &str = "127.0.0.1:9297";

/// The region every case of this suite signs for, and so the region its records belong to.
const CASE_REGION: &str = "us-east-1";

/// How often a case looks again for a record to reach `ACTIVE`.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long a case keeps looking before it calls the store hung. Generous on purpose: the
/// activation span is not what these cases assert, only that it settles.
const ACTIVATION_DEADLINE: Duration = Duration::from_secs(60);

/// A router carrying only this service, over its own engine, with request authentication
/// off so a case can send an unsigned-but-scoped request, SERVED at [`SERVED_BASE`] — so a
/// case that reads an announced endpoint has a served address to compare it with.
fn harness() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.set_url_base(
        EndpointUrl::parse(SERVED_BASE).unwrap_or_else(|| panic!("{SERVED_BASE} must parse")),
    );
    router.register_service(kvs::EmulatedService::new(engine));
    router
}

/// POST one restJson1 call to `path`, addressed at the host AWS publishes this service at
/// in the region the case signs for — which this process does not answer on, so it is not
/// an address this service may announce back.
async fn call(
    router: &MultiServiceRouter,
    path: &str,
    body: serde_json::Value,
) -> (u16, serde_json::Value) {
    let host = format!("kinesisvideo.{CASE_REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        // The SigV4 credential scope routes the request and names its region; the
        // signature itself is not checked here.
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{CASE_REGION}/kinesisvideo/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, parsed)
}

/// Create a signaling channel and return its `ChannelARN`.
async fn create_channel(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "/createSignalingChannel",
        serde_json::json!({ "ChannelName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateSignalingChannel expected HTTP 200, got {status} with {body:?}"
    );
    body.get("ChannelARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {name:?}: CreateSignalingChannel returned no ChannelARN: {body:?}")
        })
        .to_string()
}

/// Create a stream that retains data — WebRTC ingestion is recorded only into a retaining
/// stream — and return its `StreamARN`.
async fn create_retaining_stream(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "/createStream",
        serde_json::json!({ "StreamName": name, "DataRetentionInHours": 24 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateStream expected HTTP 200, got {status} with {body:?}"
    );
    body.get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: CreateStream returned no StreamARN: {body:?}"))
        .to_string()
}

/// Look at a describe call until the record it reads reports `ACTIVE`, the one status an
/// endpoint read and a mapping write are served in.
///
/// The CONDITION is what a case waits on, never a stretch of the clock, so a loaded host
/// only takes longer; the deadline is a hung-store bound, not a timing assertion.
async fn poll_until_active(
    router: &MultiServiceRouter,
    path: &str,
    request: serde_json::Value,
    pointer: &str,
) {
    let deadline = std::time::Instant::now() + ACTIVATION_DEADLINE;
    loop {
        let (_, body) = call(router, path, request.clone()).await;
        let reported = body
            .pointer(pointer)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        if reported == "ACTIVE" {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {request:?}: the record never reached ACTIVE: last status {reported:?} in \
             {body:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Configure `channel_arn` for ingestion into `stream_arn`, which is what makes the
/// `WEBRTC` protocol's media-server endpoint available on that channel.
async fn enable_media_storage(router: &MultiServiceRouter, channel_arn: &str, stream_arn: &str) {
    let (status, body) = call(
        router,
        "/updateMediaStorageConfiguration",
        serde_json::json!({
            "ChannelARN": channel_arn,
            "MediaStorageConfiguration": { "Status": "ENABLED", "StreamARN": stream_arn },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {channel_arn:?}: UpdateMediaStorageConfiguration expected HTTP 200, got {status} \
         with {body:?}"
    );
}

/// The announced endpoints of one request, as a `(Protocol, ResourceEndpoint)` list in the
/// order the answer carries them.
async fn announced_endpoints(
    router: &MultiServiceRouter,
    case: &str,
    channel_arn: &str,
    protocols: &[&str],
    role: &str,
) -> Vec<(String, String)> {
    let (status, body) = call(
        router,
        "/getSignalingChannelEndpoint",
        serde_json::json!({
            "ChannelARN": channel_arn,
            "SingleMasterChannelEndpointConfiguration": {
                "Protocols": protocols,
                "Role": role,
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetSignalingChannelEndpoint expected HTTP 200, got {status} with \
         {body:?}"
    );
    body.get("ResourceEndpointList")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no ResourceEndpointList in {body:?}"))
        .iter()
        .map(|entry| {
            let protocol = entry
                .get("Protocol")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: an entry names no Protocol: {entry:?}"))
                .to_string();
            let endpoint = entry
                .get("ResourceEndpoint")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an entry carries no ResourceEndpoint: {entry:?}")
                })
                .to_string();
            (protocol, endpoint)
        })
        .collect()
}

/// The `host:port` of a `scheme://host:port` endpoint.
fn authority_of(case: &str, endpoint: &str, scheme: &str) -> String {
    endpoint
        .strip_prefix(&format!("{scheme}://"))
        .unwrap_or_else(|| panic!("case {case:?}: expected a {scheme}:// URL, got {endpoint:?}"))
        .to_string()
}

/// One row of the endpoint table: the channel it addresses, the protocols it asks for and
/// the role it names.
struct Row {
    case: &'static str,
    /// Which of the two channels the case addresses, by index.
    channel: usize,
    protocols: &'static [&'static str],
    role: &'static str,
}

/// The rows differ along the role, the protocol set — each modeled protocol singly, pairs,
/// and all three at once — and which channel they address.
const ROWS: &[Row] = &[
    Row {
        case: "the websocket endpoint for the master",
        channel: 0,
        protocols: &["WSS"],
        role: "MASTER",
    },
    Row {
        case: "the websocket endpoint for a viewer",
        channel: 0,
        protocols: &["WSS"],
        role: "VIEWER",
    },
    Row {
        case: "both signaling protocols for the master",
        channel: 0,
        protocols: &["WSS", "HTTPS"],
        role: "MASTER",
    },
    Row {
        case: "both signaling protocols for a viewer, named in the other order",
        channel: 0,
        protocols: &["HTTPS", "WSS"],
        role: "VIEWER",
    },
    Row {
        case: "every protocol for the master, on a channel configured for ingestion",
        channel: 0,
        protocols: &["WEBRTC", "HTTPS", "WSS"],
        role: "MASTER",
    },
    Row {
        case: "the ingestion and websocket protocols for a viewer",
        channel: 0,
        protocols: &["WEBRTC", "WSS"],
        role: "VIEWER",
    },
    Row {
        case: "the master's websocket endpoint on another channel",
        channel: 1,
        protocols: &["WSS"],
        role: "MASTER",
    },
    Row {
        case: "a viewer's websocket endpoint on another channel",
        channel: 1,
        protocols: &["WSS", "HTTPS"],
        role: "VIEWER",
    },
];

#[tokio::test]
async fn the_endpoint_announced_for_a_protocol_is_the_one_for_the_requested_role() {
    // The table below must cover every value of both modeled enums, so a value added to
    // the model shows up here rather than silently.
    let roles: std::collections::BTreeSet<&str> = ROWS.iter().map(|row| row.role).collect();
    assert_eq!(
        roles,
        kvs::ops::types::CHANNEL_ROLE_VALUES
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<&str>>(),
        "the rows must cover every modeled ChannelRole, got {roles:?}"
    );
    let protocols: std::collections::BTreeSet<&str> = ROWS
        .iter()
        .flat_map(|row| row.protocols.iter().copied())
        .collect();
    assert_eq!(
        protocols,
        kvs::ops::types::CHANNEL_PROTOCOL_VALUES
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<&str>>(),
        "the rows must cover every modeled ChannelProtocol, got {protocols:?}"
    );

    let router = harness();
    let mut channels: Vec<String> = Vec::new();
    for (index, name) in ["endpoint-role-a", "endpoint-role-b"].into_iter().enumerate() {
        let arn = create_channel(&router, name).await;
        poll_until_active(
            &router,
            "/describeSignalingChannel",
            serde_json::json!({ "ChannelName": name }),
            "/ChannelInfo/ChannelStatus",
        )
        .await;
        // `WEBRTC` is announced only on a channel configured for ingestion, which is a
        // mapping into a stream that retains data.
        let stream = format!("endpoint-role-stream-{index}");
        let stream_arn = create_retaining_stream(&router, &stream).await;
        poll_until_active(
            &router,
            "/describeStream",
            serde_json::json!({ "StreamName": stream }),
            "/StreamInfo/Status",
        )
        .await;
        enable_media_storage(&router, &arn, &stream_arn).await;
        channels.push(arn);
    }

    // What each (role, protocol) was announced, gathered over the whole table: the same
    // pair must resolve to the same address every time it is asked for, and the `WSS` pair
    // of one role to an address of its own.
    let mut announced: std::collections::BTreeMap<(&str, String), String> =
        std::collections::BTreeMap::new();

    for row in ROWS {
        let case = row.case;
        let channel_arn = &channels[row.channel];
        let entries =
            announced_endpoints(&router, case, channel_arn, row.protocols, row.role).await;
        let reported: std::collections::BTreeSet<&str> =
            entries.iter().map(|(protocol, _)| protocol.as_str()).collect();
        let asked: std::collections::BTreeSet<&str> = row.protocols.iter().copied().collect();
        assert_eq!(
            reported, asked,
            "case {case:?}: expected one endpoint per protocol asked for {asked:?}, got \
             {entries:?}"
        );

        for (protocol, endpoint) in entries {
            let scheme = if protocol == "WSS" { "wss" } else { "https" };
            let authority = authority_of(case, &endpoint, scheme);
            if protocol == "WSS" {
                // The signaling plane is a socket this process owns: a loopback address
                // with the port it landed on.
                let (host, port) = authority.rsplit_once(':').unwrap_or_else(|| {
                    panic!("case {case:?}: expected a host:port, got {authority:?}")
                });
                assert_eq!(
                    host, "127.0.0.1",
                    "case {case:?}: the websocket endpoint must name an interface this \
                     emulator binds, got {endpoint:?}"
                );
                assert!(
                    port.parse::<u16>().is_ok_and(|port| port > 0),
                    "case {case:?}: the websocket endpoint must name the port it is served \
                     on, got {endpoint:?}"
                );
            } else {
                // The front door, which answers either role's calls on these two planes.
                assert_eq!(
                    authority, SERVED_AUTHORITY,
                    "case {case:?}: the {protocol} endpoint must address this emulator, got \
                     {endpoint:?}"
                );
            }

            let key = (row.role, protocol.clone());
            if let Some(first) = announced.get(&key) {
                assert_eq!(
                    first, &endpoint,
                    "case {case:?}: {protocol} for {} must resolve to the same address every \
                     time, got {endpoint:?} after {first:?}",
                    row.role
                );
            } else {
                announced.insert(key, endpoint);
            }
        }
    }

    // The ROLE is what the websocket address is resolved for: the two sides of a channel
    // are answered addresses of their own, and each of them is a socket this process
    // accepts a connection on — the client takes the value it was handed and dials it.
    let master_wss = announced
        .get(&("MASTER", "WSS".to_string()))
        .expect("the table asks for the master's WSS endpoint")
        .clone();
    let viewer_wss = announced
        .get(&("VIEWER", "WSS".to_string()))
        .expect("the table asks for a viewer's WSS endpoint")
        .clone();
    assert_ne!(
        master_wss, viewer_wss,
        "the WSS endpoint announced for MASTER must not be the one announced for VIEWER, got \
         {master_wss:?} for both"
    );
    for (role, endpoint) in [("MASTER", &master_wss), ("VIEWER", &viewer_wss)] {
        let authority = authority_of(role, endpoint, "wss");
        // The one dial of this test target, which names the loopback arms it may reach
        // (`crate::stream_data_endpoint::dial_authority`), rather than a second copy here.
        drop(crate::stream_data_endpoint::dial_authority(role, &authority).await);
    }

    // Both roles reach these two planes at the one address this process answers modeled
    // requests at, so each is announced the same value: a role-specific variant of the
    // front door would be an address nothing here answers on.
    for protocol in ["HTTPS", "WEBRTC"] {
        let master = announced.get(&("MASTER", protocol.to_string()));
        let viewer = announced.get(&("VIEWER", protocol.to_string()));
        assert_eq!(
            master, viewer,
            "case {protocol:?}: the front door answers either role, so both must be \
             announced the same address, got {master:?} and {viewer:?}"
        );
    }
}
