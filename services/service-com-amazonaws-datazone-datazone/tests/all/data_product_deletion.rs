// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `DeleteDataProduct`.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the responses as evidence, so a handler that answered from a
//! hardcoded value instead of from the store fails here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. Deleting a stored data product removes the whole record: the call answers 204 with an
//!    empty body, the product stops being readable — at its latest revision and at every
//!    revision number the store had served — and a second delete of the same identifier is
//!    the same miss as one nothing created. The products beside it in the same domain are
//!    untouched.
//! 2. What the removed record backed goes with it: the product leaves the domain's
//!    searchable inventory, and the name it held is free for another product again.
//! 3. A delete is scoped to the domain in the request path and addresses a product by the
//!    identifier that READS it, so an id stored in another domain, in no domain, or spelled
//!    differently is a `ResourceNotFoundException` naming the resource KIND and never the
//!    caller's identifier, and a domain that is not active holds no product to delete.

use crate::harness::{park_domain_unavailable, Emulator};
use serde_json::{json, Value};

/// `DataProductId`'s modelled maximum length, `^[a-zA-Z0-9_-]{1,36}$` (smithy_query
/// shape="DataProductId").
const IDENTIFIER_MAX: usize = 36;

/// The `ResourceNotFoundException` message DataZone answers for a data product it cannot
/// find: fixed text naming the KIND rather than the caller's identifier
/// (`crate::state::ResourceKind::DataProduct`).
const DATA_PRODUCT_NOT_FOUND: &str = "Requested dataProduct cannot be found in domain";

/// The same, for a domain the service cannot find (`crate::state::ResourceKind::Domain`).
const DOMAIN_NOT_FOUND: &str = "Domain not found";

/// Where the data products of a domain live: `/v2/domains/{domainIdentifier}/data-products`
/// (smithy_query operation="CreateDataProduct,DeleteDataProduct").
fn products_uri(domain: &str) -> String {
    format!("/v2/domains/{domain}/data-products")
}

/// Create the catalog assets the cases' items are drawn from, and answer their ids.
async fn fixture_assets(dz: &Emulator, domain: &str, project: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for name in ["orders", "customers"] {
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
            "creating the fixture asset {name:?}: expected 201, got {} {:?}",
            created.status, created.body
        );
        ids.push(created.s("id"));
    }
    ids
}

/// One data product to create and then delete. The rows differ along what the rule
/// generalises over: which optional members the product carries, how many of the domain's
/// assets it packages (the modelled `DataProductItems` is `len 1..`), whether an item pins a
/// revision of the asset it names, how many metadata forms are attached (`FormInputList` is
/// `len 0..10`) and how long the name is (`DataProductName` is `len 1..64`).
struct DeletableCase {
    label: &'static str,
    /// The `CreateDataProduct` body, minus `owningProjectIdentifier` and the `identifier` of
    /// each item, which the test fills with the project and the assets it created.
    body: Value,
    /// Which of the fixture's assets the items name, by index.
    items: Vec<usize>,
}

fn deletable_cases() -> Vec<DeletableCase> {
    vec![
        DeletableCase {
            label: "required members only",
            body: json!({ "name": "minimal-product" }),
            items: vec![],
        },
        DeletableCase {
            label: "a description, glossary terms and one item",
            body: json!({
                "name": "orders product",
                "description": "everything about orders",
                "glossaryTerms": ["term0000000000000001"],
                "items": [{ "itemType": "ASSET" }],
            }),
            items: vec![0],
        },
        DeletableCase {
            label: "two items, one pinning a revision of the asset it names",
            body: json!({
                "name": "customer 360",
                "items": [
                    { "itemType": "ASSET", "revision": "1" },
                    { "itemType": "ASSET", "glossaryTerms": ["term0000000000000002"] },
                ],
            }),
            items: vec![0, 1],
        },
        DeletableCase {
            label: "two metadata forms and a name at the modelled maximum",
            body: json!({
                "name": "a".repeat(64),
                "formsInput": [
                    { "formName": "Notes", "content": "{}" },
                    { "formName": "_private_notes" },
                ],
            }),
            items: vec![],
        },
    ]
}

/// `case`'s request body with the project and the fixture's asset ids filled in.
fn request_for(case: &DeletableCase, project: &str, assets: &[String]) -> Value {
    let mut body = case.body.clone();
    body["owningProjectIdentifier"] = json!(project);
    if let Some(items) = body.get_mut("items").and_then(Value::as_array_mut) {
        for (item, asset) in items.iter_mut().zip(case.items.iter()) {
            item["identifier"] = json!(assets[*asset]);
        }
    }
    body
}

#[tokio::test]
async fn deleting_a_stored_data_product_takes_the_whole_record_out_of_the_store() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-delete-domain").await;
    let project = dz.project(&domain, "delete owner").await;
    let assets = fixture_assets(&dz, &domain, &project).await;
    let products_uri = products_uri(&domain);

    // A product nothing below addresses: every delete must leave it exactly where it was,
    // so a handler that cleared the whole map instead of one entry fails here.
    let bystander = dz
        .call(
            "POST",
            &products_uri,
            Some(json!({ "name": "bystander", "owningProjectIdentifier": project })),
        )
        .await;
    assert_eq!(
        bystander.status, 201,
        "creating the bystander product: expected 201, got {} {:?}",
        bystander.status, bystander.body
    );
    let bystander_id = bystander.s("id");

    for case in deletable_cases() {
        let created = dz
            .call(
                "POST",
                &products_uri,
                Some(request_for(&case, &project, &assets)),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: creating the product: expected 201, got {} {:?}",
            case.label, created.status, created.body
        );
        let id = created.s("id");
        let product_uri = format!("{products_uri}/{id}");

        // The product is there before the delete, so the 404 afterwards is the delete's
        // doing and not a read that never worked.
        let before = dz.call("GET", &product_uri, None).await;
        assert_eq!(
            before.status, 200,
            "case {:?}: the product must be readable before the delete, got {} {:?}",
            case.label, before.status, before.body
        );

        let deleted = dz.call("DELETE", &product_uri, None).await;
        assert_eq!(
            deleted.status, 204,
            "case {:?}: expected 204, got {} {:?}",
            case.label, deleted.status, deleted.body
        );
        // A 204 carries nothing about the product: `DeleteDataProductOutput` has no members
        // (smithy_query operation="DeleteDataProduct").
        assert!(
            deleted.body == Value::Null || deleted.body == json!({}),
            "case {:?}: a 204 must carry no members, got {:?}",
            case.label,
            deleted.body
        );

        // The record went whole: the latest read, and the revision the store had served by
        // number, are both as absent as a product nothing created.
        for revision in [None, Some("1")] {
            let uri = match revision {
                Some(number) => format!("{product_uri}?revision={number}"),
                None => product_uri.clone(),
            };
            let gone = dz.call("GET", &uri, None).await;
            assert_eq!(
                (gone.status, gone.error_code.as_str(), gone.s("message")),
                (
                    404,
                    "ResourceNotFoundException",
                    DATA_PRODUCT_NOT_FOUND.to_string()
                ),
                "case {:?}: reading revision {revision:?} after the delete: expected the \
                 modelled not-found error, got {} {:?}",
                case.label,
                gone.status,
                gone.body
            );
            assert!(
                !gone.s("message").contains(&id),
                "case {:?}: a not-found message must not echo the identifier, got {:?}",
                case.label,
                gone.s("message")
            );
        }

        // A second delete of the same identifier is a miss, not a second 204: the record is
        // gone, so there is nothing left to delete.
        let again = dz.call("DELETE", &product_uri, None).await;
        assert_eq!(
            (again.status, again.error_code.as_str(), again.s("message")),
            (
                404,
                "ResourceNotFoundException",
                DATA_PRODUCT_NOT_FOUND.to_string()
            ),
            "case {:?}: a repeated delete: expected the modelled not-found error, got {} {:?}",
            case.label,
            again.status,
            again.body
        );

        // The product beside the deleted one is still readable, with its own identity.
        let survivor = dz
            .call("GET", &format!("{products_uri}/{bystander_id}"), None)
            .await;
        assert_eq!(
            (survivor.status, survivor.s("name").as_str()),
            (200, "bystander"),
            "case {:?}: the product beside the deleted one must survive, got {} {:?}",
            case.label,
            survivor.status,
            survivor.body
        );
    }
}

/// The ids of the data products `Search` reports in the `DATA_PRODUCT` scope of `domain`,
/// sorted.
async fn searched_product_ids(dz: &Emulator, domain: &str) -> (u16, Vec<String>) {
    let answer = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/search"),
            Some(json!({ "searchScope": "DATA_PRODUCT" })),
        )
        .await;
    let mut ids: Vec<String> = answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| {
            item.get("dataProductItem")?
                .get("id")?
                .as_str()
                .map(str::to_string)
        })
        .collect();
    ids.sort();
    (answer.status, ids)
}

#[tokio::test]
async fn a_deleted_product_leaves_the_domains_inventory_and_frees_the_name_it_held() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-delete-inventory").await;
    let project = dz.project(&domain, "inventory owner").await;
    let products_uri = products_uri(&domain);

    // The rows differ along the name the deleted product held — a short one, one at the
    // modelled maximum, and one made only of the characters a name may carry beside letters
    // — because the rule is about the record going, not about what it was called.
    let names = [
        "orders product",
        &"n".repeat(64),
        "orders_product-2024",
    ];

    // One product that stays, so every search below has something to answer with and a
    // handler that emptied the scope fails.
    let kept = dz
        .call(
            "POST",
            &products_uri,
            Some(json!({ "name": "kept product", "owningProjectIdentifier": project })),
        )
        .await;
    assert_eq!(
        kept.status, 201,
        "creating the kept product: expected 201, got {} {:?}",
        kept.status, kept.body
    );
    let kept_id = kept.s("id");

    for name in names {
        let created = dz
            .call(
                "POST",
                &products_uri,
                Some(json!({ "name": name, "owningProjectIdentifier": project })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {name:?}: creating the product: expected 201, got {} {:?}",
            created.status, created.body
        );
        let id = created.s("id");

        let (status, listed) = searched_product_ids(&dz, &domain).await;
        let mut expected = vec![id.clone(), kept_id.clone()];
        expected.sort();
        assert_eq!(
            (status, listed),
            (200, expected),
            "case {name:?}: the stored product must be in the domain's inventory"
        );

        let deleted = dz
            .call("DELETE", &format!("{products_uri}/{id}"), None)
            .await;
        assert_eq!(
            deleted.status, 204,
            "case {name:?}: expected 204, got {} {:?}",
            deleted.status, deleted.body
        );

        // The inventory answers from the same records the delete removed from, so the
        // deleted product is no longer among them, and the one beside it still is.
        let (status, listed) = searched_product_ids(&dz, &domain).await;
        assert_eq!(
            (status, listed),
            (200, vec![kept_id.clone()]),
            "case {name:?}: the deleted product must leave the domain's inventory"
        );

        // The name uniqueness scope is the domain's stored products, so a name the deleted
        // product held is free again — and the product that takes it is a NEW record, with
        // an id of its own.
        let retaken = dz
            .call(
                "POST",
                &products_uri,
                Some(json!({ "name": name, "owningProjectIdentifier": project })),
            )
            .await;
        assert_eq!(
            retaken.status, 201,
            "case {name:?}: the name the deleted product held must be free, got {} {:?}",
            retaken.status, retaken.body
        );
        assert_ne!(
            retaken.s("id"),
            id,
            "case {name:?}: the product taking the freed name must be a new record"
        );
        let cleared = dz
            .call("DELETE", &format!("{products_uri}/{}", retaken.s("id")), None)
            .await;
        assert_eq!(
            cleared.status, 204,
            "case {name:?}: deleting the product that retook the name: got {} {:?}",
            cleared.status, cleared.body
        );
    }
}

#[tokio::test]
async fn a_delete_the_service_cannot_satisfy_is_refused_with_a_modelled_error() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-delete-refusals").await;
    let other_domain = dz.available_domain("data-product-delete-other").await;
    let project = dz.project(&domain, "refusal owner").await;
    let created = dz
        .call(
            "POST",
            &products_uri(&domain),
            Some(json!({ "name": "scoped product", "owningProjectIdentifier": project })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the scoped product: expected 201, got {} {:?}",
        created.status, created.body
    );
    let id = created.s("id");

    // (label, domain in the path, product in the path, status, wire code)
    let cases: Vec<(&str, String, String, u16, &str)> = vec![
        (
            // A permission is held ON a domain, so the caller holds none on an identifier
            // the store serves no domain for: authorization decides the delete before any
            // lookup.
            "a well-formed domain id that names no domain",
            "dzd_doesnotexist".to_string(),
            id.clone(),
            403,
            "AccessDeniedException",
        ),
        (
            "a real domain and a product nobody created",
            domain.clone(),
            "nosuchproduct".to_string(),
            404,
            "ResourceNotFoundException",
        ),
        (
            // The product is stored in `domain`, so the OTHER domain does not hold it.
            "a product that lives in another domain",
            other_domain.clone(),
            id.clone(),
            404,
            "ResourceNotFoundException",
        ),
        (
            // `GetDataProduct` addresses a product by the exact stored id, so a delete does
            // too: a different spelling of a stored id names no product.
            "a different case of a stored identifier",
            domain.clone(),
            id.to_uppercase(),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a domain id outside the modelled pattern",
            "not-a-domain".to_string(),
            id.clone(),
            400,
            "ValidationException",
        ),
        (
            "an identifier one character past the modelled maximum",
            domain.clone(),
            "a".repeat(IDENTIFIER_MAX + 1),
            400,
            "ValidationException",
        ),
        (
            "an identifier at the modelled maximum that names no product",
            domain.clone(),
            "a".repeat(IDENTIFIER_MAX),
            404,
            "ResourceNotFoundException",
        ),
        (
            "an identifier holding a character the pattern does not admit",
            domain.clone(),
            "not.a.product".to_string(),
            400,
            "ValidationException",
        ),
    ];

    for (label, path_domain, path_product, status, code) in cases {
        let answer = dz
            .call(
                "DELETE",
                &format!("/v2/domains/{path_domain}/data-products/{path_product}"),
                None,
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (status, code),
            "case {label:?}: expected {status} {code}, got {} {:?} {:?}",
            answer.status,
            answer.error_code,
            answer.body
        );
        if status == 404 {
            // The message names the KIND that was not found and never the identifier the
            // caller supplied.
            let message = answer.s("message");
            assert!(
                message == DOMAIN_NOT_FOUND || message == DATA_PRODUCT_NOT_FOUND,
                "case {label:?}: expected a not-found message naming only the kind, got \
                 {message:?}"
            );
            assert!(
                !message.contains(&path_product) && !message.contains(&path_domain),
                "case {label:?}: a not-found message must not echo the request, got {message:?}"
            );
        }
    }

    // Every refusal above left the stored product alone.
    let survivor = dz
        .call("GET", &format!("{}/{id}", products_uri(&domain)), None)
        .await;
    assert_eq!(
        (survivor.status, survivor.s("name").as_str()),
        (200, "scoped product"),
        "a refused delete must change nothing, got {} {:?}",
        survivor.status,
        survivor.body
    );
}

#[tokio::test]
async fn a_product_of_a_domain_that_is_not_active_cannot_be_deleted() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_domain("data-product-delete-unavailable").await;
    let project = dz.project(&domain, "unavailable owner").await;
    let created = dz
        .call(
            "POST",
            &products_uri(&domain),
            Some(json!({ "name": "doomed product", "owningProjectIdentifier": project })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the doomed product: expected 201, got {} {:?}",
        created.status, created.body
    );
    let id = created.s("id");

    // A domain whose delete is UNDER WAY is gone as far as its contents go: the product is
    // no longer readable, and the delete of it reports the DOMAIN as the resource that
    // cannot be found — the same liveness rule every domain-scoped read answers by.
    park_domain_unavailable(&engine, &domain);
    let read = dz
        .call("GET", &format!("{}/{id}", products_uri(&domain)), None)
        .await;
    assert_eq!(
        (read.status, read.error_code.as_str(), read.s("message")),
        (
            404,
            "ResourceNotFoundException",
            DOMAIN_NOT_FOUND.to_string()
        ),
        "a product of a domain on its way out must not be readable, got {} {:?}",
        read.status,
        read.body
    );
    let refused = dz
        .call("DELETE", &format!("{}/{id}", products_uri(&domain)), None)
        .await;
    assert_eq!(
        (
            refused.status,
            refused.error_code.as_str(),
            refused.s("message")
        ),
        (
            404,
            "ResourceNotFoundException",
            DOMAIN_NOT_FOUND.to_string()
        ),
        "a product of a domain on its way out must not be deletable, got {} {:?}",
        refused.status,
        refused.body
    );

    // A domain a delete has TAKEN is outside every scope the caller holds a permission on,
    // so the call is denied rather than answered at all.
    let doomed = dz.available_domain("data-product-delete-taken").await;
    let doomed_project = dz.project(&doomed, "taken owner").await;
    let orphan = dz
        .call(
            "POST",
            &products_uri(&doomed),
            Some(json!({ "name": "orphan product", "owningProjectIdentifier": doomed_project })),
        )
        .await;
    assert_eq!(
        orphan.status, 201,
        "creating the orphan product: expected 201, got {} {:?}",
        orphan.status, orphan.body
    );
    let taken = dz.call("DELETE", &format!("/v2/domains/{doomed}"), None).await;
    assert_eq!(
        taken.status, 202,
        "deleting the domain: expected 202, got {} {:?}",
        taken.status, taken.body
    );
    // Straight away, and again once the clock has reaped the record: a domain a delete has
    // taken is unreachable either way, and the denial says nothing about the product.
    for (label, wait) in [
        ("once the delete has reported", false),
        ("once the record is reaped", true),
    ] {
        if wait {
            // The wait is for the CONDITION the clock owes — the record reaped — looked for
            // again until a generous deadline passes, never for a fixed time.
            dz.await_domain_gone(&doomed).await;
        }
        let answer = dz
            .call(
                "DELETE",
                &format!("{}/{}", products_uri(&doomed), orphan.s("id")),
                None,
            )
            .await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.as_str(),
                answer.s("message")
            ),
            (
                403,
                "AccessDeniedException",
                "User is not permitted to perform operation: DeleteDataProduct".to_string()
            ),
            "case {label:?}: expected the domain to be unreachable, got {} {:?}",
            answer.status,
            answer.body
        );
    }
}
