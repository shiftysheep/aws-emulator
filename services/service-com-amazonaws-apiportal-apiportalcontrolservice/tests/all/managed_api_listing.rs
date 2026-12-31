// SPDX-License-Identifier: CC0-1.0

//! `ListManagedApis` end to end over HTTP: what the account's Managed API listing reports,
//! how it narrows to one product, how it pages, and what it refuses.
//!
//! The rules under test, stated by this service's own model:
//!
//! 1. `ListManagedApis` "lists the Managed APIs in your account"
//!    (`smithy_query(query="operation", operation="ListManagedApis")`): it reports a
//!    `ManagedApiSummary` for every Managed API the store holds, member for member off
//!    that one record, in one order for every caller, bounded by `maxResults` and resumed
//!    by the `nextToken` of the previous page of results.
//! 2. `productId` is "an optional filter: when supplied, only Managed APIs associated with
//!    this product are returned" (`smithy_query(query="operation",
//!    operation="ListManagedApis")`) — the product's own membership. The member is a
//!    filter rather than a path label and the operation models no
//!    `ResourceNotFoundException`, so an id naming no product of this account selects no
//!    Managed API.
//! 3. A `nextToken` this service never issued is the modelled `BadRequestException` (400),
//!    with the one sentence every paginated operation of this service refuses such a token
//!    with.
//!
//! The tables span the class rather than one request: the seeded Managed APIs differ in
//! every member the summary reports (method, hostname, port — the HTTPS port, the HTTP
//! port and a non-default one — path, and whether the record has been changed since it was
//! minted), the listings differ in page size (both published `maxResults` bounds, every
//! size between one and the whole set, and no `maxResults` at all), and the filters differ
//! in how many Managed APIs the named product associated and in the FORM of a product id
//! the store cannot resolve.
//!
//! `CreateManagedApi` and `AssociateManagedApis` are still scaffolds, so the resource this
//! listing reports is written into the one shared store the handler reads. Every assertion
//! is then on what the SERVICE answered over HTTP against that record, so a canned or
//! echoed answer still fails.

use service_com_amazonaws_apiportal_apiportalcontrolservice::ops::types::ApiSignature;
use service_com_amazonaws_apiportal_apiportalcontrolservice::state::{
    managed_api_arn, managed_api_id, ComAmazonawsApiportalApiportalcontrolserviceState, ManagedApi,
    NEXT_TOKEN_NOT_ISSUED_MESSAGE,
};

use crate::product_harness::{
    string_of_length, Answer, Emulator, MAX_RESULTS_MAX, MAX_RESULTS_MIN, PRODUCT_ID_MAX,
    PRODUCT_ID_MIN, REGION,
};

/// The wire error code of the shape this service models for an invalid request value.
const BAD_REQUEST_CODE: &str = "BadRequestException";

/// The instant the fixtures are minted at, so what the service reports about a seeded
/// record is decided by the store and not by how fast the host runs.
const MINTED_AT_MILLIS: i64 = 1_700_000_000_000;

/// An `apiSignature` answering `method` at `path` on `port`, "the attributes that identify
/// an API" (`smithy_query(query="shape", shape="ApiSignature")`).
fn signature(method: &str, hostname: &str, port: i32, path: &str) -> ApiSignature {
    ApiSignature {
        resource_arn: format!("arn:aws:apigateway:{REGION}::/restapis/r000000001/stages/prod"),
        method: method.to_string(),
        hostname: hostname.to_string(),
        port,
        path: path.to_string(),
    }
}

/// The Managed APIs the tables below seed: one per row, differing in every member the
/// summary reports and in whether the record has been changed since it was minted.
fn fixtures() -> Vec<ManagedApi> {
    let rows: Vec<(ApiSignature, i64)> = vec![
        (signature("GET", "api.example.com", 443, "/orders"), 0),
        (signature("POST", "payments.example.com", 80, "/v1/charges"), 0),
        (
            signature("DELETE", "internal.example.com", 8080, "/orders/{orderId}"),
            60_000,
        ),
        (
            signature("PUT", "edge.example.com", 65535, "/catalog/items"),
            7 * 24 * 60 * 60 * 1_000,
        ),
    ];
    rows.into_iter()
        .enumerate()
        .map(|(index, (api_signature, changed_after_millis))| {
            let id = managed_api_id(index as u64 + 1);
            let mut managed_api = ManagedApi::new(
                id.clone(),
                managed_api_arn(REGION, &id),
                api_signature,
                MINTED_AT_MILLIS,
            );
            managed_api.updated_at_millis = MINTED_AT_MILLIS + changed_after_millis;
            managed_api
        })
        .collect()
}

/// `count` Managed APIs of one shape, for a table whose subject is the paging rather than
/// the members.
fn plain_fixtures(count: u64) -> Vec<ManagedApi> {
    (1..=count)
        .map(|sequence| {
            let id = managed_api_id(sequence);
            ManagedApi::new(
                id.clone(),
                managed_api_arn(REGION, &id),
                signature("GET", "api.example.com", 443, &format!("/orders/{sequence}")),
                MINTED_AT_MILLIS,
            )
        })
        .collect()
}

/// Write `managed_apis` into the one shared store the handlers read, and answer their ids.
fn seed(emulator: &Emulator, managed_apis: &[ManagedApi]) -> Vec<String> {
    let state = emulator
        .engine
        .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
    let mut store = state.lock();
    for managed_api in managed_apis {
        store.insert_managed_api(managed_api.clone());
    }
    managed_apis
        .iter()
        .map(|managed_api| managed_api.managed_api_id.clone())
        .collect()
}

/// Associate `managed_api_ids` with `product_id`, the membership `AssociateManagedApis`
/// would write.
fn associate(emulator: &Emulator, product_id: &str, managed_api_ids: &[String]) {
    let state = emulator
        .engine
        .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
    let mut store = state.lock();
    let product = store
        .products
        .get_mut(product_id)
        .unwrap_or_else(|| panic!("the fixture product {product_id:?} must be in the store"));
    for managed_api_id in managed_api_ids {
        product.member_managed_api_ids.insert(managed_api_id.clone());
    }
}

/// Remove `managed_api_id` from the store, the record `DeleteManagedApi` would release.
fn forget(emulator: &Emulator, managed_api_id: &str) {
    let state = emulator
        .engine
        .state::<ComAmazonawsApiportalApiportalcontrolserviceState>();
    let mut store = state.lock();
    store.managed_apis.remove(managed_api_id);
}

/// `ListManagedApis` with the query string `query` (already assembled, without `?`).
async fn list(emulator: &Emulator, query: &str) -> Answer {
    let uri = if query.is_empty() {
        "/managedapis".to_string()
    } else {
        format!("/managedapis?{query}")
    };
    emulator.call("GET", &uri, &serde_json::Value::Null).await
}

/// The `managedApiId`s a listing reported, in the order it reported them.
fn reported_ids(answer: &Answer) -> Vec<String> {
    answer.item_strings("managedApiId")
}

/// Walk every page of a listing at `max_results`, answering the ids it reported in order.
async fn walk(
    emulator: &Emulator,
    filter: Option<&str>,
    max_results: Option<i64>,
    case: &str,
) -> Vec<String> {
    let mut reported = Vec::new();
    let mut token: Option<String> = None;
    // Bounded by construction: every page but the last reports at least one item, so a
    // walk of a store this small cannot need more rounds than this.
    for _ in 0..64 {
        let mut query: Vec<String> = Vec::new();
        if let Some(product_id) = filter {
            query.push(format!("productId={product_id}"));
        }
        if let Some(max_results) = max_results {
            query.push(format!("maxResults={max_results}"));
        }
        if let Some(token) = &token {
            query.push(format!("nextToken={token}"));
        }
        let answer = list(emulator, &query.join("&")).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a listing must answer 200, got {} with {:?}",
            answer.status, answer.body
        );
        reported.extend(reported_ids(&answer));
        match answer.next_token() {
            Some(next) => token = Some(next),
            None => return reported,
        }
    }
    panic!("case {case:?}: the listing never ran out of pages, reported {reported:?}")
}

/// RULE 1: the listing reports every Managed API the account holds, member for member off
/// the stored record, in ascending id order, and reading it changes nothing a later caller
/// sees.
#[tokio::test]
async fn a_listing_reports_every_managed_api_the_account_holds() {
    let emulator = Emulator::new();
    let seeded = fixtures();
    let ids = seed(&emulator, &seeded);

    let answer = list(&emulator, "").await;
    assert_eq!(
        answer.status, 200,
        "the listing must answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        reported_ids(&answer),
        ids,
        "the listing must report every Managed API once, in ascending id order, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.next_token(),
        None,
        "a listing that reported every Managed API carries no nextToken, got {:?}",
        answer.body
    );

    for (managed_api, item) in seeded.iter().zip(answer.items()) {
        let case = managed_api.managed_api_id.as_str();
        assert_eq!(
            item["managedApiArn"].as_str(),
            Some(managed_api.managed_api_arn.as_str()),
            "case {case:?}: expected the stored managedApiArn, got {:?}",
            item["managedApiArn"]
        );
        let stored = &managed_api.api_signature;
        assert_eq!(
            item["apiSignature"]["resourceArn"].as_str(),
            Some(stored.resource_arn.as_str()),
            "case {case:?}: expected the stored resourceArn, got {:?}",
            item["apiSignature"]
        );
        assert_eq!(
            item["apiSignature"]["method"].as_str(),
            Some(stored.method.as_str()),
            "case {case:?}: expected the stored method, got {:?}",
            item["apiSignature"]
        );
        assert_eq!(
            item["apiSignature"]["hostname"].as_str(),
            Some(stored.hostname.as_str()),
            "case {case:?}: expected the stored hostname, got {:?}",
            item["apiSignature"]
        );
        assert_eq!(
            item["apiSignature"]["port"].as_i64(),
            Some(i64::from(stored.port)),
            "case {case:?}: expected the stored port, got {:?}",
            item["apiSignature"]
        );
        assert_eq!(
            item["apiSignature"]["path"].as_str(),
            Some(stored.path.as_str()),
            "case {case:?}: expected the stored path, got {:?}",
            item["apiSignature"]
        );
        assert_eq!(
            item["createdAt"].as_f64(),
            Some(managed_api.created_at_millis as f64 / 1_000.0),
            "case {case:?}: expected the stored createdAt, got {:?}",
            item["createdAt"]
        );
        assert_eq!(
            item["updatedAt"].as_f64(),
            Some(managed_api.updated_at_millis as f64 / 1_000.0),
            "case {case:?}: expected the stored updatedAt, got {:?}",
            item["updatedAt"]
        );
    }

    let again = list(&emulator, "").await;
    assert_eq!(
        reported_ids(&again),
        ids,
        "a listing must not change what a later caller sees, got {:?}",
        again.body
    );
}

/// RULE 1: an account that holds no Managed API lists none — the member is `@required`, so
/// the answer carries the empty list rather than no member at all.
#[tokio::test]
async fn an_account_holding_no_managed_api_lists_none() {
    let emulator = Emulator::new();

    let answer = list(&emulator, "").await;
    assert_eq!(
        answer.status, 200,
        "an empty account still answers 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.body["items"].as_array().map(Vec::len),
        Some(0),
        "the listing must carry an empty items list, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.next_token(),
        None,
        "an empty listing carries no nextToken, got {:?}",
        answer.body
    );
}

/// RULE 2: the `productId` filter reports exactly the Managed APIs that product associated,
/// and nothing at all for an id naming no product this account holds.
#[tokio::test]
async fn the_product_filter_reports_only_the_managed_apis_that_product_associated() {
    let emulator = Emulator::new();
    let seeded = fixtures();
    let ids = seed(&emulator, &seeded);

    let two_members = emulator.product_with_name("Payments API").await;
    associate(&emulator, &two_members, &[ids[0].clone(), ids[2].clone()]);
    let one_member = emulator.product_with_name("Catalog API").await;
    associate(&emulator, &one_member, &[ids[3].clone()]);
    let no_members = emulator.product_with_name("Empty").await;
    let deleted = emulator.product_with_name("Gone").await;
    associate(&emulator, &deleted, &[ids[1].clone()]);
    assert_eq!(
        emulator.delete_product(&deleted).await.status,
        204,
        "the fixture product must delete"
    );

    // (case, the productId the request names, the ids the listing must then report)
    let cases: Vec<(&str, Option<String>, Vec<String>)> = vec![
        ("no filter at all", None, ids.clone()),
        (
            "a product that associated two of them",
            Some(two_members.clone()),
            vec![ids[0].clone(), ids[2].clone()],
        ),
        (
            "a product that associated one",
            Some(one_member),
            vec![ids[3].clone()],
        ),
        ("a product that associated none", Some(no_members), vec![]),
        ("a product that has been deleted", Some(deleted), vec![]),
        (
            "a product id on the published minimum length",
            Some(string_of_length(PRODUCT_ID_MIN)),
            vec![],
        ),
        (
            "a product id on the published maximum length",
            Some(string_of_length(PRODUCT_ID_MAX)),
            vec![],
        ),
        (
            "a product id of digits only",
            Some("1234567890".to_string()),
            vec![],
        ),
        (
            "a product id shaped like one this service mints",
            Some("p000000999".to_string()),
            vec![],
        ),
    ];

    for (case, product_id, expected) in cases {
        let query = product_id
            .as_ref()
            .map(|product_id| format!("productId={product_id}"))
            .unwrap_or_default();
        let answer = list(&emulator, &query).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a filtered listing must answer 200, got {} with {:?}",
            answer.status, answer.body
        );
        let actual = reported_ids(&answer);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // The filter and the paging compose: a filtered listing pages through the filtered set
    // and nothing else.
    let walked = walk(
        &emulator,
        Some(&two_members),
        Some(MAX_RESULTS_MIN),
        "a filtered listing one item at a time",
    )
    .await;
    assert_eq!(
        walked,
        vec![ids[0].clone(), ids[2].clone()],
        "case {:?}: expected the filtered set, got {walked:?}",
        "a filtered listing one item at a time"
    );
}

/// RULE 1: every page size the model admits walks the same set exactly once, and the token
/// of a page resumes strictly after the Managed API it names.
#[tokio::test]
async fn a_listing_pages_through_every_managed_api_exactly_once() {
    let emulator = Emulator::new();
    let seeded = plain_fixtures(7);
    let ids = seed(&emulator, &seeded);

    // (case, maxResults): both published bounds of `MaxResults`' `@range`, the sizes
    // between one and the whole set, one above the set, and no maxResults at all.
    let cases: Vec<(&str, Option<i64>)> = vec![
        ("no maxResults at all", None),
        ("maxResults on the published minimum", Some(MAX_RESULTS_MIN)),
        ("maxResults of two", Some(2)),
        ("maxResults of three", Some(3)),
        (
            "maxResults equal to the number of Managed APIs",
            Some(ids.len() as i64),
        ),
        (
            "maxResults one above the number of Managed APIs",
            Some(ids.len() as i64 + 1),
        ),
        ("maxResults on the published maximum", Some(MAX_RESULTS_MAX)),
    ];

    for (case, max_results) in cases {
        let walked = walk(&emulator, None, max_results, case).await;
        assert_eq!(
            walked, ids,
            "case {case:?}: walking the pages must report every Managed API exactly once, in \
             ascending id order, got {walked:?}"
        );
    }

    let first = list(&emulator, "maxResults=1").await;
    let token = first.next_token().unwrap_or_else(|| {
        panic!(
            "a truncated listing must carry a nextToken, got {:?}",
            first.body
        )
    });
    let second = list(&emulator, &format!("maxResults=1&nextToken={token}")).await;
    assert_eq!(
        reported_ids(&second),
        vec![ids[1].clone()],
        "the page after the token must start at the next Managed API, got {:?}",
        second.body
    );
}

/// RULE 1: the token names a POSITION, so a resumed listing continues after it even once
/// that Managed API is gone.
#[tokio::test]
async fn a_resumed_listing_continues_after_a_managed_api_that_is_gone() {
    let emulator = Emulator::new();
    let seeded = plain_fixtures(3);
    let ids = seed(&emulator, &seeded);

    let first = list(&emulator, "maxResults=1").await;
    let token = first.next_token().unwrap_or_else(|| {
        panic!(
            "a truncated listing must carry a nextToken, got {:?}",
            first.body
        )
    });
    forget(&emulator, &ids[0]);

    let resumed = list(&emulator, &format!("nextToken={token}")).await;
    assert_eq!(
        resumed.status, 200,
        "a resumed listing must answer 200, got {} with {:?}",
        resumed.status, resumed.body
    );
    let actual = reported_ids(&resumed);
    assert_eq!(
        actual,
        vec![ids[1].clone(), ids[2].clone()],
        "the page after the token must continue at the next Managed API, got {actual:?}"
    );
}

/// RULE 3: a `nextToken` this service never issued is the modelled 400, in the one wording
/// every paginated operation of this service refuses such a token with.
#[tokio::test]
async fn a_next_token_this_service_never_issued_is_refused() {
    let emulator = Emulator::new();
    seed(&emulator, &plain_fixtures(2));

    // (case, the token the request carries) — values `NextToken`'s `@length(1, 2048)`
    // admits, none of them a token this service issued.
    let cases: Vec<(&str, String)> = vec![
        ("a token that is not a token at all", "not-a-token".to_string()),
        ("a token of one character", "z".to_string()),
        ("a token of an odd number of hex digits", "abc".to_string()),
        (
            "a token that decodes to bytes no id is written in",
            "fffe".to_string(),
        ),
        (
            "a token on the published maximum length",
            "z".repeat(2_048),
        ),
    ];

    for (case, token) in cases {
        let answer = list(&emulator, &format!("nextToken={token}")).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with {:?}",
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
            NEXT_TOKEN_NOT_ISSUED_MESSAGE,
            "case {case:?}: expected the shared nextToken sentence, got {:?}",
            answer.message()
        );
    }
}
