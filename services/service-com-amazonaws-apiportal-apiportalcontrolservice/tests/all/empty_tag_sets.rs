// SPDX-License-Identifier: CC0-1.0

//! What a response reports under `tags` when the resource it describes carries none.
//!
//! The rule under test: an operation that REPORTS a resource's tag set reports the
//! `tags` member in every case, carrying the entries the resource holds — the empty map
//! when it holds none — so a caller can tell "this resource has no tags" from "this
//! response does not report them". `Tags`' `@length(min: 1, max: 50)`
//! (`smithy_query(query="shape", shape="Tags")`) bounds what a tag WRITE may carry, which
//! is why `TagResource` refuses an empty map on the way in while every read reports one
//! on the way out.
//!
//! The tables span the class rather than one response: the rows cover every operation of
//! this service whose output carries `tags` and that this emulator implements
//! (`CreateProduct`, `GetProduct`, `CreateProductPage`, `GetProductPage`,
//! `GetProductSharingPolicy`, `PutDiscoveryConfiguration`, `GetDiscoveryConfiguration`,
//! `CreatePortal`, `GetPortal` and `ListTagsForResource`), every resource kind the
//! tagging surface addresses, and tag sets of several sizes removed one key at a time or
//! all at once.

use serde_json::{json, Value};

use crate::product_harness::{Answer, Emulator};

/// `Tags`' published `@length`, from `smithy_query(query="shape", shape="Tags")`.
const TAGS_MAX: usize = 50;

/// A policy document a `PutProductSharingPolicy` may carry: what the policy SAYS is not
/// what these rows differ in.
fn sharing_policy_document() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": "arn:aws:iam::111122223333:root"},
            "Action": "apiportal:GetProduct",
        }],
    })
    .to_string()
}

/// A map of `count` distinct tags.
fn tag_map(count: usize) -> Value {
    let mut map = serde_json::Map::new();
    for index in 0..count {
        map.insert(format!("key{index}"), Value::String(format!("value{index}")));
    }
    Value::Object(map)
}

/// Assert that `answer` reports `expected` under `tags` — present, and an object even
/// when it is empty, since a missing member and an empty map are different answers.
fn assert_reported_tags(case: &str, answer: &Answer, expected: &Value) {
    assert!(
        answer.body["tags"].is_object(),
        "case {case:?}: the response must report a tags map, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["tags"], *expected,
        "case {case:?}: expected tags {expected:?}, got {:?}",
        answer.body["tags"]
    );
}

/// Every operation of this service that reports a tag set reports an EMPTY map for a
/// resource that carries none, rather than dropping the member.
#[tokio::test]
async fn every_operation_that_reports_tags_reports_an_empty_map_for_an_untagged_resource() {
    let emulator = Emulator::new();
    let empty = json!({});

    // A product created without tags, read back through its own read and through the
    // tagging surface that addresses it by ARN.
    let created = emulator
        .create_product(&json!({"displayName": "untagged product"}))
        .await;
    assert_eq!(
        created.status, 201,
        "CreateProduct must succeed, got {} {:?}",
        created.status, created.body
    );
    let product_id = created.string("productId").to_string();
    let product_arn = created.string("productArn").to_string();
    assert_reported_tags("CreateProduct, a create carrying no tags", &created, &empty);
    assert_reported_tags(
        "GetProduct, a product carrying no tags",
        &emulator.get_product(&product_id).await,
        &empty,
    );
    assert_reported_tags(
        "ListTagsForResource, a product carrying no tags",
        &emulator.list_tags_for_resource(&product_arn).await,
        &empty,
    );

    // One page of that product, which carries a tag set of its own.
    let page = emulator
        .create_product_page(
            &product_id,
            &json!({"displayContent": {"title": "Overview", "body": "# page"}}),
        )
        .await;
    assert_eq!(
        page.status, 201,
        "CreateProductPage must succeed, got {} {:?}",
        page.status, page.body
    );
    let page_id = page.string("productPageId").to_string();
    let page_arn = page.string("productPageArn").to_string();
    assert_reported_tags("CreateProductPage, a create carrying no tags", &page, &empty);
    assert_reported_tags(
        "GetProductPage, a page carrying no tags",
        &emulator.get_product_page(&product_id, &page_id).await,
        &empty,
    );
    assert_reported_tags(
        "ListTagsForResource, a page carrying no tags",
        &emulator.list_tags_for_resource(&page_arn).await,
        &empty,
    );

    // The sharing policy that product may carry, a tag-carrying sub-resource of its own.
    let policy_arn = format!("{product_arn}/sharingpolicy");
    assert_eq!(
        emulator
            .put_sharing_policy_document(&product_id, &sharing_policy_document())
            .await
            .status,
        200,
        "PutProductSharingPolicy must succeed"
    );
    assert_reported_tags(
        "GetProductSharingPolicy, a policy carrying no tags",
        &emulator.get_product_sharing_policy(&product_id).await,
        &empty,
    );
    assert_reported_tags(
        "ListTagsForResource, a policy carrying no tags",
        &emulator.list_tags_for_resource(&policy_arn).await,
        &empty,
    );

    // The account's discovery configuration, the singleton the discovery operations
    // read and write.
    let put = emulator
        .call(
            "PUT",
            "/discovery-configuration",
            &json!({"discoverySources": ["API_GATEWAY"]}),
        )
        .await;
    assert_eq!(
        put.status, 200,
        "PutDiscoveryConfiguration must succeed, got {} {:?}",
        put.status, put.body
    );
    assert_reported_tags(
        "PutDiscoveryConfiguration, a put carrying no tags",
        &put,
        &empty,
    );
    assert_reported_tags(
        "GetDiscoveryConfiguration, a configuration carrying no tags",
        &emulator
            .call("GET", "/discovery-configuration", &Value::Null)
            .await,
        &empty,
    );

    // A portal created without tags, the other account-level resource the tagging
    // surface addresses by ARN.
    let portal = emulator
        .create_portal(&json!({
            "portalContent": {
                "displayName": "untagged portal",
                "theme": {"customColors": {
                    "backgroundColor": "#ffffff",
                    "navigationColor": "#f2f3f3",
                    "headerColor": "#232f3e",
                    "textColor": "#16191f",
                    "accentColor": "#0073bb",
                    "errorValidationColor": "#d13212",
                }},
            },
            "endpointConfiguration": {"none": {}},
            "authorization": {
                "authorizationConfig": {"none": {}},
                "fineGrainedAccessControl": "DISABLED",
            },
        }))
        .await;
    assert_eq!(
        portal.status, 201,
        "CreatePortal must succeed, got {} {:?}",
        portal.status, portal.body
    );
    let portal_id = portal.string("portalId").to_string();
    let portal_arn = portal.string("portalArn").to_string();
    assert_reported_tags("CreatePortal, a create carrying no tags", &portal, &empty);
    assert_reported_tags(
        "GetPortal, a portal carrying no tags",
        &emulator.get_portal(&portal_id).await,
        &empty,
    );
    assert_reported_tags(
        "ListTagsForResource, a portal carrying no tags",
        &emulator.list_tags_for_resource(&portal_arn).await,
        &empty,
    );
}

/// One row of the removal table: how many tags the resource is given, and how the keys
/// are taken off again.
struct RemovalCase {
    case: &'static str,
    /// The tags written before the removal.
    tags: Value,
    /// Whether the keys come off in one `UntagResource` call or one key per call.
    one_call: bool,
}

fn removal_cases() -> Vec<RemovalCase> {
    vec![
        RemovalCase {
            case: "the only tag the resource carries, removed in one call",
            tags: tag_map(1),
            one_call: true,
        },
        RemovalCase {
            case: "several tags, all named by one call",
            tags: json!({"team": "payments", "tier": "gold", "env": "staging"}),
            one_call: true,
        },
        RemovalCase {
            case: "several tags, removed one key per call",
            tags: json!({"team": "payments", "tier": "gold", "env": "staging"}),
            one_call: false,
        },
        RemovalCase {
            case: "the most tags the Tags bound admits, removed in one call",
            tags: tag_map(TAGS_MAX),
            one_call: true,
        },
    ]
}

/// Taking every tag off a resource is a state a caller can CONFIRM: the reads report the
/// tag set they hold, so a resource left with none reports the empty map rather than
/// falling back to the answer an unreported tag set would give.
#[tokio::test]
async fn a_resource_untagged_to_empty_reports_an_empty_tag_map_again() {
    let emulator = Emulator::new();

    for RemovalCase {
        case,
        tags,
        one_call,
    } in removal_cases()
    {
        // Each row runs against a product and against one of its pages, so the rule is
        // asserted on both kinds of record the tagging surface writes.
        let created = emulator
            .create_product(&json!({"displayName": case, "tags": tags}))
            .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateProduct must succeed, got {} {:?}",
            created.status, created.body
        );
        let product_id = created.string("productId").to_string();
        let product_arn = created.string("productArn").to_string();
        let (page_id, page_arn) = emulator.page_with_title(&product_id, "Overview").await;
        assert_eq!(
            emulator.tag_resource(&page_arn, &tags).await.status,
            204,
            "case {case:?}: TagResource on the page must succeed"
        );

        for (kind, resource_arn) in [("product", &product_arn), ("page", &page_arn)] {
            let written = emulator.list_tags_for_resource(resource_arn).await;
            assert_reported_tags(&format!("{case}, the {kind} before the removal"), &written, &tags);

            let keys: Vec<String> = tags
                .as_object()
                .expect("the row's tag map")
                .keys()
                .cloned()
                .collect();
            if one_call {
                let borrowed: Vec<&str> = keys.iter().map(String::as_str).collect();
                let removed = emulator.untag_resource(resource_arn, &borrowed).await;
                assert_eq!(
                    removed.status, 204,
                    "case {case:?}: UntagResource on the {kind} must answer 204, got {} {:?}",
                    removed.status, removed.body
                );
            } else {
                for key in &keys {
                    let removed = emulator
                        .untag_resource(resource_arn, &[key.as_str()])
                        .await;
                    assert_eq!(
                        removed.status, 204,
                        "case {case:?}: UntagResource({key:?}) on the {kind} must answer 204, \
                         got {} {:?}",
                        removed.status, removed.body
                    );
                }
            }

            let listed = emulator.list_tags_for_resource(resource_arn).await;
            assert_reported_tags(
                &format!("{case}, the {kind} after every key is removed"),
                &listed,
                &json!({}),
            );
        }

        // The resource's own read reports the same emptied tag set as the tagging read.
        assert_reported_tags(
            &format!("{case}, GetProduct after every key is removed"),
            &emulator.get_product(&product_id).await,
            &json!({}),
        );
        assert_reported_tags(
            &format!("{case}, GetProductPage after every key is removed"),
            &emulator.get_product_page(&product_id, &page_id).await,
            &json!({}),
        );
    }
}
