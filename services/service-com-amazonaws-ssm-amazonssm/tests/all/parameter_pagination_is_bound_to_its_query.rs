// SPDX-License-Identifier: CC0-1.0

//! A Parameter Store `NextToken` is bound to the QUERY that minted it.
//!
//! RULE: **a continuation token resumes only the read that handed it out, and only while the
//! request repeats the query conditions that read was planned from. A token re-sent with other
//! conditions — another hierarchy, another filter, another parameter's history — is refused 400
//! `InvalidNextToken` rather than answered with a page stitched from two queries, and the
//! refusal consumes nothing: the position travels inside the token, so the token still finishes
//! its own walk afterwards.**
//!
//! The wording follows WHERE the token came from: one of this read's OWN pages under other
//! conditions states that the query condition is inconsistent with the one that generated it,
//! while one ANOTHER parameter read handed out states that the token is incompatible with the
//! provided query conditions.
//!
//! Why it matters: a paginating client that moves its filter mid-walk would otherwise be served
//! a coherent-looking page assembled from two different queries, so rows are duplicated or
//! skipped with no signal at all.
//!
//! Every case goes through the front door (`AmazonSSM.<Operation>` over `awsJson1_1`) and every
//! parameter is written by `PutParameter` first, so nothing here reads a store directly.
//!
//! The rows differ along what the rule generalises over: WHICH read minted the token
//! (`GetParametersByPath`, `DescribeParameters`, `GetParameterHistory`), and WHICH query
//! condition the second request changed — the path, the recursion, a `ParameterFilters` entry,
//! the `Shared` flag, the parameter whose history is walked, and the read itself.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// The sentence a token of THIS read minted under other query conditions is refused with:
/// fixed text with no variable parts.
const INCONSISTENT: &str =
    "Query condition is inconsistent with the one that generated this token or the records no \
     longer exist.";

/// The sentence a token ANOTHER parameter read handed out is refused with.
const INCOMPATIBLE: &str = "NextToken is incompatible with the provided query conditions.";

/// Write `name` with one value, through the front door. A second write of one name is an
/// `Overwrite`, which is what appends the version a history read pages over.
async fn put(router: &MultiServiceRouter, name: &str) {
    let (status, body) = call(
        router,
        "PutParameter",
        &json!({ "Name": name, "Value": "v", "Type": "String", "Overwrite": true }),
    )
    .await;
    assert_eq!(
        status, 200,
        "PutParameter {name} must be served, got {status} with {body}"
    );
}

/// The `NextToken` a served read handed out, which every row's first call must produce.
async fn minted_token(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> String {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the first page of {operation} must be served, got {status} with {body}"
    );
    body["NextToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {operation} to hand out a NextToken, got {body}")
        })
        .to_string()
}

/// `request` with `NextToken` folded in.
fn resumed(request: &Value, token: &str) -> Value {
    let mut resumed = request.clone();
    resumed["NextToken"] = json!(token);
    resumed
}

/// RULE: a token is honoured by the read and the query that minted it, and refused by every
/// other — with the wording that says WHERE it came from.
#[tokio::test]
async fn a_next_token_resumes_only_the_query_that_minted_it() {
    let router = router();
    // Two hierarchies with two parameters each, so a page of one leaves a parameter waiting,
    // and one parameter with two versions for the history read.
    for name in [
        "/pagination/left/one",
        "/pagination/left/two",
        "/pagination/right/one",
        "/pagination/right/two",
    ] {
        put(&router, name).await;
    }
    put(&router, "/pagination/history/item").await;
    put(&router, "/pagination/history/item").await;
    put(&router, "/pagination/history/other").await;
    put(&router, "/pagination/history/other").await;

    // The three reads, each with the request that mints a token and the page size that leaves
    // something waiting behind it.
    let hierarchy = json!({ "Path": "/pagination/left", "MaxResults": 1 });
    let describe = json!({
        "ParameterFilters": [{ "Key": "Path", "Option": "Recursive", "Values": ["/pagination/left"] }],
        "MaxResults": 1,
    });
    let history = json!({ "Name": "/pagination/history/item", "MaxResults": 1 });

    // (case, the read that mints the token, the request that mints it, the request it is
    // re-sent with, the sentence that refusal states)
    let rows: Vec<(&str, &str, Value, &str, Value, &str)> = vec![
        (
            "a hierarchy token sent for another path",
            "GetParametersByPath",
            hierarchy.clone(),
            "GetParametersByPath",
            json!({ "Path": "/pagination/right", "MaxResults": 1 }),
            INCONSISTENT,
        ),
        (
            "a hierarchy token sent with the recursion changed",
            "GetParametersByPath",
            hierarchy.clone(),
            "GetParametersByPath",
            json!({ "Path": "/pagination/left", "MaxResults": 1, "Recursive": true }),
            INCONSISTENT,
        ),
        (
            "a hierarchy token sent with a filter added",
            "GetParametersByPath",
            hierarchy.clone(),
            "GetParametersByPath",
            json!({
                "Path": "/pagination/left",
                "MaxResults": 1,
                "ParameterFilters": [{ "Key": "Type", "Values": ["String"] }],
            }),
            INCONSISTENT,
        ),
        (
            "a hierarchy token sent to the metadata describe",
            "GetParametersByPath",
            hierarchy.clone(),
            "DescribeParameters",
            describe.clone(),
            INCOMPATIBLE,
        ),
        (
            "a describe token sent with another path filter",
            "DescribeParameters",
            describe.clone(),
            "DescribeParameters",
            json!({
                "ParameterFilters": [
                    { "Key": "Path", "Option": "Recursive", "Values": ["/pagination/right"] },
                ],
                "MaxResults": 1,
            }),
            INCONSISTENT,
        ),
        (
            "a describe token sent with the shared flag turned on",
            "DescribeParameters",
            describe.clone(),
            "DescribeParameters",
            json!({
                "ParameterFilters": [
                    { "Key": "Path", "Option": "Recursive", "Values": ["/pagination/left"] },
                ],
                "MaxResults": 1,
                "Shared": true,
            }),
            INCONSISTENT,
        ),
        (
            "a describe token sent to the hierarchy read",
            "DescribeParameters",
            describe.clone(),
            "GetParametersByPath",
            hierarchy.clone(),
            INCOMPATIBLE,
        ),
        (
            "a version-history token sent to the hierarchy read",
            "GetParameterHistory",
            history.clone(),
            "GetParametersByPath",
            json!({ "Path": "/pagination/history", "MaxResults": 1 }),
            INCOMPATIBLE,
        ),
        (
            "a version-history token sent for another parameter",
            "GetParameterHistory",
            history.clone(),
            "GetParameterHistory",
            json!({ "Name": "/pagination/history/other", "MaxResults": 1 }),
            INCONSISTENT,
        ),
    ];

    for (case, minted_by, mints, sent_to, re_sent, sentence) in rows {
        let token = minted_token(&router, case, minted_by, &mints).await;

        let (status, body) = call(&router, sent_to, &resumed(&re_sent, &token)).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidNextToken"),
            "case {case:?}: expected the token to be refused InvalidNextToken, got {status} \
             with {body}"
        );
        assert_eq!(
            error_message(&body),
            sentence,
            "case {case:?}: expected the refusal to state {sentence:?}, got {body}"
        );

        // The refusal consumed nothing: the token still finishes the walk it belongs to.
        let (status, body) = call(&router, minted_by, &resumed(&mints, &token)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the token to still finish its own walk, got {status} with \
             {body}"
        );
        assert!(
            body["Parameters"].as_array().is_some_and(|page| !page.is_empty()),
            "case {case:?}: expected the resumed page to carry what was waiting, got {body}"
        );
    }
}

/// RULE, the other direction: the identical query pages to the end, and each page's token
/// resumes strictly after it — so the binding refuses only a query that CHANGED.
#[tokio::test]
async fn an_unchanged_query_pages_to_the_end() {
    let router = router();
    let names = [
        "/walk/one",
        "/walk/three",
        "/walk/two",
    ];
    for name in names {
        put(&router, name).await;
    }

    // (case, the operation, the request that walks the parameters one at a time)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "the hierarchy read",
            "GetParametersByPath",
            json!({ "Path": "/walk", "MaxResults": 1 }),
        ),
        (
            "the metadata describe",
            "DescribeParameters",
            json!({
                "ParameterFilters": [
                    { "Key": "Path", "Option": "Recursive", "Values": ["/walk"] },
                ],
                "MaxResults": 1,
            }),
        ),
    ];

    for (case, operation, request) in rows {
        let mut seen: Vec<String> = Vec::new();
        let mut next: Option<String> = None;
        // At most one page per parameter plus one, so a walk that never ends cannot hang the
        // suite.
        for _ in 0..=names.len() {
            let page = match next.as_deref() {
                None => request.clone(),
                Some(token) => resumed(&request, token),
            };
            let (status, body) = call(&router, operation, &page).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected each page of the unchanged query to be served, got \
                 {status} with {body}"
            );
            seen.extend(
                body["Parameters"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|parameter| parameter["Name"].as_str())
                    .map(str::to_string),
            );
            next = body["NextToken"].as_str().map(str::to_string);
            if next.is_none() {
                break;
            }
        }
        assert_eq!(
            (seen.as_slice(), next.as_deref()),
            (
                names
                    .iter()
                    .map(|name| (*name).to_string())
                    .collect::<Vec<String>>()
                    .as_slice(),
                None
            ),
            "case {case:?}: expected the walk to report every parameter once, in order, and to \
             end"
        );
    }
}
