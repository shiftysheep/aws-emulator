// SPDX-License-Identifier: CC0-1.0

//! The functions MediaTailor holds, written and read end to end over HTTP.
//!
//! Every assertion here goes through the production router with THIS service
//! mounted on it: a signed request is built, dispatched and the JSON response
//! read back — so what is checked is the emulator's wire behaviour, not a
//! handler's return value. It mounts this service alone, so it lives in this
//! crate rather than in the router's own test target, which links every service
//! crate at once.
//!
//! The rule under test is the one the function slice implements: a function is a
//! resource persisted under its `FunctionId`, defined by the ONE configuration
//! its `FunctionType` names, so `PutFunction` stores-or-replaces it and answers
//! with the stored record (the configuration the request carried, its
//! description, its tags and the ARN the service derives), `GetFunction` and
//! `ListFunctions` report that same stored record until `DeleteFunction` removes
//! it, and a request carrying no configuration for its type — or one belonging to
//! another type — defines no function and is refused.
//!
//! The table spans the class the rule generalises over: EVERY value of
//! `FunctionType` the model declares, each with its own configuration shape,
//! with and without a description, tag sets from none to several, and several
//! forms of `FunctionId`.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops::types::FUNCTION_TYPE_VALUES;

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

/// `PutFunction`, `GetFunction` and `ListFunctions` all answer HTTP 200, and
/// `DeleteFunction` HTTP 204
/// (`smithy_query(query="operation",operation="PutFunction,GetFunction,ListFunctions,DeleteFunction")`).
const OK_STATUS: u16 = 200;
const DELETED_STATUS: u16 = 204;

/// The refusal a function route answers an identifier the account holds no
/// function under with: HTTP 404 under the error code `NotFoundException`.
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND_CODE: &str = "NotFoundException";

/// The refusal this service answers a request its model cannot constrain with:
/// `BadRequestException`, HTTP 400 — the one client error the MediaTailor model
/// declares.
const BAD_REQUEST_STATUS: u16 = 400;
const BAD_REQUEST_CODE: &str = "BadRequestException";

/// The refusal a delete of a function something still references answers with:
/// HTTP 409 under the error code `ConflictException`. The request is well formed
/// and the function exists — what it asks for conflicts with another resource
/// that holds it — so it is a conflict rather than a bad request, which is the
/// difference between a client that retries and one that fails fast.
const CONFLICT_STATUS: u16 = 409;
const CONFLICT_CODE: &str = "ConflictException";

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

    /// The refusal's text, read under whichever member the error shape that
    /// answered declares for it: this service's one modelled error spells it
    /// `Message`, the shapes it synthesises spell it `message`.
    fn message(&self) -> String {
        match self.get("/Message").as_str() {
            Some(text) => text.to_string(),
            None => self.get("/message").as_str().unwrap_or_default().to_string(),
        }
    }

    /// The `FunctionId` of each reported function, in the order reported.
    fn reported_ids(&self) -> Vec<String> {
        self.get("/Items")
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        item.get("FunctionId")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn next_token(&self) -> Option<String> {
        self.get("/NextToken").as_str().map(str::to_string)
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

    /// `PutFunction`: `FunctionId` is the `@httpLabel`, every other member
    /// travels in the body (`PUT /function/{FunctionId}`).
    async fn put_function(&self, function_id: &str, body: &Value) -> Reply {
        self.request(
            "PUT",
            &format!("/function/{}", encode(function_id)),
            Some(body.clone()),
        )
        .await
    }

    async fn get_function(&self, function_id: &str) -> Reply {
        self.request("GET", &format!("/function/{}", encode(function_id)), None)
            .await
    }

    async fn delete_function(&self, function_id: &str) -> Reply {
        self.request(
            "DELETE",
            &format!("/function/{}", encode(function_id)),
            None,
        )
        .await
    }

    /// `ListFunctions`: both members travel in the query string
    /// (`GET /functions`).
    async fn list_functions(&self, query: &[(&str, &str)]) -> Reply {
        let pairs: Vec<String> = query
            .iter()
            .map(|(name, value)| format!("{name}={}", encode(value)))
            .collect();
        let uri = if pairs.is_empty() {
            "/functions".to_string()
        } else {
            format!("/functions?{}", pairs.join("&"))
        };
        self.request("GET", &uri, None).await
    }

    /// `TagResource`: the ARN is the `@httpLabel`, the tags travel in the body.
    async fn tag_resource(&self, arn: &str, tags: Value) -> Reply {
        self.request(
            "POST",
            &format!("/tags/{}", encode(arn)),
            Some(json!({ "tags": tags })),
        )
        .await
    }

    /// `PutPlaybackConfiguration` with a lifecycle hook mapped to
    /// `function_id`, which is one of the two references that hold a function
    /// back from deletion.
    async fn map_hook_to_function(&self, name: &str, function_id: &str) -> Reply {
        self.request(
            "PUT",
            "/playbackConfiguration",
            Some(json!({
                "Name": name,
                "FunctionMapping": { "PRE_ADS_REQUEST": function_id },
            })),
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

/// The ARN a function stored under `function_id` reports.
fn expected_arn(function_id: &str) -> String {
    format!("arn:aws:mediatailor:{REGION}:{ACCOUNT}:function/{function_id}")
}

/// One row of the table: a `FunctionId`, the request body that defines the
/// function, and the configuration member that body carries.
struct Row {
    case: &'static str,
    function_id: String,
    body: Value,
    configuration_member: &'static str,
}

/// The functions the table spans: one per value of `FunctionType`, each
/// carrying that type's own configuration shape, differing in which optional
/// members they carry, how many tags they have and the form of the identifier.
///
/// The configuration members are the ones the model pairs with each type
/// (`smithy_query(query="operation",operation="PutFunction")`), and the values
/// inside them are the required members of each configuration shape
/// (`smithy_query(query="shape",shape="com.amazonaws.mediatailor#HttpRequestConfiguration")`
/// and its siblings).
fn table() -> Vec<Row> {
    vec![
        Row {
            case: "an HTTP_REQUEST function with headers, a body and a cache",
            function_id: "http-request".to_string(),
            body: json!({
                "FunctionType": "HTTP_REQUEST",
                "Description": "calls an external identity service",
                "HttpRequestConfiguration": {
                    "Runtime": "JSONATA",
                    "MethodType": "POST",
                    "RequestTimeoutMilliseconds": 500,
                    "Url": "https://identity.example.test/lookup",
                    "Body": "{% {'device': player_params.device} %}",
                    "Headers": { "x-tenant": "{% player_params.tenant %}" },
                    "Cache": { "TtlMinimumSeconds": 60, "TtlMaximumSeconds": 600, "Key": "{% player_params.device %}" },
                    "Output": { "player_params.device_type": "{% response.body.device %}" },
                },
                "tags": { "Env": "dev" },
            }),
            configuration_member: "HttpRequestConfiguration",
        },
        Row {
            case: "an AWS_SERVICE_REQUEST function, three tags",
            function_id: "aws.service-request_1".to_string(),
            body: json!({
                "FunctionType": "AWS_SERVICE_REQUEST",
                "AwsServiceRequestConfiguration": {
                    "Runtime": "JSONATA",
                    "MethodType": "GET",
                    "RequestTimeoutMilliseconds": 2000,
                    "Url": "https://elemental-inference.us-east-1.amazonaws.com/infer",
                    "TargetService": "elemental-inference",
                    "TargetRegion": "us-east-1",
                },
                "tags": { "Env": "prod", "Team": "video", "Cost-Center": "1234" },
            }),
            configuration_member: "AwsServiceRequestConfiguration",
        },
        Row {
            case: "a CUSTOM_OUTPUT function with only the required members",
            function_id: "c".to_string(),
            body: json!({
                "FunctionType": "CUSTOM_OUTPUT",
                "CustomOutputConfiguration": { "Runtime": "JSONATA" },
            }),
            configuration_member: "CustomOutputConfiguration",
        },
        Row {
            case: "a CONCURRENT_EXECUTOR function over two children",
            function_id: "concurrent-executor".to_string(),
            body: json!({
                "FunctionType": "CONCURRENT_EXECUTOR",
                "Description": "runs the two lookups in parallel",
                "ConcurrentExecutorConfiguration": {
                    "Runtime": "JSONATA",
                    "Output": { "temp.combined": "{% temp.first & temp.second %}" },
                    "FunctionList": [
                        { "FunctionId": "http-request", "Alias": "first" },
                        { "FunctionId": "c", "RunCondition": "{% temp.first %}" },
                    ],
                    "TimeoutMilliseconds": 1500,
                    "MaxConcurrency": 2,
                },
                "tags": { "Env": "dev", "Team": "video" },
            }),
            configuration_member: "ConcurrentExecutorConfiguration",
        },
        Row {
            case: "a SEQUENTIAL_EXECUTOR function over one child, no output block",
            function_id: "sequential-executor".to_string(),
            body: json!({
                "FunctionType": "SEQUENTIAL_EXECUTOR",
                "SequentialExecutorConfiguration": {
                    "Runtime": "JSONATA",
                    "FunctionList": [{ "FunctionId": "c" }],
                    "TimeoutMilliseconds": 1000,
                },
            }),
            configuration_member: "SequentialExecutorConfiguration",
        },
        Row {
            case: "a VAST_REQUEST function",
            function_id: "vast-request".to_string(),
            body: json!({
                "FunctionType": "VAST_REQUEST",
                "VastRequestConfiguration": {
                    "Runtime": "JSONATA",
                    "MethodType": "GET",
                    "RequestTimeoutMilliseconds": 100,
                    "Url": "https://ads.example.test/vast",
                    "Output": { "temp.wrappedAds": "{% response.parsedAds %}" },
                },
                "tags": { "Env": "dev" },
            }),
            configuration_member: "VastRequestConfiguration",
        },
        Row {
            case: "an HLS_TAG_PROCESSOR function with a run condition",
            function_id: "hls-tag-processor".to_string(),
            body: json!({
                "FunctionType": "HLS_TAG_PROCESSOR",
                "Description": "rewrites the daterange tags of a live manifest",
                "HlsTagProcessorConfiguration": {
                    "Runtime": "JSONATA",
                    "TagFilter": ["EXT-X-DATERANGE"],
                    "RunCondition": "{% player_params.tenant = 'a' %}",
                    "Output": { "tag": "{% $passthroughTag() %}" },
                },
            }),
            configuration_member: "HlsTagProcessorConfiguration",
        },
        Row {
            case: "a DASH_NODE_PROCESSOR function over both node filters",
            function_id: "dash-node-processor".repeat(3),
            body: json!({
                "FunctionType": "DASH_NODE_PROCESSOR",
                "DashNodeProcessorConfiguration": {
                    "Runtime": "JSONATA",
                    "NodeFilter": ["EVENT_SCTE_35_BINARY", "EVENT_SCTE_35_SPLICE_INFO"],
                    "Output": { "node": "{% $removeNode() %}" },
                },
                "tags": { "Env": "dev" },
            }),
            configuration_member: "DashNodeProcessorConfiguration",
        },
    ]
}

/// The members a stored function reports, checked against the request that
/// stored it: the identifier and type it was defined with, its configuration
/// member for member, its description, its tags and the ARN the service derives.
fn assert_reports_the_stored_function(case: &str, surface: &str, row: &Row, reply: &Reply) {
    assert_eq!(
        reply.status, OK_STATUS,
        "case {case:?}: expected {surface} to answer {OK_STATUS}, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.get("/FunctionId"),
        &json!(row.function_id),
        "case {case:?}: expected {surface} to report the identifier the function is stored under, \
         got {:?}",
        reply.get("/FunctionId")
    );
    assert_eq!(
        reply.get("/FunctionType"),
        row.body.get("FunctionType").unwrap_or(&Value::Null),
        "case {case:?}: expected {surface} to report the type the function was defined with, got \
         {:?}",
        reply.get("/FunctionType")
    );
    assert_eq!(
        reply.get(&format!("/{}", row.configuration_member)),
        row.body
            .get(row.configuration_member)
            .unwrap_or(&Value::Null),
        "case {case:?}: expected {surface} to report the stored configuration member for member, \
         got {:?}",
        reply.get(&format!("/{}", row.configuration_member))
    );
    assert_eq!(
        reply.get("/Description"),
        row.body.get("Description").unwrap_or(&Value::Null),
        "case {case:?}: expected {surface} to report the function's description, got {:?}",
        reply.get("/Description")
    );
    assert_eq!(
        reply.get("/Arn"),
        &json!(expected_arn(&row.function_id)),
        "case {case:?}: expected {surface} to report the ARN the service derives, got {:?}",
        reply.get("/Arn")
    );
    // Always a map, empty for an untagged function.
    assert_eq!(
        reply.get("/tags"),
        row.body.get("tags").unwrap_or(&json!({})),
        "case {case:?}: expected {surface} to report the function's tags, got {:?}",
        reply.get("/tags")
    );
    // A function holds exactly ONE configuration: the one its type names, and no
    // member belonging to another type.
    for member in CONFIGURATION_MEMBERS {
        if *member == row.configuration_member {
            continue;
        }
        assert_eq!(
            reply.get(&format!("/{member}")),
            &Value::Null,
            "case {case:?}: expected {surface} to report no {member}, got {:?}",
            reply.get(&format!("/{member}"))
        );
    }
}

/// Every configuration member the function shapes declare, one per value of
/// `FunctionType` (`smithy_query(query="operation",operation="PutFunction")`).
const CONFIGURATION_MEMBERS: &[&str] = &[
    "HttpRequestConfiguration",
    "AwsServiceRequestConfiguration",
    "CustomOutputConfiguration",
    "ConcurrentExecutorConfiguration",
    "SequentialExecutorConfiguration",
    "VastRequestConfiguration",
    "HlsTagProcessorConfiguration",
    "DashNodeProcessorConfiguration",
];

#[tokio::test]
async fn the_table_spans_every_modelled_function_type() {
    let mut spanned: Vec<String> = table()
        .iter()
        .map(|row| {
            row.body
                .get("FunctionType")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    spanned.sort();
    let mut modelled: Vec<String> = FUNCTION_TYPE_VALUES.iter().map(|t| t.to_string()).collect();
    modelled.sort();
    assert_eq!(
        spanned, modelled,
        "expected the table to carry one function of every modelled type, got {spanned:?}"
    );
    assert_eq!(
        CONFIGURATION_MEMBERS.len(),
        FUNCTION_TYPE_VALUES.len(),
        "expected one configuration member per modelled function type, got {}",
        CONFIGURATION_MEMBERS.len()
    );
}

#[tokio::test]
async fn a_stored_function_is_reported_by_every_read_until_it_is_deleted() {
    let emulator = Emulator::new();

    for row in table() {
        let written = emulator.put_function(&row.function_id, &row.body).await;
        assert_reports_the_stored_function(row.case, "PutFunction", &row, &written);

        // The round trip: the read reports the record the write stored.
        let read = emulator.get_function(&row.function_id).await;
        assert_reports_the_stored_function(row.case, "GetFunction", &row, &read);
        assert_eq!(
            read.body, written.body,
            "case {:?}: expected the read to report what the write answered, got {:?}",
            row.case, read.body
        );

        // And so does the list item, which carries the same members.
        let listed = emulator.list_functions(&[]).await;
        let item = listed
            .get("/Items")
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("FunctionId") == Some(&json!(row.function_id)))
            })
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            item, written.body,
            "case {:?}: expected the list item to report the same stored record, got {item:?}",
            row.case
        );
    }

    // Reading a function changes nothing a later caller sees: every function
    // written above is still reported, in one stable order.
    let mut expected: Vec<String> = table().into_iter().map(|row| row.function_id).collect();
    expected.sort();
    assert_eq!(
        emulator.list_functions(&[]).await.reported_ids(),
        expected,
        "expected the reads to leave every stored function readable, in identifier order"
    );

    // The deletes walk the executors FIRST: a function that runs another as a
    // child references it, and a referenced function is held back from
    // deletion (asserted on its own below).
    let (executors, leaves): (Vec<Row>, Vec<Row>) = table()
        .into_iter()
        .partition(|row| row.configuration_member.contains("Executor"));
    for row in executors.into_iter().chain(leaves) {
        let deleted = emulator.delete_function(&row.function_id).await;
        assert_eq!(
            deleted.status, DELETED_STATUS,
            "case {:?}: expected DeleteFunction to answer {DELETED_STATUS}, got {} {:?}",
            row.case, deleted.status, deleted.body
        );

        let missing = emulator.get_function(&row.function_id).await;
        assert_eq!(
            (missing.status, missing.error_code.as_str(), missing.message()),
            (
                NOT_FOUND_STATUS,
                NOT_FOUND_CODE,
                format!(
                    "Function {} for customer {ACCOUNT} not found",
                    row.function_id
                )
            ),
            "case {:?}: expected the deleted function to be reported as not found, got {} {:?}",
            row.case,
            missing.status,
            missing.body
        );
    }
    assert_eq!(
        emulator.list_functions(&[]).await.reported_ids(),
        Vec::<String>::new(),
        "expected the deletes to have released every function"
    );
}

#[tokio::test]
async fn a_replacement_reports_the_configuration_it_was_replaced_with() {
    let emulator = Emulator::new();
    let rows = table();

    // A second Put under one identifier REPLACES the function, including the
    // type that defines it, so the read reports the replacement and nothing of
    // the function it replaced. Each replacement states its own tag set, since a
    // Put that names no `Tags` says nothing about them and the function keeps
    // the ones it has.
    for row in &rows {
        let mut body = row.body.clone();
        body["tags"] = row.body.get("tags").cloned().unwrap_or(json!({}));
        let replaced = Row {
            case: row.case,
            function_id: "replaced".to_string(),
            body,
            configuration_member: row.configuration_member,
        };
        let written = emulator.put_function("replaced", &replaced.body).await;
        assert_reports_the_stored_function(row.case, "PutFunction", &replaced, &written);
        let read = emulator.get_function("replaced").await;
        assert_reports_the_stored_function(row.case, "GetFunction", &replaced, &read);
    }

    // One function is stored under the identifier however many times it was
    // replaced.
    assert_eq!(
        emulator.list_functions(&[]).await.reported_ids(),
        vec!["replaced".to_string()],
        "expected a replacement to store one function under the identifier"
    );
}

#[tokio::test]
async fn a_function_without_the_configuration_its_type_names_is_refused() {
    let emulator = Emulator::new();

    for row in table() {
        let function_type = row
            .body
            .get("FunctionType")
            .and_then(Value::as_str)
            .unwrap_or_default();

        // The configuration the type names, omitted.
        let refused = emulator
            .put_function(
                &row.function_id,
                &json!({ "FunctionType": function_type, "Description": "no configuration" }),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_str(), refused.message()),
            (
                BAD_REQUEST_STATUS,
                BAD_REQUEST_CODE,
                format!(
                    "{} is required when FunctionType is {function_type}",
                    row.configuration_member
                )
            ),
            "case {:?}: expected a request carrying no configuration to be refused, got {} {:?}",
            row.case,
            refused.status,
            refused.body
        );

        // A configuration belonging to ANOTHER type, carried beside the one the
        // type names.
        for other in table() {
            if other.configuration_member == row.configuration_member {
                continue;
            }
            let mut body = row.body.clone();
            body[other.configuration_member] = other.body[other.configuration_member].clone();
            let refused = emulator.put_function(&row.function_id, &body).await;
            assert_eq!(
                (refused.status, refused.error_code.as_str(), refused.message()),
                (
                    BAD_REQUEST_STATUS,
                    BAD_REQUEST_CODE,
                    format!(
                        "{} cannot be specified when FunctionType is {function_type}",
                        other.configuration_member
                    )
                ),
                "case {:?}: expected {} to be refused on a {function_type} function, got {} {:?}",
                row.case,
                other.configuration_member,
                refused.status,
                refused.body
            );
        }

        // A refused request stores nothing.
        let missing = emulator.get_function(&row.function_id).await;
        assert_eq!(
            missing.status, NOT_FOUND_STATUS,
            "case {:?}: expected a refused request to store no function, got {} {:?}",
            row.case, missing.status, missing.body
        );
    }
}

#[tokio::test]
async fn an_identifier_that_can_address_no_function_is_refused() {
    let emulator = Emulator::new();
    let configuration = json!({
        "FunctionType": "CUSTOM_OUTPUT",
        "CustomOutputConfiguration": { "Runtime": "JSONATA" },
    });

    // `FunctionId` is the `@httpLabel` of every other function route, so a value
    // carrying the path separator addresses no function. The empty identifier
    // cannot be routed to this operation at all, so what is asserted here is
    // only that it stores nothing.
    for case in ["with/a/separator", "trailing/"] {
        let refused = emulator.put_function(case, &configuration).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (BAD_REQUEST_STATUS, BAD_REQUEST_CODE),
            "case {case:?}: expected an identifier that addresses no function to be refused, got \
             {} {:?}",
            refused.status,
            refused.body
        );
    }
    assert_eq!(
        emulator.list_functions(&[]).await.reported_ids(),
        Vec::<String>::new(),
        "expected the refused writes to store nothing"
    );
}

#[tokio::test]
async fn functions_are_served_in_pages_bounded_by_max_results() {
    let emulator = Emulator::new();

    let mut stored: Vec<String> = Vec::new();
    for row in table() {
        let written = emulator.put_function(&row.function_id, &row.body).await;
        assert_eq!(
            written.status, OK_STATUS,
            "setup: PutFunction({:?}) must succeed, got {} {:?}",
            row.function_id, written.status, written.body
        );
        stored.push(row.function_id);
    }
    stored.sort();

    // Page sizes from one item to more than the store holds, and the size the
    // request leaves unstated: every walk reports every function once, in the
    // one stable order, and the last page carries no token.
    for page_size in [None, Some(1), Some(3), Some(stored.len()), Some(100)] {
        let case = format!("MaxResults={page_size:?}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut query: Vec<(&str, String)> = Vec::new();
            if let Some(size) = page_size {
                query.push(("MaxResults", size.to_string()));
            }
            if let Some(next) = token.as_ref() {
                query.push(("NextToken", next.clone()));
            }
            let pairs: Vec<(&str, &str)> = query
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            let page = emulator.list_functions(&pairs).await;
            assert_eq!(
                page.status, OK_STATUS,
                "case {case:?}: expected the page to be served, got {} {:?}",
                page.status, page.body
            );
            let reported = page.reported_ids();
            if let Some(size) = page_size {
                assert!(
                    reported.len() <= size,
                    "case {case:?}: expected at most {size} items in a page, got {}",
                    reported.len()
                );
            }
            walked.extend(reported);
            token = page.next_token();
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, stored,
            "case {case:?}: expected the walk to report every function once, in identifier order"
        );
    }
}

#[tokio::test]
async fn a_next_token_this_service_did_not_issue_is_refused() {
    let emulator = Emulator::new();
    let written = emulator
        .put_function(
            "tokened",
            &json!({
                "FunctionType": "CUSTOM_OUTPUT",
                "CustomOutputConfiguration": { "Runtime": "JSONATA" },
            }),
        )
        .await;
    assert_eq!(
        written.status, OK_STATUS,
        "setup: PutFunction must succeed, got {} {:?}",
        written.status, written.body
    );

    // The token is opaque, so a caller has nothing to build one from: a value
    // this service did not issue resumes no page.
    for case in ["tokened", "not-a-token", "zz", "%20"] {
        let refused = emulator.list_functions(&[("NextToken", case)]).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str(), refused.message()),
            (
                BAD_REQUEST_STATUS,
                BAD_REQUEST_CODE,
                "NextToken is not a pagination token this service issued.".to_string()
            ),
            "case {case:?}: expected a token this service did not issue to be refused, got {} {:?}",
            refused.status,
            refused.body
        );
    }

    assert_eq!(
        emulator.list_functions(&[]).await.reported_ids(),
        vec!["tokened".to_string()],
        "expected the refused reads to leave the stored function readable"
    );
}

#[tokio::test]
async fn a_referenced_function_is_held_back_from_deletion() {
    let emulator = Emulator::new();
    let child = json!({
        "FunctionType": "CUSTOM_OUTPUT",
        "CustomOutputConfiguration": { "Runtime": "JSONATA" },
    });

    // The two references MediaTailor documents as holding a function back: a
    // playback configuration that maps a lifecycle hook to it, and an executor
    // function that runs it as a child. The refusal names the function the
    // request addressed and the resources that use it.
    for (case, function_id, expected_message) in [
        (
            "a playback configuration's lifecycle hook",
            "mapped-child",
            "Cannot delete function 'mapped-child' because it is used by playback \
             configurations: mapping-configuration",
        ),
        (
            "an executor function's child list",
            "executor-child",
            "Cannot delete function 'executor-child' because it is used by other functions: \
             parent-executor",
        ),
    ] {
        let written = emulator.put_function(function_id, &child).await;
        assert_eq!(
            written.status, OK_STATUS,
            "setup: PutFunction({function_id:?}) must succeed, got {} {:?}",
            written.status, written.body
        );

        if function_id == "mapped-child" {
            let mapped = emulator
                .map_hook_to_function("mapping-configuration", function_id)
                .await;
            assert_eq!(
                mapped.status, OK_STATUS,
                "setup: PutPlaybackConfiguration must succeed, got {} {:?}",
                mapped.status, mapped.body
            );
        } else {
            let parent = emulator
                .put_function(
                    "parent-executor",
                    &json!({
                        "FunctionType": "SEQUENTIAL_EXECUTOR",
                        "SequentialExecutorConfiguration": {
                            "Runtime": "JSONATA",
                            "FunctionList": [{ "FunctionId": function_id }],
                            "TimeoutMilliseconds": 1000,
                        },
                    }),
                )
                .await;
            assert_eq!(
                parent.status, OK_STATUS,
                "setup: PutFunction(\"parent-executor\") must succeed, got {} {:?}",
                parent.status, parent.body
            );
        }

        let refused = emulator.delete_function(function_id).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str(), refused.message()),
            (
                CONFLICT_STATUS,
                CONFLICT_CODE,
                expected_message.to_string()
            ),
            "case {case:?}: expected the referenced function to be held back, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            emulator.get_function(function_id).await.status,
            OK_STATUS,
            "case {case:?}: expected the refused delete to leave the function stored"
        );
    }

    // An executor that references NOTHING holds nothing back, and its own
    // delete releases the child it referenced.
    let released = emulator.delete_function("parent-executor").await;
    assert_eq!(
        released.status, DELETED_STATUS,
        "expected the referencing function's own delete to succeed, got {} {:?}",
        released.status, released.body
    );
    let deleted = emulator.delete_function("executor-child").await;
    assert_eq!(
        deleted.status, DELETED_STATUS,
        "expected the child to be deletable once nothing references it, got {} {:?}",
        deleted.status, deleted.body
    );
    assert_eq!(
        emulator.get_function("executor-child").await.status,
        NOT_FOUND_STATUS,
        "expected the released child to be gone"
    );
}

#[tokio::test]
async fn a_configuration_past_a_documented_maximum_is_refused() {
    let emulator = Emulator::new();

    // The documented maxima are stated and tested per member in the state
    // module; what this asserts is that the write answers one on the wire with
    // the service's modelled client error and stores nothing. A sequence holds
    // "an ordered list of 1 to 10 steps", so eleven is one past the maximum.
    let step = json!({ "FunctionId": "c" });
    let refused = emulator
        .put_function(
            "too-many-steps",
            &json!({
                "FunctionType": "SEQUENTIAL_EXECUTOR",
                "SequentialExecutorConfiguration": {
                    "Runtime": "JSONATA",
                    "FunctionList": vec![step.clone(); 11],
                    "TimeoutMilliseconds": 1000,
                },
            }),
        )
        .await;
    assert_eq!(
        (refused.status, refused.error_code.as_str()),
        (BAD_REQUEST_STATUS, BAD_REQUEST_CODE),
        "expected a sequence past the documented maximum to be refused, got {} {:?}",
        refused.status,
        refused.body
    );
    assert_eq!(
        emulator.get_function("too-many-steps").await.status,
        NOT_FOUND_STATUS,
        "expected the refused write to store no function"
    );

    // At the maximum it stores, so the bound is the published one and not a
    // refusal of every sequence.
    let written = emulator
        .put_function(
            "ten-steps",
            &json!({
                "FunctionType": "SEQUENTIAL_EXECUTOR",
                "SequentialExecutorConfiguration": {
                    "Runtime": "JSONATA",
                    "FunctionList": vec![step; 10],
                    "TimeoutMilliseconds": 1000,
                },
            }),
        )
        .await;
    assert_eq!(
        written.status, OK_STATUS,
        "expected a sequence at the documented maximum to be stored, got {} {:?}",
        written.status, written.body
    );
}

#[tokio::test]
async fn a_functions_tags_are_the_ones_the_tagging_surface_reports() {
    let emulator = Emulator::new();
    let written = emulator
        .put_function(
            "tagged",
            &json!({
                "FunctionType": "CUSTOM_OUTPUT",
                "CustomOutputConfiguration": { "Runtime": "JSONATA" },
                "tags": { "Env": "dev" },
            }),
        )
        .await;
    assert_eq!(
        written.status, OK_STATUS,
        "setup: PutFunction must succeed, got {} {:?}",
        written.status, written.body
    );
    let arn = written.get("/Arn").as_str().unwrap_or_default().to_string();
    assert_eq!(
        arn,
        expected_arn("tagged"),
        "expected the function to report the ARN the service derives"
    );

    // Tags live once, keyed by the resource's ARN, so a tag written through the
    // tagging surface is reported by the function's own read.
    let tagged = emulator
        .tag_resource(&arn, json!({ "Team": "video" }))
        .await;
    assert_eq!(
        tagged.status, 204,
        "expected TagResource to succeed on a function ARN, got {} {:?}",
        tagged.status, tagged.body
    );
    assert_eq!(
        emulator.get_function("tagged").await.get("/tags"),
        &json!({ "Env": "dev", "Team": "video" }),
        "expected the function to report the tags written through either surface"
    );

    // And the tags go with the function: the next function of that identifier
    // starts with the ones its own request carried.
    assert_eq!(
        emulator.delete_function("tagged").await.status,
        DELETED_STATUS,
        "expected DeleteFunction to succeed"
    );
    let recreated = emulator
        .put_function(
            "tagged",
            &json!({
                "FunctionType": "CUSTOM_OUTPUT",
                "CustomOutputConfiguration": { "Runtime": "JSONATA" },
            }),
        )
        .await;
    assert_eq!(
        recreated.get("/tags"),
        &json!({}),
        "expected the deleted function's tags to have been released, got {:?}",
        recreated.get("/tags")
    );
}
