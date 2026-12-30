// SPDX-License-Identifier: CC0-1.0

//! `ListProductApiPages` end to end over HTTP: what a product's API pages listing
//! reports, and what it refuses.
//!
//! The rules under test, both stated by this service's own model:
//!
//! 1. `ListProductApiPages` "lists the API pages in a product. The results do not include
//!    page bodies" (`smithy_query(query="operation", operation="ListProductApiPages")`):
//!    it reports a `ProductApiPageSummaryNoBody` for every API page the product the path
//!    names holds, member for member, in one order for every caller, bounded by
//!    `maxResults` and resumed by the `nextToken` of the previous page of results.
//! 2. The `productId` is the path's own resource, so a listing that cannot resolve it is
//!    the modelled `ResourceNotFoundException` (404) naming the PRODUCT — the same fixed
//!    sentence every other operation of this control plane refuses an unresolvable
//!    product with — whether the product was never created, has been deleted, or is said
//!    to belong to another account (this emulator presents exactly one).
//!
//! The tables span the class rather than one request: the seeded pages differ in every
//! member the summary reports (operation name present or absent, each `TryItState`, each
//! `Status`, with and without a `statusException`), the listings differ in page size
//! (both published `maxResults` bounds, every size between one and the whole set, and no
//! `maxResults` at all), and the refusals differ in the FORM of the product id (both
//! published length bounds, digits only, letters only, a deleted product, another
//! account).
//!
//! A create mints a page from the Managed API it documents, so a page whose content
//! generation ENDED — `AVAILABLE` or `FAILED`, the latter with its `statusException` — is
//! seeded into the one shared store the handler reads, which is what lets one table span
//! every status the model declares. Every assertion is then on what the SERVICE answered
//! over HTTP, so a canned or echoed answer still fails;
//! `product_api_page_creation.rs` drives the create and the read themselves.

use serde_json::Value;

use service_com_amazonaws_apiportal_apiportalcontrolservice::ops::types::{
    ApiId, IdentifierParts, ProductApiPageStatusException, PRODUCT_API_PAGE_STATUS_EXCEPTION_TYPE_VALUES,
    STATUS_VALUES, TRY_IT_STATE_VALUES,
};
use service_com_amazonaws_apiportal_apiportalcontrolservice::state::{
    product_api_page_arn, ComAmazonawsApiportalApiportalcontrolserviceState, ProductApiPage,
    PRODUCT_NOT_FOUND_MESSAGE,
};

use crate::product_harness::{
    string_of_length, Emulator, ACCOUNT_ID, MAX_RESULTS_MAX, MAX_RESULTS_MIN, PRODUCT_ID_MAX,
    PRODUCT_ID_MIN, REGION,
};

/// The wire error code of the shape this service models for an unresolvable resource.
const RESOURCE_NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The wire error code of the shape it models for an invalid request value.
const BAD_REQUEST_CODE: &str = "BadRequestException";

/// An instant no run reaches, so a seeded page the store holds `IN_PROGRESS` is one whose
/// content generation is NOT due: what a listing reports about it is then decided by the
/// store and not by how long the run took.
const NEVER_DUE_MILLIS: i64 = i64::MAX;

/// One API page the table seeds, as the store holds it.
///
/// The members cover what `ProductApiPageSummaryNoBody` reports
/// (`smithy_query(query="shape", shape="ProductApiPageSummaryNoBody")`); the enum values
/// are the model's own sets, taken from the generated `TryItState`, `Status` and
/// `ProductApiPageStatusExceptionType` value lists rather than written out here.
fn seeded_page(product_id: &str, index: usize) -> ProductApiPage {
    let page_id = api_page_id(index);
    let status = STATUS_VALUES[index % STATUS_VALUES.len()];
    ProductApiPage {
        product_api_page_arn: product_api_page_arn(REGION, product_id, &page_id),
        product_api_page_id: page_id,
        managed_api_id: format!("ma{index:08}"),
        api_id: ApiId {
            identifier_parts: Some(IdentifierParts {
                path: format!("/orders/{index}"),
                // `Method` is a plain string of 1..20 characters, not an enum
                // (`smithy_query(query="shape", shape="IdentifierParts")`), so the rows
                // differ in the method the documented API answers.
                method: if index.is_multiple_of(2) { "GET" } else { "POST" }.to_string(),
                resource_arn: format!(
                    "arn:aws:apigateway:{REGION}::/restapis/r{index:09}/stages/prod"
                ),
            }),
        },
        // Absent on every other page, which the member's optionality admits.
        operation_name: index.is_multiple_of(2).then(|| format!("GetOrder{index}")),
        api_url: format!("https://api{index}.example.com/prod"),
        try_it_state: TRY_IT_STATE_VALUES[index % TRY_IT_STATE_VALUES.len()].to_string(),
        status: status.to_string(),
        // "Failure detail attached to a ProductApiPage's status", so only a page whose
        // content generation failed carries one.
        status_exception: (status == "FAILED").then(|| ProductApiPageStatusException {
            exception: Some(PRODUCT_API_PAGE_STATUS_EXCEPTION_TYPE_VALUES[0].to_string()),
            message: Some("The page content could not be generated.".to_string()),
        }),
        body: Some(format!("# page {index}")),
        generation_due_millis: NEVER_DUE_MILLIS,
        updated_at_millis: 1_700_000_000_000 + index as i64 * 1_000,
        tags: std::collections::BTreeMap::new(),
    }
}

/// The `productApiPageId` of the `index`-th seeded page: `^[a-z0-9]+$`, ten characters,
/// inside `ProductApiPageId`'s `@length(10, 30)`
/// (`smithy_query(query="shape", shape="ProductApiPageId")`).
fn api_page_id(index: usize) -> String {
    format!("ap{index:08}")
}

/// Seed `count` API pages under `product_id` and answer their ids in ascending order.
///
/// Seeded in DESCENDING order, so the ascending order a listing reports is the service's
/// own and not the order they were written in.
fn seed_api_pages(emulator: &Emulator, product_id: &str, count: usize) -> Vec<String> {
    let state = emulator
        .engine
        .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
    let mut store = state.lock();
    let product = store
        .products
        .get_mut(product_id)
        .unwrap_or_else(|| panic!("the fixture product {product_id:?} must be in the store"));
    for index in (0..count).rev() {
        let page = seeded_page(product_id, index);
        product.api_pages.insert(page.product_api_page_id.clone(), page);
    }
    (0..count).map(api_page_id).collect()
}

/// The `productApiPageId`s of a listing, in the order it reported them.
fn reported_ids(items: &[&Value]) -> Vec<String> {
    items
        .iter()
        .map(|item| {
            item["productApiPageId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Walk every page of results, following `nextToken`, and answer the ids in the order
/// reported.
async fn walk(
    emulator: &Emulator,
    product_id: &str,
    max_results: Option<i64>,
    case: &str,
) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut query: Vec<String> = Vec::new();
        if let Some(max_results) = max_results {
            query.push(format!("maxResults={max_results}"));
        }
        if let Some(token) = &token {
            query.push(format!("nextToken={token}"));
        }
        let answer = emulator
            .list_product_api_pages(product_id, &query.join("&"))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a listing of a product that exists must answer 200, got {} with {:?}",
            answer.status, answer.body
        );
        let page_ids = reported_ids(&answer.items());
        if let Some(max_results) = max_results {
            assert!(
                page_ids.len() as i64 <= max_results,
                "case {case:?}: a page must hold at most maxResults={max_results} items, got {:?}",
                page_ids
            );
        }
        ids.extend(page_ids);
        match answer.next_token() {
            Some(next) => token = Some(next),
            None => return ids,
        }
        assert!(
            ids.len() <= 1_000,
            "case {case:?}: following nextToken must terminate, got {ids:?}"
        );
    }
}

/// A listing reports exactly the API pages the product holds, member for member, in
/// ascending `productApiPageId` order.
#[tokio::test]
async fn a_listing_reports_every_api_page_the_product_holds() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let other_product = emulator.product_with_name("Orders API").await;
    let seeded = seed_api_pages(&emulator, &product_id, 6);

    let answer = emulator.list_product_api_pages(&product_id, "").await;
    assert_eq!(
        answer.status, 200,
        "a listing of a product that exists must answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        reported_ids(&answer.items()),
        seeded,
        "the listing must report every page the product holds, in ascending id order, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.next_token(),
        None,
        "one page holds every item, so there is no nextToken, got {:?}",
        answer.body
    );

    for (index, item) in answer.items().iter().enumerate() {
        let page = seeded_page(&product_id, index);
        let case = page.product_api_page_id.clone();
        assert_eq!(
            item["productApiPageArn"].as_str(),
            Some(page.product_api_page_arn.as_str()),
            "case {case:?}: expected the stored ARN, got {:?}",
            item["productApiPageArn"]
        );
        assert_eq!(
            item["apiUrl"].as_str(),
            Some(page.api_url.as_str()),
            "case {case:?}: expected the stored apiUrl, got {:?}",
            item["apiUrl"]
        );
        assert_eq!(
            item["tryItState"].as_str(),
            Some(page.try_it_state.as_str()),
            "case {case:?}: expected the stored tryItState, got {:?}",
            item["tryItState"]
        );
        assert_eq!(
            item["status"].as_str(),
            Some(page.status.as_str()),
            "case {case:?}: expected the stored status, got {:?}",
            item["status"]
        );
        assert_eq!(
            item["operationName"].as_str().map(str::to_string),
            page.operation_name,
            "case {case:?}: expected the stored operationName, got {:?}",
            item["operationName"]
        );
        let parts = page
            .api_id
            .identifier_parts
            .as_ref()
            .expect("the seeded page identifies its API");
        assert_eq!(
            item["apiId"]["identifierParts"]["path"].as_str(),
            Some(parts.path.as_str()),
            "case {case:?}: expected the stored API path, got {:?}",
            item["apiId"]
        );
        assert_eq!(
            item["apiId"]["identifierParts"]["method"].as_str(),
            Some(parts.method.as_str()),
            "case {case:?}: expected the stored API method, got {:?}",
            item["apiId"]
        );
        assert_eq!(
            item["apiId"]["identifierParts"]["resourceArn"].as_str(),
            Some(parts.resource_arn.as_str()),
            "case {case:?}: expected the stored API resource ARN, got {:?}",
            item["apiId"]
        );
        assert_eq!(
            item["updatedAt"].as_f64(),
            Some(page.updated_at_millis as f64 / 1_000.0),
            "case {case:?}: expected the stored updatedAt, got {:?}",
            item["updatedAt"]
        );
        assert_eq!(
            item["statusException"]["exception"]
                .as_str()
                .map(str::to_string),
            page.status_exception
                .as_ref()
                .and_then(|exception| exception.exception.clone()),
            "case {case:?}: expected the stored statusException, got {:?}",
            item["statusException"]
        );
        assert!(
            item.get("body").is_none(),
            "case {case:?}: the results do not include page bodies, got {item:?}"
        );
    }

    // A page belongs to the product it was created under: another product lists none of
    // them, and the listing is a READ, so a second call answers exactly the same.
    let others = emulator.list_product_api_pages(&other_product, "").await;
    assert_eq!(
        reported_ids(&others.items()),
        Vec::<String>::new(),
        "a product that holds no API page must list none, got {:?}",
        others.body
    );
    let again = emulator.list_product_api_pages(&product_id, "").await;
    assert_eq!(
        reported_ids(&again.items()),
        seeded,
        "a listing must not change what a later caller sees, got {:?}",
        again.body
    );
}

/// Every page size the model admits walks the same set exactly once, and the token of a
/// page resumes strictly after the item it names.
#[tokio::test]
async fn a_listing_pages_through_every_api_page_exactly_once() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let seeded = seed_api_pages(&emulator, &product_id, 7);

    // (case, maxResults): both published bounds of `MaxResults`' `@range`, the sizes
    // between one and the whole set, one above the set, and no maxResults at all.
    let cases: Vec<(&str, Option<i64>)> = vec![
        ("no maxResults at all", None),
        ("maxResults on the published minimum", Some(MAX_RESULTS_MIN)),
        ("maxResults of two", Some(2)),
        ("maxResults of three", Some(3)),
        (
            "maxResults equal to the number of pages",
            Some(seeded.len() as i64),
        ),
        (
            "maxResults one above the number of pages",
            Some(seeded.len() as i64 + 1),
        ),
        ("maxResults on the published maximum", Some(MAX_RESULTS_MAX)),
    ];

    for (case, max_results) in cases {
        let walked = walk(&emulator, &product_id, max_results, case).await;
        assert_eq!(
            walked, seeded,
            "case {case:?}: walking the pages must report every API page exactly once, in \
             ascending id order, got {walked:?}"
        );
    }

    // A token resumes STRICTLY after the item it names: the first page of one item hands
    // back a token, and the next page starts at the second item.
    let first = emulator
        .list_product_api_pages(&product_id, "maxResults=1")
        .await;
    let token = first
        .next_token()
        .unwrap_or_else(|| panic!("a truncated listing must carry a nextToken, got {:?}", first.body));
    let second = emulator
        .list_product_api_pages(&product_id, &format!("maxResults=1&nextToken={token}"))
        .await;
    assert_eq!(
        reported_ids(&second.items()),
        vec![seeded[1].clone()],
        "the page after the token must start at the next API page, got {:?}",
        second.body
    );
}

/// A product id the store cannot resolve is the modelled 404 naming the product, on every
/// form such an id can take.
///
/// Every row names the caller's OWN account's products, whether it supplies the
/// resource-owner scope or not: a read scoped to another account never reaches the resource
/// at all, since that scope is authorized ahead of the read (`resource_owner_scope.rs`).
#[tokio::test]
async fn a_listing_under_an_unresolvable_product_names_the_product() {
    let emulator = Emulator::new();
    let held = emulator.product_with_name("Payments API").await;
    seed_api_pages(&emulator, &held, 2);
    let deleted = emulator.product_with_name("Gone").await;
    assert_eq!(
        emulator.delete_product(&deleted).await.status,
        204,
        "the fixture product must delete"
    );

    // (case, productId, query) — ids `ProductId`'s `@length(10, 30)` and `^[a-z0-9]+$`
    // admit, none of them a product the store holds.
    let cases: Vec<(&str, String, String)> = vec![
        (
            "a product id on the published minimum length",
            string_of_length(PRODUCT_ID_MIN),
            String::new(),
        ),
        (
            "a product id on the published maximum length",
            string_of_length(PRODUCT_ID_MAX),
            String::new(),
        ),
        (
            "a product id of digits only",
            "1234567890".to_string(),
            String::new(),
        ),
        (
            "a product id shaped like one this service mints",
            "p000000999".to_string(),
            String::new(),
        ),
        (
            "a product that has been deleted",
            deleted.clone(),
            String::new(),
        ),
        (
            "an unknown product read under this account's own scope",
            "p000000999".to_string(),
            format!("resourceOwnerAccountId={ACCOUNT_ID}"),
        ),
    ];

    for (case, product_id, query) in cases {
        let answer = emulator.list_product_api_pages(&product_id, &query).await;
        assert_eq!(
            answer.status, 404,
            "case {case:?}: expected HTTP 404, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            RESOURCE_NOT_FOUND_CODE,
            "case {case:?}: expected {RESOURCE_NOT_FOUND_CODE}, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            PRODUCT_NOT_FOUND_MESSAGE,
            "case {case:?}: expected the product's fixed not-found sentence, got {:?}",
            answer.message()
        );
    }

    // The account this emulator does present reads the product's pages.
    let own = emulator
        .list_product_api_pages(&held, &format!("resourceOwnerAccountId={ACCOUNT_ID}"))
        .await;
    assert_eq!(
        own.status, 200,
        "the account this emulator presents must read its own product, got {} with {:?}",
        own.status, own.body
    );
    assert_eq!(
        reported_ids(&own.items()).len(),
        2,
        "the listing must report the pages the product holds, got {:?}",
        own.body
    );
}

/// A `maxResults` outside its published `@range` and a `nextToken` this service never
/// issued are refused, and refusing reports nothing.
#[tokio::test]
async fn a_listing_outside_the_published_bounds_is_refused() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let seeded = seed_api_pages(&emulator, &product_id, 3);

    // (case, query, expected status, expected error code)
    let cases: Vec<(&str, String, u16, &str)> = vec![
        (
            "maxResults on the published minimum",
            format!("maxResults={MAX_RESULTS_MIN}"),
            200,
            "",
        ),
        (
            "maxResults on the published maximum",
            format!("maxResults={MAX_RESULTS_MAX}"),
            200,
            "",
        ),
        (
            "maxResults one below the published minimum",
            format!("maxResults={}", MAX_RESULTS_MIN - 1),
            400,
            BAD_REQUEST_CODE,
        ),
        (
            "maxResults one above the published maximum",
            format!("maxResults={}", MAX_RESULTS_MAX + 1),
            400,
            BAD_REQUEST_CODE,
        ),
        (
            "a nextToken this service never issued",
            "nextToken=not-a-token".to_string(),
            400,
            BAD_REQUEST_CODE,
        ),
        (
            "a nextToken of hex that decodes to no id this service mints",
            "nextToken=7a7a".to_string(),
            200,
            "",
        ),
    ];

    for (case, query, status, code) in cases {
        let answer = emulator.list_product_api_pages(&product_id, &query).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} with {:?}",
            answer.status, answer.body
        );
        if !code.is_empty() {
            assert_eq!(
                answer.error_code(),
                code,
                "case {case:?}: expected {code}, got {:?}",
                answer.body
            );
        }
        assert!(
            !answer.message().contains("not implemented"),
            "case {case:?}: the answer must not be the scaffold's 501 signal, got {:?}",
            answer.message()
        );
    }

    // Every refusal left the store exactly as it was.
    let listed = emulator.list_product_api_pages(&product_id, "").await;
    assert_eq!(
        reported_ids(&listed.items()),
        seeded,
        "a refused listing must leave the product's API pages as they were, got {:?}",
        listed.body
    );
}
