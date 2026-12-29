// SPDX-License-Identifier: CC0-1.0

//! Which resource a `ResourceNotFoundException` names when a page is addressed under its
//! parent product, end to end over HTTP.
//!
//! The rule under test: a request addresses the resources of its path in order — the
//! parent product first, then the page under it — so a 404 names the FIRST resource of
//! the path the service cannot resolve. `Product not found` when the product does not
//! resolve, whatever the page label says, because there is nothing left to look a page up
//! in; `ProductPage not found` only for a page missing under a product that does exist.
//! Both sentences are the fixed text this control plane publishes for a missing resource
//! — the resource's name, then `not found` — with no identifier of the request in them,
//! so a client branching on the message can tell whether to re-create the product or only
//! the page.
//!
//! The paths the rule covers are the ones the model binds under the product:
//! `GET|PATCH|DELETE /products/{productId}/productpages/{productPageId}` and
//! `POST /products/{productId}/productpages`
//! (`smithy_query(query="operation", operation="GetProductPage,UpdateProductPage,
//! DeleteProductPage,CreateProductPage")`), each modelling `ResourceNotFoundException`
//! with `httpError` 404 and a single `@required` `message`.
//!
//! The table spans the class rather than the one recorded request: the rows differ in
//! WHICH of the two path labels does not resolve, in the form of the unresolved
//! identifier (both published `@length` bounds, digits only, one shaped like a minted
//! id), in whether the resource was never minted or was minted and released, and in
//! whether the page belongs to another product.

use serde_json::json;

use crate::product_harness::{string_of_length, Emulator, PRODUCT_ID_MAX, PRODUCT_ID_MIN};

/// The fixed sentence a refusal carries when the parent product of the path does not
/// resolve.
const PRODUCT_NOT_FOUND: &str = "Product not found";

/// The fixed sentence a refusal carries when the product resolves and the page under it
/// does not.
const PRODUCT_PAGE_NOT_FOUND: &str = "ProductPage not found";

/// The error code this service's model declares for a resource it does not hold.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// One addressed page path, and the resource a refusal of it must name.
struct PathCase {
    case: &'static str,
    product_id: String,
    product_page_id: String,
    expected_message: &'static str,
}

/// Every operation addressed at `/products/{productId}/productpages/{productPageId}`
/// names the first resource of that path it cannot resolve, and writes nothing.
#[tokio::test]
async fn a_page_path_refusal_names_the_first_resource_that_does_not_resolve() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let other_product_id = emulator.product_with_name("Billing API").await;
    let (page_id, _) = emulator.page_with_title(&product_id, "Overview").await;
    let (released_page_id, _) = emulator.page_with_title(&product_id, "Retired").await;
    assert_eq!(
        emulator
            .delete_product_page(&product_id, &released_page_id)
            .await
            .status,
        204,
        "the fixture page must delete"
    );
    let released_product_id = emulator.product_with_name("Retired API").await;
    assert_eq!(
        emulator.delete_product(&released_product_id).await.status,
        204,
        "the fixture product must delete"
    );

    // Every identifier below is inside `ProductId`/`ProductPageId`'s own
    // `@length(10, 30)` and `^[a-z0-9]+$`, so the refusal under test is the handler's
    // resolution and not the boundary's constraint check.
    let cases = vec![
        PathCase {
            case: "an unminted product id, the shortest the bound admits",
            product_id: string_of_length(PRODUCT_ID_MIN),
            product_page_id: page_id.clone(),
            expected_message: PRODUCT_NOT_FOUND,
        },
        PathCase {
            case: "an unminted product id, the longest the bound admits",
            product_id: "z".repeat(PRODUCT_ID_MAX),
            product_page_id: page_id.clone(),
            expected_message: PRODUCT_NOT_FOUND,
        },
        PathCase {
            case: "an unminted product id of digits only",
            product_id: "0123456789".to_string(),
            product_page_id: page_id.clone(),
            expected_message: PRODUCT_NOT_FOUND,
        },
        PathCase {
            case: "a product the store held and released",
            product_id: released_product_id.clone(),
            product_page_id: page_id.clone(),
            expected_message: PRODUCT_NOT_FOUND,
        },
        PathCase {
            case: "neither label resolves: the parent decides",
            product_id: "p999999999x".to_string(),
            product_page_id: "pg99999999".to_string(),
            expected_message: PRODUCT_NOT_FOUND,
        },
        PathCase {
            case: "an unminted page id under a product that resolves",
            product_id: product_id.clone(),
            product_page_id: "pg99999999".to_string(),
            expected_message: PRODUCT_PAGE_NOT_FOUND,
        },
        PathCase {
            case: "an unminted page id at the longest bound, under a product that resolves",
            product_id: product_id.clone(),
            product_page_id: "y".repeat(PRODUCT_ID_MAX),
            expected_message: PRODUCT_PAGE_NOT_FOUND,
        },
        PathCase {
            case: "another product's page",
            product_id: other_product_id.clone(),
            product_page_id: page_id.clone(),
            expected_message: PRODUCT_PAGE_NOT_FOUND,
        },
        PathCase {
            case: "a page the product held and released",
            product_id: product_id.clone(),
            product_page_id: released_page_id.clone(),
            expected_message: PRODUCT_PAGE_NOT_FOUND,
        },
    ];

    for PathCase {
        case,
        product_id: requested_product_id,
        product_page_id: requested_page_id,
        expected_message,
    } in cases
    {
        let read = emulator
            .get_product_page(&requested_product_id, &requested_page_id)
            .await;
        let updated = emulator
            .update_product_page(
                &requested_product_id,
                &requested_page_id,
                &json!({"displayContent": {"title": "Hijacked", "body": "# hijacked"}}),
            )
            .await;
        let removed = emulator
            .delete_product_page(&requested_product_id, &requested_page_id)
            .await;

        for (operation, answer) in [
            ("GetProductPage", &read),
            ("UpdateProductPage", &updated),
            ("DeleteProductPage", &removed),
        ] {
            assert_eq!(
                answer.status, 404,
                "case {case:?}: {operation} must answer 404, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                RESOURCE_NOT_FOUND,
                "case {case:?}: {operation} must answer the modelled not-found error, got {:?}",
                answer.body
            );
            assert_eq!(
                answer.message(),
                expected_message,
                "case {case:?}: {operation} must name the first unresolved resource \
                 ({expected_message:?}), got {:?}",
                answer.message()
            );
        }
    }

    // None of the refusals touched the page they failed to reach: it still reads through
    // the product that owns it, with the content it was created with.
    let read = emulator.get_product_page(&product_id, &page_id).await;
    assert_eq!(
        read.status, 200,
        "case \"the owning product\": the page must still read as 200, got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.body["displayContent"],
        json!({"title": "Overview", "body": "# page"}),
        "case \"the owning product\": a refused call must write nothing, got {:?}",
        read.body
    );
}

/// `CreateProductPage` addresses only the parent product, so a create under a product
/// that does not resolve names the product — as fixed text, with no identifier of the
/// request interpolated into it.
#[tokio::test]
async fn creating_a_page_under_an_unresolved_product_names_the_product() {
    let emulator = Emulator::new();
    let released_product_id = emulator.product_with_name("Retired API").await;
    assert_eq!(
        emulator.delete_product(&released_product_id).await.status,
        204,
        "the fixture product must delete"
    );

    let cases = vec![
        (
            "an unminted product id, the shortest the bound admits",
            string_of_length(PRODUCT_ID_MIN),
        ),
        (
            "an unminted product id, the longest the bound admits",
            "z".repeat(PRODUCT_ID_MAX),
        ),
        ("an unminted product id of digits only", "0123456789".to_string()),
        (
            "an unminted product id shaped like a minted one",
            "p0000ffffe".to_string(),
        ),
        (
            "a product the store held and released",
            released_product_id.clone(),
        ),
    ];

    for (case, requested_product_id) in cases {
        let refused = emulator
            .create_product_page(
                &requested_product_id,
                &json!({"displayContent": {"title": "Orphan", "body": "# orphan"}}),
            )
            .await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: CreateProductPage must answer 404, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            RESOURCE_NOT_FOUND,
            "case {case:?}: expected the modelled not-found error, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.message(),
            PRODUCT_NOT_FOUND,
            "case {case:?}: expected {PRODUCT_NOT_FOUND:?}, got {:?}",
            refused.message()
        );
        assert!(
            !refused.message().contains(&requested_product_id),
            "case {case:?}: the sentence is fixed text and must not carry the request's \
             product id, got {:?}",
            refused.message()
        );
    }
}

/// Deleting the product takes its pages with it, and a later read of one of those pages
/// names the PRODUCT as the missing resource: the page is addressed through a parent that
/// no longer resolves.
#[tokio::test]
async fn a_page_of_a_deleted_product_reads_as_a_missing_product() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let (page_id, _) = emulator.page_with_title(&product_id, "Overview").await;

    // Before the product is deleted the page resolves, so the refusals below are the
    // delete's doing and not a page that was never there.
    let read = emulator.get_product_page(&product_id, &page_id).await;
    assert_eq!(
        read.status, 200,
        "the page must read as 200 while its product exists, got {} with {:?}",
        read.status, read.body
    );

    assert_eq!(
        emulator.delete_product(&product_id).await.status,
        204,
        "DeleteProduct must answer 204"
    );

    for (operation, answer) in [
        (
            "GetProductPage",
            emulator.get_product_page(&product_id, &page_id).await,
        ),
        (
            "UpdateProductPage",
            emulator
                .update_product_page(&product_id, &page_id, &json!({}))
                .await,
        ),
        (
            "DeleteProductPage",
            emulator.delete_product_page(&product_id, &page_id).await,
        ),
        (
            "CreateProductPage",
            emulator
                .create_product_page(
                    &product_id,
                    &json!({"displayContent": {"title": "Orphan", "body": "# orphan"}}),
                )
                .await,
        ),
    ] {
        assert_eq!(
            answer.status, 404,
            "case \"a page of a deleted product\": {operation} must answer 404, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.message(),
            PRODUCT_NOT_FOUND,
            "case \"a page of a deleted product\": {operation} must name the product, got {:?}",
            answer.message()
        );
    }
}
