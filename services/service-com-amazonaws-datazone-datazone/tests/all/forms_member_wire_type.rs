// SPDX-License-Identifier: CC0-1.0

//! The WIRE TYPE of every response member this service serves that targets the modelled
//! `Forms` shape.
//!
//! The rule under test: `com.amazonaws.datazone#Forms` is a STRING (smithy_query
//! shape="Forms"), so every member targeting it is carried on the wire as a JSON string whose
//! TEXT is the forms document — never as a nested JSON object keyed by form name. A generated
//! SDK deserializes such a member into a string field, so a response that nests the document
//! structurally there cannot be read at all.
//!
//! The members this model declares against that shape, and where each is asserted here:
//!
//! * `SubscribedAssetListing$forms` — reported by every reader of a SUBSCRIBED asset listing:
//!   the ask for access (`CreateSubscriptionRequest`, `GetSubscriptionRequestDetails`,
//!   `ListSubscriptionRequests`), the DECISION that grants it (`AcceptSubscriptionRequest`)
//!   and the access itself (`ListSubscriptions`, `GetSubscription`, `RevokeSubscription`).
//! * `AssetListing$forms` — reported by the catalog's own read of the published listing
//!   (`GetListing`).
//! * `AssetListingItem$forms` — reported by `SearchListings`, which is still a scaffolded
//!   operation in this crate (it answers 501), so no surface serves that member yet and it is
//!   left to that operation's own issue.
//!
//! What is asserted is the member's TYPE and that its text really is the document — nothing
//! about which forms the document names, which each surface's own suite
//! ([`crate::subscribed_listing_forms`]) pins. The subscription surfaces' answers are also held
//! against each other: one published revision has ONE document, so a handler that built its own
//! body instead of reading the shared projection answers a different text here.
//!
//! The table's rows differ along what the rule generalises over: how many metadata forms the
//! published entity carries and whether a form's content is itself a JSON object, an array or
//! plain text, so a projection that handed any of those back structurally fails here.

use crate::harness::{attribute_project_to, Emulator, DESIGNATION_PROJECT_CONTRIBUTOR};
use crate::subscribed_listing_forms::{ask, asset_type, publish, ANOTHER_OWNER};
use serde_json::{json, Value};

/// One published entity, and whether the CATALOG's read of its listing carries a `forms`
/// member at all — the catalog reports the forms the published revision captured, so an entity
/// that attached none has nothing there, while every SUBSCRIPTION surface reports the document
/// the service writes about the entity for all of them.
struct Row {
    label: &'static str,
    /// The `CreateAsset` body, minus the members the fixture fills.
    asset: Value,
    catalog_carries_forms: bool,
}

/// The rows: no form at all, one form whose content is a JSON object, two forms one of which
/// carries text that is no JSON document, and one form whose content is a JSON array.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "an entity attaching no metadata form",
            asset: json!({ "name": "plain-entity" }),
            catalog_carries_forms: false,
        },
        Row {
            label: "an entity attaching one form whose content is a JSON object",
            asset: json!({
                "name": "orders-entity",
                "description": "the orders fact table",
                "formsInput": [{
                    "formName": "Feed",
                    "content": "{\"region_code\":\"emea\",\"refresh\":\"hourly\"}",
                }],
            }),
            catalog_carries_forms: true,
        },
        Row {
            label: "an entity attaching two forms, one of them not a JSON document",
            asset: json!({
                "name": "shipments-entity",
                "description": "the shipments fact table",
                "formsInput": [
                    { "formName": "OwnershipForm", "content": "{\"owner\":\"data-eng\"}" },
                    { "formName": "Plain", "content": "not json" },
                ],
            }),
            catalog_carries_forms: true,
        },
        Row {
            label: "an entity attaching one form whose content is a JSON array",
            asset: json!({
                "name": "partitions-entity",
                "formsInput": [{ "formName": "Partitions", "content": "[\"dt\",\"region\"]" }],
            }),
            catalog_carries_forms: true,
        },
    ]
}

/// Assert that the member at `pointer` of `body` is the modelled `Forms` string — present, a
/// JSON string, and carrying the forms document as its TEXT, so a reader parses the string to
/// reach the document rather than reading the member itself as one — and answer that text.
fn forms_string(case: &str, surface: &str, body: &Value, pointer: &str) -> String {
    let member = body.pointer(pointer);
    assert!(
        member.is_some_and(Value::is_string),
        "case {case:?}: {surface} must carry {pointer} as the modelled Forms string, got \
         {member:?} in {body:?}"
    );
    let text = member.and_then(Value::as_str).unwrap_or_default().to_string();
    let parsed = serde_json::from_str::<Value>(&text);
    assert!(
        parsed.as_ref().is_ok_and(Value::is_object),
        "case {case:?}: {surface}'s {pointer} must carry the forms document as its text, got \
         {text:?}"
    );
    let named_by_forms = parsed
        .as_ref()
        .ok()
        .and_then(Value::as_object)
        .is_some_and(|document| document.keys().all(|name| !name.is_empty()));
    assert!(
        named_by_forms,
        "case {case:?}: {surface}'s {pointer} document names each form it carries, got {text:?}"
    );
    text
}

/// The id of the subscription held on `listing` among the items `ListSubscriptions` answered.
fn subscription_on<'a>(listed: &'a Value, listing: &str, case: &str) -> &'a Value {
    listed
        .get("items")
        .and_then(Value::as_array)
        .and_then(|items| {
            items.iter().find(|item| {
                item.pointer("/subscribedListing/id").and_then(Value::as_str) == Some(listing)
            })
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: the accept granted a subscription on {listing:?}, got {listed:?}")
        })
}

#[tokio::test]
async fn every_served_forms_member_is_carried_as_the_modelled_string() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_domain("forms-member-wire-type").await;
    let producer = dz.project(&domain, "producer").await;
    let consumer = dz.project(&domain, "consumer").await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.label;
        let type_name = format!("FormsWireTypeKind{index}");
        asset_type(&dz, &domain, &producer, &type_name).await;
        let (_, listing) = publish(&dz, &domain, &producer, &type_name, row.asset.clone()).await;
        // The producing project belongs to somebody else, so the ask awaits a decision and
        // there is an accept to take; the caller keeps a non-owner membership in it, which is
        // who a decision over what that project publishes is taken by.
        attribute_project_to(&engine, &domain, &producer, ANOTHER_OWNER);
        dz.add_member(
            &domain,
            &producer,
            service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID,
            DESIGNATION_PROJECT_CONTRIBUTOR,
        )
        .await;

        // Every surface's answer for this published entity, so the one projection they all
        // read can be held against itself below.
        let mut served: Vec<(&str, String)> = Vec::new();

        // The ask for access, and the reads of it.
        let created = ask(&dz, &domain, &listing, &consumer).await;
        let request_id = created
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the created ask reports an id, got {created:?}"))
            .to_string();
        served.push((
            "the subscription-request create",
            forms_string(
                case,
                "the subscription-request create",
                &created,
                "/subscribedListings/0/item/assetListing/forms",
            ),
        ));
        let read = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/subscription-requests/{request_id}"),
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: reading the ask: expected 200, got {} {:?}",
            read.status, read.body
        );
        served.push((
            "the subscription-request read",
            forms_string(
                case,
                "the subscription-request read",
                &read.body,
                "/subscribedListings/0/item/assetListing/forms",
            ),
        ));
        let listed_asks = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/subscription-requests?status=PENDING"),
                None,
            )
            .await;
        assert_eq!(
            listed_asks.status, 200,
            "case {case:?}: listing the pending asks: expected 200, got {} {:?}",
            listed_asks.status, listed_asks.body
        );
        let summary = listed_asks
            .body
            .get("items")
            .and_then(Value::as_array)
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("id").and_then(Value::as_str) == Some(&*request_id))
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the listing reports the ask {request_id:?}, got {:?}",
                    listed_asks.body
                )
            });
        served.push((
            "the subscription-request listing",
            forms_string(
                case,
                "the subscription-request listing",
                summary,
                "/subscribedListings/0/item/assetListing/forms",
            ),
        ));

        // The DECISION that grants the ask, which reports the subscribed listing too.
        let accepted = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/subscription-requests/{request_id}/accept"),
                None,
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: accepting the ask: expected 200, got {} {:?}",
            accepted.status, accepted.body
        );
        served.push((
            "the accept",
            forms_string(
                case,
                "the accept",
                &accepted.body,
                "/subscribedListings/0/item/assetListing/forms",
            ),
        ));

        // And the access that accept granted, read, listed and withdrawn.
        let listed = dz
            .call("GET", &format!("/v2/domains/{domain}/subscriptions"), None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: listing the subscriptions: expected 200, got {} {:?}",
            listed.status, listed.body
        );
        let held = subscription_on(&listed.body, &listing, case);
        served.push((
            "the subscription listing",
            forms_string(
                case,
                "the subscription listing",
                held,
                "/subscribedListing/item/assetListing/forms",
            ),
        ));
        let subscription = held
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: a listed subscription reports an id, got {held:?}"))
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
            "case {case:?}: reading the subscription: expected 200, got {} {:?}",
            subscription_read.status, subscription_read.body
        );
        served.push((
            "the subscription read",
            forms_string(
                case,
                "the subscription read",
                &subscription_read.body,
                "/subscribedListing/item/assetListing/forms",
            ),
        ));
        let revoked = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/subscriptions/{subscription}/revoke"),
                None,
            )
            .await;
        assert_eq!(
            revoked.status, 200,
            "case {case:?}: revoking the subscription: expected 200, got {} {:?}",
            revoked.status, revoked.body
        );
        served.push((
            "the revoke",
            forms_string(
                case,
                "the revoke",
                &revoked.body,
                "/subscribedListing/item/assetListing/forms",
            ),
        ));

        // One published revision, one document: every reader of the SUBSCRIBED listing reads
        // the same projection, so a handler that built its own body — the shape of the defect
        // this suite guards — would answer a different text here.
        let (first_surface, first_text) = served
            .first()
            .cloned()
            .expect("the case asserted at least one surface");
        for (surface, text) in &served {
            assert_eq!(
                text, &first_text,
                "case {case:?}: {surface} must report the same Forms text {first_surface} \
                 reports, got {text:?}"
            );
        }

        // The CATALOG's own read of the same listing reports its own document under the same
        // modelled shape — a string there too, for every entity that attached a form at all.
        let catalog = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/listings/{listing}"),
                None,
            )
            .await;
        assert_eq!(
            catalog.status, 200,
            "case {case:?}: reading the listing: expected 200, got {} {:?}",
            catalog.status, catalog.body
        );
        if row.catalog_carries_forms {
            // Its own document — the forms the published revision captured — so only the
            // member's type is held against the subscription surfaces' here.
            forms_string(
                case,
                "the catalog read",
                &catalog.body,
                "/item/assetListing/forms",
            );
        } else {
            let member = catalog.body.pointer("/item/assetListing/forms");
            assert!(
                member.is_none(),
                "case {case:?}: the catalog read of an entity attaching no form carries no \
                 forms member, got {member:?}"
            );
        }
    }
}
