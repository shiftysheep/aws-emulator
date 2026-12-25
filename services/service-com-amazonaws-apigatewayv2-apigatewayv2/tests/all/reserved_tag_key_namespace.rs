// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the tag-key NAMESPACE a customer may not write into, over every
//! operation of this service that writes a tag collection.
//!
//! The rule these cases assert, one level above the recorded case that filed the issue:
//!
//! > **A tag key a request writes may not lie in the `aws:` namespace.** That namespace holds
//! > the tags AWS's own services generate, so a request whose tag collection names a key
//! > beginning with `aws:` — matched however the key cases those letters, and only where the
//! > key BEGINS with them — is refused `400 BadRequestException` carrying the tagging layer's
//! > fixed sentence, which names neither the key, nor the member the collection arrived in,
//! > nor the resource addressed. It is refused by EVERY writer of a tag collection of this
//! > service — the ARN-addressed tag write and every create of a taggable resource — before
//! > any resource is resolved and before anything is stored, so a refused call leaves the
//! > resource's collection exactly as it was and a refused create mints nothing. A key that
//! > merely LOOKS reserved — those letters without the separator, or the prefix anywhere but
//! > at the key's start — is a key of the customer's own and is stored and read back as
//! > written. The reservation is about WHO states the key: AWS's own services write tags in
//! > that namespace through no public API at all — which is how a resource a CloudFormation
//! > stack provisioned carries the records that service keeps about it — so the in-process
//! > path those writes arrive on may name such a key, and nothing a client sends can claim
//! > that path. These cases are a CLIENT's, over the wire; the unit rows beside the rule
//! > (`src/state/tag_key_bound.rs`) carry the service path's half.
//!
//! The rows vary what the rule generalises over: how the prefix is CASED (lower, upper, mixed,
//! capitalised), what follows it (nothing at all, a key one of AWS's own services generates, a
//! plain word), how many entries the collection carries and whether a storable entry sits
//! beside the reserved one, WHICH writer carried the collection (the tag plane on each of the
//! six taggable kinds, and each of the six creates), and — for the other half of the rule —
//! the near misses that are stored.
//!
//! The model states none of this: `Tags` is a map whose key is `__string`
//! (`smithy_query(query="shape", shape="Tags")`), with no `@pattern` and no `@length` on the
//! key, so the namespace is a rule of the resource-tagging layer this plane is fronted by and
//! is asserted here against the wire, through `MultiServiceRouter::dispatch` over a signed
//! request, rather than against a handler called directly.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, call_reading_headers, emulator, error_code};
use crate::domain_name_lifecycle::certificate_arn;
use crate::empty_answer_framing::content_length;
use crate::path_label::addressed;
use crate::portal_lifecycle::portal_content;
use crate::resource_tag_removal::{taggable_resources, Target, TAGS};

/// The error class this refusal carries, in the header a restJson1 client resolves the error
/// shape from. Spelled out here rather than taken from the crate's own constants: a test that
/// asserts a handler's own value back at it cannot catch the wording drifting away from the
/// service's.
const BAD_REQUEST: &str = "BadRequestException";

/// The prefix of the namespace AWS keeps for itself, written out for the same reason.
const RESERVED_PREFIX: &str = "aws:";

/// The sentence a write naming a key in that namespace is refused with — ALL fixed text, so it
/// is written out whole and carries no value of the request.
const RESERVED_KEY_MESSAGE: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";

/// The URI one tag operation of `arn` is addressed at: the ARN is the operation's one path
/// label, percent-encoded the way an SDK client sends it.
fn tags_uri(arn: &str) -> String {
    format!("{TAGS}/{}", addressed(arn))
}

/// A tag collection built from `pairs` — `json!` takes a literal key, and every key here is
/// built from the prefix.
fn tags(pairs: &[(&str, &str)]) -> Value {
    let mut map = serde_json::Map::new();
    for (key, value) in pairs {
        map.insert((*key).to_string(), Value::String((*value).to_string()));
    }
    Value::Object(map)
}

/// Assert one request is refused with the namespace sentence, END TO END: the status, the error
/// class in the header a restJson1 client resolves it from, the body — the exception's one
/// modelled member carrying that sentence, and nothing else — and the length of the envelope.
async fn assert_refused(
    emulator: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) {
    let (status, headers, answered) = call_reading_headers(emulator, method, uri, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {method} {uri}, got {status} {answered}"
    );
    assert_eq!(
        error_code(&answered),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {answered}"
    );
    assert_eq!(
        as_str(&answered, "message"),
        RESERVED_KEY_MESSAGE,
        "case {case:?}: expected the reserved-namespace sentence, got {answered}"
    );
    assert!(
        content_length(&headers).is_some(),
        "case {case:?}: expected the refusal to state the length of the envelope it carries, \
         got {:?}",
        content_length(&headers)
    );
}

/// The collections a write is refused for: how the prefix is cased, what follows it, and what
/// sits beside it.
fn reserved_collections() -> Vec<(String, Value)> {
    let capitalised = format!("A{}", &RESERVED_PREFIX[1..]);
    vec![
        (
            "the prefix as the whole key".to_string(),
            tags(&[(RESERVED_PREFIX, "v")]),
        ),
        (
            "a key one of AWS's own services generates".to_string(),
            tags(&[(
                &format!("{RESERVED_PREFIX}cloudformation:stack-name"),
                "a-stack",
            )]),
        ),
        (
            "the prefix in capitals".to_string(),
            tags(&[(&format!("{}owner", RESERVED_PREFIX.to_uppercase()), "v")]),
        ),
        (
            "the prefix capitalised".to_string(),
            tags(&[(&format!("{capitalised}owner"), "v")]),
        ),
        (
            "a reserved key beside a storable entry".to_string(),
            tags(&[
                ("team", "payments"),
                (&format!("{RESERVED_PREFIX}owner"), "platform"),
            ]),
        ),
    ]
}

#[tokio::test]
async fn a_tag_write_naming_a_reserved_key_is_refused_and_writes_nothing() {
    let emulator = emulator();
    let created = json!({ "team": "payments" });
    let targets = taggable_resources(&emulator, "reserved-keys", &created).await;

    for target in &targets {
        for (form, collection) in reserved_collections() {
            let case = format!("{form} written onto {}", target.kind);
            assert_refused(
                &emulator,
                &case,
                "POST",
                &tags_uri(&target.arn),
                Some(json!({ "tags": collection })),
            )
            .await;
        }
    }

    // Not one refused write reached a record: every resource carries exactly the collection it
    // was created with, so neither the reserved key nor the storable key beside it was stored.
    for target in &targets {
        let case = format!("the tags of {} after the refusals", target.kind);
        assert_eq!(
            reported_tags(&emulator, &case, target).await,
            created,
            "case {case:?}: expected a refused tag write to write nothing"
        );
    }
}

/// One create of a taggable resource: the URI it is addressed at and the members it carries
/// beside its `tags`.
struct CreateRow {
    case: &'static str,
    uri: String,
    members: Value,
}

#[tokio::test]
async fn every_create_that_carries_a_tag_collection_refuses_a_reserved_key() {
    let emulator = emulator();

    // The api the stage row is created under, carrying no tag of its own.
    let (status, api) = call(
        &emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "reserved-key-create-parent", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from the CreateApi the stage row is created under, got {status} {api}"
    );
    let api_id = as_str(&api, "apiId");

    // One row per create of a taggable resource: all six kinds whose modelled shape carries a
    // `Tags` member.
    let rows = vec![
        CreateRow {
            case: "CreateApi",
            uri: "/v2/apis".to_string(),
            members: json!({ "name": "reserved-key-api", "protocolType": "HTTP" }),
        },
        CreateRow {
            case: "CreateStage",
            uri: format!("/v2/apis/{api_id}/stages"),
            members: json!({ "stageName": "reserved-key-stage" }),
        },
        CreateRow {
            case: "CreateVpcLink",
            uri: "/v2/vpclinks".to_string(),
            members: json!({
                "name": "reserved-key-link",
                "subnetIds": ["subnet-0a1b2c3d"]
            }),
        },
        CreateRow {
            case: "CreateDomainName",
            uri: "/v2/domainnames".to_string(),
            members: json!({
                "domainName": "reserved-key.example.com",
                "domainNameConfigurations": [
                    { "certificateArn": certificate_arn("reserved-key") }
                ]
            }),
        },
        CreateRow {
            case: "CreatePortal",
            uri: "/v2/portals".to_string(),
            members: json!({
                "authorization": { "none": {} },
                "endpointConfiguration": { "none": {} },
                "portalContent": portal_content("Reserved Key Portal")
            }),
        },
        CreateRow {
            case: "CreatePortalProduct",
            uri: "/v2/portalproducts".to_string(),
            members: json!({ "displayName": "Reserved Key Product" }),
        },
    ];

    for row in &rows {
        for (form, collection) in reserved_collections() {
            let mut body = row.members.clone();
            body["tags"] = collection;
            let case = format!("{} carrying {form}", row.case);
            assert_refused(&emulator, &case, "POST", &row.uri, Some(body)).await;
        }
    }

    // And nothing was minted: each collection reader reports no resource at all, so a refused
    // create is not a resource carrying a reserved tag key.
    for (case, uri) in [
        ("the VPC links after the refused creates", "/v2/vpclinks"),
        (
            "the domain names after the refused creates",
            "/v2/domainnames",
        ),
        ("the portals after the refused creates", "/v2/portals"),
        (
            "the portal products after the refused creates",
            "/v2/portalproducts",
        ),
    ] {
        let (status, listed) = call(&emulator, "GET", uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the collection reader at {uri}, got {status} \
             {listed}"
        );
        let items = listed
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            items.is_empty(),
            "case {case:?}: expected a refused create to mint nothing, got {listed}"
        );
    }
}

#[tokio::test]
async fn a_key_that_only_looks_reserved_is_stored_and_read_back() {
    // The other half of the rule: the namespace is the prefix at the START of a key, cased any
    // way — so a key carrying those letters anywhere else, or without the separator that ends
    // the prefix, is a key of the customer's own.
    let emulator = emulator();
    let created = json!({ "team": "payments" });
    let targets = taggable_resources(&emulator, "near-miss-keys", &created).await;
    let target = targets
        .first()
        .expect("the api is the first taggable resource");

    let letters = RESERVED_PREFIX.trim_end_matches(':');
    let storable = vec![
        // The prefix's letters without the separator that ends it.
        format!("{letters}-owner"),
        // Another letter between the prefix's letters and its separator.
        format!("{letters}x:owner"),
        // The prefix, but inside the key rather than at its start.
        format!("team:{RESERVED_PREFIX}owner"),
        format!("_{RESERVED_PREFIX}owner"),
        // A character outside ASCII where the prefix would begin.
        format!("é{RESERVED_PREFIX}owner"),
    ];

    let mut expected = created
        .as_object()
        .expect("the created collection is a map")
        .clone();
    for key in &storable {
        let case = format!("the near-miss key {key:?}");
        let (status, answered) = call(
            &emulator,
            "POST",
            &tags_uri(&target.arn),
            Some(json!({ "tags": tags(&[(key.as_str(), "platform")]) })),
        )
        .await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected 204 from TagResource, got {status} {answered}"
        );
        expected.insert(key.clone(), json!("platform"));
    }

    assert_eq!(
        reported_tags(&emulator, "the api after the near-miss writes", target).await,
        Value::Object(expected),
        "case \"the api after the near-miss writes\": expected every near-miss key stored \
         beside the created one"
    );
}

/// The tag collection `target` reports, read BOTH ways and asserted to agree: through
/// `GetTags`, addressed by the very ARN a write was, and through the resource's own reader —
/// one collection, so a refused write cannot be missing from one reader and present in the
/// other. A reader that reports no `tags` member at all reports no tags.
async fn reported_tags(emulator: &MultiServiceRouter, case: &str, target: &Target) -> Value {
    let uri = tags_uri(&target.arn);
    let (status, body) = call(emulator, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetTags at {uri}, got {status} {body}"
    );
    let Some(through_get_tags) = body.get("tags").cloned() else {
        panic!("case {case:?}: expected GetTags to report a tags member, got {body}");
    };

    let (status, body) = call(emulator, "GET", &target.read_uri, None).await;
    assert_eq!(
        status,
        200,
        "case {case:?}: expected 200 reading {} back, got {status} {body}",
        target.read_uri
    );
    let through_own_reader = body.get("tags").cloned().unwrap_or_else(|| json!({}));
    assert_eq!(
        through_get_tags, through_own_reader,
        "case {case:?}: expected GetTags and the resource's own reader to report one collection"
    );
    through_get_tags
}
