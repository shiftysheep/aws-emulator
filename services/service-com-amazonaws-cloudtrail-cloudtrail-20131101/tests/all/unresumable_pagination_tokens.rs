// SPDX-License-Identifier: CC0-1.0

//! What a listing answers a `NextToken` it cannot resume, and in which order the two rules
//! that can refuse one are applied.
//!
//! Every case goes over the wire through the shared [`Emulator`] harness — an `awsJson1_1`
//! `POST /` dispatched by the same `MultiServiceRouter` the production router serves — so
//! what is asserted is what a client sees: the HTTP status, the error code, and the exact
//! message.
//!
//! The two rules under test, each held over a CLASS of tokens rather than over one:
//!
//! * a token a listing cannot resume — one this service never minted, one minted for
//!   another page size or another Region, one naming a resume key it does not mint — is
//!   refused with `InvalidNextTokenException` (HTTP 400) and CloudTrail's FIXED sentence for
//!   that class, which carries no part of the request: not the token, not the operation, not
//!   the parameter the token disagreed with;
//! * a `NextToken` value that does not satisfy the member's modelled `@pattern` over the
//!   WHOLE value is refused by modelled validation FIRST — `ValidationException` (HTTP 400)
//!   with the constraint clause naming the member and the expression — because modelled
//!   validation precedes the service's own token lookup. `PaginationToken` declares
//!   `@pattern .*` (`smithy_query(query="shape", shape="PaginationToken")`), whose `.`
//!   matches no line feed, so a token carrying one is such a value.
//!
//! Both rules hold for every listing that reads its token through the shared reader
//! (`state::page_token`): `ListChannels` and `ListEventDataStores`, which are the two rows
//! each table carries.

use serde_json::{json, Value};

use super::emulator::{Emulator, HOME_REGION};

/// The HTTP status this awsJson1_1 API answers a client refusal with.
const REFUSED_STATUS: u16 = 400;

/// Another Region to replay a token in: the registries span every Region, so a token belongs
/// to the walk over ONE Region's resources.
const OTHER_REGION: &str = "eu-central-1";

/// CloudTrail's fixed sentence for a `NextToken` a listing cannot resume.
const NEXT_TOKEN_NOT_VALID: &str = "The NextToken is not valid.";

/// The modelled `@pattern` of `PaginationToken`, which every `NextToken` member of these
/// listings targets — the expression a refusal states, as the model writes it (it carries no
/// anchors to strip).
const PAGINATION_TOKEN_PATTERN: &str = ".*";

/// One listing whose `NextToken` the shared reader reads.
struct Listing {
    /// The operation name, as `X-Amz-Target` names it.
    operation: &'static str,
    /// The member path the validating walk spells its `NextToken` at.
    member_path: &'static str,
}

/// The listings under test: every operation of this service that resumes a walk through the
/// shared page-token reader.
const LISTINGS: [Listing; 2] = [
    Listing {
        operation: "ListChannels",
        member_path: "nextToken",
    },
    Listing {
        operation: "ListEventDataStores",
        member_path: "nextToken",
    },
];

/// A listing request carrying `max_results` and `token` only where given.
fn request(max_results: Option<i32>, token: Option<&str>) -> Value {
    let mut body = json!({});
    if let Some(max_results) = max_results {
        body["MaxResults"] = json!(max_results);
    }
    if let Some(token) = token {
        body["NextToken"] = json!(token);
    }
    body
}

/// The `ValidationException` message a value outside `member_path`'s modelled `@pattern`
/// earns: the AWS envelope over the clause naming the member and the expression, with no
/// value in it — the rendering every constraint refusal of this service carries.
fn pattern_clause(member_path: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member_path}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {PAGINATION_TOKEN_PATTERN}"
    )
}

/// RULE: a token a listing cannot resume is refused with `InvalidNextTokenException` and the
/// one fixed sentence of that class, whichever way the token fails to belong to the walk.
///
/// The rows span those ways: a value that is not this service's coding at all, a coded
/// payload that is not text, a coded payload missing a field, and a coded payload naming a
/// resume key the service never mints. Each token is at least four characters, so the
/// member's modelled `@length 4..1000` is satisfied and it is the handler that refuses it.
#[tokio::test]
async fn an_unresumable_token_states_the_fixed_sentence() {
    let emulator = Emulator::new();

    // (case, the token the request carries)
    let tokens: Vec<(&str, String)> = vec![
        ("not this service's coding", "zzzz-not-a-token".to_string()),
        ("coded bytes that are not text", "abcdef".to_string()),
        (
            "a coded payload with no field separator",
            ::hex::encode("no-separator-here"),
        ),
        (
            "a coded payload with only one separator",
            ::hex::encode("2|no-region-field"),
        ),
        (
            "a coded payload naming a resume key this service never mints",
            ::hex::encode(format!("2|{HOME_REGION}|not-a-minted-id")),
        ),
        (
            "a coded payload whose page size is not a number",
            ::hex::encode(format!("many|{HOME_REGION}|not-a-minted-id")),
        ),
    ];

    for listing in &LISTINGS {
        for (case, token) in &tokens {
            let case = format!("{} with {case}", listing.operation);
            let reply = emulator
                .call(listing.operation, &request(Some(2), Some(token)))
                .await;
            reply.expect_error(&case, REFUSED_STATUS, "InvalidNextTokenException");
            assert_eq!(
                reply.message(),
                NEXT_TOKEN_NOT_VALID,
                "case {case:?}: expected the fixed sentence {NEXT_TOKEN_NOT_VALID:?}, got {:?}",
                reply.message()
            );
            // The sentence is fixed text: nothing of the request is interpolated into it.
            assert!(
                !reply.message().contains(token.as_str())
                    && !reply.message().contains(listing.operation)
                    && !reply.message().contains(HOME_REGION),
                "case {case:?}: expected a sentence carrying no part of the request, got {:?}",
                reply.message()
            );
        }
    }
}

/// RULE: the same fixed sentence answers a token this service DID issue that was replayed
/// against another walk — another page size, or another Region.
///
/// Seeded through `ListChannels`, which issues a token as soon as a page is full; the rows
/// replay that very token with the page size changed, with it omitted, and in another
/// Region.
#[tokio::test]
async fn a_token_replayed_against_another_walk_states_the_same_sentence() {
    let emulator = Emulator::new();
    for index in 0..3u32 {
        emulator
            .call(
                "CreateEventDataStore",
                &json!({"Name": format!("token-walk-store-{index}")}),
            )
            .await
            .expect_ok("CreateEventDataStore");
    }

    let issued = emulator
        .call("ListEventDataStores", &request(Some(2), None))
        .await
        .expect_ok("the first of two pages")
        .get("NextToken")
        .and_then(Value::as_str)
        .expect("a page boundary issues a token")
        .to_string();

    // (case, the page size the replay asks for, the Region it is made in)
    let replays = [
        ("another MaxResults", Some(3), HOME_REGION),
        ("a MaxResults the request omits", None, HOME_REGION),
        ("another Region", Some(2), OTHER_REGION),
    ];

    for (case, max_results, region) in replays {
        let reply = emulator
            .call_in(
                "ListEventDataStores",
                region,
                &request(max_results, Some(&issued)),
            )
            .await;
        reply.expect_error(case, REFUSED_STATUS, "InvalidNextTokenException");
        assert_eq!(
            reply.message(),
            NEXT_TOKEN_NOT_VALID,
            "case {case:?}: expected the fixed sentence {NEXT_TOKEN_NOT_VALID:?}, got {:?}",
            reply.message()
        );
    }

    // The control: replayed as it was issued, the token resumes the walk it belongs to.
    emulator
        .call("ListEventDataStores", &request(Some(2), Some(&issued)))
        .await
        .expect_ok("the token replayed as issued");
}

/// RULE: a `NextToken` whose value the member's modelled `@pattern` cannot match over the
/// WHOLE value is refused as a constraint violation — `ValidationException` with the clause
/// naming the member and the expression — BEFORE the service looks the token up, so such a
/// value is never reported as a merely stale token.
///
/// The rows span where the line feed sits in the value (interior, leading, trailing,
/// alone), and they are driven against
/// both a value the service never minted and a token it DID mint with a terminator appended:
/// the second is the one that proves the ORDER, since without the pattern rule it would be
/// read as a token of another walk.
#[tokio::test]
async fn a_token_outside_the_members_pattern_is_refused_before_the_lookup() {
    let emulator = Emulator::new();

    // (case, the value the member carries)
    //
    // Every row carries a LINE FEED, the terminator `.` cannot match in the expression
    // engine the request boundary itself matches with; where in the value it sits is what
    // the rows vary.
    let values: Vec<(&str, String)> = vec![
        ("a line feed inside the value", "zq7\nmw4p".to_string()),
        ("a line feed leading the value", "\nzq7mw4p".to_string()),
        ("a line feed closing the value", "zq7mw4p\n".to_string()),
        ("line feeds alone", "\n\n\n\n".to_string()),
        (
            "a line feed inside a value this service could have coded",
            format!("{}\n{}", ::hex::encode("2|"), ::hex::encode("x")),
        ),
    ];

    for listing in &LISTINGS {
        for (case, value) in &values {
            let case = format!("{} with {case}", listing.operation);
            let reply = emulator
                .call(listing.operation, &request(Some(2), Some(value)))
                .await;
            reply.expect_error(&case, REFUSED_STATUS, "ValidationException");
            let expected = pattern_clause(listing.member_path);
            assert_eq!(
                reply.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reply.message()
            );
        }
    }

    // The ORDER: the same value WITHOUT the line feed satisfies the expression, so it
    // reaches the token lookup and is refused as a token of no walk instead.
    for listing in &LISTINGS {
        let case = format!("{} with the same value, line feed removed", listing.operation);
        let reply = emulator
            .call(listing.operation, &request(Some(2), Some("zq7mw4p")))
            .await;
        reply.expect_error(&case, REFUSED_STATUS, "InvalidNextTokenException");
        assert_eq!(
            reply.message(),
            NEXT_TOKEN_NOT_VALID,
            "case {case:?}: expected the fixed sentence {NEXT_TOKEN_NOT_VALID:?}, got {:?}",
            reply.message()
        );
    }
}
