// SPDX-License-Identifier: CC0-1.0

//! `ListPaymentManagers` (`POST /payments/managers-list`) — what this account's payments
//! plane holds, reported from the records the creates, updates and deletes beside it
//! wrote.
//!
//! THE RULE UNDER TEST: the listing reports exactly the payment managers this account
//! holds, each as the members its own summary shape declares and no others
//! (`smithy_query(query="shape", shape="PaymentManagerSummary")`), off the SAME record
//! every read of that manager answers from, in ascending `paymentManagerId` order, at
//! most `maxResults` per page — the modelled range 1..100, defaulting to that maximum —
//! handing back an opaque `nextToken` exactly while managers are left over, which
//! resumes strictly after the one the page ended on; a `nextToken` outside the codec this
//! service issues is the modelled HTTP 400 `ValidationException` carrying this control
//! plane's fixed sentence for a token it did not issue, rather than a page; and the
//! listing itself writes nothing, so what it reports changes only when a create, an
//! update or a delete changes the store.
//!
//! The rows span what the rule generalises over: how many managers the account holds
//! (none, one, several), which optional members each carries (a description at the
//! shortest length the model admits, a customer managed KMS key, tags, both values of
//! `PaymentsAuthorizerType` with the configuration that goes with each), the shape of the
//! names they are created under (one letter, digits and mixed case, the longest the model
//! admits), the page size (each published bound of `maxResults`, one past each, and sizes
//! below, at and above the number held), the form of the `nextToken` (none, one this
//! service issued, several it never did, one that resumes past everything held), and the
//! lifecycle stage each manager is at (created, settled, being updated, going away,
//! removed).
//!
//! Every wait below polls for the CONDITION it is about until it holds or a generous
//! deadline passes, so nothing here depends on how fast the host runs.

use std::sync::Arc;
use std::time::Duration;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-west-2";

/// The published bounds of `maxResults` (`MaxResults`, range 1..100, from
/// `smithy_query(query="operation", operation="ListPaymentManagers")`).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// `PaymentManagerStatus` members this suite expects (`smithy_query(query="shape",
/// shape="PaymentManagerStatus")`).
const STATUS_CREATING: &str = "CREATING";
const STATUS_UPDATING: &str = "UPDATING";
const STATUS_DELETING: &str = "DELETING";
const STATUS_READY: &str = "READY";

/// The members `PaymentManagerSummary` declares, which is what one row of a page carries
/// — and no more: the summary shape declares neither the tags, the authorizer
/// configuration nor the workload identity the manager holds.
const SUMMARY_MEMBERS: [&str; 10] = [
    "paymentManagerArn",
    "paymentManagerId",
    "name",
    "description",
    "authorizerType",
    "roleArn",
    "status",
    "createdAt",
    "lastUpdatedAt",
    "kmsKeyArn",
];

/// The whole of the sentence this control plane answers for a pagination token it did not
/// issue. Written out rather than computed, so the expectation pins the words a caller
/// reads.
const UNISSUED_PAGE_TOKEN: &str = "The pagination token is invalid or expired. Please start a \
                                   new request without the token to get the first page of \
                                   results.";

/// How long a wait for a clock-owed transition or removal may take before the test gives
/// up. Far longer than the span the service gives either, so a loaded host cannot fail a
/// row; every wait below waits for the CONDITION, never for a span to pass.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The longest `PaymentManagerName` the model admits: one leading letter and up to 47 more
/// characters, pattern `^[a-zA-Z][a-zA-Z0-9]{0,47}$` (`smithy_query(query="operation",
/// operation="CreatePaymentManager")`).
const MAX_NAME_LEN: usize = 48;

/// `PaymentsDescription`'s shortest admitted value (`len 1..4096`).
const MIN_DESCRIPTION_LEN: usize = 1;

/// An IAM role ARN inside the modelled `RoleArn` pattern
/// `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/PaymentManagerRole";

/// A second role ARN, for the row that re-points a manager at another role.
const OTHER_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/OtherPaymentManagerRole";

/// Customer managed KMS key ARNs inside the modelled `KmsKeyArn` pattern
/// `^arn:aws(|-cn|-us-gov):kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$`.
const KMS_KEY_ARN: &str =
    "arn:aws:kms:us-west-2:123456789012:key/12345678-1234-1234-1234-123456789012";
const OTHER_KMS_KEY_ARN: &str =
    "arn:aws:kms:us-west-2:123456789012:key/abcdefab-abcd-abcd-abcd-abcdefabcdef";

/// `PaymentsAuthorizerType`'s full value list, `AWS_IAM | CUSTOM_JWT` (`smithy_query(
/// query="shape", shape="PaymentsAuthorizerType")`).
const AUTHORIZER_AWS_IAM: &str = "AWS_IAM";
const AUTHORIZER_CUSTOM_JWT: &str = "CUSTOM_JWT";

/// The `AuthorizerConfiguration` union's one member, `customJWTAuthorizer`, with a
/// `discoveryUrl` its own pattern admits (`smithy_query(query="shape",
/// shape="CustomJWTAuthorizerConfiguration")`).
fn jwt_authorizer() -> Value {
    json!({
        "customJWTAuthorizer": {
            "discoveryUrl": "https://auth.example.com/.well-known/openid-configuration",
            "allowedClients": ["payments-checkout"]
        }
    })
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service: what the router routes on, and what
/// the handlers read the ARN Region from.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// `ListPaymentManagers`: `POST /payments/managers-list`, with `maxResults` and
/// `nextToken` on the query string (`smithy_query(query="operation",
/// operation="ListPaymentManagers")`).
async fn list(
    router: &MultiServiceRouter,
    max_results: Option<i64>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut query = Vec::new();
    if let Some(max) = max_results {
        query.push(format!("maxResults={max}"));
    }
    if let Some(token) = next_token {
        query.push(format!("nextToken={token}"));
    }
    let uri = if query.is_empty() {
        "/payments/managers-list".to_string()
    } else {
        format!("/payments/managers-list?{}", query.join("&"))
    };
    send(router, "POST", &uri, Some(&json!({}))).await
}

/// `CreatePaymentManager`: `POST /payments/managers`, answering HTTP 202. Hands back the
/// `paymentManagerId` the create minted.
async fn given_manager(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    authorizer_type: &str,
    extra: &Value,
) -> String {
    let mut request = json!({
        "name": name,
        "authorizerType": authorizer_type,
        "roleArn": ROLE_ARN,
    });
    for (member, value) in extra.as_object().expect("the row's members are an object") {
        request[member] = value.clone();
    }
    let (status, created) = send(router, "POST", "/payments/managers", Some(&request)).await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected HTTP 202 from CreatePaymentManager, got {status} ({created})"
    );
    text(&created, "paymentManagerId")
}

/// `GetPaymentManager`: `GET /payments/managers/{paymentManagerId}`.
async fn get_manager(router: &MultiServiceRouter, payment_manager_id: &str) -> (u16, Value) {
    send(
        router,
        "GET",
        &format!("/payments/managers/{payment_manager_id}"),
        None,
    )
    .await
}

/// `UpdatePaymentManager`: `PATCH /payments/managers/{paymentManagerId}`.
async fn update_manager(
    router: &MultiServiceRouter,
    payment_manager_id: &str,
    body: &Value,
) -> (u16, Value) {
    send(
        router,
        "PATCH",
        &format!("/payments/managers/{payment_manager_id}"),
        Some(body),
    )
    .await
}

/// `DeletePaymentManager`: `DELETE /payments/managers/{paymentManagerId}`.
async fn delete_manager(router: &MultiServiceRouter, payment_manager_id: &str) -> (u16, Value) {
    send(
        router,
        "DELETE",
        &format!("/payments/managers/{payment_manager_id}"),
        None,
    )
    .await
}

/// The error code `restJson1` puts in `__type` / `x-amzn-errortype`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The rows one page carries.
fn rows(page: &Value) -> Vec<Value> {
    page.get("paymentManagers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `paymentManagerId` of every row of a page, in the order the page carries them.
fn listed_ids(page: &Value) -> Vec<String> {
    rows(page)
        .iter()
        .map(|row| text(row, "paymentManagerId"))
        .collect()
}

/// The one page that holds everything: `maxResults` at its modelled maximum, which is more
/// than any row of this suite creates.
async fn list_all(router: &MultiServiceRouter, case: &str) -> Value {
    let (status, page) = list(router, Some(MAX_RESULTS_MAX), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListPaymentManagers, got {status} ({page})"
    );
    page
}

/// The hex the opaque `nextToken` codec of this service encodes a cursor in, so a row can
/// present a token this service WOULD have issued for a key beyond everything held.
fn hex_encode(key: &str) -> String {
    key.bytes().map(|byte| format!("{byte:02x}")).collect()
}

/// Assert one `DateTimestamp` member's wire form: a JSON STRING in the canonical RFC 3339
/// form, naming a real instant. `createdAt` and `lastUpdatedAt` target `DateTimestamp`,
/// which carries `@timestampFormat("date-time")`.
fn assert_date_time(case: &str, member: &str, value: &Value) {
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: {member} must be an RFC 3339 date-time string, got {value:?}")
    });
    let parsed = DateTime::from_str(rendered, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} must parse as a date-time ({error}), got {rendered:?}")
    });
    assert!(
        parsed.secs() > 0,
        "case {case:?}: {member} must name a real instant, got {rendered:?}"
    );
}

/// One `DateTimestamp` member as the instant it names, for a comparison between two of
/// them: the rendered forms differ in how many fractional digits they carry, so they are
/// compared as instants rather than as text.
fn instant(case: &str, body: &Value, member: &str) -> (i64, u32) {
    let rendered = text(body, member);
    let parsed = DateTime::from_str(&rendered, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} must parse as a date-time ({error}), got {rendered:?}")
    });
    (parsed.secs(), parsed.subsec_nanos())
}

/// Look again at the LISTING until the manager `id` reports `expected`, or the generous
/// [`POLL_DEADLINE`] passes: a transition is owed by the clock, so this waits for the
/// CONDITION rather than for a span.
async fn wait_until_listed_status(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    expected: &str,
) -> Value {
    let deadline = tokio::time::Instant::now() + POLL_DEADLINE;
    loop {
        let page = list_all(router, case).await;
        let found = rows(&page)
            .into_iter()
            .find(|row| text(row, "paymentManagerId") == id);
        if let Some(row) = &found {
            if text(row, "status") == expected {
                return row.clone();
            }
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the listed manager {id:?} never reported {expected:?}, last row \
             {found:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again at the LISTING until the manager `id` is gone from it, or the deadline
/// passes.
async fn wait_until_unlisted(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let deadline = tokio::time::Instant::now() + POLL_DEADLINE;
    loop {
        let page = list_all(router, case).await;
        if !listed_ids(&page).iter().any(|listed| listed == id) {
            return page;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the manager {id:?} was never dropped from the listing ({page})"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every payment manager the account holds is listed, each as the members
/// `PaymentManagerSummary` declares and off the same record `GetPaymentManager` answers
/// from — and an account holding none lists none.
#[tokio::test]
async fn every_payment_manager_held_is_listed_as_its_summary_shape_declares() {
    let router = router();

    let (status, empty) = list(&router, None, None).await;
    assert_eq!(
        status, 200,
        "case \"an account holding no payment manager\": expected HTTP 200, got {status} ({empty})"
    );
    assert_eq!(
        rows(&empty),
        Vec::<Value>::new(),
        "case \"an account holding no payment manager\": the listing reports an empty list, got \
         {empty}"
    );
    assert!(
        empty.get("nextToken").is_none(),
        "case \"an account holding no payment manager\": nothing is left over, so no token is \
         handed back, got {empty}"
    );

    let longest_name = format!("n{}", "A".repeat(MAX_NAME_LEN - 1));
    let shortest_description = "x".repeat(MIN_DESCRIPTION_LEN);

    // (case, name, authorizerType, the members beyond `name`, `authorizerType` and `roleArn`)
    let created: [(&str, String, &str, Value); 6] = [
        (
            "only the required members",
            "plainManager".to_string(),
            AUTHORIZER_AWS_IAM,
            json!({}),
        ),
        (
            "the shortest description the model admits",
            "minDescribed".to_string(),
            AUTHORIZER_AWS_IAM,
            json!({"description": shortest_description.clone()}),
        ),
        (
            "a customer managed KMS key and tags",
            "encryptedManager".to_string(),
            AUTHORIZER_AWS_IAM,
            json!({"kmsKeyArn": KMS_KEY_ARN, "tags": {"owner": "retail"}}),
        ),
        (
            "a bearer-token authorizer with its configuration",
            "jwtManager".to_string(),
            AUTHORIZER_CUSTOM_JWT,
            json!({
                "authorizerConfiguration": jwt_authorizer(),
                "description": "the storefront's payment manager",
            }),
        ),
        (
            "a one-letter name",
            "m".to_string(),
            AUTHORIZER_AWS_IAM,
            json!({}),
        ),
        (
            "the longest name the model admits, carrying upper case",
            longest_name,
            AUTHORIZER_AWS_IAM,
            json!({"kmsKeyArn": OTHER_KMS_KEY_ARN}),
        ),
    ];

    let mut ids = Vec::new();
    for (case, name, authorizer_type, extra) in &created {
        ids.push(given_manager(&router, case, name, authorizer_type, extra).await);
    }

    let page = list_all(&router, "every manager the account holds").await;
    let listed = listed_ids(&page);
    let mut expected = ids.clone();
    expected.sort();
    assert_eq!(
        listed, expected,
        "case \"every manager the account holds\": the listing reports each manager once, in \
         ascending paymentManagerId order, got {listed:?} for {expected:?}"
    );
    assert!(
        page.get("nextToken").is_none(),
        "case \"every manager the account holds\": nothing is left over at the modelled maximum \
         page size, so no token is handed back, got {page}"
    );

    for ((case, ..), id) in created.iter().zip(&ids) {
        let row = rows(&page)
            .into_iter()
            .find(|row| &text(row, "paymentManagerId") == id)
            .unwrap_or_else(|| panic!("case {case:?}: the manager {id:?} must be listed ({page})"));
        let (status, read) = get_manager(&router, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetPaymentManager, got {status} ({read})"
        );

        // The summary is a PROJECTION of the record the read answers from: every member it
        // declares reads exactly what the read reports for it.
        for member in SUMMARY_MEMBERS {
            assert_eq!(
                row.get(member),
                read.get(member),
                "case {case:?}: the listed {member} is the one GetPaymentManager reports, got \
                 {:?} for {:?}",
                row.get(member),
                read.get(member)
            );
        }
        assert_date_time(case, "createdAt", &row["createdAt"]);
        assert_date_time(case, "lastUpdatedAt", &row["lastUpdatedAt"]);
        assert_eq!(
            text(&row, "status"),
            STATUS_CREATING,
            "case {case:?}: a manager whose create has not settled is listed {STATUS_CREATING}, \
             got {row}"
        );

        // And NOTHING beyond the members the summary shape declares: the tags, the
        // authorizer configuration and the workload identity stay with the read.
        let members: Vec<String> = row
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: a listed row is an object, got {row}"))
            .keys()
            .cloned()
            .collect();
        for member in &members {
            assert!(
                SUMMARY_MEMBERS.contains(&member.as_str()),
                "case {case:?}: PaymentManagerSummary declares no {member:?}, got {row}"
            );
        }
    }
}

/// A page holds at most `maxResults` managers and resumes strictly after the one it ended
/// on, so walking the pages reports every manager exactly once whatever the page size.
#[tokio::test]
async fn the_listing_pages_by_max_results_and_resumes_after_the_page_it_ended_on() {
    let router = router();

    let held = 5;
    let mut ids = Vec::new();
    for index in 0..held {
        let name = format!("pagedManager{index}");
        ids.push(given_manager(&router, &name, &name, AUTHORIZER_AWS_IAM, &json!({})).await);
    }
    ids.sort();

    // Page sizes below, at and above the number held, plus each published bound of
    // `maxResults` and the absent member (which pages at that same documented maximum).
    let page_sizes: [Option<i64>; 6] = [
        Some(MAX_RESULTS_MIN),
        Some(2),
        Some(held as i64),
        Some(held as i64 + 1),
        Some(MAX_RESULTS_MAX),
        None,
    ];

    for page_size in page_sizes {
        let case = format!("maxResults={page_size:?}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let (status, page) = list(&router, page_size, token.as_deref()).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from ListPaymentManagers, got {status} ({page})"
            );
            let page_ids = listed_ids(&page);
            if let Some(size) = page_size {
                assert!(
                    page_ids.len() as i64 <= size,
                    "case {case:?}: a page holds at most {size} managers, got {}",
                    page_ids.len()
                );
            }
            walked.extend(page_ids);
            match page.get("nextToken").and_then(Value::as_str) {
                Some(next) => {
                    assert!(
                        walked.len() < ids.len(),
                        "case {case:?}: a token is handed back only while managers are left \
                         over, got {next:?} after {} of {}",
                        walked.len(),
                        ids.len()
                    );
                    token = Some(next.to_string());
                }
                None => break,
            }
        }
        assert_eq!(
            walked, ids,
            "case {case:?}: walking the pages reports every manager exactly once in ascending \
             paymentManagerId order, got {walked:?} for {ids:?}"
        );
    }
}

/// A page size outside the modelled range and a `nextToken` outside the codec this service
/// issues are both refused, in this plane's own words; a token this service WOULD issue for
/// a cursor past everything held pages nothing rather than being refused.
#[tokio::test]
async fn a_page_size_or_token_outside_the_model_is_refused() {
    let router = router();
    given_manager(
        &router,
        "the manager the refusals are asked around",
        "refusalManager",
        AUTHORIZER_AWS_IAM,
        &json!({}),
    )
    .await;

    // Each published bound of `maxResults`, and one past each.
    let sizes: [(&str, i64, u16); 4] = [
        ("maxResults at the modelled minimum", MAX_RESULTS_MIN, 200),
        ("maxResults at the modelled maximum", MAX_RESULTS_MAX, 200),
        ("one below the modelled minimum", MAX_RESULTS_MIN - 1, 400),
        ("one above the modelled maximum", MAX_RESULTS_MAX + 1, 400),
    ];
    for (case, max_results, expected) in sizes {
        let (status, body) = list(&router, Some(max_results), None).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected} for maxResults={max_results}, got {status} \
             ({body})"
        );
        if expected == 400 {
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: a page size outside the modelled range is the modelled \
                 ValidationException, got {body}"
            );
        }
    }

    // Tokens outside the codec: text that is not hex at all, an odd number of hex digits,
    // and hex that decodes to no UTF-8 cursor.
    let unissued: [(&str, &str); 4] = [
        ("a token that is not hex at all", "notAToken"),
        ("an odd number of hex digits", "abc"),
        ("hex that is no UTF-8 cursor", "ff"),
        ("a token from another service", "zzzzzzzz"),
    ];
    for (case, token) in unissued {
        let (status, body) = list(&router, None, Some(token)).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: a token this service never issued is the modelled 400 \
             ValidationException, got {status} ({body})"
        );
        assert_eq!(
            text(&body, "message"),
            UNISSUED_PAGE_TOKEN,
            "case {case:?}: the refusal states this plane's own sentence, got {body}"
        );
        let fields = body
            .get("fieldList")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            fields
                .iter()
                .map(|field| text(field, "name"))
                .collect::<Vec<_>>(),
            vec!["nextToken".to_string()],
            "case {case:?}: the refusal names the member at fault, got {body}"
        );
    }

    // A token of the issued form whose cursor sorts after every id held: the page it
    // resumes is empty, which is an answer rather than a refusal.
    let case = "a token that resumes past everything held";
    let (status, page) = list(&router, None, Some(&hex_encode("zzzzzzzzzzzz"))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} ({page})"
    );
    assert_eq!(
        rows(&page),
        Vec::<Value>::new(),
        "case {case:?}: nothing sorts after that cursor, so the page is empty, got {page}"
    );
    assert!(
        page.get("nextToken").is_none(),
        "case {case:?}: an empty page leaves nothing over, so no token is handed back, got {page}"
    );
}

/// What the listing reports follows the store: the create, the clock-owed settle, the
/// update and the delete each change it, and the listing itself changes nothing.
#[tokio::test]
async fn the_listing_follows_the_store_and_changes_nothing() {
    let router = router();

    let held = given_manager(
        &router,
        "the manager under test",
        "followedManager",
        AUTHORIZER_AWS_IAM,
        &json!({"description": "as created", "kmsKeyArn": KMS_KEY_ARN}),
    )
    .await;
    let bystander = given_manager(
        &router,
        "the manager beside it",
        "bystanderManager",
        AUTHORIZER_AWS_IAM,
        &json!({}),
    )
    .await;

    // A READ changes nothing a later caller sees: two listings of an unchanged store
    // report the same rows.
    let first = list_all(&router, "a repeated listing").await;
    let again = list_all(&router, "a repeated listing").await;
    assert_eq!(
        listed_ids(&first),
        listed_ids(&again),
        "case \"a repeated listing\": a listing writes nothing, so a second one reports the same \
         managers, got {first} then {again}"
    );
    for (before, after) in rows(&first).iter().zip(rows(&again).iter()) {
        for member in ["paymentManagerArn", "name", "description", "createdAt"] {
            assert_eq!(
                before.get(member),
                after.get(member),
                "case \"a repeated listing\": the listed {member} is unchanged by being read, \
                 got {before} then {after}"
            );
        }
    }

    // The transition to READY is owed by the clock, not by any call.
    let settled =
        wait_until_listed_status(&router, "the clock-owed transition", &held, STATUS_READY).await;
    assert_eq!(
        text(&settled, "kmsKeyArn"),
        KMS_KEY_ARN,
        "case \"the clock-owed transition\": the key the create persisted is reported in clear, \
         got {settled}"
    );

    // An update is reported by the listing off the same record: the members it changed, the
    // status it moved the manager to and the instant of the write. The KEY is not among them
    // — a manager keeps the key it was created with, and an update naming another one is
    // refused — so the update re-states the key the manager already runs under, which asks
    // for no change at all.
    let (status, updated) = update_manager(
        &router,
        &held,
        &json!({
            "description": "as updated",
            "kmsKeyArn": KMS_KEY_ARN,
            "roleArn": OTHER_ROLE_ARN,
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "case \"the update\": expected HTTP 202 from UpdatePaymentManager, got {status} ({updated})"
    );
    let page = list_all(&router, "the update").await;
    let row = rows(&page)
        .into_iter()
        .find(|row| text(row, "paymentManagerId") == held)
        .unwrap_or_else(|| panic!("case \"the update\": the manager must be listed ({page})"));
    assert_eq!(
        (
            text(&row, "description").as_str(),
            text(&row, "kmsKeyArn").as_str(),
            text(&row, "roleArn").as_str(),
            text(&row, "status").as_str(),
        ),
        (
            "as updated",
            KMS_KEY_ARN,
            OTHER_ROLE_ARN,
            STATUS_UPDATING,
        ),
        "case \"the update\": the listing reports what the update wrote, got {row}"
    );
    assert!(
        instant("the update", &row, "lastUpdatedAt") >= instant("the update", &row, "createdAt"),
        "case \"the update\": the write is not before the create, got {row}"
    );

    // A delete is ACCEPTED, not carried out: the manager is listed DELETING until the
    // removal the clock owes it comes due, and is listed no more after that — while the
    // manager beside it stays exactly where it was.
    wait_until_listed_status(&router, "the settled update", &held, STATUS_READY).await;
    let (status, deleted) = delete_manager(&router, &held).await;
    assert_eq!(
        status, 202,
        "case \"the delete\": expected HTTP 202 from DeletePaymentManager, got {status} ({deleted})"
    );
    let row = wait_until_listed_status(&router, "the delete", &held, STATUS_DELETING).await;
    assert_eq!(
        text(&row, "paymentManagerId"),
        held,
        "case \"the delete\": the manager going away is still listed, got {row}"
    );
    let page = wait_until_unlisted(&router, "the clock-owed removal", &held).await;
    assert_eq!(
        listed_ids(&page),
        vec![bystander.clone()],
        "case \"the clock-owed removal\": the removed manager is gone and the one beside it \
         stays, got {page}"
    );
}
