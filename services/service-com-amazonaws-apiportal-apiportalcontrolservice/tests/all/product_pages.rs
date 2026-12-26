// SPDX-License-Identifier: CC0-1.0

//! Product pages and the tags a resource carries, end to end over HTTP:
//! `CreateProductPage` -> `GetProductPage` -> `DeleteProductPage`, and `TagResource`
//! against the resources this service holds.
//!
//! The rules under test, both stated by this service's own model:
//!
//! 1. `CreateProductPage` mints a `productPageId` inside `ProductPageId`'s
//!    `@length(10, 30)` and `^[a-z0-9]+$`, builds the `productPageArn`
//!    `ProductPageArn`'s pattern describes, and PERSISTS the page under the product the
//!    request names: a later `GetProductPage` answers the same record, member for
//!    member, and after `DeleteProductPage` it is the modelled 404.
//! 2. `TagResource` "adds or updates tags on an API Portal resource"
//!    (`smithy_query(query="doc", shape="TagResource")`): the keys it names take its
//!    values, the keys it does not name keep theirs, and every read of that resource
//!    reports the result under `tags` — `Tags` is a map the read shapes carry, so a
//!    caller confirms its own tagging through the resource's own read.
//!
//! The tables span the class rather than one request: pages differ in title and body
//! length (both published `@length` bounds included) and in whether the create carried
//! tags; tag writes differ in how many keys they carry, whether they add or replace,
//! and which resource they name.

use serde_json::{json, Value};

use crate::product_harness::{
    is_well_formed_product_id, is_well_formed_product_page_arn, string_of_length, Emulator,
    PAGE_BODY_MIN, PAGE_TITLE_MAX, PAGE_TITLE_MIN,
};

/// One page the table creates, with what every later read of it must report.
struct PageCase {
    case: &'static str,
    request: Value,
    title: String,
    body: String,
    tags: Value,
}

fn page_cases() -> Vec<PageCase> {
    let longest_title = string_of_length(PAGE_TITLE_MAX);
    let long_body = string_of_length(4096);
    vec![
        PageCase {
            case: "the shortest title and body the bounds admit",
            request: json!({"displayContent": {"title": "a", "body": "b"}}),
            title: string_of_length(PAGE_TITLE_MIN),
            body: string_of_length(PAGE_BODY_MIN).replace('a', "b"),
            tags: json!({}),
        },
        PageCase {
            case: "the longest title the bound admits, and a long Markdown body",
            request: json!({
                "displayContent": {"title": longest_title, "body": long_body},
            }),
            title: longest_title.clone(),
            body: long_body.clone(),
            tags: json!({}),
        },
        PageCase {
            case: "an ordinary page created with tags",
            request: json!({
                "displayContent": {"title": "Getting started", "body": "# Getting started"},
                "tags": {"team": "payments", "stage": "beta"},
            }),
            title: "Getting started".to_string(),
            body: "# Getting started".to_string(),
            tags: json!({"team": "payments", "stage": "beta"}),
        },
    ]
}

/// A created page is persisted: the read answers the record the create reported, and
/// the delete takes it out of every read.
#[tokio::test]
async fn a_created_page_round_trips_through_its_own_read() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;

    for PageCase {
        case,
        request,
        title,
        body,
        tags,
    } in page_cases()
    {
        let created = emulator.create_product_page(&product_id, &request).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateProductPage must answer 201, got {} with {:?}",
            created.status, created.body
        );
        let page_id = created.string("productPageId").to_string();
        assert!(
            is_well_formed_product_id(&page_id),
            "case {case:?}: expected a ProductPageId inside its modelled bounds, got {page_id:?}"
        );
        let page_arn = created.string("productPageArn").to_string();
        assert!(
            is_well_formed_product_page_arn(&page_arn),
            "case {case:?}: expected a well-formed ProductPageArn, got {page_arn:?}"
        );
        assert!(
            page_arn.ends_with(&format!("products/{product_id}/productpages/{page_id}")),
            "case {case:?}: the ARN must name the product and page it was minted for, \
             got {page_arn:?}"
        );

        let read = emulator.get_product_page(&product_id, &page_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetProductPage must answer 200, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["displayContent"],
            json!({"title": title, "body": body}),
            "case {case:?}: expected the stored displayContent, got {:?}",
            read.body["displayContent"]
        );
        assert_eq!(
            read.string("productPageArn"),
            page_arn,
            "case {case:?}: the read must report the ARN the create minted, got {:?}",
            read.body
        );
        assert_eq!(
            read.body["tags"],
            tags,
            "case {case:?}: expected tags {tags:?}, got {:?}",
            read.body
        );
        assert_eq!(
            read.updated_at(),
            created.updated_at(),
            "case {case:?}: the read must report the updatedAt the create stored, got {:?}",
            read.body
        );

        let deleted = emulator.delete_product_page(&product_id, &page_id).await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: DeleteProductPage must answer 204, got {} with {:?}",
            deleted.status, deleted.body
        );
        let gone = emulator.get_product_page(&product_id, &page_id).await;
        assert_eq!(
            gone.status, 404,
            "case {case:?}: a deleted page must read as 404, got {} with {:?}",
            gone.status, gone.body
        );
    }
}

/// A page belongs to the product the request names: a create against a product the
/// service does not hold, and a read of a page under the wrong product, are both the
/// modelled 404.
#[tokio::test]
async fn a_page_is_reachable_only_through_the_product_that_owns_it() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let other_product_id = emulator.product_with_name("Billing API").await;
    let (page_id, _) = emulator.page_with_title(&product_id, "Overview").await;

    let created = emulator
        .create_product_page(
            "p999999999",
            &json!({"displayContent": {"title": "Orphan", "body": "none"}}),
        )
        .await;
    assert_eq!(
        created.status, 404,
        "case \"a product the service does not hold\": expected 404, got {} with {:?}",
        created.status, created.body
    );

    let read = emulator.get_product_page(&other_product_id, &page_id).await;
    assert_eq!(
        read.status, 404,
        "case \"another product's page\": expected 404, got {} with {:?}",
        read.status, read.body
    );

    let deleted = emulator.delete_product_page(&other_product_id, &page_id).await;
    assert_eq!(
        deleted.status, 404,
        "case \"another product's page\": DeleteProductPage must answer 404, got {} with {:?}",
        deleted.status, deleted.body
    );

    // The page is still there for the product that owns it.
    let read = emulator.get_product_page(&product_id, &page_id).await;
    assert_eq!(
        read.status, 200,
        "case \"the owning product\": expected 200, got {} with {:?}",
        read.status, read.body
    );
}

/// One tag write, and the tags the resource must report afterwards.
struct TagCase {
    case: &'static str,
    /// The tags the create carried.
    created_with: Value,
    /// The tags `TagResource` then supplies.
    written: Value,
    /// What every read of the resource must report under `tags`.
    expected: Value,
}

fn tag_cases() -> Vec<TagCase> {
    vec![
        TagCase {
            case: "one tag on a resource that carried none",
            created_with: Value::Null,
            written: json!({"stage": "beta"}),
            expected: json!({"stage": "beta"}),
        },
        TagCase {
            case: "several tags at once",
            created_with: Value::Null,
            written: json!({"stage": "beta", "team": "payments", "cost-centre": "1234"}),
            expected: json!({"stage": "beta", "team": "payments", "cost-centre": "1234"}),
        },
        TagCase {
            case: "a key the resource already carries, replaced",
            created_with: json!({"stage": "alpha", "team": "payments"}),
            written: json!({"stage": "beta"}),
            expected: json!({"stage": "beta", "team": "payments"}),
        },
        TagCase {
            case: "an empty value, which TagValue's @length(min: 0) admits",
            created_with: json!({"stage": "alpha"}),
            written: json!({"stage": ""}),
            expected: json!({"stage": ""}),
        },
    ]
}

/// Tags written through `TagResource` are reported by the resource's own read, for
/// every resource this service holds.
#[tokio::test]
async fn tags_written_through_tagresource_are_reported_by_every_read() {
    let emulator = Emulator::new();

    for TagCase {
        case,
        created_with,
        written,
        expected,
    } in tag_cases()
    {
        let mut request = json!({"displayName": "Payments API"});
        if !created_with.is_null() {
            request["tags"] = created_with.clone();
        }
        let created = emulator.create_product(&request).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateProduct must answer 201, got {} with {:?}",
            created.status, created.body
        );
        let product_id = created.string("productId").to_string();
        let product_arn = created.string("productArn").to_string();

        let tagged = emulator.tag_resource(&product_arn, &written).await;
        assert_eq!(
            tagged.status, 204,
            "case {case:?}: TagResource must answer 204, got {} with {:?}",
            tagged.status, tagged.body
        );
        let read = emulator.get_product(&product_id).await;
        assert_eq!(
            read.body["tags"],
            expected,
            "case {case:?}: expected GetProduct to report tags {expected:?}, got {:?}",
            read.body
        );

        // The same write against a page of that product, which carries its own tags.
        let mut page_request =
            json!({"displayContent": {"title": "Overview", "body": "# overview"}});
        if !created_with.is_null() {
            page_request["tags"] = created_with.clone();
        }
        let page = emulator
            .create_product_page(&product_id, &page_request)
            .await;
        assert_eq!(
            page.status, 201,
            "case {case:?}: CreateProductPage must answer 201, got {} with {:?}",
            page.status, page.body
        );
        let page_id = page.string("productPageId").to_string();
        let tagged = emulator
            .tag_resource(page.string("productPageArn"), &written)
            .await;
        assert_eq!(
            tagged.status, 204,
            "case {case:?}: TagResource on a page must answer 204, got {} with {:?}",
            tagged.status, tagged.body
        );
        let read = emulator.get_product_page(&product_id, &page_id).await;
        assert_eq!(
            read.body["tags"],
            expected,
            "case {case:?}: expected GetProductPage to report tags {expected:?}, got {:?}",
            read.body
        );
    }
}

/// A tag write against an ARN this service holds no record of is the modelled 404, and
/// writes nothing: the ARN names the resource that carries the tags, so there is
/// nothing to carry them.
#[tokio::test]
async fn tagging_a_resource_the_service_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let (page_id, page_arn) = emulator.page_with_title(&product_id, "Overview").await;
    let deleted = emulator.delete_product_page(&product_id, &page_id).await;
    assert_eq!(
        deleted.status, 204,
        "DeleteProductPage must answer 204, got {} with {:?}",
        deleted.status, deleted.body
    );

    let cases = [
        (
            "a product the service does not hold",
            "arn:aws:apiportal:us-west-2:000000000000:products/p999999999".to_string(),
        ),
        ("a page that was deleted", page_arn),
        (
            "a resource of another service",
            "arn:aws:apigateway:us-west-2:000000000000:/restapis/abcdefghij".to_string(),
        ),
    ];
    for (case, resource_arn) in cases {
        let refused = emulator
            .tag_resource(&resource_arn, &json!({"stage": "beta"}))
            .await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected 404, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found error, got {:?}",
            refused.body
        );
    }
}
