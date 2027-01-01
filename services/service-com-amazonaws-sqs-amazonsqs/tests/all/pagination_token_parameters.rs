// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT A PAGINATION TOKEN CONTINUES, driven over the wire (`POST /`
//! with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The rule under test: **a `NextToken` continues the listing the request parameters that
//! issued it select, so a token handed back beside any of those parameters CHANGED is refused
//! HTTP 400 `InvalidParameterValue` with "Invalid NextToken value. If you are passing in
//! NextToken, you must not change the other request parameters." — and nothing is listed.** A
//! cursor is a position in one sequence: the same position in a sequence selected by other
//! parameters names nothing the client asked to continue, so a paginating client that mutates
//! its filter mid-walk is told to restart the listing instead of being handed a silently wrong
//! page. The page SIZE selects no sequence — it says how many entries one answer hands over —
//! so a walk that asks for another page size continues the same listing.
//!
//! The rows span what the rule generalises over: WHICH parameter the second call changes (the
//! name prefix a queue listing filters by, the queue a dead-letter source listing is addressed
//! at, and dropping a filter the first call carried), the
//! OPERATION (both listings this service models as `paginated`), and — as the control — the
//! walk that changes no filter, page size included, which must keep being served. The sibling
//! refusal of a token no
//! page issued keeps its own sentence, which [`super::pagination_token_refusal`] pins; this
//! suite asserts the two are not collapsed into one wording.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    call, create_ok, emulator, error_code, expected_arn, expected_url, message_of, ok, redrives_to,
};

/// The refusal class and status a pagination parameter this service will not take carries.
const REFUSED: (u16, &str) = (400, "InvalidParameterValue");

/// The sentence Amazon SQS answers a token presented beside changed request parameters with,
/// written out here rather than taken from the service, so this suite pins the WORDING and not
/// merely that the service is self-consistent.
const CHANGED_PARAMETERS: &str = "Invalid NextToken value. If you are passing in NextToken, you \
                                  must not change the other request parameters.";

/// The sentence the sibling refusal — a token no page of this listing issued — carries, which
/// this one must not be confused with.
const UNISSUED_TOKEN: &str = "Invalid or expired next token.";

/// The first page of `operation`, and the `NextToken` it answered with.
async fn first_page(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (Value, String) {
    let reply = ok(router, operation, request.clone()).await;
    let token = reply["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {operation} {request}: expected a NextToken in {reply}"))
        .to_string();
    (reply, token)
}

/// The urls one listing reply handed over, under whichever member the operation carries them
/// in (`QueueUrls` for the queue listing, `queueUrls` for the source listing).
fn listed_urls(reply: &Value) -> Vec<String> {
    reply
        .get("QueueUrls")
        .or_else(|| reply.get("queueUrls"))
        .and_then(Value::as_array)
        .map(|urls| {
            urls.iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// A `ListQueues` token continues the listing its own request selected: presented beside a
/// changed prefix or a changed page size it is refused, and presented beside the request that
/// issued it it still pages.
#[tokio::test]
async fn a_queue_listing_token_continues_only_the_listing_that_issued_it() {
    let router = emulator();
    // Two prefixes with two queues each, so every listing under test has a second page.
    for group in ["a", "b"] {
        for index in 0..2 {
            let _ = create_ok(
                &router,
                &format!("token-parameters-{group}-{index}"),
                &json!({}),
            )
            .await;
        }
    }

    let issued_under = json!({"QueueNamePrefix": "token-parameters-a", "MaxResults": 1});
    // (case, the request the token is handed back beside)
    let changed: Vec<(&str, Value)> = vec![
        (
            "another prefix",
            json!({"QueueNamePrefix": "token-parameters-b", "MaxResults": 1}),
        ),
        (
            "a wider prefix",
            json!({"QueueNamePrefix": "token-parameters", "MaxResults": 1}),
        ),
        (
            "no prefix at all",
            json!({"MaxResults": 1}),
        ),
    ];

    for (case, request) in &changed {
        let (_, token) = first_page(&router, "ListQueues", &issued_under).await;
        let mut resumed = request.clone();
        resumed["NextToken"] = json!(token);
        let (status, answer) = call(&router, "ListQueues", &resumed).await;
        assert_eq!(
            (status, error_code(&answer).as_str(), message_of(&answer)),
            (REFUSED.0, REFUSED.1, CHANGED_PARAMETERS.to_string()),
            "case ListQueues resumed under {case}: expected the changed-parameters refusal, \
             got {status} with {answer}"
        );
        assert!(
            listed_urls(&answer).is_empty(),
            "case ListQueues resumed under {case}: a refused page lists nothing, got {answer}"
        );
    }

    // The control: the token handed back beside the request that issued it still pages, and
    // the walk reaches the second queue of that prefix — whatever page size it then asks for,
    // because the page size selects no listing of its own.
    for (case, page_size) in [
        ("the page size that issued it", Some(1)),
        ("another page size", Some(2)),
        ("no page size at all", None),
    ] {
        let (first, token) = first_page(&router, "ListQueues", &issued_under).await;
        let mut resumed = json!({"QueueNamePrefix": "token-parameters-a"});
        if let Some(size) = page_size {
            resumed["MaxResults"] = json!(size);
        }
        resumed["NextToken"] = json!(token);
        let second = ok(&router, "ListQueues", resumed).await;
        assert_eq!(
            (listed_urls(&first).len(), listed_urls(&second).len()),
            (1, 1),
            "case the unchanged walk under {case}: expected the page the cursor continues, got \
             {first} then {second}"
        );
        assert_ne!(
            listed_urls(&first),
            listed_urls(&second),
            "case the unchanged walk under {case}: the second page must continue the first, \
             got {second}"
        );
    }
}

/// The same rule on the other paged listing of this service: its cursor is bound to the
/// dead-letter queue the listing is addressed at and to the page size it asks for.
#[tokio::test]
async fn a_source_listing_token_continues_only_the_listing_that_issued_it() {
    let router = emulator();
    // Two dead-letter queues, each with two source queues, so each listing has a second page.
    for group in ["a", "b"] {
        let dead_letter = format!("token-parameters-dlq-{group}");
        let _ = create_ok(&router, &dead_letter, &json!({})).await;
        for index in 0..2 {
            redrives_to(
                &router,
                &format!("token-parameters-source-{group}-{index}"),
                &expected_arn(&dead_letter),
            )
            .await;
        }
    }
    let url_of = |group: &str| expected_url(&format!("token-parameters-dlq-{group}"));

    let issued_under = json!({"QueueUrl": url_of("a"), "MaxResults": 1});
    let changed: Vec<(&str, Value)> = vec![(
        "another dead-letter queue",
        json!({"QueueUrl": url_of("b"), "MaxResults": 1}),
    )];

    for (case, request) in &changed {
        let (_, token) = first_page(&router, "ListDeadLetterSourceQueues", &issued_under).await;
        let mut resumed = request.clone();
        resumed["NextToken"] = json!(token);
        let (status, answer) = call(&router, "ListDeadLetterSourceQueues", &resumed).await;
        assert_eq!(
            (status, error_code(&answer).as_str(), message_of(&answer)),
            (REFUSED.0, REFUSED.1, CHANGED_PARAMETERS.to_string()),
            "case ListDeadLetterSourceQueues resumed under {case}: expected the \
             changed-parameters refusal, got {status} with {answer}"
        );
        assert!(
            listed_urls(&answer).is_empty(),
            "case ListDeadLetterSourceQueues resumed under {case}: a refused page lists \
             nothing, got {answer}"
        );
    }

    let (first, token) = first_page(&router, "ListDeadLetterSourceQueues", &issued_under).await;
    let mut resumed = issued_under.clone();
    resumed["NextToken"] = json!(token);
    let second = ok(&router, "ListDeadLetterSourceQueues", resumed).await;
    assert_eq!(
        (listed_urls(&first).len(), listed_urls(&second).len()),
        (1, 1),
        "case the unchanged walk: expected one url a page, got {first} then {second}"
    );
    assert_ne!(
        listed_urls(&first),
        listed_urls(&second),
        "case the unchanged walk: the second page must continue the first, got {second}"
    );
}

/// The two refusals are told apart by their sentence: a token this listing never issued is
/// still "Invalid or expired next token.", whatever parameters it is presented beside.
#[tokio::test]
async fn a_token_no_page_issued_keeps_its_own_sentence() {
    let router = emulator();
    for index in 0..2 {
        let _ = create_ok(&router, &format!("token-sentences-{index}"), &json!({})).await;
    }

    // (case, the token the request carries) — a bare count, which is no cursor of this
    // listing, and a value carrying a separator but no listing identity.
    let rows: &[(&str, &str)] = &[
        ("a bare count", "1"),
        ("a fractional count", "1.5"),
        ("a count beside a value that is no listing identity", "1.not-a-digest"),
        ("not a cursor at all", "token-sentences"),
    ];

    for (case, token) in rows {
        let request = json!({
            "QueueNamePrefix": "token-sentences",
            "MaxResults": 1,
            "NextToken": token,
        });
        let (status, answer) = call(&router, "ListQueues", &request).await;
        assert_eq!(
            (status, error_code(&answer).as_str(), message_of(&answer)),
            (REFUSED.0, REFUSED.1, UNISSUED_TOKEN.to_string()),
            "case {case} ({token:?}): expected the unissued-token refusal, got {status} with \
             {answer}"
        );
        assert_ne!(
            message_of(&answer),
            CHANGED_PARAMETERS,
            "case {case} ({token:?}): a token no page issued is not a changed-parameters \
             refusal"
        );
    }
}
