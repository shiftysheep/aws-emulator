// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for two rules about the `NextToken` every paginated read of this
//! service hands out: the CHARACTER CLASS it is spelled in, and the fact that its value is
//! a function of the POSITION alone — of nothing about the page that issued it.
//!
//! `NextToken` is documented only as "The token to use to retrieve the next set of results"
//! and constrained only by `@pattern(^[A-Za-z0-9+\/=_-]+$)`
//! (`smithy_query(query="shape", shape="NextToken")`): the model states no internal syntax,
//! because a client does not read a token — it hands the value back as it was given. Two
//! things follow for the value, and they are what this suite pins:
//!
//! 1. A token is handed back AS IT WAS HANDED OUT, so it must survive the wire that way,
//!    and the CHARACTER CLASS it is drawn from is itself observable — a client stores, logs
//!    or pattern-checks the value. Every read that binds `NextToken` to the query string
//!    reaches the server through a query component, where a `+` is form-decoded to a space
//!    and a space is outside the member's own pattern — so a token carrying a `+` would be
//!    refused at the boundary for a caller that returned it verbatim rather than
//!    percent-escaped. The service therefore spells its tokens in the base64url class
//!    (`A-Za-z0-9-_`), the class a Well-Architected continuation token is handed out in, and
//!    a token returned VERBATIM in the query string continues the enumeration.
//!
//!    Where each half of that comes from, since the model's `@pattern` is wider than both:
//!    the `+` and `/` exclusion is this emulator's own wire — the framework decodes a query
//!    component the `application/x-www-form-urlencoded` way, which no handler can opt out
//!    of — while the base64url class itself is recorded behaviour, the one property the
//!    recorded AWS token for this service establishes about its form. The bytes of a token
//!    are per-run and are asserted nowhere here.
//! 2. A token names a POSITION and carries nothing else: the same position, reached at a
//!    different page size and therefore issued on a different page of the walk, is a
//!    byte-identical token — so neither the size of the page nor its ordinal is inside the
//!    value — while two different positions of one enumeration are two different tokens.
//!    (That no position can be read out of a token or written into one is pinned by
//!    `super::next_token_position_tampering`; this is the complementary statement, that the
//!    token does not even vary with the page it was issued on.)
//!
//! The rows differ along what the rules generalise over: WHICH paginated read issued the
//! token, and therefore what kind of position its cursor names (a `QuestionId` of a lens
//! review, a minted `WorkloadId`), the wire form each read binds its paging members to (the
//! query string and the request body), and the page size the walk was driven at — four of
//! them, so one position is reached on four different page ordinals.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the resource builders are the shared
//! `super::workload_harness`.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::workload_harness::{created_id, encode_path_segment, minimal_create, Answer, Client};

/// The page sizes every read under test is walked at. All of them are inside the modelled
/// `@range(min: 1, max: 50)`, and they divide the seeded collection differently, so one
/// position of an enumeration is reached on four different page ordinals.
const PAGE_SIZES: [usize; 4] = [1, 2, 3, 6];

/// How many workloads the `ListWorkloads` row holds: a multiple of every page size above,
/// and more than the largest of them, so every walk takes more than one page and ends on a
/// full one.
const WORKLOAD_COUNT: usize = 12;

/// A page large enough to hold the whole of either selection under test at once: the
/// modelled `MaxResults` maximum, which is also what a request omitting the member asks for.
const WHOLE_PAGE: usize = 50;

/// The lens a workload reviews by default — the one AWS-official lens this emulator ships a
/// question set for — and the pillar the answers read is narrowed to, so one page of
/// [`WHOLE_PAGE`] holds the whole selection (the lens asks more questions than that).
const FRAMEWORK_LENS: &str = "wellarchitected";
const FRAMEWORK_PILLAR: &str = "costOptimization";

/// How a caller returns a token it was handed.
#[derive(Clone, Copy, Debug)]
enum Returned {
    /// Percent-escaped, the way an SDK encodes a query value.
    Escaped,
    /// Exactly as handed out, byte for byte — the form rule 1 is about.
    Verbatim,
}

/// One paginated read under test, with whatever its pages are listed from.
enum Read {
    /// `ListAnswers`: the cursor names a `QuestionId`, and the paging members travel in the
    /// query string.
    Answers(String),
    /// `ListWorkloads`: the cursor names a minted `WorkloadId`, and the paging members
    /// travel in the request body, which no query decoding touches.
    Workloads,
}

impl Read {
    /// The list member the read reports its page in.
    fn page_member(&self) -> &'static str {
        match self {
            Read::Answers(_) => "AnswerSummaries",
            Read::Workloads => "WorkloadSummaries",
        }
    }

    /// The member that identifies one reported item, which is also what the read resumes
    /// its pages by — the position a token stands for.
    fn id_member(&self) -> &'static str {
        match self {
            Read::Answers(_) => "QuestionId",
            Read::Workloads => "WorkloadId",
        }
    }

    /// The read itself, at `page_size` items a page and resuming from `token` when one is
    /// given, returned the way `returned` names. A token carried in the request body is the
    /// same value either way, so `returned` only changes what the query-bound read sends.
    async fn list(
        &self,
        client: &Client,
        page_size: usize,
        token: Option<&str>,
        returned: Returned,
    ) -> Answer {
        match self {
            Read::Answers(workload_id) => {
                let query = match token {
                    None => format!("MaxResults={page_size}"),
                    Some(token) => {
                        let value = match returned {
                            Returned::Escaped => encode_path_segment(token),
                            Returned::Verbatim => token.to_string(),
                        };
                        format!("MaxResults={page_size}&NextToken={value}")
                    }
                };
                client
                    .send(
                        "GET",
                        &format!(
                            "/workloads/{}/lensReviews/{FRAMEWORK_LENS}/answers\
                             ?PillarId={FRAMEWORK_PILLAR}&{query}",
                            encode_path_segment(workload_id)
                        ),
                        None,
                    )
                    .await
            }
            Read::Workloads => {
                let mut body = json!({ "MaxResults": page_size });
                if let Some(token) = token {
                    body["NextToken"] = json!(token);
                }
                client.list(body).await
            }
        }
    }
}

/// One page: the ids it reported, in order, and the `NextToken` it answered with.
async fn page_of(
    client: &Client,
    read: &Read,
    page_size: usize,
    token: Option<&str>,
    returned: Returned,
    case: &str,
) -> (Vec<String>, Option<String>) {
    let answer = read.list(client, page_size, token, returned).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200, got {answer:?}"
    );
    let page = answer
        .body
        .get(read.page_member())
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the read must report {}, got {answer:?}",
                read.page_member()
            )
        });
    let ids = page
        .iter()
        .map(|item| {
            item.get(read.id_member())
                .unwrap_or(&Value::Null)
                .to_string()
        })
        .collect();
    let next_token = answer
        .body
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (ids, next_token)
}

/// Rule 1 over one token: every character is one the member's pattern admits, one no wire
/// rewrites, and one of the base64url class this service's tokens are handed out in — so the
/// value a caller returns is the value it was handed, and its form is the form AWS hands out.
fn assert_token_characters(case: &str, token: &str) {
    assert!(
        !token.is_empty()
            && token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
        "case {case:?}: a NextToken must be spelled in the base64url class alone, got \
         {token:?}"
    );
    assert!(
        !token.contains('+'),
        "case {case:?}: a '+' is form-decoded to a space in a query component, which is \
         outside NextToken's pattern, got {token:?}"
    );
    assert!(
        !token.contains('/') && !token.contains('='),
        "case {case:?}: '/' and the '=' padding of the standard alphabet are outside the \
         base64url form a Well-Architected NextToken is handed out in, got {token:?}"
    );
}

/// Walk one read to the end at `page_size` items a page, returning the ids it enumerated in
/// order and, for every token it issued, how many items had been served when it was issued.
///
/// Every token of the walk is returned the way `returned` names, so a walk at
/// [`Returned::Verbatim`] continues only if the tokens survive a query component unescaped.
async fn walk(
    client: &Client,
    read: &Read,
    page_size: usize,
    returned: Returned,
    items: usize,
    case: &str,
) -> (Vec<String>, BTreeMap<usize, String>) {
    let mut enumerated: Vec<String> = Vec::new();
    let mut tokens: BTreeMap<usize, String> = BTreeMap::new();
    let mut next_token: Option<String> = None;
    let mut pages = 0usize;

    loop {
        let page_case = format!("{case}/page-{pages}");
        let (ids, following) = page_of(
            client,
            read,
            page_size,
            next_token.as_deref(),
            returned,
            &page_case,
        )
        .await;
        assert_eq!(
            ids.len(),
            page_size.min(items - enumerated.len()),
            "case {page_case:?}: a page must hold {page_size} item(s) while that many remain, \
             got {ids:?}"
        );
        enumerated.extend(ids);
        pages += 1;
        assert!(
            pages <= items + 1,
            "case {page_case:?}: paging must terminate, enumerated {enumerated:?}"
        );
        match &following {
            None => {
                assert_eq!(
                    enumerated.len(),
                    items,
                    "case {page_case:?}: a page without a NextToken must be the last one"
                );
                break;
            }
            Some(token) => {
                assert_token_characters(&page_case, token);
                assert!(
                    enumerated.len() < items,
                    "case {page_case:?}: a NextToken is owed only while items remain"
                );
                tokens.insert(enumerated.len(), token.clone());
            }
        }
        next_token = following;
    }

    (enumerated, tokens)
}

/// The reads under test, each over a collection of more than one page's worth.
async fn reads() -> Vec<(&'static str, Client, Read)> {
    let answer_client = Client::new();
    let answer_host = created_id(
        &answer_client
            .create(minimal_create("token-identity-answers", "tok-identity-answers"))
            .await,
        "answer-host",
    );

    let workload_client = Client::new();
    for index in 0..WORKLOAD_COUNT {
        let answer = workload_client
            .create(minimal_create(
                &format!("token-identity-{index}"),
                &format!("tok-identity-workload-{index}"),
            ))
            .await;
        created_id(&answer, &format!("workload-{index}"));
    }

    vec![
        ("ListAnswers", answer_client, Read::Answers(answer_host)),
        ("ListWorkloads", workload_client, Read::Workloads),
    ]
}

/// Rules 1 and 2, over every read under test crossed with every page size.
#[tokio::test]
async fn a_next_token_names_a_position_and_survives_the_wire_verbatim() {
    for (operation, client, read) in reads().await {
        // What the selection reports in one page: the order every walk below has to
        // enumerate, and the case where no token is owed at all.
        let whole = format!("{operation}/whole-selection");
        let (expected, whole_token) = page_of(
            &client,
            &read,
            WHOLE_PAGE,
            None,
            Returned::Escaped,
            &whole,
        )
        .await;
        assert!(
            expected.len() > PAGE_SIZES.iter().copied().max().unwrap_or(1),
            "case {whole:?}: the selection must hold more than one page at every size under \
             test, got {expected:?}"
        );
        assert_eq!(
            whole_token, None,
            "case {whole:?}: a page holding every item carries no NextToken, got \
             {whole_token:?}"
        );

        // For each position of the enumeration, the token every walk that stopped there was
        // handed, labelled with the page size that walk was driven at.
        let mut by_position: BTreeMap<usize, Vec<(usize, String)>> = BTreeMap::new();
        for page_size in PAGE_SIZES {
            // Rule 1: the walk continues on tokens returned VERBATIM, so the rendering
            // survived the query component as it was handed out.
            let case = format!("{operation}/page-size-{page_size}");
            let (enumerated, tokens) = walk(
                &client,
                &read,
                page_size,
                Returned::Verbatim,
                expected.len(),
                &case,
            )
            .await;
            assert_eq!(
                enumerated, expected,
                "case {case:?}: the walk must enumerate the whole selection, in order"
            );
            // Two positions of one enumeration are two different tokens.
            let mut issued: Vec<&String> = tokens.values().collect();
            let distinct = {
                issued.sort_unstable();
                issued.dedup();
                issued.len()
            };
            assert_eq!(
                distinct,
                tokens.len(),
                "case {case:?}: each position must have its own token, got {tokens:?}"
            );
            for (position, token) in tokens {
                by_position
                    .entry(position)
                    .or_default()
                    .push((page_size, token));
            }
        }

        // Rule 2: one position is ONE token, whatever page size — and therefore whatever
        // page ordinal — it was issued on.
        let mut compared = 0usize;
        for (position, issued) in &by_position {
            let case = format!("{operation}/position-after-{position}-item(s)");
            let (first_size, first_token) = &issued[0];
            for (page_size, token) in &issued[1..] {
                compared += 1;
                assert_eq!(
                    token, first_token,
                    "case {case:?}: the token for one position must not depend on the page \
                     size, got {token:?} at MaxResults={page_size} and {first_token:?} at \
                     MaxResults={first_size}"
                );
            }
        }
        assert!(
            compared > 0,
            "case {operation:?}: the page sizes under test must reach at least one position \
             in common, got {by_position:?}"
        );
    }
}
