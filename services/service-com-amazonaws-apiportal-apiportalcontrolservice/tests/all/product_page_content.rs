// SPDX-License-Identifier: CC0-1.0

//! What `UpdateProductPage` writes, end to end over HTTP:
//! `CreateProductPage` -> `UpdateProductPage` -> `GetProductPage`.
//!
//! The rules under test, both stated by this service's own model:
//!
//! 1. `UpdateProductPage` "updates a product page": a request that carries
//!    `displayContent` replaces the page's title and body with the ones it carries —
//!    both members of `DisplayContent` are `@required`, so the content is replaced
//!    whole — and one that omits it keeps the content the page already had
//!    (`smithy_query(query="doc", shape="UpdateProductPageRequest",
//!    member="displayContent")`). What it writes is PERSISTED under the page it names
//!    and nothing else about the page changes: the identifiers are the page's identity,
//!    its tags are untouched, and `updatedAt` is "when the resource was last updated",
//!    so a later `GetProductPage` answers exactly the record the update reported.
//! 2. A page is reachable only through the product that owns it, so an update naming a
//!    page that product does not carry — a page id nothing minted, a page of another
//!    product, a page that was deleted, or a product the service does not hold — is the
//!    modelled 404 `ResourceNotFoundException` and writes nothing. The refusal names the
//!    FIRST resource of the path that does not resolve, so an update under a product the
//!    service does not hold names the product.
//!
//! The table spans the class rather than one request: the rows differ in whether the
//! request carries `displayContent` at all, in the length of the title and body it
//! carries (both published `@length` bounds included) and in whether the content it
//! supplies differs from the stored one.

use serde_json::{json, Value};

use crate::product_harness::{
    string_of_length, Emulator, PAGE_BODY_MIN, PAGE_TITLE_MAX, PAGE_TITLE_MIN,
};

/// The fixed sentence `ResourceNotFoundException` carries for a product page the
/// service holds no record of.
const PRODUCT_PAGE_NOT_FOUND: &str = "ProductPage not found";

/// The same sentence for the PARENT product of the path, which a refusal names when it
/// is the product that does not resolve.
const PRODUCT_NOT_FOUND: &str = "Product not found";

/// The error code this service's model declares for a resource it does not hold.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The tags every page of the table is created with, so each case also proves the
/// update left the page's tags where they were.
fn created_tags() -> Value {
    json!({"team": "payments", "stage": "beta"})
}

/// One update the table applies, and the content every later read of the page must
/// report afterwards.
struct UpdateCase {
    case: &'static str,
    /// The title and body the page is created with.
    created: (String, String),
    /// The `UpdateProductPage` request body.
    request: Value,
    /// The title and body the update must leave the page carrying.
    expected: (String, String),
}

fn update_cases() -> Vec<UpdateCase> {
    let shortest_title = string_of_length(PAGE_TITLE_MIN);
    let shortest_body = string_of_length(PAGE_BODY_MIN).replace('a', "b");
    let longest_title = string_of_length(PAGE_TITLE_MAX);
    let long_body = string_of_length(4096);
    vec![
        UpdateCase {
            case: "new title and body replace the stored ones",
            created: ("Overview".to_string(), "# overview".to_string()),
            request: json!({"displayContent": {"title": "Getting started", "body": "# start"}}),
            expected: ("Getting started".to_string(), "# start".to_string()),
        },
        UpdateCase {
            case: "the shortest title and body the bounds admit",
            created: ("Overview".to_string(), "# overview".to_string()),
            request: json!({
                "displayContent": {"title": shortest_title, "body": shortest_body},
            }),
            expected: (shortest_title.clone(), shortest_body.clone()),
        },
        UpdateCase {
            case: "the longest title the bound admits, and a long Markdown body",
            created: (shortest_title.clone(), shortest_body.clone()),
            request: json!({
                "displayContent": {"title": longest_title, "body": long_body},
            }),
            expected: (longest_title.clone(), long_body.clone()),
        },
        UpdateCase {
            case: "a request that omits displayContent keeps the current content",
            created: ("Overview".to_string(), "# overview".to_string()),
            request: json!({}),
            expected: ("Overview".to_string(), "# overview".to_string()),
        },
        UpdateCase {
            case: "the content already stored, supplied again",
            created: ("Overview".to_string(), "# overview".to_string()),
            request: json!({"displayContent": {"title": "Overview", "body": "# overview"}}),
            expected: ("Overview".to_string(), "# overview".to_string()),
        },
    ]
}

/// An update is persisted under the page it names: the response is the stored record,
/// and the page's own read answers it member for member.
#[tokio::test]
async fn an_updated_page_round_trips_through_its_own_read() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;

    for UpdateCase {
        case,
        created,
        request,
        expected,
    } in update_cases()
    {
        let (created_title, created_body) = created;
        let page = emulator
            .create_product_page(
                &product_id,
                &json!({
                    "displayContent": {"title": created_title, "body": created_body},
                    "tags": created_tags(),
                }),
            )
            .await;
        assert_eq!(
            page.status, 201,
            "case {case:?}: CreateProductPage must answer 201, got {} with {:?}",
            page.status, page.body
        );
        let page_id = page.string("productPageId").to_string();
        let page_arn = page.string("productPageArn").to_string();

        let updated = emulator
            .update_product_page(&product_id, &page_id, &request)
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: UpdateProductPage must answer 200, got {} with {:?}",
            updated.status, updated.body
        );
        let (expected_title, expected_body) = expected;
        let expected_content = json!({"title": expected_title, "body": expected_body});
        assert_eq!(
            updated.body["displayContent"], expected_content,
            "case {case:?}: expected the update to report displayContent \
             {expected_content:?}, got {:?}",
            updated.body["displayContent"]
        );
        assert_eq!(
            updated.string("productPageId"),
            page_id,
            "case {case:?}: the page's identifier is its identity and must not change, \
             got {:?}",
            updated.body
        );
        assert_eq!(
            updated.string("productPageArn"),
            page_arn,
            "case {case:?}: the page's ARN must not change, got {:?}",
            updated.body
        );
        assert!(
            updated.updated_at() >= page.updated_at(),
            "case {case:?}: expected updatedAt at or after the create's {}, got {}",
            page.updated_at(),
            updated.updated_at()
        );

        let read = emulator.get_product_page(&product_id, &page_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetProductPage must answer 200, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["displayContent"], expected_content,
            "case {case:?}: expected the read to report the stored displayContent \
             {expected_content:?}, got {:?}",
            read.body["displayContent"]
        );
        assert_eq!(
            read.updated_at(),
            updated.updated_at(),
            "case {case:?}: the read must report the updatedAt the update stored, got {:?}",
            read.body
        );
        assert_eq!(
            read.body["tags"],
            created_tags(),
            "case {case:?}: an update of the content must leave the page's tags alone, \
             got {:?}",
            read.body
        );
    }
}

/// An update names a page through the product that owns it: every other address is the
/// modelled 404, and the page the request did not reach is left as it was.
#[tokio::test]
async fn updating_a_page_the_product_does_not_carry_is_refused() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let other_product_id = emulator.product_with_name("Billing API").await;
    let (page_id, _) = emulator.page_with_title(&product_id, "Overview").await;
    let (deleted_page_id, _) = emulator.page_with_title(&product_id, "Retired").await;
    let deleted = emulator
        .delete_product_page(&product_id, &deleted_page_id)
        .await;
    assert_eq!(
        deleted.status, 204,
        "DeleteProductPage must answer 204, got {} with {:?}",
        deleted.status, deleted.body
    );

    // Each address is inside `ProductId`/`ProductPageId`'s own `@length(10, 30)` and
    // `^[a-z0-9]+$`, so the refusal under test is the handler's and not the boundary's.
    let cases = [
        (
            "a page id nothing minted",
            product_id.clone(),
            "pg99999999".to_string(),
            PRODUCT_PAGE_NOT_FOUND,
        ),
        (
            "another product's page",
            other_product_id.clone(),
            page_id.clone(),
            PRODUCT_PAGE_NOT_FOUND,
        ),
        (
            "a page that was deleted",
            product_id.clone(),
            deleted_page_id.clone(),
            PRODUCT_PAGE_NOT_FOUND,
        ),
        (
            "a product the service does not hold",
            "p999999999x".to_string(),
            page_id.clone(),
            PRODUCT_NOT_FOUND,
        ),
    ];
    for (case, requested_product_id, requested_page_id, expected_message) in cases {
        let refused = emulator
            .update_product_page(
                &requested_product_id,
                &requested_page_id,
                &json!({"displayContent": {"title": "Hijacked", "body": "# hijacked"}}),
            )
            .await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected 404, got {} with {:?}",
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
            expected_message,
            "case {case:?}: expected the refusal to name the first unresolved resource \
             ({expected_message:?}), got {:?}",
            refused.body
        );
    }

    // Nothing the refusals named was written: the page still carries what it was created
    // with, read through the product that owns it.
    let read = emulator.get_product_page(&product_id, &page_id).await;
    assert_eq!(
        read.body["displayContent"],
        json!({"title": "Overview", "body": "# page"}),
        "case \"the owning product\": a refused update must write nothing, got {:?}",
        read.body
    );
}

/// Updating a page's content does not change the page's identity, so every navigation
/// entry that referenced it still does.
#[tokio::test]
async fn an_update_leaves_the_navigation_entries_that_reference_the_page() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let (page_id, page_arn) = emulator.page_with_title(&product_id, "Overview").await;

    let ordered = emulator
        .update_product(
            &product_id,
            &json!({
                "displayOrder": {
                    "overviewPageArn": page_arn,
                    "productPageArns": [page_arn],
                },
            }),
        )
        .await;
    assert_eq!(
        ordered.status, 200,
        "UpdateProduct must answer 200, got {} with {:?}",
        ordered.status, ordered.body
    );

    let updated = emulator
        .update_product_page(
            &product_id,
            &page_id,
            &json!({"displayContent": {"title": "Overview v2", "body": "# overview v2"}}),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "UpdateProductPage must answer 200, got {} with {:?}",
        updated.status, updated.body
    );

    let product = emulator.get_product(&product_id).await;
    assert_eq!(
        product.display_order(),
        &json!({
            "overviewPageArn": page_arn,
            "productPageArns": [page_arn],
            "contents": [],
        }),
        "the order must still reference the page the update rewrote, got {:?}",
        product.body
    );
    let read = emulator.get_product_page(&product_id, &page_id).await;
    assert_eq!(
        read.body["displayContent"],
        json!({"title": "Overview v2", "body": "# overview v2"}),
        "the referenced page must report the content the update stored, got {:?}",
        read.body
    );
}
