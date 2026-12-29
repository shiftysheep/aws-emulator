// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the DataZone DATA PRODUCT publication surface: the item set a
//! data-product request is refused over, and the catalog record
//! `CreateListingChangeSet(entityType=DATA_PRODUCT)` publishes.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response body as evidence, so a handler that answered from
//! a hardcoded value instead of from the store would fail here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. An operation taking a data-product item list refuses an item naming an asset the
//!    domain holds no record of — or pinning an asset revision that asset has no record of —
//!    as an invalid REQUEST: HTTP 400 `ValidationException` whose message names neither the
//!    asset nor the revision, and nothing is stored.
//! 2. A PUBLISH change set naming a stored data product records it in its domain's catalog:
//!    the listing is minted at revision 1, `CREATING` until the clock makes the publish due,
//!    and `GetListing` reports it as the `dataProductListing` of the product at the published
//!    revision, grouping the catalog records of the data assets that revision packages.
//! 3. The entity a change set names is resolved against the domain's own data products, so a
//!    product the domain does not hold, or a revision the product has no record of, is
//!    refused with the operation's own `ResourceNotFoundException`.

use crate::harness::Emulator;
use serde_json::{json, Value};

/// The `ValidationException` message DataZone answers a data-product request whose `items`
/// name assets, or asset revisions, the domain holds no record of — fixed text with no
/// variable part (`crate::state::DATA_PRODUCT_ITEMS_INVALID_MESSAGE`).
const ITEMS_INVALID: &str = "One or more assets with versions provided in the input are invalid.";

/// The `ResourceNotFoundException` message DataZone answers for a data product it cannot
/// find (`crate::state::DATA_PRODUCT_NOT_FOUND_MESSAGE`).
const DATA_PRODUCT_NOT_FOUND: &str = "Requested dataProduct cannot be found in domain";

/// The `ResourceNotFoundException` message DataZone answers for a listing it cannot find
/// (`crate::state::ResourceKind::Listing`).
const LISTING_NOT_FOUND: &str = "Listing not found";

/// `ListingId`'s modelled pattern, `^[a-zA-Z0-9_-]{1,36}$` (smithy_query
/// shape="ListingId").
fn is_listing_id(id: &str) -> bool {
    (1..=36).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn products_uri(domain: &str) -> String {
    format!("/v2/domains/{domain}/data-products")
}

fn change_sets_uri(domain: &str) -> String {
    format!("/v2/domains/{domain}/listings/change-set")
}

/// Create `names.len()` catalog assets in `project` and answer their ids.
async fn assets(dz: &Emulator, domain: &str, project: &str, names: &[&str]) -> Vec<String> {
    let mut ids = Vec::new();
    for name in names {
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/assets"),
                Some(json!({
                    "name": name,
                    "typeIdentifier": "amazon.datazone.RelationalTable",
                    "owningProjectIdentifier": project,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "creating asset {name:?}: expected 201, got {} {:?}",
            created.status, created.body
        );
        ids.push(created.s("id"));
    }
    ids
}

/// The `item.dataProductListing` of a `GetListing` answer, or `Value::Null` when the answer
/// reports another arm of the union or none at all.
fn data_product_listing(body: &Value) -> Value {
    body.get("item")
        .and_then(|item| item.get("dataProductListing"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// One data product to publish. The rows differ along what rule 2 generalises over: how many
/// data assets the product packages, whether an item pins the asset's revision, which
/// optional metadata the product carries, and whether a member asset already has a catalog
/// record of its own.
struct PublishCase {
    label: &'static str,
    /// The `CreateDataProduct` body, minus `owningProjectIdentifier` and the `identifier` of
    /// each item, which the test fills with the project and the assets it created.
    product: Value,
    /// Which of the fixture's assets the items name, by index and in order.
    members: Vec<usize>,
    /// Whether the member assets are published on their own terms first.
    publish_members_first: bool,
}

fn publish_cases() -> Vec<PublishCase> {
    vec![
        PublishCase {
            label: "a product packaging one asset",
            product: json!({
                "name": "one-asset product",
                "items": [{ "itemType": "ASSET" }],
            }),
            members: vec![0],
            publish_members_first: false,
        },
        PublishCase {
            label: "a product packaging nothing at all",
            product: json!({ "name": "no-asset product" }),
            members: vec![],
            publish_members_first: false,
        },
        PublishCase {
            label: "three assets, one pinning the asset's revision, with forms and terms",
            product: json!({
                "name": "customer 360 product",
                "description": "everything about customers",
                "formsInput": [{
                    "formName": "ProductNotes",
                    "content": "{\"owner\":\"data-eng\"}",
                }],
                "items": [
                    { "itemType": "ASSET", "revision": "1" },
                    { "itemType": "ASSET" },
                    { "itemType": "ASSET" },
                ],
            }),
            members: vec![0, 1, 2],
            publish_members_first: false,
        },
        PublishCase {
            label: "a product whose member asset is already published on its own",
            product: json!({
                "name": "already-published member",
                "items": [{ "itemType": "ASSET" }],
            }),
            members: vec![1],
            publish_members_first: true,
        },
    ]
}

#[tokio::test]
async fn publishing_a_data_product_records_a_listing_that_groups_its_member_assets() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-publication").await;
    let project = dz.project(&domain, "product owner").await;
    let fixture = assets(&dz, &domain, &project, &["orders", "customers", "payments"]).await;
    let change_sets = change_sets_uri(&domain);

    for case in publish_cases() {
        let mut body = case.product.clone();
        body["owningProjectIdentifier"] = json!(project);
        let member_ids: Vec<String> = case
            .members
            .iter()
            .map(|index| fixture[*index].clone())
            .collect();
        if let Some(items) = body.get_mut("items").and_then(Value::as_array_mut) {
            for (item, member) in items.iter_mut().zip(member_ids.iter()) {
                item["identifier"] = json!(member);
            }
        }
        if case.publish_members_first {
            for member in &member_ids {
                let published = dz
                    .call(
                        "POST",
                        &change_sets,
                        Some(json!({
                            "entityIdentifier": member,
                            "entityType": "ASSET",
                            "action": "PUBLISH",
                        })),
                    )
                    .await;
                assert_eq!(
                    published.status, 200,
                    "case {:?}: publishing the member asset first: got {} {:?}",
                    case.label, published.status, published.body
                );
                dz.await_listing_status(&domain, &published.s("listingId"), "ACTIVE")
                    .await;
            }
        }

        let created = dz
            .call("POST", &products_uri(&domain), Some(body))
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: creating the data product: got {} {:?}",
            case.label, created.status, created.body
        );
        let product_id = created.s("id");

        let answer = dz
            .call(
                "POST",
                &change_sets,
                Some(json!({
                    "entityIdentifier": product_id,
                    "entityType": "DATA_PRODUCT",
                    "action": "PUBLISH",
                })),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: publishing the data product: expected 200, got {} {:?}",
            case.label, answer.status, answer.body
        );
        let listing_id = answer.s("listingId");
        assert!(
            is_listing_id(&listing_id),
            "case {:?}: expected a listingId matching ^[a-zA-Z0-9_-]{{1,36}}$, got {listing_id:?}",
            case.label
        );
        assert_eq!(
            (answer.s("listingRevision").as_str(), answer.s("status").as_str()),
            ("1", "CREATING"),
            "case {:?}: a first publish records revision 1 and is in progress, got {:?}",
            case.label,
            answer.body
        );

        // Rule 2: the catalog reports the published product from the record the change set
        // stored, as the `dataProductListing` arm of the item union.
        let read = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/listings/{listing_id}"),
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {:?}: GetListing on the published product: got {} {:?}",
            case.label, read.status, read.body
        );
        let item = data_product_listing(&read.body);
        assert_eq!(
            item.get("dataProductId").and_then(Value::as_str),
            Some(product_id.as_str()),
            "case {:?}: the listing names the published product, got {item:?}",
            case.label
        );
        assert_eq!(
            item.get("dataProductRevision").and_then(Value::as_str),
            Some(created.s("revision").as_str()),
            "case {:?}: the listing records the published revision, got {item:?}",
            case.label
        );
        assert_eq!(
            item.get("owningProjectId").and_then(Value::as_str),
            Some(project.as_str()),
            "case {:?}: the listing names the product's owning project, got {item:?}",
            case.label
        );
        assert_eq!(
            read.s("name"),
            created.s("name"),
            "case {:?}: the listing is named after the product, got {:?}",
            case.label,
            read.body
        );

        // Rule 2: the member assets are grouped by their own catalog records — one entry per
        // packaged asset, each naming a listing this store really holds.
        let grouped = item
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            grouped.len(),
            member_ids.len(),
            "case {:?}: one grouped record per packaged asset, got {item:?}",
            case.label
        );
        for (member, summary) in member_ids.iter().zip(grouped.iter()) {
            let member_listing = summary
                .get("listingId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                is_listing_id(&member_listing),
                "case {:?}: a grouped record names a listing, got {summary:?}",
                case.label
            );
            // The grouped record is the member asset's OWN catalog record: its own reader
            // agrees about which listing it has, and the listing answers for the revision
            // the group reports.
            let asset = dz
                .call("GET", &format!("/v2/domains/{domain}/assets/{member}"), None)
                .await;
            let reported = asset.body.get("listing").cloned().unwrap_or(Value::Null);
            assert_eq!(
                reported.get("listingId").and_then(Value::as_str),
                Some(member_listing.as_str()),
                "case {:?}: the asset's own reader names the grouped listing, got {reported:?}",
                case.label
            );
            // A member published only as part of the product is in the catalog as part of
            // it rather than on its own terms; one published on its own keeps the status
            // its own publish left.
            let expected_status = if case.publish_members_first {
                "ACTIVE"
            } else {
                "INACTIVE"
            };
            assert_eq!(
                reported.get("listingStatus").and_then(Value::as_str),
                Some(expected_status),
                "case {:?}: the member listing's status, got {reported:?}",
                case.label
            );
            let member_read = dz
                .call(
                    "GET",
                    &format!("/v2/domains/{domain}/listings/{member_listing}"),
                    None,
                )
                .await;
            assert_eq!(
                (
                    member_read.status,
                    member_read.s("listingRevision").as_str()
                ),
                (
                    200,
                    summary
                        .get("listingRevision")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                ),
                "case {:?}: the grouped revision is the member listing's own, got {} {:?}",
                case.label,
                member_read.status,
                member_read.body
            );
        }

        // Rule 2: the publish the clock owed lands, so the product's listing enters the
        // catalog and the record it reports is still the product's.
        let active = dz
            .await_listing_status(&domain, &listing_id, "ACTIVE")
            .await;
        assert_eq!(
            data_product_listing(&active.body)
                .get("dataProductId")
                .and_then(Value::as_str),
            Some(product_id.as_str()),
            "case {:?}: the landed publish still records the product, got {:?}",
            case.label,
            active.body
        );
    }
}

#[tokio::test]
async fn a_published_product_records_the_revision_the_change_set_pins() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-pinned-publication").await;
    let project = dz.project(&domain, "product owner").await;
    let fixture = assets(&dz, &domain, &project, &["first", "second"]).await;

    let created = dz
        .call(
            "POST",
            &products_uri(&domain),
            Some(json!({
                "name": "revised product",
                "owningProjectIdentifier": project,
                "items": [{ "itemType": "ASSET", "identifier": fixture[0] }],
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the data product: got {} {:?}",
        created.status, created.body
    );
    let product_id = created.s("id");
    let revised = dz
        .call(
            "POST",
            &format!("{}/{product_id}/revisions", products_uri(&domain)),
            Some(json!({
                "name": "revised product",
                "items": [
                    { "itemType": "ASSET", "identifier": fixture[0] },
                    { "itemType": "ASSET", "identifier": fixture[1] },
                ],
            })),
        )
        .await;
    assert_eq!(
        revised.status, 201,
        "recording a second revision: got {} {:?}",
        revised.status, revised.body
    );

    // The rows differ along the revision the change set addresses: the one it pins, and the
    // one the product is at when it pins none.
    for (label, pinned, expect_revision, expect_members) in [
        ("the revision the change set pins", Some("1"), "1", 1_usize),
        ("the revision the product is at", None, "2", 2),
    ] {
        let mut body = json!({
            "entityIdentifier": product_id,
            "entityType": "DATA_PRODUCT",
            "action": "PUBLISH",
        });
        if let Some(pinned) = pinned {
            body["entityRevision"] = json!(pinned);
        }
        let answer = dz.call("POST", &change_sets_uri(&domain), Some(body)).await;
        assert_eq!(
            answer.status, 200,
            "case {label:?}: publishing: expected 200, got {} {:?}",
            answer.status, answer.body
        );
        let listing_id = answer.s("listingId");
        let read = dz
            .call(
                "GET",
                &format!(
                    "/v2/domains/{domain}/listings/{listing_id}?listingRevision={}",
                    answer.s("listingRevision")
                ),
                None,
            )
            .await;
        let item = data_product_listing(&read.body);
        assert_eq!(
            item.get("dataProductRevision").and_then(Value::as_str),
            Some(expect_revision),
            "case {label:?}: the listing records the addressed revision, got {item:?}"
        );
        assert_eq!(
            item.get("items").and_then(Value::as_array).map(Vec::len),
            Some(expect_members),
            "case {label:?}: the listing groups that revision's assets, got {item:?}"
        );
        // Waiting for the publish to LAND keeps the next round a fact about the store
        // rather than about how fast the host is.
        dz.await_listing_status(&domain, &listing_id, "ACTIVE").await;
    }
}

#[tokio::test]
async fn a_data_product_change_set_naming_nothing_stored_is_refused_as_modelled() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-change-set-misses").await;
    let project = dz.project(&domain, "product owner").await;
    let fixture = assets(&dz, &domain, &project, &["orders"]).await;

    let created = dz
        .call(
            "POST",
            &products_uri(&domain),
            Some(json!({
                "name": "the one product",
                "owningProjectIdentifier": project,
                "items": [{ "itemType": "ASSET", "identifier": fixture[0] }],
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the data product: got {} {:?}",
        created.status, created.body
    );
    let product_id = created.s("id");

    // The rows differ along WHAT the change set addresses that this store does not hold.
    let rows = vec![
        (
            "a data product identifier nothing created",
            json!({
                "entityIdentifier": "nosuchdataproduct",
                "entityType": "DATA_PRODUCT",
                "action": "PUBLISH",
            }),
            DATA_PRODUCT_NOT_FOUND,
        ),
        (
            "an asset's identifier addressed as a data product",
            json!({
                "entityIdentifier": fixture[0],
                "entityType": "DATA_PRODUCT",
                "action": "PUBLISH",
            }),
            DATA_PRODUCT_NOT_FOUND,
        ),
        (
            "a revision the data product has no record of",
            json!({
                "entityIdentifier": product_id,
                "entityType": "DATA_PRODUCT",
                "action": "PUBLISH",
                "entityRevision": "7",
            }),
            DATA_PRODUCT_NOT_FOUND,
        ),
        (
            "a data product identifier addressed as an asset",
            json!({
                "entityIdentifier": product_id,
                "entityType": "ASSET",
                "action": "PUBLISH",
            }),
            "The given Asset doesn't exist. Try creating Asset before accessing it.",
        ),
        (
            "unpublishing a data product that was never published",
            json!({
                "entityIdentifier": product_id,
                "entityType": "DATA_PRODUCT",
                "action": "UNPUBLISH",
            }),
            LISTING_NOT_FOUND,
        ),
    ];
    for (label, body, message) in rows {
        let answer = dz.call("POST", &change_sets_uri(&domain), Some(body)).await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.as_str(),
                answer.s("message").as_str()
            ),
            (404, "ResourceNotFoundException", message),
            "case {label:?}: expected 404 ResourceNotFoundException {message:?}, got {} {:?}",
            answer.status,
            answer.body
        );
    }

    // The product itself is still publishable, so no refusal above left anything behind.
    let published = dz
        .call(
            "POST",
            &change_sets_uri(&domain),
            Some(json!({
                "entityIdentifier": product_id,
                "entityType": "DATA_PRODUCT",
                "action": "PUBLISH",
            })),
        )
        .await;
    assert_eq!(
        published.status, 200,
        "the stored product must still publish, got {} {:?}",
        published.status, published.body
    );
}

/// One request whose item set names something this store cannot resolve. The rows differ
/// along which item is unresolvable, how many items the list carries, and whether the item
/// names an absent asset or pins an absent revision of a stored one.
struct ItemCase {
    label: &'static str,
    /// A `DataProductName` (len 1..64) for the create each row makes, unique in the domain.
    name: &'static str,
    /// The items, with the fixture's stored asset id filled in where a row names it.
    items: Vec<Value>,
}

#[tokio::test]
async fn an_item_naming_no_stored_asset_is_refused_as_an_invalid_request() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-item-validation").await;
    let project = dz.project(&domain, "product owner").await;
    let fixture = assets(&dz, &domain, &project, &["orders"]).await;
    let stored_asset = fixture[0].clone();

    // The product every `CreateDataProductRevision` row is recorded against, so the rule is
    // asserted over BOTH operations that take an item list.
    let created = dz
        .call(
            "POST",
            &products_uri(&domain),
            Some(json!({
                "name": "item validation product",
                "owningProjectIdentifier": project,
                "items": [{ "itemType": "ASSET", "identifier": stored_asset }],
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the data product: got {} {:?}",
        created.status, created.body
    );
    let product_id = created.s("id");

    let cases = vec![
        ItemCase {
            label: "one item naming an asset nothing created",
            name: "refused-absent-identifier",
            items: vec![json!({ "itemType": "ASSET", "identifier": "nosuchasset000000001" })],
        },
        ItemCase {
            label: "a second item naming an absent asset beside a stored one",
            name: "refused-second-item",
            items: vec![
                json!({ "itemType": "ASSET", "identifier": stored_asset }),
                json!({ "itemType": "ASSET", "identifier": "nosuchasset000000002" }),
            ],
        },
        ItemCase {
            label: "an item pinning a revision the stored asset has no record of",
            name: "refused-absent-revision",
            items: vec![json!({
                "itemType": "ASSET",
                "identifier": stored_asset,
                "revision": "7",
            })],
        },
        ItemCase {
            label: "three items, none of them resolvable",
            name: "refused-three-items",
            items: vec![
                json!({ "itemType": "ASSET", "identifier": "nosuchasset000000003" }),
                json!({ "itemType": "ASSET", "identifier": "nosuchasset000000004" }),
                json!({ "itemType": "ASSET", "identifier": "nosuchasset000000005" }),
            ],
        },
    ];

    for case in cases {
        for (operation, uri, mut body) in [
            (
                "CreateDataProduct",
                products_uri(&domain),
                json!({
                    "name": case.name,
                    "owningProjectIdentifier": project,
                }),
            ),
            (
                "CreateDataProductRevision",
                format!("{}/{product_id}/revisions", products_uri(&domain)),
                json!({ "name": "item validation product" }),
            ),
        ] {
            body["items"] = json!(case.items);
            let answer = dz.call("POST", &uri, Some(body)).await;
            assert_eq!(
                (
                    answer.status,
                    answer.error_code.as_str(),
                    answer.s("message").as_str()
                ),
                (400, "ValidationException", ITEMS_INVALID),
                "case {:?} on {operation}: expected 400 ValidationException {ITEMS_INVALID:?}, \
                 got {} {:?}",
                case.label,
                answer.status,
                answer.body
            );
        }

        // The refusal stored nothing: the name the refused create asked for is still free,
        // and the product it was refused against is still at the revision it was created at.
        let repaired = dz
            .call(
                "POST",
                &products_uri(&domain),
                Some(json!({
                    "name": case.name,
                    "owningProjectIdentifier": project,
                    "items": [{ "itemType": "ASSET", "identifier": stored_asset }],
                })),
            )
            .await;
        assert_eq!(
            repaired.status, 201,
            "case {:?}: the refused create must have stored nothing, got {} {:?}",
            case.label, repaired.status, repaired.body
        );
        let read = dz
            .call(
                "GET",
                &format!("{}/{product_id}", products_uri(&domain)),
                None,
            )
            .await;
        assert_eq!(
            (read.status, read.s("revision").as_str()),
            (200, "1"),
            "case {:?}: the refused revision must have recorded nothing, got {} {:?}",
            case.label,
            read.status,
            read.body
        );
    }
}
