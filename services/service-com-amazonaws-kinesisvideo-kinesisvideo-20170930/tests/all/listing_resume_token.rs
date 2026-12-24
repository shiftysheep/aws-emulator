// SPDX-License-Identifier: CC0-1.0

//! The ONE truncation rule every paginated listing of this service answers under.
//!
//! `state::PageTokenCodec::page` is the crate's statement of that rule — "a `NextToken`
//! only while the matched sequence still has an item left over, carrying the key of the
//! LAST item the page reported" — and all four listings take their page and their token
//! with it: `ListStreams`, `ListSignalingChannels`, `ListEdgeAgentConfigurations` and the
//! mapped-resource listing `DescribeMappedResourceConfiguration`.
//!
//! This suite walks each of those listings page by page over the same table of bounds, so
//! a listing minting its token from a second copy of the rule — a different leftover test
//! or a different resume key — would either repeat a record, skip one, or never stop.
//!
//! Its router, call and record-creation helpers are its own, as every suite of this test
//! target keeps its own: the nearest variants are `pub`-less locals of
//! `tests/all/listing_page_bound.rs`, and widening their visibility would edit an existing
//! suite, which this change deliberately does not do.

use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::MultiServiceRouter;

/// The emulator endpoint every case addresses.
const ENDPOINT_HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// The `Content-Type` `restJson1` answers with, success or failure.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The terminal `Status`/`ChannelStatus` a record reaches, from
/// `smithy_query(query="shape", shape="Status")` / `ChannelStatus`.
const ACTIVE: &str = "ACTIVE";

/// How often [`poll_until_active`] looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long [`poll_until_active`] keeps looking before it gives up. Generous on purpose:
/// it is not a span under test, only a bound a hung store trips.
const ACTIVATION_DEADLINE: Duration = Duration::from_secs(60);

/// The device the edge-agent listing is addressed by, as `HubDeviceArn`'s modeled pattern
/// spells an IoT thing.
const HUB_DEVICE_ARN: &str = "arn:aws:iot:us-east-1:000000000000:thing/resume-token-hub";

/// A router carrying only this service, over a store of its own, so the records one
/// section creates are the whole of what the listing under test reports.
fn harness() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(kvs::EmulatedService::new(engine));
    router
}

/// One answer from the router: HTTP status and the parsed JSON body.
struct Answer {
    status: u16,
    body: serde_json::Value,
}

/// POST one restJson1 call to `path`.
async fn call(router: &MultiServiceRouter, path: &str, body: serde_json::Value) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{ENDPOINT_HOST}{path}"))
        .header("host", ENDPOINT_HOST)
        .header("content-type", JSON_CONTENT_TYPE)
        // The SigV4 credential scope is what routes the request to this service and names
        // its region; the signature itself is not checked here.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    Answer { status, body }
}

/// Create a stream that retains data (which an edge-configuration submission requires).
async fn create_stream(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "/createStream",
        serde_json::json!({ "StreamName": name, "DataRetentionInHours": 24 }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: CreateStream failed with {:?}",
        answer.body
    );
    answer
        .body
        .get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: CreateStream returned no StreamARN"))
        .to_string()
}

/// Create a signaling channel named `name` and return its `ChannelARN`.
async fn create_channel(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "/createSignalingChannel",
        serde_json::json!({ "ChannelName": name }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: CreateSignalingChannel failed with {:?}",
        answer.body
    );
    answer
        .body
        .get("ChannelARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: CreateSignalingChannel returned no ChannelARN"))
        .to_string()
}

/// Look at `path` until the record `request` names reports [`ACTIVE`] under `envelope`.
///
/// The CONDITION is what a case waits on, not a stretch of the clock, so a loaded host
/// only takes longer rather than failing; the deadline is a hung-store bound, not a timing
/// assertion.
async fn poll_until_active(
    router: &MultiServiceRouter,
    path: &str,
    envelope: &str,
    status_member: &str,
    request: serde_json::Value,
) {
    let deadline = std::time::Instant::now() + ACTIVATION_DEADLINE;
    loop {
        let answer = call(router, path, request.clone()).await;
        let status = answer
            .body
            .get(envelope)
            .and_then(|info| info.get(status_member))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status == ACTIVE {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {request:?}: never reached {ACTIVE}: last status {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One paginated listing, as a case walks it.
struct Listing {
    /// How the case names this listing.
    case: &'static str,
    /// The operation's HTTP path.
    path: &'static str,
    /// The output member carrying the page.
    items: &'static str,
    /// The item member this listing's tokens carry as the resume key.
    key: &'static str,
    /// Every other member the request has to carry (the hub device, the stream).
    required: serde_json::Value,
    /// Every key the listing reports, in the order it reports them.
    expected: Vec<String>,
}

/// Walk `listing` one page at a time under `max_results`, following each `NextToken`, and
/// return every key it reported in order.
///
/// Each page is checked as it comes: HTTP 200, a token present exactly while the walk has
/// not yet reached the end of the stored set, and a token that satisfies `NextToken`'s
/// modeled `@pattern` (`^[a-zA-Z0-9+/=]*$`).
async fn walk_pages(
    router: &MultiServiceRouter,
    listing: &Listing,
    max_results: Option<i64>,
) -> Vec<String> {
    let case = listing.case;
    let mut seen: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    // One page per stored record is the most any bound of at least one can need; a listing
    // that never stops trips this rather than hanging the suite.
    let page_budget = listing.expected.len() + 1;

    for page_number in 0..=page_budget {
        let mut request = listing.required.clone();
        let object = request
            .as_object_mut()
            .expect("a listing's required members are a JSON object");
        if let Some(bound) = max_results {
            object.insert("MaxResults".to_string(), serde_json::json!(bound));
        }
        if let Some(token) = next_token.clone() {
            object.insert("NextToken".to_string(), serde_json::json!(token));
        }

        let answer = call(router, listing.path, request.clone()).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?} (MaxResults {max_results:?}, page {page_number}): expected HTTP 200, \
             got {} {:?}",
            answer.status, answer.body
        );

        let page: Vec<String> = answer
            .body
            .get(listing.items)
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?} (MaxResults {max_results:?}, page {page_number}): expected a \
                     {} list, got {:?}",
                    listing.items, answer.body
                )
            })
            .iter()
            .map(|item| {
                item.get(listing.key)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?} (MaxResults {max_results:?}, page {page_number}): an \
                             item carries no {}: {item:?}",
                            listing.key
                        )
                    })
                    .to_string()
            })
            .collect();
        seen.extend(page.iter().cloned());

        let token = answer
            .body
            .get("NextToken")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let left_over = seen.len() < listing.expected.len();
        assert_eq!(
            token.is_some(),
            left_over,
            "case {case:?} (MaxResults {max_results:?}, page {page_number}): with {} of {} \
             records reported, expected a resume token present: {left_over}, got {token:?}",
            seen.len(),
            listing.expected.len()
        );
        if let Some(token) = token.as_deref() {
            assert!(
                token
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '='),
                "case {case:?} (MaxResults {max_results:?}, page {page_number}): a token must \
                 satisfy NextToken's pattern, got {token:?}"
            );
        }

        match token {
            None => return seen,
            Some(token) => next_token = Some(token),
        }
    }

    panic!(
        "case {case:?} (MaxResults {max_results:?}): the listing still offered a resume token \
         after {page_budget} pages, having reported {seen:?}"
    );
}

/// RULE: a paginated listing of this service carries a `NextToken` exactly while the
/// records it matched are not exhausted, and that token resumes it after the LAST record
/// the page reported — so following every token walks each record of the listing exactly
/// once, in the listing's own order, whatever the page bound is.
///
/// The rows differ along which listing is walked (the stream, signaling-channel,
/// edge-agent-configuration and mapped-resource listings, whose resume keys are the
/// reported `StreamName`, `ChannelName`, `StreamName` and mapping `ARN`) and, per listing,
/// along the page bound: one record a page, several a page, and the listing's own
/// documented default, which takes the whole stored set in one page.
#[tokio::test]
async fn following_every_resume_token_walks_each_listing_exactly_once() {
    // The bound a request names, for a listing holding four records: one record a page
    // (the modeled minimum, four pages), two a page (an intermediate bound whose last page
    // exactly exhausts the set), three a page (a bound the stored set does not divide by),
    // and absent — the documented default, which exceeds the stored set, so the one page
    // is the last one.
    const BOUNDS: &[Option<i64>] = &[Some(1), Some(2), Some(3), None];

    // The stream listing: reported in sorted `StreamName` order.
    let router = harness();
    let mut stream_names = ["resume-d", "resume-b", "resume-a", "resume-c"];
    for name in stream_names {
        create_stream(&router, name).await;
    }
    stream_names.sort_unstable();
    let streams = Listing {
        case: "the stream listing",
        path: "/listStreams",
        items: "StreamInfoList",
        key: "StreamName",
        required: serde_json::json!({}),
        expected: stream_names.iter().map(|name| (*name).to_string()).collect(),
    };
    for bound in BOUNDS {
        let walked = walk_pages(&router, &streams, *bound).await;
        assert_eq!(
            walked, streams.expected,
            "case {:?} (MaxResults {bound:?}): expected every record once in order, got {walked:?}",
            streams.case
        );
    }

    // The signaling-channel listing: reported in sorted `ChannelName` order.
    let router = harness();
    let mut channel_names = ["resume-two", "resume-four", "resume-one", "resume-three"];
    for name in channel_names {
        create_channel(&router, name).await;
    }
    channel_names.sort_unstable();
    let channels = Listing {
        case: "the signaling channel listing",
        path: "/listSignalingChannels",
        items: "ChannelInfoList",
        key: "ChannelName",
        required: serde_json::json!({}),
        expected: channel_names
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
    };
    for bound in BOUNDS {
        let walked = walk_pages(&router, &channels, *bound).await;
        assert_eq!(
            walked, channels.expected,
            "case {:?} (MaxResults {bound:?}): expected every record once in order, got \
             {walked:?}",
            channels.case
        );
    }

    // The edge-agent-configuration listing: four streams of one hub device, each carrying
    // a stored configuration, reported in sorted `StreamName` order.
    let router = harness();
    let mut edge_names = [
        "resume-edge-c",
        "resume-edge-a",
        "resume-edge-d",
        "resume-edge-b",
    ];
    for name in edge_names {
        create_stream(&router, name).await;
    }
    for name in edge_names {
        poll_until_active(
            &router,
            "/describeStream",
            "StreamInfo",
            "Status",
            serde_json::json!({ "StreamName": name }),
        )
        .await;
        let answer = call(
            &router,
            "/startEdgeConfigurationUpdate",
            serde_json::json!({
                "StreamName": name,
                "EdgeConfig": {
                    "HubDeviceArn": HUB_DEVICE_ARN,
                    "RecorderConfig": {
                        "MediaSourceConfig": {
                            "MediaUriSecretArn":
                                "arn:aws:secretsmanager:us-east-1:000000000000:secret:resume",
                            "MediaUriType": "RTSP_URI"
                        }
                    }
                }
            }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {name:?}: StartEdgeConfigurationUpdate failed with {:?}",
            answer.body
        );
    }
    edge_names.sort_unstable();
    let edge_configs = Listing {
        case: "the edge agent configuration listing",
        path: "/listEdgeAgentConfigurations",
        items: "EdgeConfigs",
        key: "StreamName",
        required: serde_json::json!({ "HubDeviceArn": HUB_DEVICE_ARN }),
        expected: edge_names.iter().map(|name| (*name).to_string()).collect(),
    };
    for bound in BOUNDS {
        let walked = walk_pages(&router, &edge_configs, *bound).await;
        assert_eq!(
            walked, edge_configs.expected,
            "case {:?} (MaxResults {bound:?}): expected every record once in order, got \
             {walked:?}",
            edge_configs.case
        );
    }

    // The mapped-resource listing: one channel recording into one stream, which is as many
    // as the mapping admits — a stream holds at most one channel's media — so this listing
    // is the one that reports its whole set on the first page and mints no token at all.
    let router = harness();
    let stream_arn = create_stream(&router, "resume-mapped").await;
    let channel_arn = create_channel(&router, "resume-mapped-channel").await;
    poll_until_active(
        &router,
        "/describeStream",
        "StreamInfo",
        "Status",
        serde_json::json!({ "StreamName": "resume-mapped" }),
    )
    .await;
    poll_until_active(
        &router,
        "/describeSignalingChannel",
        "ChannelInfo",
        "ChannelStatus",
        serde_json::json!({ "ChannelName": "resume-mapped-channel" }),
    )
    .await;
    let answer = call(
        &router,
        "/updateMediaStorageConfiguration",
        serde_json::json!({
            "ChannelARN": channel_arn,
            "MediaStorageConfiguration": { "Status": "ENABLED", "StreamARN": stream_arn },
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"map the channel onto the stream\": expected HTTP 200, got {} {:?}",
        answer.status, answer.body
    );
    let mapped = Listing {
        case: "the mapped resource listing",
        path: "/describeMappedResourceConfiguration",
        items: "MappedResourceConfigurationList",
        key: "ARN",
        required: serde_json::json!({ "StreamARN": stream_arn }),
        expected: vec![channel_arn],
    };
    // The only bounds `MappedResourceConfigurationListLimit`'s modeled `@range(min: 1,
    // max: 1)` admits.
    for bound in [Some(1), None] {
        let walked = walk_pages(&router, &mapped, bound).await;
        assert_eq!(
            walked, mapped.expected,
            "case {:?} (MaxResults {bound:?}): expected every record once in order, got \
             {walked:?}",
            mapped.case
        );
    }
}
