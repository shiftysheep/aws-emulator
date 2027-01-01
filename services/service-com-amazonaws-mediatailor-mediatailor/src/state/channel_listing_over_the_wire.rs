// SPDX-License-Identifier: CC0-1.0

//! The channels MediaTailor holds, reported in pages end to end over HTTP.
//!
//! Every assertion here goes through the production router with THIS service
//! mounted on it: a signed request is built, dispatched and the JSON response
//! read back — so what is checked is the emulator's wire behaviour, not a
//! handler's return value. It mounts this service alone, so it lives in this
//! crate rather than in the router's own test target, which links every service
//! crate at once.
//!
//! The rule under test is the one every paginated read of this service
//! implements, here for the channel store: the listing REPORTS the channels the
//! account holds, walking them in the order of the `ChannelName` each is stored
//! under, serving at most the requested `MaxResults` (default and maximum 100)
//! per page and issuing a continuation token only while a channel is left to
//! report, so the pages together report every stored channel exactly once; a
//! `NextToken` this service never issued resumes no page and is refused; and the
//! read reports each channel exactly as that channel's own read does, changing
//! nothing a later caller sees.
//!
//! The table spans the class the rule generalises over: both playback modes,
//! every tier including the defaulted one, one and several outputs over the
//! HLS/DASH/both playlist forms, audiences present and absent, time-shifted
//! viewing, tag sets from none to several, and several forms of name — crossed
//! with every page size from one item to the published maximum, with a store
//! holding one channel more than a whole page, and with the ways a token can
//! fail to be one this service issued.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region this suite signs for, so the ARNs it builds are the ones the
/// request's SigV4 credential scope names.
const REGION: &str = "us-east-1";

/// The account every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The signature a request of this suite carries. It is never verified here
/// (this router runs with request authentication off); the `Authorization`
/// header's CREDENTIAL SCOPE is what matters, since it routes the request to
/// this service and tells the handler which Region's ARN to mint.
const SIGNATURE: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// `CreateChannel`, `DescribeChannel` and `ListChannels` all answer HTTP 200
/// (`smithy_query(query="operation",operation="CreateChannel,DescribeChannel,ListChannels")`).
const OK_STATUS: u16 = 200;

/// The refusal this service answers a request its model cannot constrain with:
/// `BadRequestException`, HTTP 400 — the one client error the MediaTailor model
/// declares ("A request contains unexpected data").
const BAD_REQUEST_STATUS: u16 = 400;
const BAD_REQUEST_CODE: &str = "BadRequestException";

/// `MaxResults`' modelled range on this operation, `@range(min: 1, max: 100)`
/// (`smithy_query(query="operation",operation="ListChannels")`), whose maximum
/// is also the documented default ("The default value is 100.").
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// One dispatched request's answer.
struct Reply {
    status: u16,
    /// The `x-amzn-errortype` header restJson1 resolves an error shape from.
    error_code: String,
    /// The parsed JSON body, or `Value::Null` for an empty one.
    body: Value,
}

impl Reply {
    fn get(&self, pointer: &str) -> &Value {
        self.body.pointer(pointer).unwrap_or(&Value::Null)
    }

    /// The reported items, in the order reported.
    fn items(&self) -> Vec<Value> {
        self.get("/Items")
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// The `ChannelName` of each reported channel, in the order reported.
    fn reported_names(&self) -> Vec<String> {
        self.items()
            .iter()
            .map(|item| {
                item.get("ChannelName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }

    fn next_token(&self) -> Option<String> {
        self.get("/NextToken").as_str().map(str::to_string)
    }

    /// The refusal's text, read under whichever member the error shape that
    /// answered declares for it: this service's one modelled error spells it
    /// `Message`, the shapes it synthesises spell it `message`.
    fn message(&self) -> String {
        match self.get("/Message").as_str() {
            Some(text) => text.to_string(),
            None => self.get("/message").as_str().unwrap_or_default().to_string(),
        }
    }
}

/// The emulator under test: the MediaTailor service mounted on the real router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        Self { router }
    }

    async fn request(&self, method: &str, uri: &str, body: Option<Value>) -> Reply {
        let payload = match body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("api.mediatailor.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/mediatailor/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature={SIGNATURE}"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// `CreateChannel`: `ChannelName` is the `@httpLabel`, every other member
    /// travels in the body (`POST /channel/{ChannelName}`).
    async fn create(&self, name: &str, body: &Value) -> Reply {
        self.request(
            "POST",
            &format!("/channel/{}", encode(name)),
            Some(body.clone()),
        )
        .await
    }

    async fn describe(&self, name: &str) -> Reply {
        self.request("GET", &format!("/channel/{}", encode(name)), None)
            .await
    }

    /// `ListChannels`: both members travel in the query string
    /// (`GET /channels`).
    async fn list(&self, query: &[(&str, String)]) -> Reply {
        let pairs: Vec<String> = query
            .iter()
            .map(|(name, value)| format!("{name}={}", encode(value)))
            .collect();
        let uri = if pairs.is_empty() {
            "/channels".to_string()
        } else {
            format!("/channels?{}", pairs.join("&"))
        };
        self.request("GET", &uri, None).await
    }

    /// `ConfigureLogsForChannel`: the channel name and the log types travel in
    /// the body (`PUT /configureLogs/channel`).
    async fn configure_logs(&self, name: &str, log_types: &Value) -> Reply {
        self.request(
            "PUT",
            "/configureLogs/channel",
            Some(json!({ "ChannelName": name, "LogTypes": log_types })),
        )
        .await
    }

    /// `TagResource`: the ARN is the `@httpLabel`, the tags travel in the body.
    async fn tag(&self, arn: &str, tags: Value) -> Reply {
        self.request(
            "POST",
            &format!("/tags/{}", encode(arn)),
            Some(json!({ "tags": tags })),
        )
        .await
    }
}

/// Percent-encode a value bound to a URI path segment or query parameter, the
/// way an AWS SDK does: everything outside the RFC 3986 unreserved set is
/// escaped, so an ARN's `:` and `/` travel as one value.
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// The ARN a channel stored under `name` reports.
fn expected_arn(name: &str) -> String {
    format!("arn:aws:mediatailor:{REGION}:{ACCOUNT}:channel/{name}")
}

/// `LogType`'s modelled values, as the generated `ops::types::LOG_TYPE_VALUES`
/// enumerates them, so the log types written below are the ones the model
/// declares rather than a hand-written sample.
const LOG_TYPES: &[&str] = crate::ops::types::LOG_TYPE_VALUES;

/// The channels the table spans: each row differs from the others in its
/// playback mode, its tier, how many outputs it has and in which playlist form,
/// whether it carries audiences or a time-shift configuration, how many tags it
/// has, and the form of its name — so the names below are deliberately NOT in
/// creation order.
fn table() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "a LOOP channel with one HLS output and no optional member",
            "loop-minimal",
            json!({
                "PlaybackMode": "LOOP",
                "Outputs": [{
                    "ManifestName": "index",
                    "SourceGroup": "default",
                    "HlsPlaylistSettings": { "ManifestWindowSeconds": 30 },
                }],
            }),
        ),
        (
            "a LINEAR channel with its required filler slate, STANDARD tier and one tag",
            "linear.standard_1",
            json!({
                "PlaybackMode": "LINEAR",
                "Tier": "STANDARD",
                "FillerSlate": {
                    "SourceLocationName": "slate-location",
                    "VodSourceName": "slate-source",
                },
                "Outputs": [{
                    "ManifestName": "main",
                    "SourceGroup": "group-a",
                    "HlsPlaylistSettings": {
                        "ManifestWindowSeconds": 3600,
                        "AdMarkupType": ["DATERANGE"],
                    },
                }],
                "tags": { "Env": "prod" },
            }),
        ),
        (
            "a DASH-only output, the tier stated explicitly, three tags",
            "dash-only",
            json!({
                "PlaybackMode": "LOOP",
                "Tier": "BASIC",
                "Outputs": [{
                    "ManifestName": "manifest",
                    "SourceGroup": "group-b",
                    "DashPlaylistSettings": {
                        "ManifestWindowSeconds": 60,
                        "MinBufferTimeSeconds": 2,
                        "MinUpdatePeriodSeconds": 2,
                        "SuggestedPresentationDelaySeconds": 60,
                    },
                }],
                "tags": { "Env": "dev", "Team": "video", "Cost-Center": "1234" },
            }),
        ),
        (
            "three outputs: HLS, DASH and one carrying both playlist forms, a one-letter name",
            "a",
            json!({
                "PlaybackMode": "LOOP",
                "Outputs": [
                    {
                        "ManifestName": "hls",
                        "SourceGroup": "group-a",
                        "HlsPlaylistSettings": { "ManifestWindowSeconds": 30 },
                    },
                    {
                        "ManifestName": "dash",
                        "SourceGroup": "group-b",
                        "DashPlaylistSettings": { "ManifestWindowSeconds": 30 },
                    },
                    {
                        "ManifestName": "both",
                        "SourceGroup": "group-c",
                        "HlsPlaylistSettings": { "ManifestWindowSeconds": 30 },
                        "DashPlaylistSettings": { "ManifestWindowSeconds": 30 },
                    },
                ],
                "Audiences": ["en", "fr", "de"],
            }),
        ),
        (
            "time-shifted viewing, with one audience",
            "time-shift",
            json!({
                "PlaybackMode": "LOOP",
                "Outputs": [{ "ManifestName": "index", "SourceGroup": "default" }],
                "TimeShiftConfiguration": { "MaxTimeDelaySeconds": 60 },
                "Audiences": ["en"],
            }),
        ),
        (
            "a 64-character name, one tag",
            "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
            json!({
                "PlaybackMode": "LOOP",
                "Outputs": [{ "ManifestName": "index", "SourceGroup": "default" }],
                "tags": { "k": "v" },
            }),
        ),
    ]
}

/// Stores every channel the table spans, answering the names in the order the
/// store holds them: the listing walks the `ChannelName` each channel is stored
/// under, which the rows above deliberately do not create in.
async fn store_the_table(emulator: &Emulator) -> Vec<String> {
    let mut stored: BTreeSet<String> = BTreeSet::new();
    for (case, name, body) in table() {
        let created = emulator.create(name, &body).await;
        assert_eq!(
            created.status, OK_STATUS,
            "case {case:?}: expected the channel under test to be created, got {} {:?}",
            created.status, created.body
        );
        stored.insert(name.to_string());
    }
    stored.into_iter().collect()
}

/// Walks every page of a listing from the first, following the continuation
/// token, and answers the names reported in order. Each page is held to the
/// requested size, and the walk is held to a page count a terminating listing
/// cannot exceed.
async fn walk_pages(emulator: &Emulator, case: &str, page_size: Option<i64>, held: usize) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut query: Vec<(&str, String)> = Vec::new();
        if let Some(size) = page_size {
            query.push(("maxResults", size.to_string()));
        }
        if let Some(resume) = token.clone() {
            query.push(("nextToken", resume));
        }
        let page = emulator.list(&query).await;
        assert_eq!(
            page.status, OK_STATUS,
            "case {case:?}: expected page {pages} to answer {OK_STATUS}, got {} {:?}",
            page.status, page.body
        );
        let names = page.reported_names();
        let requested = page_size.unwrap_or(MAX_MAX_RESULTS);
        assert!(
            names.len() as i64 <= requested,
            "case {case:?}: expected at most {requested} items on page {pages}, got {}",
            names.len()
        );
        seen.extend(names);
        pages += 1;
        assert!(
            pages <= held + 1,
            "case {case:?}: expected the listing of {held} channels to terminate, got {pages} pages"
        );
        match page.next_token() {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    seen
}

#[tokio::test]
async fn the_listing_pages_every_stored_channel_in_name_order() {
    let emulator = Emulator::new();
    let in_name_order = store_the_table(&emulator).await;
    let held = in_name_order.len();

    // Every page size from one item up to the published maximum, each walked to
    // the end: the pages together report every stored channel, once, in name
    // order — including the sizes either side of the number of channels held.
    for page_size in [
        MIN_MAX_RESULTS,
        2,
        3,
        held as i64 - 1,
        held as i64,
        held as i64 + 1,
        MAX_MAX_RESULTS,
    ] {
        let case = format!("MaxResults={page_size}");
        let seen = walk_pages(&emulator, &case, Some(page_size), held).await;
        assert_eq!(
            seen, in_name_order,
            "case {case:?}: expected every stored channel once, in name order, got {seen:?}"
        );
    }

    // A listing that asks for no page size reports them all, and carries no
    // token: there is nothing left to report.
    let whole = emulator.list(&[]).await;
    assert_eq!(
        whole.reported_names(),
        in_name_order,
        "expected a listing with no MaxResults to report every stored channel, got {:?}",
        whole.reported_names()
    );
    assert_eq!(
        whole.next_token(),
        None,
        "expected the last page to carry no continuation token, got {:?}",
        whole.next_token()
    );
}

#[tokio::test]
async fn an_account_holding_no_channel_is_reported_as_an_empty_listing() {
    let emulator = Emulator::new();
    let empty = emulator.list(&[]).await;
    assert_eq!(
        empty.status, OK_STATUS,
        "expected an empty account to be served, got {} {:?}",
        empty.status, empty.body
    );
    assert_eq!(
        empty.get("/Items"),
        &json!([]),
        "expected an account holding no channel to report an empty list, got {:?}",
        empty.get("/Items")
    );
    assert_eq!(
        empty.next_token(),
        None,
        "expected no continuation token when there is nothing left to report, got {:?}",
        empty.next_token()
    );
}

#[tokio::test]
async fn a_max_results_outside_the_modelled_range_is_refused() {
    let emulator = Emulator::new();
    store_the_table(&emulator).await;

    // Each published bound, and one past it on each side: the bound itself is
    // served, the value outside the range is refused.
    for (max_results, accepted) in [
        (MIN_MAX_RESULTS - 1, false),
        (MIN_MAX_RESULTS, true),
        (MAX_MAX_RESULTS, true),
        (MAX_MAX_RESULTS + 1, false),
    ] {
        let reply = emulator
            .list(&[("maxResults", max_results.to_string())])
            .await;
        if accepted {
            assert_eq!(
                reply.status, OK_STATUS,
                "case MaxResults={max_results}: expected the bound itself to be served, got {} {:?}",
                reply.status, reply.body
            );
        } else {
            assert_eq!(
                reply.status, BAD_REQUEST_STATUS,
                "case MaxResults={max_results}: expected a value outside the range to be \
                 refused, got {} {:?}",
                reply.status, reply.body
            );
        }
    }
}

#[tokio::test]
async fn a_next_token_this_service_did_not_issue_is_refused() {
    let emulator = Emulator::new();
    let in_name_order = store_the_table(&emulator).await;

    // A token this service never issued resumes no page: it is refused as
    // unexpected data rather than served from a boundary the service invented.
    // The rows differ in how they fail to be a token this service issued: text
    // that is no token at all, a truncated one, one of odd length, and one
    // whose bytes are not text.
    for token in ["not-a-token", "zz", "0", "ff00", "6c6f6f702d6d696e696d616c0"] {
        let reply = emulator.list(&[("nextToken", token.to_string())]).await;
        assert_eq!(
            reply.status, BAD_REQUEST_STATUS,
            "case {token:?}: expected a token this service did not issue to be refused, got {} \
             {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code, BAD_REQUEST_CODE,
            "case {token:?}: expected {BAD_REQUEST_CODE}, got {:?}",
            reply.error_code
        );
        assert_eq!(
            reply.message(),
            crate::state::INVALID_PAGE_TOKEN_MESSAGE,
            "case {token:?}: expected the invalid-token sentence, got {:?}",
            reply.message()
        );
        assert!(
            reply.get("/Items").is_null(),
            "case {token:?}: expected a refused listing to report no channel, got {:?}",
            reply.get("/Items")
        );
    }

    // And the refusals changed nothing: the listing still reports every stored
    // channel.
    assert_eq!(
        emulator.list(&[]).await.reported_names(),
        in_name_order,
        "expected the refused tokens to leave every stored channel reported"
    );
}

#[tokio::test]
async fn the_listing_reports_each_channel_as_that_channel_s_own_read_does() {
    let emulator = Emulator::new();
    let in_name_order = store_the_table(&emulator).await;

    // The tags and the log types of a channel are written through their own
    // operations, so one channel carries both: whatever a channel HAS, the
    // listing reports what the read of that channel reports.
    let tagged = in_name_order
        .first()
        .expect("the table stores at least one channel")
        .clone();
    assert_eq!(
        emulator
            .tag(&expected_arn(&tagged), json!({ "Listed": "yes" }))
            .await
            .status,
        204,
        "the channel under test must accept a tag"
    );
    assert_eq!(
        emulator
            .configure_logs(&tagged, &json!(LOG_TYPES))
            .await
            .status,
        OK_STATUS,
        "the channel under test must accept log types"
    );

    let listed = emulator.list(&[]).await;
    assert_eq!(
        listed.reported_names(),
        in_name_order,
        "expected the listing to report every stored channel"
    );

    for item in listed.items() {
        let name = item
            .get("ChannelName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let described = emulator.describe(&name).await;
        assert_eq!(
            described.status, OK_STATUS,
            "case {name:?}: expected the read of a listed channel to be served, got {} {:?}",
            described.status, described.body
        );

        // The list item carries the read's member set apart from
        // `TimeShiftConfiguration`, which the `Channel` shape does not declare.
        let mut expected = described.body.clone();
        expected
            .as_object_mut()
            .expect("a channel read object")
            .remove("TimeShiftConfiguration");
        assert_eq!(
            item, expected,
            "case {name:?}: expected the list item to report what the read reports, got {item:?}"
        );
        assert!(
            item.get("TimeShiftConfiguration").is_none(),
            "case {name:?}: expected the list item to carry no TimeShiftConfiguration, got {:?}",
            item.get("TimeShiftConfiguration")
        );

        // The members the model declares required of a list item are all there.
        for member in [
            "Arn",
            "ChannelName",
            "ChannelState",
            "Outputs",
            "PlaybackMode",
            "Tier",
            "LogConfiguration",
        ] {
            assert!(
                item.get(member).is_some(),
                "case {name:?}: expected the required member {member} to be reported, got \
                 {item:?}"
            );
        }
        assert_eq!(
            item.get("Arn").and_then(Value::as_str),
            Some(expected_arn(&name).as_str()),
            "case {name:?}: expected the stored channel's own ARN, got {:?}",
            item.get("Arn")
        );
    }
}

#[tokio::test]
async fn the_listing_leaves_every_channel_as_a_later_caller_sees_it() {
    let emulator = Emulator::new();
    let in_name_order = store_the_table(&emulator).await;

    let before: Vec<Value> = {
        let mut snapshots = Vec::new();
        for name in &in_name_order {
            snapshots.push(emulator.describe(name).await.body);
        }
        snapshots
    };

    // Listed every way: whole, paged to the end, and refused — a read reports
    // and never writes, so what every later caller sees is what it saw before.
    let first = emulator.list(&[]).await;
    walk_pages(&emulator, "repeat", Some(MIN_MAX_RESULTS), in_name_order.len()).await;
    emulator
        .list(&[("nextToken", "not-a-token".to_string())])
        .await;
    let second = emulator.list(&[]).await;

    assert_eq!(
        second.body, first.body,
        "expected two listings of an unchanged store to report the same channels, got {:?}",
        second.body
    );
    for (name, snapshot) in in_name_order.iter().zip(before) {
        let described = emulator.describe(name).await;
        assert_eq!(
            described.body, snapshot,
            "case {name:?}: expected the listings to leave the channel untouched, got {:?}",
            described.body
        );
    }
}

#[tokio::test]
async fn a_store_holding_more_than_a_whole_page_is_served_a_page_at_a_time() {
    let emulator = Emulator::new();

    // One channel more than the largest page this service serves, so the
    // default page size is what bounds the first page and a token carries the
    // boundary to the rest.
    let held = MAX_MAX_RESULTS as usize + 1;
    let names: Vec<String> = (0..held).map(|index| format!("paged-{index:03}")).collect();
    for name in &names {
        let created = emulator
            .create(
                name,
                &json!({
                    "PlaybackMode": "LOOP",
                    "Outputs": [{ "ManifestName": "index", "SourceGroup": "default" }],
                }),
            )
            .await;
        assert_eq!(
            created.status, OK_STATUS,
            "case {name:?}: expected the channel to be created, got {} {:?}",
            created.status, created.body
        );
    }
    let mut in_name_order = names.clone();
    in_name_order.sort();

    let first = emulator.list(&[]).await;
    assert_eq!(
        first.items().len() as i64,
        MAX_MAX_RESULTS,
        "expected a listing that asked for no page size to serve the documented default of \
         {MAX_MAX_RESULTS}, got {}",
        first.items().len()
    );
    let token = first
        .next_token()
        .expect("a page with a channel left to report carries a continuation token");

    let rest = emulator.list(&[("nextToken", token)]).await;
    assert_eq!(
        rest.status, OK_STATUS,
        "expected the token this service issued to resume the listing, got {} {:?}",
        rest.status, rest.body
    );
    assert_eq!(
        rest.next_token(),
        None,
        "expected the last page to carry no continuation token, got {:?}",
        rest.next_token()
    );

    let mut seen = first.reported_names();
    seen.extend(rest.reported_names());
    assert_eq!(
        seen, in_name_order,
        "expected the two pages together to report every stored channel once, in name order"
    );
}
