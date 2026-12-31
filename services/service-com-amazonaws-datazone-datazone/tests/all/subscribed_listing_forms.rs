// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `forms` a SUBSCRIBED asset listing reports.
//!
//! The rule under test, asserted over a TABLE of published entities rather than one request:
//! every reader of a subscribed asset listing — the ask for access (the subscription-REQUEST
//! surface) and the ACCESS that ask was granted (every operation that reports a stored
//! SUBSCRIPTION) alike — reports, as the modelled `Forms` string, ONE document: the form
//! DataZone itself writes about the published entity, stating how that entity is named and,
//! where it has one, how it is described. The service generates that form, so a subscription
//! surface reports a document even for an entity carrying no metadata form of its own, and the
//! producer's own metadata forms — the catalog's record of the published entity — never appear
//! there.
//!
//! The CATALOG's own read of the same listing revision is asserted beside each case, where
//! those producer forms ARE reported, keyed by the `formName` each is addressed by: the two
//! surfaces read one published revision and each reports its own document from it.
//!
//! Every assertion is made on the HTTP answer alone: the subscription-request create and its
//! reader, the LISTING of the asks a domain holds, the accept that grants a pending ask, and
//! the list, the read, the cancel and the revoke the granted subscription is reported through.
//! A handler that rebuilds the document from the producer's entity record as it stands now,
//! that projects the producer's forms into a subscription, or that leaves the member out of a
//! summary, fails here.

use crate::harness::{attribute_project_to, Emulator, DESIGNATION_PROJECT_CONTRIBUTOR};
use serde_json::{json, Value};
use service_com_amazonaws_datazone_datazone::state::{
    SUBSCRIPTION_REQUEST_STATUS_ACCEPTED, SUBSCRIPTION_REQUEST_STATUS_PENDING,
};

/// `ListingName`'s modelled length bound (smithy_query shape="ListingName"), which is what
/// clips the name a listing records for a longer-named entity.
const LISTING_NAME_MAX_LEN: usize = 64;

/// The form name DataZone reports its own descriptive form under, read from the service's own
/// constant so a drift between it and the value on the wire fails here.
const SERVICE_FORM_NAME: &str =
    service_com_amazonaws_datazone_datazone::state::SUBSCRIBED_LISTING_FORM_NAME;

/// The document a subscribed asset listing's `forms` string must parse to for a published
/// entity the listing records as `name`, described by `description` (empty where it has none):
/// the form DataZone writes about that entity, and nothing the producer attached.
///
/// Shared with [`crate::subscription_requests`], so the two suites cannot assert two
/// different projections of one published revision.
pub(crate) fn subscribed_forms_document(name: &str, description: &str) -> Value {
    let mut content = serde_json::Map::new();
    content.insert("name".to_string(), json!(name));
    if !description.is_empty() {
        content.insert("description".to_string(), json!(description));
    }
    let mut document = serde_json::Map::new();
    document.insert(SERVICE_FORM_NAME.to_string(), Value::Object(content));
    Value::Object(document)
}

/// A DataZone user profile id of the form the model admits (smithy_query
/// shape="UserProfileId"), and NOT the one this emulator authenticates the caller as, so a
/// project attributed to it is one the caller does not own and an ask against its listing
/// awaits a decision.
pub(crate) const ANOTHER_OWNER: &str = "a21c5b80-2d3e-4f11-8ab7-0c1d2e3f4a5c";

/// One published entity and what the rule says every reader of its subscribed listing
/// reports for it.
struct FormsCase {
    label: &'static str,
    /// The `CreateAsset` body, minus `owningProjectIdentifier` (filled by the fixture).
    asset: Value,
    /// The name the LISTING records for it — the entity's own, clipped to the listing's
    /// modelled bound — which is what the service's own form states about it.
    expect_name: String,
    /// The description the listing records, empty when the entity has none.
    expect_description: String,
    /// The document a read of the LISTING must report under `item.assetListing.forms`: the
    /// forms the published revision captured, keyed by form name. Absent when the entity
    /// carries no form at all.
    expect_catalog_forms: Option<Value>,
}

/// The rows differ along what the rule generalises over: whether the published entity
/// carries no form, one form or several, whether a form's content is JSON or not, whether a
/// form carries the service's own form name, whether the entity is described, and whether its
/// name fits the listing's own bound.
fn forms_cases() -> Vec<FormsCase> {
    let long_name = "quarterly-orders-fact-table-".repeat(4);
    vec![
        FormsCase {
            label: "an entity with no form and no description",
            asset: json!({ "name": "plain-asset" }),
            expect_name: "plain-asset".to_string(),
            expect_description: String::new(),
            expect_catalog_forms: None,
        },
        FormsCase {
            label: "a described entity carrying one JSON form",
            asset: json!({
                "name": "orders-table",
                "description": "the orders fact table",
                "formsInput": [{
                    "formName": "Feed",
                    "content": "{\"region_code\":\"emea\",\"refresh\":\"hourly\"}",
                }],
            }),
            expect_name: "orders-table".to_string(),
            expect_description: "the orders fact table".to_string(),
            expect_catalog_forms: Some(json!({
                "Feed": { "region_code": "emea", "refresh": "hourly" },
            })),
        },
        FormsCase {
            label: "a described entity carrying two forms, one of them not JSON",
            asset: json!({
                "name": "shipments-table",
                "description": "d".repeat(512),
                "formsInput": [
                    { "formName": "OwnershipForm", "content": "{\"owner\":\"data-eng\"}" },
                    { "formName": "Plain", "content": "not json" },
                ],
            }),
            expect_name: "shipments-table".to_string(),
            expect_description: "d".repeat(512),
            expect_catalog_forms: Some(json!({
                "OwnershipForm": { "owner": "data-eng" },
                "Plain": "not json",
            })),
        },
        FormsCase {
            label: "an undescribed entity whose name is longer than a listing's bound",
            asset: json!({
                "name": long_name.clone(),
                "formsInput": [{ "formName": "NoContent" }],
            }),
            expect_name: long_name.chars().take(LISTING_NAME_MAX_LEN).collect(),
            expect_description: String::new(),
            expect_catalog_forms: Some(json!({ "NoContent": Value::Null })),
        },
        FormsCase {
            label: "a described entity whose form content is a JSON array",
            asset: json!({
                "name": "partitions-asset",
                "description": "the partitions the table is split on",
                "formsInput": [{
                    "formName": "Partitions",
                    "content": "[\"dt\",\"region\"]",
                }],
            }),
            expect_name: "partitions-asset".to_string(),
            expect_description: "the partitions the table is split on".to_string(),
            expect_catalog_forms: Some(json!({ "Partitions": ["dt", "region"] })),
        },
        FormsCase {
            label: "an entity carrying a form named after the service's own form",
            asset: json!({
                "name": "collision-asset",
                "description": "a producer form claims the service's form name",
                "formsInput": [{
                    "formName": SERVICE_FORM_NAME,
                    "content": "{\"name\":\"a name the producer wrote\"}",
                }],
            }),
            expect_name: "collision-asset".to_string(),
            expect_description: "a producer form claims the service's form name".to_string(),
            expect_catalog_forms: Some(json!({
                SERVICE_FORM_NAME: { "name": "a name the producer wrote" },
            })),
        },
    ]
}

/// Create the asset type every case publishes against, answering nothing: the type carries
/// the empty `formsInput` the docs allow, so what a case varies is the ASSET's forms.
pub(crate) async fn asset_type(dz: &Emulator, domain: &str, producer: &str, name: &str) {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/asset-types"),
            Some(json!({
                "name": name,
                "owningProjectIdentifier": producer,
                "formsInput": {},
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating asset type {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
}

/// Publish `asset` (a `CreateAsset` body) owned by `producer` into the catalog, answering
/// the asset id and the listing id the change set recorded it under.
pub(crate) async fn publish(
    dz: &Emulator,
    domain: &str,
    producer: &str,
    type_name: &str,
    mut asset: Value,
) -> (String, String) {
    asset["owningProjectIdentifier"] = json!(producer);
    asset["typeIdentifier"] = json!(type_name);
    let created = dz
        .call("POST", &format!("/v2/domains/{domain}/assets"), Some(asset))
        .await;
    assert_eq!(
        created.status, 201,
        "creating the asset: expected 201, got {} {:?}",
        created.status, created.body
    );
    let asset_id = created.s("id");
    let published = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/listings/change-set"),
            Some(json!({
                "entityIdentifier": asset_id,
                "entityType": "ASSET",
                "action": "PUBLISH",
            })),
        )
        .await;
    assert_eq!(
        published.status, 200,
        "publishing the asset: expected 200, got {} {:?}",
        published.status, published.body
    );
    (asset_id, published.s("listingId"))
}

/// The document the `Forms` string at `pointer` within `body` parses to, or `None` when the
/// member is absent — so a case asserts the member's absence rather than some empty stand-in
/// for it.
pub(crate) fn forms_at(body: &Value, pointer: &str) -> Option<Value> {
    body.pointer(pointer).and_then(Value::as_str).map(|forms| {
        serde_json::from_str::<Value>(forms)
            .unwrap_or_else(|_| panic!("the forms member is a JSON document, got {forms:?}"))
    })
}

/// Ask for access to `listing` on behalf of `principal`, answering the create's response.
pub(crate) async fn ask(dz: &Emulator, domain: &str, listing: &str, principal: &str) -> Value {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/subscription-requests"),
            Some(json!({
                "subscribedPrincipals": [{ "project": { "identifier": principal } }],
                "subscribedListings": [{ "identifier": listing }],
                "requestReason": "the consumer needs the published asset",
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "asking for access to {listing:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.body
}

#[tokio::test]
async fn a_subscribed_listing_reports_the_published_revisions_form_output() {
    let dz = Emulator::new();
    let domain = dz.available_domain("subscribed-listing-forms").await;
    let producer = dz.project(&domain, "producer").await;

    for (index, case) in forms_cases().into_iter().enumerate() {
        let type_name = format!("FormsCaseType{index}");
        asset_type(&dz, &domain, &producer, &type_name).await;
        let (asset_id, listing) =
            publish(&dz, &domain, &producer, &type_name, case.asset.clone()).await;
        let expected = Some(subscribed_forms_document(
            &case.expect_name,
            &case.expect_description,
        ));

        // The ask itself: the caller owns the producing project, so it resolves when it is
        // made and the access it asks for is granted with it.
        let created = ask(&dz, &domain, &listing, &producer).await;
        assert_eq!(
            created.get("status").and_then(Value::as_str),
            Some(SUBSCRIPTION_REQUEST_STATUS_ACCEPTED),
            "case {:?}: the owner's own ask resolves when it is made, got {created:?}",
            case.label
        );
        assert_eq!(
            created
                .pointer("/subscribedListings/0/name")
                .and_then(Value::as_str),
            Some(case.expect_name.as_str()),
            "case {:?}: the ask records the published entity, got {created:?}",
            case.label
        );
        assert_eq!(
            created
                .pointer("/subscribedListings/0/description")
                .and_then(Value::as_str),
            Some(case.expect_description.as_str()),
            "case {:?}: and the description that entity's revision recorded, got {created:?}",
            case.label
        );
        assert_eq!(
            forms_at(&created, "/subscribedListings/0/item/assetListing/forms"),
            expected,
            "case {:?}: the create reports the form DataZone writes about the published \
             entity, got {created:?}",
            case.label
        );

        // The reader of the same record reports the same document.
        let request_id = created
            .get("id")
            .and_then(Value::as_str)
            .expect("the created request reports an id")
            .to_string();
        let read = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/subscription-requests/{request_id}"),
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {:?}: reading the request back: expected 200, got {} {:?}",
            case.label, read.status, read.body
        );
        assert_eq!(
            forms_at(&read.body, "/subscribedListings/0/item/assetListing/forms"),
            expected,
            "case {:?}: the reader reports the same forms the create did, got {:?}",
            case.label,
            read.body
        );

        // The access the resolved ask granted is read through the subscription surface,
        // which reports that same document — listed, read by id, and given up.
        let listed = dz
            .call("GET", &format!("/v2/domains/{domain}/subscriptions"), None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: listing subscriptions: expected 200, got {} {:?}",
            case.label, listed.status, listed.body
        );
        let held = listed
            .body
            .get("items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|item| {
                        item.pointer("/subscribedListing/id").and_then(Value::as_str)
                            == Some(listing.as_str())
                    })
                    .cloned()
                    .collect::<Vec<Value>>()
            })
            .unwrap_or_default();
        assert_eq!(
            held.len(),
            1,
            "case {:?}: the resolved ask granted exactly one subscription on {listing:?}, got \
             {:?}",
            case.label,
            listed.body
        );
        assert_eq!(
            forms_at(&held[0], "/subscribedListing/item/assetListing/forms"),
            expected,
            "case {:?}: the listed subscription reports that same document, got {:?}",
            case.label,
            held[0]
        );
        let subscription = held[0]
            .get("id")
            .and_then(Value::as_str)
            .expect("a listed subscription reports an id")
            .to_string();

        let subscription_read = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/subscriptions/{subscription}"),
                None,
            )
            .await;
        assert_eq!(
            subscription_read.status, 200,
            "case {:?}: reading the subscription: expected 200, got {} {:?}",
            case.label, subscription_read.status, subscription_read.body
        );
        assert_eq!(
            forms_at(
                &subscription_read.body,
                "/subscribedListing/item/assetListing/forms"
            ),
            expected,
            "case {:?}: the subscription read reports that same document, got {:?}",
            case.label,
            subscription_read.body
        );

        let cancelled = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/subscriptions/{subscription}/cancel"),
                None,
            )
            .await;
        assert_eq!(
            cancelled.status, 200,
            "case {:?}: cancelling the subscription: expected 200, got {} {:?}",
            case.label, cancelled.status, cancelled.body
        );
        assert_eq!(
            forms_at(&cancelled.body, "/subscribedListing/item/assetListing/forms"),
            expected,
            "case {:?}: the cancel reports that same document, got {:?}",
            case.label,
            cancelled.body
        );

        // And the CATALOG's own read of the same listing reports the forms that revision
        // captured instead — the producer's own metadata forms, keyed by form name, which no
        // subscription surface reports.
        let catalog = dz
            .call("GET", &format!("/v2/domains/{domain}/listings/{listing}"), None)
            .await;
        assert_eq!(
            catalog.status, 200,
            "case {:?}: reading the listing: expected 200, got {} {:?}",
            case.label, catalog.status, catalog.body
        );
        assert_eq!(
            forms_at(&catalog.body, "/item/assetListing/forms"),
            case.expect_catalog_forms,
            "case {:?}: the catalog read reports the forms the published revision captured, \
             got {:?}",
            case.label,
            catalog.body
        );
        assert_eq!(
            catalog
                .body
                .pointer("/item/assetListing/assetId")
                .and_then(Value::as_str),
            Some(asset_id.as_str()),
            "case {:?}: and reports them for the asset that was published, got {:?}",
            case.label,
            catalog.body
        );
    }
}

/// The asks `domain` holds with the status `status`, as `ListSubscriptionRequests` reports
/// them: a listing names its filter explicitly, because a request naming no `status` is
/// answered with the PENDING asks alone ([`crate::subscription_request_listing`]).
async fn listed_asks(dz: &Emulator, domain: &str, status: &str) -> Vec<Value> {
    let listed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/subscription-requests?status={status}"),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the {status} asks: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("the listing reports its asks under items, got {:?}", listed.body))
}

/// The listed summary of the ask `request` among `items`.
fn summary_of<'a>(items: &'a [Value], request: &str, label: &str) -> &'a Value {
    items
        .iter()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(request))
        .unwrap_or_else(|| {
            panic!("case {label:?}: the listing reports the ask {request:?}, got {items:?}")
        })
}

#[tokio::test]
async fn the_listing_of_subscription_requests_reports_each_asks_published_forms() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz
        .available_domain("listed-subscribed-listing-forms")
        .await;
    let producer = dz.project(&domain, "producer").await;
    let consumer = dz.project(&domain, "consumer").await;

    // One ask per published entity, each awaiting a decision, so one listing reports them all.
    let mut asked: Vec<(String, &'static str, Option<Value>)> = Vec::new();
    for (index, case) in forms_cases().into_iter().enumerate() {
        let type_name = format!("ListedFormsCaseType{index}");
        asset_type(&dz, &domain, &producer, &type_name).await;
        let (_, listing) = publish(&dz, &domain, &producer, &type_name, case.asset.clone()).await;
        // The producing project belongs to somebody else, so the ask awaits a decision; the
        // caller keeps a membership in it, which is who a decision over what it publishes is
        // taken by.
        attribute_project_to(&engine, &domain, &producer, ANOTHER_OWNER);
        dz.add_member(
            &domain,
            &producer,
            service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID,
            DESIGNATION_PROJECT_CONTRIBUTOR,
        )
        .await;
        let expected = Some(subscribed_forms_document(
            &case.expect_name,
            &case.expect_description,
        ));

        let created = ask(&dz, &domain, &listing, &consumer).await;
        assert_eq!(
            created.get("status").and_then(Value::as_str),
            Some(SUBSCRIPTION_REQUEST_STATUS_PENDING),
            "case {:?}: an ask against somebody else's listing awaits a decision, got \
             {created:?}",
            case.label
        );
        assert_eq!(
            forms_at(&created, "/subscribedListings/0/item/assetListing/forms"),
            expected,
            "case {:?}: the create reports the form DataZone writes about the published \
             entity, got {created:?}",
            case.label
        );
        let request_id = created
            .get("id")
            .and_then(Value::as_str)
            .expect("the created request reports an id")
            .to_string();
        asked.push((request_id, case.label, expected));
    }

    // The LISTING of those asks reports, for every one of them, the document its own create
    // reported: the summary projection reads the same published revision, so no ask is
    // listed without the member and none is listed with another ask's forms.
    let pending = listed_asks(&dz, &domain, SUBSCRIPTION_REQUEST_STATUS_PENDING).await;
    assert_eq!(
        pending.len(),
        asked.len(),
        "the listing reports every ask that was made, got {pending:?}"
    );
    for (request_id, label, expected) in &asked {
        let summary = summary_of(&pending, request_id, label);
        assert_eq!(
            forms_at(summary, "/subscribedListings/0/item/assetListing/forms"),
            *expected,
            "case {label:?}: the listed summary reports the forms the create reported, got \
             {summary:?}"
        );
    }

    // A decision does not change what is published, so the same document is listed once the
    // ask is resolved — on the other side of the status filter.
    let (decided_id, decided_label, decided_forms) = asked
        .first()
        .cloned()
        .expect("the table holds at least one case");
    let accepted = dz
        .call(
            "PUT",
            &format!("/v2/domains/{domain}/subscription-requests/{decided_id}/accept"),
            None,
        )
        .await;
    assert_eq!(
        accepted.status, 200,
        "case {decided_label:?}: accepting the ask: expected 200, got {} {:?}",
        accepted.status, accepted.body
    );
    let resolved = listed_asks(&dz, &domain, SUBSCRIPTION_REQUEST_STATUS_ACCEPTED).await;
    let summary = summary_of(&resolved, &decided_id, decided_label);
    assert_eq!(
        forms_at(summary, "/subscribedListings/0/item/assetListing/forms"),
        decided_forms,
        "case {decided_label:?}: the resolved ask is listed with that same document, got \
         {summary:?}"
    );
}

#[tokio::test]
async fn accepting_a_pending_ask_reports_the_same_forms_the_create_reported() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_domain("accepted-subscribed-listing-forms").await;
    let producer = dz.project(&domain, "producer").await;
    let consumer = dz.project(&domain, "consumer").await;

    for (index, case) in forms_cases().into_iter().enumerate() {
        let type_name = format!("AcceptedFormsCaseType{index}");
        asset_type(&dz, &domain, &producer, &type_name).await;
        let (_, listing) = publish(&dz, &domain, &producer, &type_name, case.asset.clone()).await;
        // The producing project belongs to somebody else, so the ask awaits a decision and
        // there is an accept to take.
        attribute_project_to(&engine, &domain, &producer, ANOTHER_OWNER);
        // The caller still holds a non-owner MEMBERSHIP in it, which is who a decision over
        // what that project publishes is taken by.
        dz.add_member(
            &domain,
            &producer,
            service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID,
            DESIGNATION_PROJECT_CONTRIBUTOR,
        )
        .await;
        let expected = Some(subscribed_forms_document(
            &case.expect_name,
            &case.expect_description,
        ));

        let created = ask(&dz, &domain, &listing, &consumer).await;
        assert_eq!(
            created.get("status").and_then(Value::as_str),
            Some(SUBSCRIPTION_REQUEST_STATUS_PENDING),
            "case {:?}: an ask against somebody else's listing awaits a decision, got \
             {created:?}",
            case.label
        );
        let request_id = created
            .get("id")
            .and_then(Value::as_str)
            .expect("the created request reports an id")
            .to_string();

        let accepted = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/subscription-requests/{request_id}/accept"),
                Some(json!({ "decisionComment": "approved for the quarterly report" })),
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {:?}: accepting the ask: expected 200, got {} {:?}",
            case.label, accepted.status, accepted.body
        );
        assert_eq!(
            forms_at(
                &accepted.body,
                "/subscribedListings/0/item/assetListing/forms"
            ),
            expected,
            "case {:?}: the accept reports the forms the create reported, got {:?}",
            case.label,
            accepted.body
        );

        // The access that accept granted is the consumer's, and every reader of it reports
        // that same document — the reader that WITHDRAWS it too.
        let listed = dz
            .call("GET", &format!("/v2/domains/{domain}/subscriptions"), None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: listing subscriptions: expected 200, got {} {:?}",
            case.label, listed.status, listed.body
        );
        let subscription = listed
            .body
            .get("items")
            .and_then(Value::as_array)
            .and_then(|items| {
                items.iter().find(|item| {
                    item.pointer("/subscribedListing/id").and_then(Value::as_str)
                        == Some(listing.as_str())
                })
            })
            .and_then(|item| item.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the accept granted a subscription on {listing:?}, got {:?}",
                    case.label, listed.body
                )
            })
            .to_string();
        let revoked = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/subscriptions/{subscription}/revoke"),
                None,
            )
            .await;
        assert_eq!(
            revoked.status, 200,
            "case {:?}: revoking the subscription: expected 200, got {} {:?}",
            case.label, revoked.status, revoked.body
        );
        assert_eq!(
            forms_at(&revoked.body, "/subscribedListing/item/assetListing/forms"),
            expected,
            "case {:?}: the revoke reports that same document, got {:?}",
            case.label,
            revoked.body
        );
    }
}
