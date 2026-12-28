// SPDX-License-Identifier: CC0-1.0

//! The `ResourceNotFoundException` a call that resolves a DATA PRODUCT by its identifier is
//! refused with, when the domain holds no such product.
//!
//! The rule under test: a data product the addressed domain does not hold is refused with
//! HTTP 404 `ResourceNotFoundException` carrying the service's own fixed sentence for its
//! data-product surface — the same answer for every operation that addresses a product by
//! id, whatever well-formed identifier the request carried and however the product came to
//! be absent. The sentence has no variable part, so nothing from the request or the store
//! may appear in it.
//!
//! The rows differ along what the rule generalises over: the shape of the well-formed
//! identifier (the shortest and the longest the pattern admits, one built only from the
//! pattern's punctuation, a made-up word, a differently-spelled stored id), HOW the product
//! is absent (nothing ever created it, a delete removed it, it lives in another domain, or
//! the revision the request pins was never recorded), whether the domain holds any product
//! at all, and WHICH of the four operations resolves it.

use crate::harness::Emulator;
use serde_json::json;

/// The sentence the service answers a data product it cannot find with, recorded from AWS.
/// Fixed text with no variable part, so it is written out here rather than built from the
/// case (`crate::state::DATA_PRODUCT_NOT_FOUND_MESSAGE`).
const RECORDED_NOT_FOUND_MESSAGE: &str = "Requested dataProduct cannot be found in domain";

/// `DataProductId`'s modelled pattern is `^[a-zA-Z0-9_-]{1,36}$` (smithy_query
/// shape="DataProductId"), so 36 is the longest identifier a request may carry at all.
const IDENTIFIER_MAX: usize = 36;

/// Where the data products of a domain live:
/// `/v2/domains/{domainIdentifier}/data-products` (smithy_query
/// operation="CreateDataProduct").
fn products_uri(domain: &str) -> String {
    format!("/v2/domains/{domain}/data-products")
}

/// Every operation that addresses a data product by its identifier, as the request a client
/// sends: the read, the pinned-revision read, the revision create, the revision list and the
/// delete (smithy_query
/// operation="GetDataProduct,CreateDataProductRevision,ListDataProductRevisions,DeleteDataProduct").
fn addressing_calls(
    domain: &str,
    product: &str,
) -> Vec<(&'static str, &'static str, String, Option<serde_json::Value>)> {
    let product_uri = format!("{}/{product}", products_uri(domain));
    vec![
        ("GetDataProduct", "GET", product_uri.clone(), None),
        (
            "GetDataProduct at a pinned revision",
            "GET",
            format!("{product_uri}?revision=1"),
            None,
        ),
        (
            "CreateDataProductRevision",
            "POST",
            format!("{product_uri}/revisions"),
            Some(json!({ "name": "a revised product" })),
        ),
        (
            "ListDataProductRevisions",
            "GET",
            format!("{product_uri}/revisions"),
            None,
        ),
        ("DeleteDataProduct", "DELETE", product_uri, None),
    ]
}

/// Drive every operation that addresses `product` in `domain` and assert each one answers the
/// recorded miss.
async fn assert_every_call_misses(dz: &Emulator, case: &str, domain: &str, product: &str) {
    for (operation, method, uri, body) in addressing_calls(domain, product) {
        let answer = dz.call(method, &uri, body).await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.clone(),
                answer.s("message")
            ),
            (
                404,
                "ResourceNotFoundException".to_string(),
                RECORDED_NOT_FOUND_MESSAGE.to_string()
            ),
            "case {case:?}: {operation} on {product:?} must answer the recorded miss, got {} {:?}",
            answer.status,
            answer.body
        );
        // The sentence is fixed: neither the identifier the caller supplied nor the domain
        // it addressed may appear in it. Only tokens long enough not to occur in ordinary
        // English are looked for, since a one- or two-letter identifier is a substring of
        // almost any sentence.
        let message = answer.s("message");
        for token in [product, domain] {
            if token.len() >= 4 {
                assert!(
                    !message.contains(token),
                    "case {case:?}: {operation} must not echo {token:?} back, got {message:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_data_product_no_domain_holds_is_refused_with_the_recorded_sentence() {
    let dz = Emulator::new();

    // One domain that holds no data product at all, and one that does: the miss is the same
    // in both, so the answer cannot depend on what the domain happens to hold.
    let fresh = dz.available_domain("data-product-miss-fresh").await;
    let used = dz.available_domain("data-product-miss-used").await;
    let project = dz.project(&used, "data product owner").await;
    let held = dz
        .call(
            "POST",
            &products_uri(&used),
            Some(json!({ "name": "held product", "owningProjectIdentifier": project })),
        )
        .await;
    assert_eq!(
        held.status, 201,
        "the fixture's product: expected 201, got {} {:?}",
        held.status, held.body
    );
    let held_id = held.s("id");

    // Identifiers that SATISFY the modelled pattern and that no product carries.
    let unknown_ids: Vec<(&str, String)> = vec![
        ("the shortest identifier the pattern admits", "a".to_string()),
        (
            "the longest identifier the pattern admits",
            "z".repeat(IDENTIFIER_MAX),
        ),
        ("only the punctuation the pattern allows", "_-_-_-".to_string()),
        ("a made-up word", "nosuchdataproduct".to_string()),
        (
            "a different case of a stored identifier",
            held_id.to_uppercase(),
        ),
    ];

    for (domain_label, domain) in [
        ("a domain holding no data product", &fresh),
        ("a domain holding one", &used),
    ] {
        for (id_label, identifier) in &unknown_ids {
            assert_ne!(
                identifier, &held_id,
                "case {id_label:?}: the fixture must not hand out the identifier under test"
            );
            assert_every_call_misses(
                &dz,
                &format!("{domain_label} / {id_label}"),
                domain,
                identifier,
            )
            .await;
        }
    }

    // A product stored in ANOTHER domain is as absent as one nothing created: a call is
    // scoped to the domain its path names.
    assert_every_call_misses(&dz, "a product that lives in another domain", &fresh, &held_id).await;

    // And the product the domain DOES hold is still served, so the misses above are about
    // the identifier and not about the operations refusing everything.
    let read = dz
        .call("GET", &format!("{}/{held_id}", products_uri(&used)), None)
        .await;
    assert_eq!(
        (read.status, read.s("name").as_str()),
        (200, "held product"),
        "the stored product must still be served, got {} {:?}",
        read.status,
        read.body
    );
}

#[tokio::test]
async fn a_deleted_data_product_and_an_unrecorded_revision_answer_the_same_sentence() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-product-miss-deleted").await;
    let project = dz.project(&domain, "deleted product owner").await;

    // The rows differ along how many revisions the product had recorded before the delete,
    // because the rule is about the record being absent, not about its history.
    for (case, extra_revisions) in [("one revision", 0usize), ("three revisions", 2usize)] {
        let created = dz
            .call(
                "POST",
                &products_uri(&domain),
                Some(json!({
                    "name": format!("{case} product"),
                    "owningProjectIdentifier": project,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: creating the product: expected 201, got {} {:?}",
            created.status, created.body
        );
        let id = created.s("id");
        let product_uri = format!("{}/{id}", products_uri(&domain));

        for round in 0..extra_revisions {
            let revised = dz
                .call(
                    "POST",
                    &format!("{product_uri}/revisions"),
                    Some(json!({ "name": format!("{case} product r{round}") })),
                )
                .await;
            assert_eq!(
                revised.status, 201,
                "case {case:?}: recording revision {round}: expected 201, got {} {:?}",
                revised.status, revised.body
            );
        }

        // A revision the product has NO record of is a miss of the product's revision, and
        // the service words it with the same sentence.
        let unrecorded = dz
            .call("GET", &format!("{product_uri}?revision=99"), None)
            .await;
        assert_eq!(
            (
                unrecorded.status,
                unrecorded.error_code.clone(),
                unrecorded.s("message")
            ),
            (
                404,
                "ResourceNotFoundException".to_string(),
                RECORDED_NOT_FOUND_MESSAGE.to_string()
            ),
            "case {case:?}: a revision the product never recorded must answer the recorded \
             miss, got {} {:?}",
            unrecorded.status,
            unrecorded.body
        );

        let deleted = dz.call("DELETE", &product_uri, None).await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: deleting the product: expected 204, got {} {:?}",
            deleted.status, deleted.body
        );

        // Once the record is gone, every operation that addresses it — including a second
        // delete — answers the one sentence.
        assert_every_call_misses(&dz, &format!("after the delete, {case}"), &domain, &id).await;
    }
}
