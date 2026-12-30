// SPDX-License-Identifier: CC0-1.0

//! `UpdateProductApiPage` and `DeleteProductApiPage` end to end over HTTP: what a write
//! changes on an API page this service holds, what a delete leaves behind, and what both
//! refuse.
//!
//! The rules under test, both stated by this service's own model:
//!
//! 1. An update "updates an API page. Only the fields supplied in the request are changed"
//!    (`smithy_query(query="operation", operation="UpdateProductApiPage")`), and every
//!    member of `DisplayContentOverrides` is optional, so a request replaces exactly the
//!    members it names and leaves every other one at its stored value; the `none`
//!    alternative asks for "the content generated from the Managed API" again. The page's
//!    `apiId` is taken from the Managed API rather than supplied by a caller, so no update
//!    changes it.
//! 2. A delete removes the page from the product that owns it, and a `displayOrder` entry
//!    naming it is a REFERENCE to that page, so the product's navigation no longer carries
//!    it. The delete is `@idempotent`, so a page that is already absent is one the call has
//!    already had its whole effect on and the call succeeds; the PRODUCT the path addresses
//!    must still resolve, and a write naming a product — or, for the update, a page — this
//!    store cannot resolve is the modelled `ResourceNotFoundException` (404) naming the
//!    first of the two that does not resolve.
//!
//! Every assertion is on what the SERVICE answered over HTTP, read back through
//! `GetProductApiPage`, `ListProductApiPages` and `GetProduct`.

use serde_json::{json, Value};

use service_com_amazonaws_apiportal_apiportalcontrolservice::ops::types::ApiSignature;
use service_com_amazonaws_apiportal_apiportalcontrolservice::state::{
    managed_api_arn, managed_api_id, ComAmazonawsApiportalApiportalcontrolserviceState, ManagedApi,
    PAGE_STATUS_IN_PROGRESS, PRODUCT_API_PAGE_NOT_FOUND_MESSAGE, PRODUCT_NOT_FOUND_MESSAGE,
    TRY_IT_REQUIRES_HTTPS_MESSAGE, TRY_IT_STATE_DISABLED, TRY_IT_STATE_ENABLED,
};

use crate::product_harness::{Emulator, REGION};

/// The wire error code of the shape this service models for an unresolvable resource.
const RESOURCE_NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The wire error code of the shape it models for an invalid request value.
const BAD_REQUEST_CODE: &str = "BadRequestException";

/// The port an API reached over HTTPS listens on.
const HTTPS_PORT: i32 = 443;

/// The Managed API every fixture page documents: one API answered over HTTPS, so the page
/// it generates may carry Try-It.
fn fixture_signature() -> ApiSignature {
    ApiSignature {
        resource_arn: format!("arn:aws:apigateway:{REGION}::/restapis/r000000001/stages/prod"),
        method: "GET".to_string(),
        hostname: "api.example.com".to_string(),
        port: HTTPS_PORT,
        path: "/orders".to_string(),
    }
}

/// A product holding one API page, answering `(productId, productApiPageId)`.
///
/// `CreateManagedApi` and `AssociateManagedApis` are still scaffolds, so the Managed API
/// the page documents is seeded into the one shared store the handlers read; the page
/// itself is created through the service.
async fn product_with_one_api_page(emulator: &Emulator) -> (String, String) {
    let product_id = emulator.product_with_name("Payments API").await;
    let managed_api = {
        let state = emulator
            .engine
            .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
        let mut store = state.lock();
        let id = managed_api_id(1);
        store.insert_managed_api(ManagedApi::new(
            id.clone(),
            managed_api_arn(REGION, &id),
            fixture_signature(),
            1_700_000_000_000,
        ));
        store
            .products
            .get_mut(&product_id)
            .expect("the fixture product must be in the store")
            .member_managed_api_ids
            .insert(id.clone());
        id
    };
    let created = emulator
        .create_product_api_page(&product_id, &json!({"managedApiId": managed_api}))
        .await;
    assert_eq!(
        created.status, 201,
        "CreateProductApiPage must answer 201, got {} with {:?}",
        created.status, created.body
    );
    (
        product_id,
        created.string("productApiPageId").to_string(),
    )
}

/// One row of the update table: the request, and the title, URL and Try-It state the page
/// must carry afterwards.
struct UpdateCase {
    case: &'static str,
    request: fn() -> Value,
    expected_operation_name: &'static str,
    expected_api_url: &'static str,
    expected_try_it_state: &'static str,
}

/// RULE 1: an update changes only the members the request supplied, and every later read
/// answers the record it left.
///
/// The rows span the class: a request that changes nothing, one that changes only Try-It,
/// one that overrides only the title, only the URL, only the body, every member at once,
/// and one that asks for the generated content back.
#[tokio::test]
async fn an_update_changes_only_the_members_the_request_supplied() {
    let rows = [
        UpdateCase {
            case: "a request that supplies no member at all",
            request: || json!({}),
            expected_operation_name: "GET /orders",
            expected_api_url: "https://api.example.com/orders",
            expected_try_it_state: TRY_IT_STATE_DISABLED,
        },
        UpdateCase {
            case: "a request that only enables Try-It",
            request: || json!({"tryItState": TRY_IT_STATE_ENABLED}),
            expected_operation_name: "GET /orders",
            expected_api_url: "https://api.example.com/orders",
            expected_try_it_state: TRY_IT_STATE_ENABLED,
        },
        UpdateCase {
            case: "a request that overrides the title only",
            request: || json!({"displayContent": {"overrides": {"operationName": "List orders"}}}),
            expected_operation_name: "List orders",
            expected_api_url: "https://api.example.com/orders",
            expected_try_it_state: TRY_IT_STATE_DISABLED,
        },
        UpdateCase {
            case: "a request that overrides the invoke URL only",
            request: || {
                json!({"displayContent": {"overrides": {"apiUrl": "https://docs.example.com/orders"}}})
            },
            expected_operation_name: "GET /orders",
            expected_api_url: "https://docs.example.com/orders",
            expected_try_it_state: TRY_IT_STATE_DISABLED,
        },
        UpdateCase {
            case: "a request that overrides the body only",
            request: || json!({"displayContent": {"overrides": {"body": "# Orders\n\nUpdated."}}}),
            expected_operation_name: "GET /orders",
            expected_api_url: "https://api.example.com/orders",
            expected_try_it_state: TRY_IT_STATE_DISABLED,
        },
        UpdateCase {
            case: "a request that overrides every member and enables Try-It",
            request: || {
                json!({
                    "displayContent": {"overrides": {
                        "operationName": "List orders",
                        "apiUrl": "https://docs.example.com/orders",
                        "body": "# Orders\n\nUpdated.",
                    }},
                    "tryItState": TRY_IT_STATE_ENABLED,
                })
            },
            expected_operation_name: "List orders",
            expected_api_url: "https://docs.example.com/orders",
            expected_try_it_state: TRY_IT_STATE_ENABLED,
        },
        UpdateCase {
            case: "a request that asks for the generated content back",
            request: || json!({"displayContent": {"none": {}}}),
            expected_operation_name: "GET /orders",
            expected_api_url: "https://api.example.com/orders",
            expected_try_it_state: TRY_IT_STATE_DISABLED,
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let (product_id, page_id) = product_with_one_api_page(&emulator).await;
        let created = emulator
            .get_product_api_page(&product_id, &page_id, "")
            .await;

        let updated = emulator
            .update_product_api_page(&product_id, &page_id, &(row.request)())
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: UpdateProductApiPage must answer 200, got {} with {:?}",
            updated.status, updated.body
        );
        assert_eq!(
            updated.body["displayContent"]["operationName"],
            json!(row.expected_operation_name),
            "case {case:?}: expected the title {:?}, got {:?}",
            row.expected_operation_name,
            updated.body["displayContent"]
        );
        assert_eq!(
            updated.body["displayContent"]["apiUrl"],
            json!(row.expected_api_url),
            "case {case:?}: expected the invoke URL {:?}, got {:?}",
            row.expected_api_url,
            updated.body["displayContent"]
        );
        assert_eq!(
            updated.body["tryItState"],
            json!(row.expected_try_it_state),
            "case {case:?}: expected tryItState {:?}, got {:?}",
            row.expected_try_it_state,
            updated.body["tryItState"]
        );
        // The members no caller supplies are the ones the create computed from the Managed
        // API: the page's identity and the API it documents are unchanged.
        assert_eq!(
            updated.body["productApiPageId"], created.body["productApiPageId"],
            "case {case:?}: an update must not change the page's id, got {:?}",
            updated.body["productApiPageId"]
        );
        assert_eq!(
            updated.body["productApiPageArn"], created.body["productApiPageArn"],
            "case {case:?}: an update must not change the page's ARN, got {:?}",
            updated.body["productApiPageArn"]
        );
        assert_eq!(
            updated.body["apiId"], created.body["apiId"],
            "case {case:?}: the apiId is taken from the Managed API, so an update must not \
             change it, got {:?}",
            updated.body["apiId"]
        );
        assert_eq!(
            updated.body["status"],
            json!(PAGE_STATUS_IN_PROGRESS),
            "case {case:?}: the page's content generation is still pending, got {:?}",
            updated.body["status"]
        );

        // ROUND TRIP: the reader answers the updated record, member for member.
        let read = emulator
            .get_product_api_page(&product_id, &page_id, "")
            .await;
        for member in [
            "productApiPageId",
            "productApiPageArn",
            "apiId",
            "displayContent",
            "tryItState",
            "status",
            "updatedAt",
        ] {
            assert_eq!(
                read.body[member], updated.body[member],
                "case {case:?}: the reader must answer the updated page's {member}, got {:?}",
                read.body[member]
            );
        }
    }
}

/// RULE 1, the Try-It requirement the update is held to as well: an update that would
/// leave Try-It enabled on a page whose API is not called over HTTPS is refused, and the
/// stored page is left exactly as it was.
#[tokio::test]
async fn an_update_cannot_leave_try_it_enabled_on_a_page_that_is_not_https() {
    // (case, whether the page already carries Try-It before the update, the update request)
    let rows: Vec<(&str, bool, Value)> = vec![
        (
            "enabling Try-It while overriding the URL to one that is not HTTPS",
            false,
            json!({
                "displayContent": {"overrides": {"apiUrl": "http://docs.example.com/orders"}},
                "tryItState": TRY_IT_STATE_ENABLED,
            }),
        ),
        (
            "overriding the URL to one that is not HTTPS on a page that already has Try-It",
            true,
            json!({"displayContent": {"overrides": {"apiUrl": "http://docs.example.com/orders"}}}),
        ),
    ];

    for (case, try_it_already_enabled, request) in rows {
        let emulator = Emulator::new();
        let (product_id, page_id) = product_with_one_api_page(&emulator).await;
        // A row whose page already carries Try-It has it enabled while the page's URL still
        // is one Try-It is allowed on.
        if try_it_already_enabled {
            let enabled = emulator
                .update_product_api_page(
                    &product_id,
                    &page_id,
                    &json!({"tryItState": TRY_IT_STATE_ENABLED}),
                )
                .await;
            assert_eq!(
                enabled.status, 200,
                "case {case:?}: enabling Try-It on an HTTPS page must be accepted, got {} with \
                 {:?}",
                enabled.status, enabled.body
            );
        }
        let before = emulator
            .get_product_api_page(&product_id, &page_id, "")
            .await;

        let answer = emulator
            .update_product_api_page(&product_id, &page_id, &request)
            .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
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

        let after = emulator
            .get_product_api_page(&product_id, &page_id, "")
            .await;
        assert_eq!(
            after.body, before.body,
            "case {case:?}: a refused update must leave the page exactly as it was, got {:?}",
            after.body
        );
    }
}

/// RULE 2: a delete removes the page from the product that owns it and with it every
/// navigation entry that pointed at the page.
#[tokio::test]
async fn a_delete_removes_the_page_and_every_reference_to_it() {
    let emulator = Emulator::new();
    let (product_id, page_id) = product_with_one_api_page(&emulator).await;
    let page_arn = emulator
        .get_product_api_page(&product_id, &page_id, "")
        .await
        .string("productApiPageArn")
        .to_string();

    // The product's navigation REFERENCES the page, so the order carries it while the
    // page exists.
    let ordered = emulator
        .update_product(
            &product_id,
            &json!({"displayOrder": {"contents": [
                {"sectionName": "Orders", "productApiPageArns": [page_arn]},
            ]}}),
        )
        .await;
    assert_eq!(
        ordered.status, 200,
        "UpdateProduct must answer 200, got {} with {:?}",
        ordered.status, ordered.body
    );
    assert_eq!(
        ordered.display_order()["contents"][0]["productApiPageArns"],
        json!([page_arn]),
        "the product's navigation must carry the page it references, got {:?}",
        ordered.display_order()
    );

    let deleted = emulator.delete_product_api_page(&product_id, &page_id).await;
    assert_eq!(
        deleted.status, 204,
        "DeleteProductApiPage must answer 204, got {} with {:?}",
        deleted.status, deleted.body
    );

    let read = emulator
        .get_product_api_page(&product_id, &page_id, "")
        .await;
    assert_eq!(
        read.status, 404,
        "a deleted page must no longer be read, got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.message(),
        PRODUCT_API_PAGE_NOT_FOUND_MESSAGE,
        "a deleted page must be reported as no page of the product, got {:?}",
        read.message()
    );
    let listed = emulator.list_product_api_pages(&product_id, "").await;
    assert!(
        listed.items().is_empty(),
        "a deleted page must no longer be listed, got {:?}",
        listed.body
    );
    let product = emulator.get_product(&product_id).await;
    assert_eq!(
        product.display_order()["contents"][0]["productApiPageArns"],
        json!([]),
        "the navigation entry of a deleted page must be gone, got {:?}",
        product.display_order()
    );

    // Deleting it again changes nothing and is not a failure: the operation is
    // `@idempotent` and its whole effect — that the page is not there — has already
    // happened.
    let again = emulator.delete_product_api_page(&product_id, &page_id).await;
    assert_eq!(
        again.status, 204,
        "an idempotent delete of a page that is already gone must answer 204, got {} with {:?}",
        again.status, again.body
    );
    assert!(
        emulator
            .list_product_api_pages(&product_id, "")
            .await
            .items()
            .is_empty(),
        "deleting a page that is already gone must leave the product as it was"
    );
}

/// RULE 2: both writes resolve the parent product, and the update resolves the page under
/// it, so each names the first resource of the path it cannot resolve — while the
/// `@idempotent` delete of a page that is already absent succeeds.
///
/// The rows differ in which resource does not resolve, since the two writes share one
/// resolution of the path.
#[tokio::test]
async fn a_write_naming_an_unresolvable_resource_names_that_resource() {
    let emulator = Emulator::new();
    let (product_id, page_id) = product_with_one_api_page(&emulator).await;

    // (case, productId, productApiPageId, the sentence an update must carry, the status a
    // delete must answer)
    let cases: Vec<(&str, String, String, Option<&str>, u16)> = vec![
        (
            "a product this store does not hold",
            "p000000999".to_string(),
            page_id.clone(),
            Some(PRODUCT_NOT_FOUND_MESSAGE),
            404,
        ),
        (
            "a page this product does not hold",
            product_id.clone(),
            "ap00000099".to_string(),
            Some(PRODUCT_API_PAGE_NOT_FOUND_MESSAGE),
            204,
        ),
        (
            "neither resource resolving, which names the product first",
            "p000000999".to_string(),
            "ap00000099".to_string(),
            Some(PRODUCT_NOT_FOUND_MESSAGE),
            404,
        ),
    ];

    for (case, product, page, update_message, delete_status) in cases {
        let updated = emulator
            .update_product_api_page(&product, &page, &json!({"tryItState": TRY_IT_STATE_DISABLED}))
            .await;
        assert_eq!(
            updated.status, 404,
            "case {case:?} on UpdateProductApiPage: expected HTTP 404, got {} with {:?}",
            updated.status, updated.body
        );
        assert_eq!(
            updated.error_code(),
            RESOURCE_NOT_FOUND_CODE,
            "case {case:?} on UpdateProductApiPage: expected {RESOURCE_NOT_FOUND_CODE}, got {:?}",
            updated.body
        );
        assert_eq!(
            Some(updated.message()),
            update_message,
            "case {case:?} on UpdateProductApiPage: expected the fixed sentence of the \
             resource that does not resolve, got {:?}",
            updated.message()
        );

        let deleted = emulator.delete_product_api_page(&product, &page).await;
        assert_eq!(
            deleted.status, delete_status,
            "case {case:?} on DeleteProductApiPage: expected HTTP {delete_status}, got {} with \
             {:?}",
            deleted.status, deleted.body
        );
        if delete_status == 404 {
            assert_eq!(
                deleted.error_code(),
                RESOURCE_NOT_FOUND_CODE,
                "case {case:?} on DeleteProductApiPage: expected {RESOURCE_NOT_FOUND_CODE}, got \
                 {:?}",
                deleted.body
            );
            assert_eq!(
                Some(deleted.message()),
                update_message,
                "case {case:?} on DeleteProductApiPage: expected the product's fixed sentence, \
                 got {:?}",
                deleted.message()
            );
        }
    }

    // Every refusal left the page the product does hold exactly where it was.
    let read = emulator
        .get_product_api_page(&product_id, &page_id, "")
        .await;
    assert_eq!(
        read.status, 200,
        "a refused write must leave the product's own page readable, got {} with {:?}",
        read.status, read.body
    );
}
