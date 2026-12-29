// SPDX-License-Identifier: CC0-1.0

//! Amazon MQ as an OWNING service of this API.
//!
//! The rule under test: this API is a per-ARN VIEW over the owning service's own tag store.
//! For every ARN of a request, the service that owns the ARN's namespace resolves it and
//! holds its tags — so a tag written here is the tag that service reports, a tag that
//! service wrote is discoverable here, and an ARN of a kind that service tags but holds no
//! resource for is reported in `FailedResourcesMap` keyed by that ARN, carrying that
//! service's own HTTP status, error code and message, while every other ARN of the same
//! batch is written.
//!
//! Amazon MQ holds the tag set of a broker and of a configuration, so each of those records
//! is the one tag home: `mq:ListTags`, `GetResources` and the tag writes of both APIs read
//! and write ONE set.
//!
//! Every test drives the real wire path over ONE engine carrying both services, which is how
//! the emulator runs: this API's awsJson front door (`POST /` with an `X-Amz-Target`) and
//! Amazon MQ's restJson1 one (`/v1/configurations`, `/v1/brokers`, `/v1/tags/{ResourceArn}`).
//!
//! The tables span what the rule generalises over: the KIND of MQ resource (a configuration
//! and a broker), how many tags it carries and where they came from (its create, this API,
//! MQ's own `CreateTags`), and the ways an ARN of this namespace can name no resource — an
//! id of the right shape that was never minted, a configuration whose delete retired its id,
//! and a resource id that exists under the OTHER taggable kind. The resource nobody created,
//! batched beside one live resource, is one row.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_mq_mq as owner_mq;
use service_com_amazonaws_resourcegroupstaggingapi_resourcegroupstaggingapi_20170126::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and therefore the one both endpoints
/// serve. Deliberately not either service's fallback Region, so an ARN or a projection that
/// ignored the request's credential scope would be visible.
const REGION: &str = "eu-west-2";

/// The SigV4 signing names the router routes on.
const TAGGING: &str = "tagging";
const MQ: &str = "mq";

/// A router carrying the tagging API and Amazon MQ over ONE engine — the arrangement
/// `core/router` builds.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The tests exercise handler behaviour, not SigV4: the `Authorization` header below is
    // present because it is what routes a request to a signing name, not to be verified.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(owner_mq::EmulatedService::new(engine));
    router
}

/// Dispatch one request and return its HTTP status, its headers and its body bytes.
async fn dispatch_raw(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    signing_name: &str,
    target: Option<&str>,
    content_type: &str,
    body: Option<Value>,
) -> (u16, http::HeaderMap, bytes::Bytes) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", content_type)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        );
    if let Some(target) = target {
        builder = builder.header("x-amz-target", target);
    }
    let body = body.map_or_else(bytes::Bytes::new, |json| {
        bytes::Bytes::from(json.to_string())
    });
    let request = builder.body(body).expect("a well-formed test request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    (status, headers, response.into_body())
}

/// Dispatch one request and return its HTTP status and parsed body. An empty body parses as
/// `null`.
async fn dispatch(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    signing_name: &str,
    target: Option<&str>,
    content_type: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let (status, _headers, bytes) =
        dispatch_raw(router, method, uri, signing_name, target, content_type, body).await;
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// One tagging-API operation.
async fn tagging(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    dispatch(
        router,
        "POST",
        "/",
        TAGGING,
        Some(&format!("ResourceGroupsTaggingAPI_20170126.{operation}")),
        "application/x-amz-json-1.1",
        Some(body),
    )
    .await
}

/// One tagging-API operation that must answer 200.
async fn tagging_ok(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, parsed) = tagging(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must answer 200, got {status} with body {parsed}"
    );
    parsed
}

/// One Amazon MQ operation, on its restJson1 front door.
async fn mq(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
    dispatch(router, method, uri, MQ, None, "application/json", body).await
}

/// One Amazon MQ operation, also reporting the error code a restJson1 client branches on: the
/// `x-amzn-errortype` header, falling back to the body's `__type`, as a bare shape name.
async fn mq_with_code(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, String, Value) {
    let (status, headers, bytes) =
        dispatch_raw(router, method, uri, MQ, None, "application/json", body).await;
    let parsed: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    let header_code = headers
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let code = if header_code.is_empty() {
        parsed
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    } else {
        header_code
    };
    // An error type is sent as a shape id or a bare name; the name is what a client matches on.
    let code = code
        .rsplit(['#', '/', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    (status, code, parsed)
}

/// The message a restJson1 error carries, whichever casing the envelope spells it with.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// A tag map as Amazon MQ's wire carries it: `tags` is a map of strings.
fn tag_object(pairs: &[(&str, &str)]) -> Value {
    json!(pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), json!(value)))
        .collect::<serde_json::Map<String, Value>>())
}

/// The tag map Amazon MQ's own `ListTags` reports for one ARN.
async fn mq_tags(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let (status, body) = mq(router, "GET", &format!("/v1/tags/{arn}"), None).await;
    assert_eq!(
        status, 200,
        "mq:ListTags({arn}) must answer 200, got {status} with body {body}"
    );
    body.get("tags")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// `mq:CreateTags`: that service's OWN tag write.
async fn mq_tag(router: &MultiServiceRouter, arn: &str, tags: &[(&str, &str)]) -> (u16, Value) {
    mq(
        router,
        "POST",
        &format!("/v1/tags/{arn}"),
        Some(json!({ "tags": tag_object(tags) })),
    )
    .await
}

/// The ARNs of a `GetResources` page, in the order the service returned them.
fn page_arns(body: &Value) -> Vec<String> {
    body["ResourceTagMappingList"]
        .as_array()
        .unwrap_or_else(|| panic!("a GetResources body with no ResourceTagMappingList: {body}"))
        .iter()
        .map(|mapping| {
            mapping["ResourceARN"]
                .as_str()
                .unwrap_or_else(|| panic!("a mapping with no ResourceARN: {mapping}"))
                .to_string()
        })
        .collect()
}

/// The tag map a `GetResources` page reports for one ARN.
fn page_tags(body: &Value, arn: &str) -> BTreeMap<String, String> {
    let mapping = body["ResourceTagMappingList"]
        .as_array()
        .unwrap_or_else(|| panic!("a GetResources body with no ResourceTagMappingList: {body}"))
        .iter()
        .find(|mapping| mapping["ResourceARN"] == json!(arn))
        .unwrap_or_else(|| panic!("{arn} is not in the page: {body}"));
    mapping["Tags"]
        .as_array()
        .unwrap_or_else(|| panic!("a mapping with no Tags: {mapping}"))
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().expect("Tag.Key").to_string(),
                tag["Value"].as_str().expect("Tag.Value").to_string(),
            )
        })
        .collect()
}

/// `GetResources` restricted to one ARN.
async fn resources_for(router: &MultiServiceRouter, arn: &str) -> Value {
    tagging_ok(router, "GetResources", json!({ "ResourceARNList": [arn] })).await
}

/// The ARNs `GetResources` reports for one request, sorted.
async fn query_arns(router: &MultiServiceRouter, request: Value) -> Vec<String> {
    let body = tagging_ok(router, "GetResources", request).await;
    let mut arns = page_arns(&body);
    arns.sort();
    arns
}

/// A tag map as the expected `BTreeMap`.
fn expected(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// The taggable record types Amazon MQ holds a tag set for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Configuration,
    Broker,
}

/// One MQ resource a case drives the loop over: the kind, the name its create carries and
/// the tags it already holds before this API touches it.
struct Row {
    case: &'static str,
    kind: Kind,
    name: &'static str,
    /// The tags the resource's create carried.
    created_with: &'static [(&'static str, &'static str)],
}

/// The resources the tables below span: BOTH taggable kinds, and the tag counts a create can
/// carry (none, one, several).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a configuration created with one tag",
            kind: Kind::Configuration,
            name: "tagged-configuration",
            created_with: &[("sim2real", "seeded")],
        },
        Row {
            case: "a configuration created with three tags",
            kind: Kind::Configuration,
            name: "Billing.Pipeline-v2",
            created_with: &[
                ("Environment", "prod"),
                ("Project", "project1"),
                ("owner", "billing"),
            ],
        },
        Row {
            case: "a configuration created with no tags",
            kind: Kind::Configuration,
            name: "untagged-configuration",
            created_with: &[],
        },
        Row {
            case: "a broker created with one tag",
            kind: Kind::Broker,
            name: "tagged-broker",
            created_with: &[("sim2real", "seeded")],
        },
    ]
}

/// Create one row's resource through Amazon MQ's own API, answering the ARN that service
/// minted and the id it carries.
///
/// A `CreateBroker` body carries the members the model requires plus the one administrative
/// user Amazon MQ requires of a broker; a `CreateConfiguration` body carries its `Name` and
/// `EngineType`.
async fn create(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let (path, mut body, arn_member, id_member) = match row.kind {
        Kind::Configuration => (
            "/v1/configurations",
            json!({ "name": row.name, "engineType": "ACTIVEMQ" }),
            "arn",
            "id",
        ),
        Kind::Broker => (
            "/v1/brokers",
            json!({
                "brokerName": row.name,
                "engineType": "ACTIVEMQ",
                "deploymentMode": "SINGLE_INSTANCE",
                "hostInstanceType": "mq.t3.micro",
                "publiclyAccessible": false,
                "users": [{ "username": "admin", "password": "SuperSecret123" }],
            }),
            "brokerArn",
            "brokerId",
        ),
    };
    if !row.created_with.is_empty() {
        body["tags"] = tag_object(row.created_with);
    }
    let (status, created) = mq(router, "POST", path, Some(body)).await;
    assert_eq!(
        status, 200,
        "case {:?}: creating the resource must answer 200, got {status} with body {created}",
        row.case
    );
    let arn = created[arn_member]
        .as_str()
        .unwrap_or_else(|| panic!("no {arn_member} in {created}"))
        .to_string();
    let id = created[id_member]
        .as_str()
        .unwrap_or_else(|| panic!("no {id_member} in {created}"))
        .to_string();
    assert!(
        arn.starts_with(&format!("arn:aws:mq:{REGION}:")),
        "case {:?}: the resource must be minted in the serving Region, got {arn}",
        row.case
    );
    (arn, id)
}

/// The tags an MQ create recorded are the resource's own, so `GetResources` reports them with
/// no tagging call in between — and that service's own `ListTags` reports the same pairs,
/// because there is ONE tag set and both operations read it. A resource carrying no tag is in
/// neither answer: "GetResources does not return untagged resources."
#[tokio::test]
async fn create_time_mq_tags_are_reported_by_get_resources() {
    let router = emulator();
    for row in rows() {
        let (arn, _) = create(&router, &row).await;
        let want = expected(row.created_with);

        let page = resources_for(&router, &arn).await;
        let arns = page_arns(&page);
        if row.created_with.is_empty() {
            assert!(
                arns.is_empty(),
                "case {:?}: an untagged resource must not be reported, got {arns:?}",
                row.case
            );
        } else {
            assert_eq!(
                arns,
                vec![arn.clone()],
                "case {:?}: expected exactly one mapping for {arn}, got {arns:?}",
                row.case
            );
            let got = page_tags(&page, &arn);
            assert_eq!(
                got, want,
                "case {:?}: expected GetResources to report {want:?} for {arn}, got {got:?}",
                row.case
            );
            // And the resource is discoverable BY one of the tags its create recorded, which
            // is the query a cost-allocation client reaches MQ resources with.
            let (key, value) = row.created_with[0];
            let selected = query_arns(
                &router,
                json!({ "TagFilters": [{ "Key": key, "Values": [value] }] }),
            )
            .await;
            assert!(
                selected.contains(&arn),
                "case {:?}: expected the tag query {key}={value} to select {arn}, got \
                 {selected:?}",
                row.case
            );
        }

        let echoed = mq_tags(&router, &arn).await;
        assert_eq!(
            echoed, want,
            "case {:?}: expected mq:ListTags to report {want:?} for {arn}, got {echoed:?}",
            row.case
        );
    }
}

/// Amazon MQ holds the tag set of the resource this API is asked to tag, so the resource has
/// ONE tag home: that service's own record. A tag written through this API is immediately the
/// tag `mq:ListTags` reports, the keys the create recorded are left exactly as they were, a
/// tag MQ's own `CreateTags` wrote is reported here, and an untag through this API removes the
/// key from that same record — while the key this API added goes on matching.
#[tokio::test]
async fn tags_written_through_this_api_are_mqs_own_tags() {
    let router = emulator();
    for row in rows() {
        let (arn, _) = create(&router, &row).await;

        let body = tagging_ok(
            &router,
            "TagResources",
            json!({
                "ResourceARNList": [&arn],
                // The cost-centre VALUE is this row's own, so the query below selects this
                // resource alone out of everything the loop has tagged so far.
                "Tags": { "sim2real-costcentre": row.name, "sim2real-owner": "platform" },
            }),
        )
        .await;
        assert_eq!(
            body["FailedResourcesMap"],
            json!({}),
            "case {:?}: expected no failed resource for {arn}, got {}",
            row.case,
            body["FailedResourcesMap"]
        );

        let mut want = expected(row.created_with);
        want.insert("sim2real-costcentre".to_string(), row.name.to_string());
        want.insert("sim2real-owner".to_string(), "platform".to_string());
        let got = mq_tags(&router, &arn).await;
        assert_eq!(
            got, want,
            "case {:?}: expected mq:ListTags to report {want:?} for {arn}, got {got:?}",
            row.case
        );

        // The resource is discoverable BY the tag this API just wrote, among the resources of
        // that service, carrying its whole tag set.
        let selected = query_arns(
            &router,
            json!({
                "TagFilters": [{ "Key": "sim2real-costcentre", "Values": [row.name] }],
                "ResourceTypeFilters": ["mq"],
            }),
        )
        .await;
        assert_eq!(
            selected,
            vec![arn.clone()],
            "case {:?}: expected the tag query to select {arn}, got {selected:?}",
            row.case
        );
        let page = resources_for(&router, &arn).await;
        let got = page_tags(&page, &arn);
        assert_eq!(
            got, want,
            "case {:?}: expected GetResources to report {want:?} for {arn}, got {got:?}",
            row.case
        );

        // A tag written by that service's OWN API lands in the same set.
        let (status, answered) = mq_tag(&router, &arn, &[("sim2real-team", "finance")]).await;
        assert_eq!(
            status, 204,
            "case {:?}: mq:CreateTags must answer 204, got {status} with body {answered}",
            row.case
        );
        want.insert("sim2real-team".to_string(), "finance".to_string());
        let page = resources_for(&router, &arn).await;
        let got = page_tags(&page, &arn);
        assert_eq!(
            got, want,
            "case {:?}: expected GetResources to report {want:?} for {arn}, got {got:?}",
            row.case
        );

        // And an untag through this API removes the key from that one record.
        let body = tagging_ok(
            &router,
            "UntagResources",
            json!({ "ResourceARNList": [&arn], "TagKeys": ["sim2real-owner"] }),
        )
        .await;
        assert_eq!(
            body["FailedResourcesMap"],
            json!({}),
            "case {:?}: expected no failed resource for {arn}, got {}",
            row.case,
            body["FailedResourcesMap"]
        );
        want.remove("sim2real-owner");
        let got = mq_tags(&router, &arn).await;
        assert_eq!(
            got, want,
            "case {:?}: expected the untag to leave {want:?} on {arn}, got {got:?}",
            row.case
        );
        let selected = query_arns(
            &router,
            json!({
                "TagFilters": [{ "Key": "sim2real-owner" }],
                "ResourceTypeFilters": ["mq"],
            }),
        )
        .await;
        assert!(
            selected.is_empty(),
            "case {:?}: expected the removed key to select nothing, got {selected:?}",
            row.case
        );
        // The key this API added and did not remove goes on matching.
        let selected = query_arns(
            &router,
            json!({
                "TagFilters": [{ "Key": "sim2real-costcentre", "Values": [row.name] }],
                "ResourceTypeFilters": ["mq"],
            }),
        )
        .await;
        assert_eq!(
            selected,
            vec![arn.clone()],
            "case {:?}: expected the kept key to go on selecting {arn}, got {selected:?}",
            row.case
        );
    }
}

/// `ResourceTypeFilters` select Amazon MQ resources by the `service[:resourceType]` key their
/// ARN carries: the bare service token selects both kinds, the qualified one selects its own
/// kind, and a type nothing answers to is an empty page, not an error.
#[tokio::test]
async fn resource_type_filters_select_mq_resources() {
    let router = emulator();
    let mut configurations: Vec<String> = Vec::new();
    let mut brokers: Vec<String> = Vec::new();
    for row in rows() {
        let (arn, _) = create(&router, &row).await;
        if row.created_with.is_empty() {
            continue;
        }
        match row.kind {
            Kind::Configuration => configurations.push(arn),
            Kind::Broker => brokers.push(arn),
        }
    }
    let mut both: Vec<String> = configurations.iter().chain(brokers.iter()).cloned().collect();
    both.sort();
    configurations.sort();
    brokers.sort();

    // (case, filters, the ARNs they must select). Source for the key: "the string for each
    // service name and resource type is the same as that embedded in a resource's ARN"
    // (`GetResourcesInput.ResourceTypeFilters`), and an Amazon MQ ARN carries
    // `configuration:<id>` or `broker:<id>`.
    let cases: Vec<(&str, Vec<&str>, Vec<String>)> = vec![
        ("the bare service token", vec!["mq"], both.clone()),
        (
            "the qualified configuration type",
            vec!["mq:configuration"],
            configurations.clone(),
        ),
        (
            "the qualified broker type",
            vec!["mq:broker"],
            brokers.clone(),
        ),
        // Amazon MQ holds no tag set for a user of a broker, so nothing answers to this kind.
        ("a kind nothing tagged", vec!["mq:user"], Vec::new()),
    ];
    for (case, filters, want) in cases {
        let got = query_arns(&router, json!({ "ResourceTypeFilters": filters })).await;
        assert_eq!(
            got, want,
            "case {case:?}: expected ResourceTypeFilters={filters:?} to select {want:?}, got \
             {got:?}"
        );
    }
}

/// An ARN of this namespace that Amazon MQ holds no resource for is answered per RESOURCE,
/// with that service's own refusal: its tagging path classifies an ARN addressing a taggable
/// resource it NEVER held as that MISSING resource (its `NotFoundException`, its 404 and its
/// fixed sentence) and the ARN of a resource it deleted as the bad ARN that value now is
/// (its `BadRequestException`, its 400 and its sentence naming the ARN). The other ARNs of
/// the same batch are tagged, nothing is created for the failed entry, and the same holds
/// for `UntagResources`.
#[tokio::test]
async fn an_unknown_mq_arn_in_a_batch_carries_mqs_own_refusal() {
    let router = emulator();
    let live_row = Row {
        case: "the live configuration of every batch",
        kind: Kind::Configuration,
        name: "live-configuration",
        created_with: &[("sim2real", "seeded")],
    };
    let (live, live_id) = create(&router, &live_row).await;

    // A configuration whose delete retired its id names nothing any more just as an id
    // nobody ever minted does: the rows differ along HOW the ARN comes to name nothing, and
    // carry the refusal that service answers each with.
    let deleted_row = Row {
        case: "the configuration deleted below",
        kind: Kind::Configuration,
        name: "deleted-configuration",
        created_with: &[("sim2real", "seeded")],
    };
    let (deleted, deleted_id) = create(&router, &deleted_row).await;
    let (status, body) = mq(
        &router,
        "DELETE",
        &format!("/v1/configurations/{deleted_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "DeleteConfiguration must answer 200, got {status} with body {body}"
    );

    let account = engine::emulator_account_id();
    let cases: Vec<(&str, String, (u16, &str))> = vec![
        (
            "a configuration id nobody minted",
            format!("arn:aws:mq:{REGION}:{account}:configuration:c-11111111-2222-3333-4444-555555555555"),
            (404, "NotFoundException"),
        ),
        (
            "a broker id nobody minted",
            format!("arn:aws:mq:{REGION}:{account}:broker:b-11111111-2222-3333-4444-555555555555"),
            (404, "NotFoundException"),
        ),
        (
            "a configuration whose delete retired its id",
            deleted.clone(),
            (400, "BadRequestException"),
        ),
        (
            "a live configuration's id read as a broker",
            format!("arn:aws:mq:{REGION}:{account}:broker:{live_id}"),
            (404, "NotFoundException"),
        ),
    ];

    for (case, arn, (expected_status, expected_code)) in cases {
        // Amazon MQ's own refusal for such an ARN, as its own tag mutation words it.
        let (status, code, refused) = mq_with_code(
            &router,
            "POST",
            &format!("/v1/tags/{arn}"),
            Some(json!({"tags": tag_object(&[("probe", "sim2real")])})),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (expected_status, expected_code),
            "case {case:?}: mq:CreateTags must refuse the ARN as that service does, got \
             {status} with body {refused}"
        );
        let sentence = error_message(&refused);

        for (operation, request) in [
            (
                "TagResources",
                json!({
                    "ResourceARNList": [&arn, &live],
                    "Tags": { "batch": "sim2real" },
                }),
            ),
            (
                "UntagResources",
                json!({ "ResourceARNList": [&arn, &live], "TagKeys": ["batch"] }),
            ),
        ] {
            let body = tagging_ok(&router, operation, request).await;
            let failures = body["FailedResourcesMap"]
                .as_object()
                .unwrap_or_else(|| panic!("no FailedResourcesMap in {body}"));
            assert_eq!(
                failures.keys().collect::<Vec<&String>>(),
                vec![&arn],
                "case {case:?} ({operation}): expected exactly {arn} to fail, got {:?}",
                failures.keys().collect::<Vec<&String>>()
            );
            let failure = &failures[&arn];
            assert_eq!(
                (
                    failure["StatusCode"].clone(),
                    failure["ErrorCode"].clone(),
                    failure["ErrorMessage"].clone(),
                ),
                (
                    json!(expected_status),
                    json!(expected_code),
                    json!(sentence)
                ),
                "case {case:?} ({operation}): expected the owning service's own refusal \
                 for {arn}, got {failure}"
            );
        }

        // Nothing was created for the failed entry: that service still refuses the ARN,
        // with the same sentence, holds no tag for it, and no mapping answers to it.
        let (status, code, after) = mq_with_code(
            &router,
            "POST",
            &format!("/v1/tags/{arn}"),
            Some(json!({"tags": tag_object(&[("probe", "sim2real")])})),
        )
        .await;
        assert_eq!(
            (status, code.as_str(), error_message(&after)),
            (expected_status, expected_code, sentence.clone()),
            "case {case:?}: a failed entry must create nothing, got {status} with body {after}"
        );
        let (status, code, listed) = mq_with_code(
            &router,
            "GET",
            &format!("/v1/tags/{arn}"),
            None,
        )
        .await;
        if expected_status == 404 {
            assert_eq!(
                (status, code.as_str(), error_message(&listed)),
                (404, "NotFoundException", sentence.clone()),
                "case {case:?}: an ARN naming no resource must hold no tag, got {status} with \
                 body {listed}"
            );
        } else {
            // That service reports the ARN of a resource it deleted as the empty tag set
            // the deletion left, so the entry holds no tag here either.
            assert_eq!(
                (status, listed["tags"].clone()),
                (200, json!({})),
                "case {case:?}: a deleted resource's ARN must hold no tag, got {status} with \
                 body {listed}"
            );
        }
        let page = resources_for(&router, &arn).await;
        let arns = page_arns(&page);
        assert!(
            arns.is_empty(),
            "case {case:?}: expected no mapping for {arn}, got {arns:?}"
        );
    }

    // The live configuration in every batch above did carry the write, and the last untag
    // removed it again — the per-resource failures changed nothing about it.
    let got = mq_tags(&router, &live).await;
    assert_eq!(
        got,
        expected(&[("sim2real", "seeded")]),
        "the live configuration of the batch must keep its own tags, got {got:?}"
    );
}

/// Amazon MQ's not-found WORDING, pinned literally rather than read back out of whatever
/// that service answered.
///
/// `FailureInfo` reports "the HTTP status code of the common error" beside "any valid error
/// code returned by the … service that hosts the resource that the ARN key represents" and
/// the message accompanying it, so a `FailedResourcesMap` entry is the owning service's
/// refusal verbatim — never a status, a code or prose of this API's own. Amazon MQ words a
/// tagging `ResourceArn` that addresses a taggable resource of its namespace it NEVER held
/// as `NotFoundException` at HTTP 404 (`smithy_query(query="operation",
/// operation="CreateTags")` on the mq model), with a sentence that is ENTIRELY fixed: it
/// interpolates nothing from the request, so the ARN appears only as the map KEY. The ARN
/// of a resource it DELETED is that service's other refusal — `BadRequestException` at HTTP
/// 400, worded with the ARN the request sent — which the last rows below pin.
#[tokio::test]
async fn an_absent_mq_arn_fails_with_mqs_literal_not_found_wording() {
    /// Amazon MQ's fixed sentence for the not-found class, as its own tag operations word
    /// it — no ARN, no id, no account.
    const NOT_FOUND: &str = "Resource was not found";

    let router = emulator();
    let live_row = Row {
        case: "the live configuration of every batch",
        kind: Kind::Configuration,
        name: "literal-wording-configuration",
        created_with: &[("sim2real", "seeded")],
    };
    let (live, _live_id) = create(&router, &live_row).await;

    // A configuration created only to be deleted, so one row's ARN is well formed, was
    // minted by this service, and names nothing any more.
    let retired_row = Row {
        case: "the configuration deleted below",
        kind: Kind::Configuration,
        name: "literal-wording-retired",
        created_with: &[("sim2real", "seeded")],
    };
    let (retired, retired_id) = create(&router, &retired_row).await;
    let (status, body) = mq(
        &router,
        "DELETE",
        &format!("/v1/configurations/{retired_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "DeleteConfiguration must answer 200, got {status} with body {body}"
    );

    let account = engine::emulator_account_id();
    // The rows span what the rule generalises over: BOTH taggable kinds, both resource
    // separator forms AWS writes, and another account in the same Region — every one of
    // them an ARN of this namespace that addresses a taggable kind and names a resource
    // that service NEVER held. The ARN it minted and retired is the row after the loop,
    // where that service answers its other refusal.
    let cases: Vec<(&str, String)> = vec![
        (
            "a configuration id nobody minted, colon form",
            format!(
                "arn:aws:mq:{REGION}:{account}:configuration:\
                 c-aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"
            ),
        ),
        (
            "a configuration id nobody minted, slash form",
            format!(
                "arn:aws:mq:{REGION}:{account}:configuration/\
                 c-aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeef"
            ),
        ),
        (
            "a broker id nobody minted, colon form",
            format!("arn:aws:mq:{REGION}:{account}:broker:b-aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
        ),
        (
            "a broker id nobody minted, slash form",
            format!("arn:aws:mq:{REGION}:{account}:broker/b-aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeef"),
        ),
        (
            "another account's configuration in this Region",
            format!(
                "arn:aws:mq:{REGION}:210987654321:configuration:\
                 c-aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeee0"
            ),
        ),
    ];

    for (case, arn) in cases {
        let body = tagging_ok(
            &router,
            "TagResources",
            json!({
                "ResourceARNList": [&arn, &live],
                "Tags": { "batch": "sim2real" },
            }),
        )
        .await;
        let failures = body["FailedResourcesMap"]
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: no FailedResourcesMap in {body}"));
        assert_eq!(
            failures.keys().collect::<Vec<&String>>(),
            vec![&arn],
            "case {case:?}: expected exactly {arn} to fail, got {:?}",
            failures.keys().collect::<Vec<&String>>()
        );
        let failure = &failures[&arn];
        assert_eq!(
            (
                failure["StatusCode"].clone(),
                failure["ErrorCode"].clone(),
                failure["ErrorMessage"].clone(),
            ),
            (json!(404), json!("NotFoundException"), json!(NOT_FOUND)),
            "case {case:?}: expected the owning service's not-found refusal for {arn}, \
             got {failure}"
        );
        // The sentence is fixed text: nothing of the ARN the request named reaches it.
        let message = failure["ErrorMessage"].as_str().unwrap_or_default();
        assert!(
            !message.contains(&arn) && !message.contains("arn:aws:mq"),
            "case {case:?}: the not-found sentence must interpolate nothing from the \
             request, got {message:?}"
        );

        // The live ARN of the same batch was tagged, so the failure is per RESOURCE and the
        // call itself succeeded.
        let got = mq_tags(&router, &live).await;
        assert_eq!(
            got,
            expected(&[("sim2real", "seeded"), ("batch", "sim2real")]),
            "case {case:?}: the live configuration of the batch must carry the write, \
             got {got:?}"
        );
        let untagged = tagging_ok(
            &router,
            "UntagResources",
            json!({ "ResourceARNList": [&live], "TagKeys": ["batch"] }),
        )
        .await;
        assert_eq!(
            untagged["FailedResourcesMap"],
            json!({}),
            "case {case:?}: untagging the live ARN must fail for nothing, got {untagged}"
        );
    }

    // The ARN that service MINTED and has since deleted takes its other refusal: a bad
    // request naming the value, whose only variable part is the ARN the request sent.
    let case = "a configuration whose delete retired its id";
    let body = tagging_ok(
        &router,
        "TagResources",
        json!({
            "ResourceARNList": [&retired, &live],
            "Tags": { "batch": "sim2real" },
        }),
    )
    .await;
    let failure = &body["FailedResourcesMap"][&retired];
    assert_eq!(
        (
            failure["StatusCode"].clone(),
            failure["ErrorCode"].clone(),
            failure["ErrorMessage"].clone(),
        ),
        (
            json!(400),
            json!("BadRequestException"),
            json!(owner_mq::state::resource_arn_does_not_exist_message(
                &retired
            ))
        ),
        "case {case:?}: expected the owning service's bad-ARN refusal for {retired}, \
         got {failure}"
    );
    let got = mq_tags(&router, &live).await;
    assert_eq!(
        got,
        expected(&[("sim2real", "seeded"), ("batch", "sim2real")]),
        "case {case:?}: the live configuration of the batch must carry the write, got {got:?}"
    );
}
