// SPDX-License-Identifier: CC0-1.0

//! `CreateProductApiPage` and `GetProductApiPage` end to end over HTTP: what a create
//! mints under a product, what a read of the page answers, and what both refuse.
//!
//! The rules under test, all stated by this service's own model:
//!
//! 1. A create "creates an API page that documents a Managed API in a product"
//!    (`smithy_query(query="operation", operation="CreateProductApiPage")`), and "the
//!    page's API identifier is taken from the Managed API rather than supplied by the
//!    caller" (`smithy_query(query="doc", shape="CreateProductApiPageRequest",
//!    member="managedApiId")`): the page's `apiId`, the invoke URL it shows and the
//!    content generated for it are COMPUTED from that Managed API's `apiSignature`, and
//!    `displayContent` chooses between those defaults and the caller's own overrides,
//!    member by member.
//! 2. Both resources the request names are resolved, the product first and the Managed API
//!    under it, and a request naming one this store cannot resolve is the modelled
//!    `ResourceNotFoundException` (404) naming THAT resource — the product's fixed
//!    sentence for a product, the Managed API's for an id that names no Managed API of the
//!    account or one the product has not associated.
//! 3. "The page content is generated asynchronously. Use `status` to track it", and the
//!    body is "absent while the page is `IN_PROGRESS`": a new page is `IN_PROGRESS` with no
//!    body, and is `AVAILABLE` with its body from the instant the generation falls due,
//!    whether or not anybody called.
//! 4. Try-It "defaults to `DISABLED`. To enable it, the page's API URL must use HTTPS", so
//!    a create asking for it on a page whose API is not called over HTTPS is the modelled
//!    `BadRequestException` (400).
//!
//! `CreateManagedApi` and `AssociateManagedApis` are still scaffolds, so the Managed API a
//! page documents is seeded into the one shared store every handler reads; every assertion
//! is on what the SERVICE answered over HTTP, so an echoed or canned answer fails.

use serde_json::{json, Value};

use service_com_amazonaws_apiportal_apiportalcontrolservice::ops::types::ApiSignature;
use service_com_amazonaws_apiportal_apiportalcontrolservice::state::{
    managed_api_arn, managed_api_id, product_api_page_arn, ComAmazonawsApiportalApiportalcontrolserviceState,
    ManagedApi, ProductApiPage, MANAGED_API_NOT_FOUND_MESSAGE, MAX_API_PAGES_PER_PRODUCT,
    PAGE_STATUS_AVAILABLE, PAGE_STATUS_IN_PROGRESS, PRODUCT_API_PAGE_NOT_FOUND_MESSAGE,
    PRODUCT_NOT_FOUND_MESSAGE, TRY_IT_REQUIRES_HTTPS_MESSAGE, TRY_IT_STATE_DISABLED,
    TRY_IT_STATE_ENABLED,
};

use crate::product_harness::{
    string_of_length, Answer, Emulator, ACCOUNT_ID, PRODUCT_ID_MAX, PRODUCT_ID_MIN, REGION,
};

/// The wire error code of the shape this service models for an unresolvable resource.
const RESOURCE_NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The wire error code of the shape it models for an invalid request value.
const BAD_REQUEST_CODE: &str = "BadRequestException";

/// The wire error code of the shape it models for an exceeded quota.
const LIMIT_EXCEEDED_CODE: &str = "LimitExceededException";

/// `ProductApiPageId`'s modelled `@length`, from
/// `smithy_query(query="shape", shape="ProductApiPageId")`.
const PAGE_ID_MIN: usize = 10;
const PAGE_ID_MAX: usize = 30;

/// The port an API reached over HTTPS listens on, and the only port Try-It can be enabled
/// on a generated URL for.
const HTTPS_PORT: i64 = 443;

/// An `apiSignature` on `port` answering `method` at `path`, "the attributes that identify
/// an API" (`smithy_query(query="shape", shape="ApiSignature")`).
fn signature(method: &str, host: &str, port: i64, path: &str) -> ApiSignature {
    ApiSignature {
        resource_arn: format!("arn:aws:apigateway:{REGION}::/restapis/r000000001/stages/prod"),
        method: method.to_string(),
        hostname: host.to_string(),
        port: port as i32,
        path: path.to_string(),
    }
}

/// Seed one Managed API into the account and associate it with `product_id`, answering its
/// `managedApiId`.
///
/// `CreateManagedApi` ("promote a discovered API in the API inventory into the managed API
/// list") and `AssociateManagedApis` are still scaffolds, so the resource a page documents
/// is written into the one shared store the handlers read. Nothing else about the page is
/// seeded: every value a create reports is the service's own.
fn seed_associated_managed_api(
    emulator: &Emulator,
    product_id: &str,
    sequence: u64,
    api_signature: ApiSignature,
) -> String {
    let state = emulator
        .engine
        .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
    let mut store = state.lock();
    let id = managed_api_id(sequence);
    store.insert_managed_api(ManagedApi::new(
        id.clone(),
        managed_api_arn(REGION, &id),
        api_signature,
        1_700_000_000_000,
    ));
    let product = store
        .products
        .get_mut(product_id)
        .unwrap_or_else(|| panic!("the fixture product {product_id:?} must be in the store"));
    product.member_managed_api_ids.insert(id.clone());
    id
}

/// Seed one Managed API the account holds but `product_id` has NOT associated.
fn seed_unassociated_managed_api(
    emulator: &Emulator,
    sequence: u64,
    api_signature: ApiSignature,
) -> String {
    let state = emulator
        .engine
        .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
    let mut store = state.lock();
    let id = managed_api_id(sequence);
    store.insert_managed_api(ManagedApi::new(
        id.clone(),
        managed_api_arn(REGION, &id),
        api_signature,
        1_700_000_000_000,
    ));
    id
}

/// Move the instant the content generation of `page_id` falls due to `due_millis`, so what
/// a reader reports about that page is decided by the store and not by the host's speed.
fn pin_the_generation(emulator: &Emulator, product_id: &str, page_id: &str, due_millis: i64) {
    let state = emulator
        .engine
        .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
    let mut store = state.lock();
    let page = store
        .products
        .get_mut(product_id)
        .unwrap_or_else(|| panic!("the fixture product {product_id:?} must be in the store"))
        .api_pages
        .get_mut(page_id)
        .unwrap_or_else(|| panic!("the page {page_id:?} must be in the store"));
    page.generation_due_millis = due_millis;
}

/// The instant the store holds for the content generation of `page_id`. Read WITHOUT going
/// through an operation, so no transition is settled by the reading.
fn stored_generation_due(emulator: &Emulator, product_id: &str, page_id: &str) -> i64 {
    let state = emulator
        .engine
        .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
    let store = state.lock();
    store
        .products
        .get(product_id)
        .unwrap_or_else(|| panic!("the fixture product {product_id:?} must be in the store"))
        .api_pages
        .get(page_id)
        .unwrap_or_else(|| panic!("the page {page_id:?} must be in the store"))
        .generation_due_millis
}

/// Whether `page_id` satisfies `ProductApiPageId`: `^[a-z0-9]+$`, 10..30 characters.
fn is_well_formed_page_id(page_id: &str) -> bool {
    (PAGE_ID_MIN..=PAGE_ID_MAX).contains(&page_id.len())
        && page_id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// One row of the create table: what the Managed API serves, what the request asks for,
/// and what the page must then show.
struct CreateCase {
    case: &'static str,
    api_signature: fn() -> ApiSignature,
    /// The `displayContent` member of the request, or `None` to leave it out entirely.
    display_content: Option<Value>,
    /// The `tryItState` member of the request, or `None` to leave it out.
    try_it_state: Option<&'static str>,
    /// The tags the request carries, or `None` to leave the member out.
    tags: Option<Value>,
    /// The `operationName` the page must show.
    expected_operation_name: &'static str,
    /// The `apiUrl` the page must show.
    expected_api_url: &'static str,
    /// The `tryItState` the page must report.
    expected_try_it_state: &'static str,
}

/// RULE 1: a create computes the page from the Managed API it documents, overriding only
/// what the request overrode, and persists exactly what it reported — so the reader, the
/// listing and the tagging surface all answer that same record.
///
/// The rows span the class: the Managed API's signature differs in method, host, port
/// (the HTTPS port, the HTTP port and a non-default one) and path, and the request differs
/// in the `displayContent` alternative it chooses (absent, `none`, and `overrides` naming
/// one member, two, or all three), in whether it asks for Try-It, and in whether it
/// carries tags.
#[tokio::test]
async fn a_create_computes_the_page_from_the_managed_api_it_documents() {
    let rows = [
        CreateCase {
            case: "the smallest request the model admits",
            api_signature: || signature("GET", "api.example.com", HTTPS_PORT, "/orders"),
            display_content: None,
            try_it_state: None,
            tags: None,
            expected_operation_name: "GET /orders",
            expected_api_url: "https://api.example.com/orders",
            expected_try_it_state: TRY_IT_STATE_DISABLED,
        },
        CreateCase {
            case: "a request choosing the generated content explicitly",
            api_signature: || signature("POST", "api.example.com", HTTPS_PORT, "/orders"),
            display_content: Some(json!({"none": {}})),
            try_it_state: Some(TRY_IT_STATE_DISABLED),
            tags: None,
            expected_operation_name: "POST /orders",
            expected_api_url: "https://api.example.com/orders",
            expected_try_it_state: TRY_IT_STATE_DISABLED,
        },
        CreateCase {
            case: "an API served on the HTTP port",
            api_signature: || signature("ANY", "lb.example.com", 80, "/"),
            display_content: Some(json!({"none": {}})),
            try_it_state: None,
            tags: Some(json!({"team": "payments"})),
            expected_operation_name: "ANY /",
            expected_api_url: "http://lb.example.com/",
            expected_try_it_state: TRY_IT_STATE_DISABLED,
        },
        CreateCase {
            case: "an API served on a non-default port",
            api_signature: || signature("PUT", "lb.example.com", 8080, "/orders/{orderId}"),
            display_content: None,
            try_it_state: None,
            tags: None,
            expected_operation_name: "PUT /orders/{orderId}",
            expected_api_url: "http://lb.example.com:8080/orders/{orderId}",
            expected_try_it_state: TRY_IT_STATE_DISABLED,
        },
        CreateCase {
            case: "a request overriding the page title only",
            api_signature: || signature("GET", "api.example.com", HTTPS_PORT, "/orders"),
            display_content: Some(json!({"overrides": {"operationName": "List orders"}})),
            try_it_state: None,
            tags: None,
            expected_operation_name: "List orders",
            expected_api_url: "https://api.example.com/orders",
            expected_try_it_state: TRY_IT_STATE_DISABLED,
        },
        CreateCase {
            case: "a request overriding the invoke URL only",
            api_signature: || signature("GET", "api.example.com", 8080, "/orders"),
            display_content: Some(
                json!({"overrides": {"apiUrl": "https://docs.example.com/invoke/orders"}}),
            ),
            try_it_state: Some(TRY_IT_STATE_ENABLED),
            tags: None,
            expected_operation_name: "GET /orders",
            expected_api_url: "https://docs.example.com/invoke/orders",
            expected_try_it_state: TRY_IT_STATE_ENABLED,
        },
        CreateCase {
            case: "a request overriding every member of the content",
            api_signature: || signature("DELETE", "api.example.com", HTTPS_PORT, "/orders/1"),
            display_content: Some(json!({"overrides": {
                "operationName": "Cancel an order",
                "apiUrl": "https://api.example.com/orders/1",
                "body": "# Cancel an order\n\nSend DELETE.",
            }})),
            try_it_state: Some(TRY_IT_STATE_ENABLED),
            tags: Some(json!({"team": "orders", "tier": "gold"})),
            expected_operation_name: "Cancel an order",
            expected_api_url: "https://api.example.com/orders/1",
            expected_try_it_state: TRY_IT_STATE_ENABLED,
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let product_id = emulator.product_with_name("Payments API").await;
        let api_signature = (row.api_signature)();
        let managed_api_id =
            seed_associated_managed_api(&emulator, &product_id, 1, api_signature.clone());

        let mut request = json!({"managedApiId": managed_api_id});
        if let Some(display_content) = &row.display_content {
            request["displayContent"] = display_content.clone();
        }
        if let Some(try_it_state) = row.try_it_state {
            request["tryItState"] = json!(try_it_state);
        }
        if let Some(tags) = &row.tags {
            request["tags"] = tags.clone();
        }

        let created = emulator
            .create_product_api_page(&product_id, &request)
            .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateProductApiPage must answer 201, got {} with {:?}",
            created.status, created.body
        );

        let page_id = created.string("productApiPageId").to_string();
        assert!(
            is_well_formed_page_id(&page_id),
            "case {case:?}: expected a ProductApiPageId of 10..30 lowercase alphanumerics, got \
             {page_id:?}"
        );
        assert_eq!(
            created.string("productApiPageArn"),
            product_api_page_arn(REGION, &product_id, &page_id),
            "case {case:?}: expected the ARN of the page under its product, got {:?}",
            created.body["productApiPageArn"]
        );
        assert_eq!(
            created.body["apiId"]["identifierParts"],
            json!({
                "path": api_signature.path,
                "method": api_signature.method,
                "resourceArn": api_signature.resource_arn,
            }),
            "case {case:?}: the page's apiId must be the Managed API's own signature, got {:?}",
            created.body["apiId"]
        );
        assert_eq!(
            created.body["displayContent"]["operationName"],
            json!(row.expected_operation_name),
            "case {case:?}: expected the title {:?}, got {:?}",
            row.expected_operation_name,
            created.body["displayContent"]
        );
        assert_eq!(
            created.body["displayContent"]["apiUrl"],
            json!(row.expected_api_url),
            "case {case:?}: expected the invoke URL {:?}, got {:?}",
            row.expected_api_url,
            created.body["displayContent"]
        );
        assert_eq!(
            created.body["displayContent"]["body"],
            Value::Null,
            "case {case:?}: the body is absent while the page is IN_PROGRESS, got {:?}",
            created.body["displayContent"]
        );
        assert_eq!(
            created.body["status"],
            json!(PAGE_STATUS_IN_PROGRESS),
            "case {case:?}: a page whose content is being generated reports \
             {PAGE_STATUS_IN_PROGRESS:?}, got {:?}",
            created.body["status"]
        );
        assert_eq!(
            created.body["tryItState"],
            json!(row.expected_try_it_state),
            "case {case:?}: expected tryItState {:?}, got {:?}",
            row.expected_try_it_state,
            created.body["tryItState"]
        );
        assert_eq!(
            created.body["statusException"],
            Value::Null,
            "case {case:?}: a page whose generation has not failed carries no \
             statusException, got {:?}",
            created.body["statusException"]
        );
        assert_eq!(
            created.body["tags"],
            row.tags.clone().unwrap_or_else(|| json!({})),
            "case {case:?}: expected the tags the request carried, got {:?}",
            created.body["tags"]
        );
        assert!(
            created.updated_at() > 0.0,
            "case {case:?}: a created page reports when it was last updated, got {:?}",
            created.body["updatedAt"]
        );

        // ROUND TRIP: the reader answers the record the create persisted, member for
        // member, and the listing reports the same page.
        let read = emulator
            .get_product_api_page(&product_id, &page_id, "")
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetProductApiPage must answer 200, got {} with {:?}",
            read.status, read.body
        );
        for member in [
            "productApiPageId",
            "productApiPageArn",
            "apiId",
            "displayContent",
            "tryItState",
            "status",
            "updatedAt",
            "tags",
        ] {
            assert_eq!(
                read.body[member], created.body[member],
                "case {case:?}: the reader must answer the created page's {member}, got {:?}",
                read.body[member]
            );
        }
        let listed = emulator.list_product_api_pages(&product_id, "").await;
        assert_eq!(
            listed
                .items()
                .iter()
                .map(|item| item["productApiPageId"].as_str().unwrap_or_default())
                .collect::<Vec<&str>>(),
            vec![page_id.as_str()],
            "case {case:?}: the listing must report the created page, got {:?}",
            listed.body
        );

        // The tags the create supplied live on the page's own record, so the ARN-addressed
        // tagging surface reports them for that ARN.
        let tags = emulator
            .list_tags_for_resource(created.string("productApiPageArn"))
            .await;
        assert_eq!(
            tags.body["tags"],
            row.tags.unwrap_or_else(|| json!({})),
            "case {case:?}: ListTagsForResource must report the page's own tags, got {:?}",
            tags.body
        );
    }
}

/// RULE 2: a create naming a resource this store cannot resolve is the modelled 404
/// naming THAT resource, and persists nothing.
///
/// The rows differ in which of the two resources does not resolve and in the form the
/// unresolvable id takes: both published length bounds, digits only, an id shaped like one
/// this service mints, a product that has been deleted, and a Managed API the account
/// holds but the product has not associated.
#[tokio::test]
async fn a_create_naming_an_unresolvable_resource_names_that_resource() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let associated = seed_associated_managed_api(
        &emulator,
        &product_id,
        1,
        signature("GET", "api.example.com", HTTPS_PORT, "/orders"),
    );
    let unassociated = seed_unassociated_managed_api(
        &emulator,
        2,
        signature("GET", "api.example.com", HTTPS_PORT, "/invoices"),
    );
    let deleted = emulator.product_with_name("Gone").await;
    assert_eq!(
        emulator.delete_product(&deleted).await.status,
        204,
        "the fixture product must delete"
    );

    // (case, productId, managedApiId, the sentence the refusal must carry)
    let cases: Vec<(&str, String, String, &str)> = vec![
        (
            "a product id on the published minimum length",
            string_of_length(PRODUCT_ID_MIN),
            associated.clone(),
            PRODUCT_NOT_FOUND_MESSAGE,
        ),
        (
            "a product id on the published maximum length",
            string_of_length(PRODUCT_ID_MAX),
            associated.clone(),
            PRODUCT_NOT_FOUND_MESSAGE,
        ),
        (
            "a product id of digits only",
            "1234567890".to_string(),
            associated.clone(),
            PRODUCT_NOT_FOUND_MESSAGE,
        ),
        (
            "a product that has been deleted",
            deleted.clone(),
            associated.clone(),
            PRODUCT_NOT_FOUND_MESSAGE,
        ),
        (
            "a Managed API id on the published minimum length",
            product_id.clone(),
            string_of_length(PAGE_ID_MIN),
            MANAGED_API_NOT_FOUND_MESSAGE,
        ),
        (
            "a Managed API id on the published maximum length",
            product_id.clone(),
            string_of_length(PAGE_ID_MAX),
            MANAGED_API_NOT_FOUND_MESSAGE,
        ),
        (
            "a Managed API id shaped like one this service mints",
            product_id.clone(),
            managed_api_id(999),
            MANAGED_API_NOT_FOUND_MESSAGE,
        ),
        (
            "a Managed API the product has not associated",
            product_id.clone(),
            unassociated.clone(),
            MANAGED_API_NOT_FOUND_MESSAGE,
        ),
        (
            "neither resource resolving, which names the product first",
            "p000000999".to_string(),
            managed_api_id(999),
            PRODUCT_NOT_FOUND_MESSAGE,
        ),
    ];

    for (case, product, managed_api, message) in cases {
        let answer = emulator
            .create_product_api_page(&product, &json!({"managedApiId": managed_api}))
            .await;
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
            message,
            "case {case:?}: expected the fixed not-found sentence of the resource that does \
             not resolve, got {:?}",
            answer.message()
        );
    }

    // Every refusal persisted nothing: the product still holds no API page, and a read of
    // a page id none of them minted names the page.
    let listed = emulator.list_product_api_pages(&product_id, "").await;
    assert!(
        listed.items().is_empty(),
        "a refused create must persist no API page, got {:?}",
        listed.body
    );
    let read = emulator
        .get_product_api_page(&product_id, "ap00000001", "")
        .await;
    assert_eq!(
        read.status, 404,
        "a read of a page nothing created must answer 404, got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.message(),
        PRODUCT_API_PAGE_NOT_FOUND_MESSAGE,
        "a read of a page nothing created must name the page, got {:?}",
        read.message()
    );
    // The product is resolved FIRST, so a read under a product this store does not hold
    // names the product rather than the page under it.
    let orphan = emulator
        .get_product_api_page("p000000999", "ap00000001", "")
        .await;
    assert_eq!(
        orphan.message(),
        PRODUCT_NOT_FOUND_MESSAGE,
        "a read under a product this store does not hold must name the product, got {:?}",
        orphan.message()
    );
}

/// RULE 3: the content is generated asynchronously — a new page is `IN_PROGRESS` with no
/// body, and is `AVAILABLE` with the content from the instant the generation falls due.
///
/// The body is the one generated from the Managed API when the create overrode none, and
/// the caller's own when it did, so both rows are driven; `rawDisplayContent` is "returned
/// only when `includeRawDisplayContent` is `true`".
#[tokio::test]
async fn the_page_content_becomes_available_when_its_generation_falls_due() {
    // (case, the overrides the request carries, the body the page must publish)
    let rows: Vec<(&str, Option<Value>, String)> = vec![
        (
            "a page whose content the service generated",
            None,
            format!(
                "# GET /orders\n\n`GET https://api.example.com/orders`\n\nServed by \
                 `arn:aws:apigateway:{REGION}::/restapis/r000000001/stages/prod`.\n"
            ),
        ),
        (
            "a page whose body the create overrode",
            Some(json!({"overrides": {"body": "# Orders\n\nWritten by hand."}})),
            "# Orders\n\nWritten by hand.".to_string(),
        ),
    ];

    for (case, display_content, expected_body) in rows {
        let emulator = Emulator::new();
        let product_id = emulator.product_with_name("Payments API").await;
        let managed_api = seed_associated_managed_api(
            &emulator,
            &product_id,
            1,
            signature("GET", "api.example.com", HTTPS_PORT, "/orders"),
        );
        let mut request = json!({"managedApiId": managed_api});
        if let Some(display_content) = display_content {
            request["displayContent"] = display_content;
        }

        let created = emulator
            .create_product_api_page(&product_id, &request)
            .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateProductApiPage must answer 201, got {} with {:?}",
            created.status, created.body
        );
        let page_id = created.string("productApiPageId").to_string();

        // The generation the create started falls due at an instant of its own, which is
        // never the instant of the call: a caller reading straight after it still sees the
        // transient status.
        let due = stored_generation_due(&emulator, &product_id, &page_id);
        let created_at = (created.updated_at() * 1_000.0) as i64;
        assert!(
            due > created_at,
            "case {case:?}: the content generation must fall due after the create, got {due} \
             against {created_at}"
        );

        // Pinned, so what every reader answers below is decided by the store rather than by
        // how fast the host ran between these calls.
        pin_the_generation(&emulator, &product_id, &page_id, i64::MAX);
        let pending = emulator
            .get_product_api_page(&product_id, &page_id, "includeRawDisplayContent=true")
            .await;
        assert_eq!(
            pending.body["status"],
            json!(PAGE_STATUS_IN_PROGRESS),
            "case {case:?}: a page whose generation is not due reports \
             {PAGE_STATUS_IN_PROGRESS:?}, got {:?}",
            pending.body
        );
        assert_eq!(
            pending.body["displayContent"]["body"],
            Value::Null,
            "case {case:?}: the body is absent while the page is IN_PROGRESS, got {:?}",
            pending.body["displayContent"]
        );
        assert_eq!(
            pending.body["rawDisplayContent"],
            Value::Null,
            "case {case:?}: a page with no published content reports no raw body, got {:?}",
            pending.body
        );

        // The instant the generation falls due, the page is AVAILABLE and publishes its
        // content — and `updatedAt` is that instant, not the instant it was observed.
        pin_the_generation(&emulator, &product_id, &page_id, 1_700_000_500_000);
        let ready = emulator
            .get_product_api_page(&product_id, &page_id, "")
            .await;
        assert_eq!(
            ready.body["status"],
            json!(PAGE_STATUS_AVAILABLE),
            "case {case:?}: a page whose generation came due reports \
             {PAGE_STATUS_AVAILABLE:?}, got {:?}",
            ready.body
        );
        assert_eq!(
            ready.body["displayContent"]["body"],
            json!(expected_body),
            "case {case:?}: expected the published content {expected_body:?}, got {:?}",
            ready.body["displayContent"]
        );
        assert_eq!(
            ready.updated_at(),
            1_700_000_500_000_f64 / 1_000.0,
            "case {case:?}: updatedAt must be the instant the generation fell due, got {:?}",
            ready.body["updatedAt"]
        );
        assert_eq!(
            ready.body["rawDisplayContent"],
            Value::Null,
            "case {case:?}: the raw body is returned only when it was asked for, got {:?}",
            ready.body
        );
        let raw = emulator
            .get_product_api_page(&product_id, &page_id, "includeRawDisplayContent=true")
            .await;
        assert_eq!(
            raw.body["rawDisplayContent"],
            json!(expected_body),
            "case {case:?}: expected the page's Markdown body, got {:?}",
            raw.body
        );

        // Every reporter of the page agrees about the status the clock settled.
        let listed = emulator.list_product_api_pages(&product_id, "").await;
        assert_eq!(
            listed.items().first().map(|item| &item["status"]),
            Some(&json!(PAGE_STATUS_AVAILABLE)),
            "case {case:?}: the listing must report the settled status, got {:?}",
            listed.body
        );
    }
}

/// One row of the Try-It table: where the page's URL comes from, what the request asks
/// for, and the HTTP status the create must answer.
struct TryItCase {
    case: &'static str,
    /// The port the Managed API this page documents is served on.
    port: i64,
    /// The `displayContent` member of the request, or `None` to leave it out.
    display_content: Option<Value>,
    /// The `tryItState` member of the request, or `None` to leave it out.
    try_it_state: Option<&'static str>,
    expected_status: u16,
}

/// RULE 4: Try-It is enabled only on a page whose API is called over HTTPS, and the
/// refusal states that requirement.
///
/// The rows differ in where the page's URL comes from (the Managed API's own port, or the
/// override the request carries) and in what the request asks for.
#[tokio::test]
async fn try_it_is_enabled_only_on_a_page_whose_api_uses_https() {
    let rows = vec![
        TryItCase {
            case: "Try-It on an API served over HTTPS",
            port: HTTPS_PORT,
            display_content: None,
            try_it_state: Some(TRY_IT_STATE_ENABLED),
            expected_status: 201,
        },
        TryItCase {
            case: "Try-It on an API served over HTTP",
            port: 8080,
            display_content: None,
            try_it_state: Some(TRY_IT_STATE_ENABLED),
            expected_status: 400,
        },
        TryItCase {
            case: "Try-It on an API served on the HTTP port",
            port: 80,
            display_content: None,
            try_it_state: Some(TRY_IT_STATE_ENABLED),
            expected_status: 400,
        },
        TryItCase {
            case: "Try-It on an overridden HTTPS URL for an API served over HTTP",
            port: 8080,
            display_content: Some(
                json!({"overrides": {"apiUrl": "https://docs.example.com/orders"}}),
            ),
            try_it_state: Some(TRY_IT_STATE_ENABLED),
            expected_status: 201,
        },
        TryItCase {
            case: "Try-It on an overridden HTTP URL for an API served over HTTPS",
            port: HTTPS_PORT,
            display_content: Some(json!({"overrides": {"apiUrl": "http://docs.example.com/orders"}})),
            try_it_state: Some(TRY_IT_STATE_ENABLED),
            expected_status: 400,
        },
        TryItCase {
            case: "a page that does not ask for Try-It on an API served over HTTP",
            port: 8080,
            display_content: None,
            try_it_state: Some(TRY_IT_STATE_DISABLED),
            expected_status: 201,
        },
        TryItCase {
            case: "a page that names no Try-It state at all on an API served over HTTP",
            port: 8080,
            display_content: None,
            try_it_state: None,
            expected_status: 201,
        },
    ];

    for row in rows {
        let case = row.case;
        let status = row.expected_status;
        let emulator = Emulator::new();
        let product_id = emulator.product_with_name("Payments API").await;
        let managed_api = seed_associated_managed_api(
            &emulator,
            &product_id,
            1,
            signature("GET", "api.example.com", row.port, "/orders"),
        );
        let mut request = json!({"managedApiId": managed_api});
        if let Some(display_content) = row.display_content {
            request["displayContent"] = display_content;
        }
        if let Some(try_it_state) = row.try_it_state {
            request["tryItState"] = json!(try_it_state);
        }

        let answer = emulator
            .create_product_api_page(&product_id, &request)
            .await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} with {:?}",
            answer.status, answer.body
        );
        if status == 400 {
            assert_eq!(
                answer.error_code(),
                BAD_REQUEST_CODE,
                "case {case:?}: expected {BAD_REQUEST_CODE}, got {:?}",
                answer.body
            );
            assert_eq!(
                answer.message(),
                TRY_IT_REQUIRES_HTTPS_MESSAGE,
                "case {case:?}: expected the fixed Try-It sentence, got {:?}",
                answer.message()
            );
            let listed = emulator.list_product_api_pages(&product_id, "").await;
            assert!(
                listed.items().is_empty(),
                "case {case:?}: a refused create must persist no API page, got {:?}",
                listed.body
            );
        }
    }
}

/// A product fills up at the bound this emulator's store holds API pages to, and the
/// create beyond it is the modelled 429 rather than a page the store cannot keep.
#[tokio::test]
async fn a_create_beyond_the_stores_bound_is_refused() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let managed_api = seed_associated_managed_api(
        &emulator,
        &product_id,
        1,
        signature("GET", "api.example.com", HTTPS_PORT, "/orders"),
    );

    // One page short of the bound: the next create is accepted, the one after it is not.
    seed_api_pages_up_to(&emulator, &product_id, MAX_API_PAGES_PER_PRODUCT - 1);
    let last = emulator
        .create_product_api_page(&product_id, &json!({"managedApiId": managed_api.clone()}))
        .await;
    assert_eq!(
        last.status, 201,
        "the create that fills the product must be accepted, got {} with {:?}",
        last.status, last.body
    );

    let beyond = emulator
        .create_product_api_page(&product_id, &json!({"managedApiId": managed_api}))
        .await;
    assert_eq!(
        beyond.status, 429,
        "a create beyond the bound must answer 429, got {} with {:?}",
        beyond.status, beyond.body
    );
    assert_eq!(
        beyond.error_code(),
        LIMIT_EXCEEDED_CODE,
        "expected {LIMIT_EXCEEDED_CODE}, got {:?}",
        beyond.body
    );
    assert!(
        beyond
            .message()
            .contains(&MAX_API_PAGES_PER_PRODUCT.to_string()),
        "the quota sentence must state the bound that was exceeded, got {:?}",
        beyond.message()
    );
}

/// Fill `product_id` with `count` API pages, written straight into the store so the bound
/// is reached without one HTTP call per page.
fn seed_api_pages_up_to(emulator: &Emulator, product_id: &str, count: usize) {
    let state = emulator
        .engine
        .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
    let mut store = state.lock();
    let managed_api = ManagedApi::new(
        managed_api_id(1),
        managed_api_arn(REGION, &managed_api_id(1)),
        signature("GET", "api.example.com", HTTPS_PORT, "/orders"),
        1_700_000_000_000,
    );
    let product = store
        .products
        .get_mut(product_id)
        .unwrap_or_else(|| panic!("the fixture product {product_id:?} must be in the store"));
    for index in 0..count {
        // Ids outside the form this service MINTS (`ap<hex>`), so filling the product
        // cannot collide with the page the create below mints.
        let page_id = format!("sd{index:08}");
        product.insert_api_page(ProductApiPage::new(
            page_id.clone(),
            product_api_page_arn(REGION, product_id, &page_id),
            &managed_api,
            Option::None,
            Option::None,
            std::collections::BTreeMap::new(),
            1_700_000_000_000,
        ));
    }
}

/// A page belongs to the product it was created under: another product neither lists it
/// nor reads it, and the account this emulator presents is the only scope that reaches it.
#[tokio::test]
async fn a_page_belongs_to_the_product_it_was_created_under() {
    let emulator = Emulator::new();
    let owner = emulator.product_with_name("Payments API").await;
    let other = emulator.product_with_name("Orders API").await;
    let managed_api = seed_associated_managed_api(
        &emulator,
        &owner,
        1,
        signature("GET", "api.example.com", HTTPS_PORT, "/orders"),
    );
    let created = emulator
        .create_product_api_page(&owner, &json!({"managedApiId": managed_api}))
        .await;
    assert_eq!(
        created.status, 201,
        "CreateProductApiPage must answer 201, got {} with {:?}",
        created.status, created.body
    );
    let page_id = created.string("productApiPageId").to_string();

    let foreign: Answer = emulator.get_product_api_page(&other, &page_id, "").await;
    assert_eq!(
        foreign.status, 404,
        "another product must not read this product's page, got {} with {:?}",
        foreign.status, foreign.body
    );
    assert_eq!(
        foreign.message(),
        PRODUCT_API_PAGE_NOT_FOUND_MESSAGE,
        "a page of another product must be reported as no page of this one, got {:?}",
        foreign.message()
    );

    // The one account this emulator presents reads the page under its own scope.
    let own = emulator
        .get_product_api_page(&owner, &page_id, &format!("resourceOwnerAccountId={ACCOUNT_ID}"))
        .await;
    assert_eq!(
        own.status, 200,
        "the account this emulator presents must read its own page, got {} with {:?}",
        own.status, own.body
    );
    assert_eq!(
        own.string("productApiPageId"),
        page_id,
        "the read under this account's own scope must answer the same page, got {:?}",
        own.body
    );
}
