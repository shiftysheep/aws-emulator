// SPDX-License-Identifier: CC0-1.0

//! The EVENTS the execution log of a simulated authorizer execution states for a request whose
//! identity the api did not accept.
//!
//! The rule the rows assert, one level above the recorded case:
//!
//! > An execution log states what the api DID in API Gateway's own execution-log events, whose
//! > only variable parts are the request's own id, the api's configuration and the request's
//! > values: a request the api authenticated nobody for is stated as an unauthorized request,
//! > naming it by the id the log opens with, and the gateway response it was answered through
//! > is stated as that response type and the status it carried. An authorizer that EVALUATED
//! > the identity the request presented states its verdict as one event either way — the token
//! > accepted, or not accepted — naming the authorizer by the ID the log's own authorizer line
//! > names it by, so the step of the authorizer walk the request stopped at is readable
//! > whichever way it went. Nothing of how the emulator read a value presented as a
//! > credential reaches the log, and neither does the value.
//!
//! The rows differ along what the rule generalises over: WHAT the simulated request presented at
//! the authorizer's identity source — a value that is not a signed token at all, a token another
//! pool minted, the pool's own token with its signature rewritten (a different gateway response
//! and so a different status), and nothing — and the accepted token is the control, whose log
//! states no such event at all.
//!
//! Only a cross-service suite can pin this: the api and the authorizer record are API Gateway's,
//! while the pool that minted the tokens is Amazon Cognito's. The harness is the sibling
//! `tests/all/test_invoke_authorizer_cognito_claims.rs` suite's, so both read this surface the
//! one way.

use serde_json::{json, Value};

use crate::test_invoke_authorizer_cognito_claims::{
    accepted, as_str, emulator, pool_with_signed_in_user, simulate, IDENTITY_HEADER,
};

/// The gateway response type a request that authorized nobody is answered through.
const UNAUTHORIZED_TYPE: &str = "UNAUTHORIZED";

/// The name the authorizer under test is created with; its verdict event names it by the ID the
/// create minted instead, which is how the log identifies an authorizer.
const AUTHORIZER_NAME: &str = "log-pool-authorizer";

/// The status that response type carries.
const UNAUTHORIZED_STATUS: u16 = 401;

/// The gateway response type a token claiming a pool the authorizer TRUSTS that does not verify
/// against that pool's published key set is answered through: the authorizer denying the call.
const DENIED_TYPE: &str = "ACCESS_DENIED";

/// The status that response type carries.
const DENIED_STATUS: u16 = 403;

/// Words no execution-log event of API Gateway carries: the emulator's own reading of a value
/// presented as a credential, and the sentence it once composed about a gateway response.
const EMULATOR_PROSE: &[&str] = &[
    "JSON Web Token",
    "would have received HTTP",
    "Answered through this API",
    "is not one its issuer signed",
    "is no user pool this authorizer accepts",
];

/// The id the log opens with, which is the id of the invocation it is the log of.
fn logged_request_id(case: &str, log: &str) -> String {
    log.lines()
        .next()
        .and_then(|opening| opening.strip_prefix("Execution log for request "))
        .unwrap_or_else(|| panic!("case {case:?}: expected the log to open by naming the request, got {log:?}"))
        .trim()
        .to_string()
}

/// One row: what the request presents, and the gateway response the api then answers through.
struct Row {
    case: &'static str,
    /// The value the identity header carries, or `None` for a request carrying no header.
    presented: Option<String>,
    /// The gateway response the log must state, or `None` for the accepted control, whose log
    /// states a completed execution instead.
    answered_through: Option<(&'static str, u16)>,
}

/// The verdict event an authorizer that EVALUATED the presented identity token states, for the
/// outcome `accepted`: the pair of events the refusal and the acceptance are stated as. The
/// authorizer is named the way the log's own authorizer line names it — by its ID.
fn verdict_event(authorizer_id: &str, accepted: bool) -> String {
    let verdict = if accepted { "accepted" } else { "did not accept" };
    format!("Authorizer {authorizer_id} {verdict} the presented identity token")
}

#[tokio::test]
async fn an_unaccepted_identity_is_logged_as_an_unauthorized_request_and_its_gateway_response() {
    let router = emulator();

    // The pool whose tokens the authorizer accepts, and a second pool whose tokens come from an
    // issuer it names none of.
    let home = pool_with_signed_in_user(&router, "authorizer-log-pool", "log-user").await;
    let foreign = pool_with_signed_in_user(&router, "authorizer-log-other-pool", "other-user").await;

    let api = accepted(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "simulated-authorizer-log-api" })),
        201,
    )
    .await;
    let api = as_str("CreateRestApi", &api, "id");
    let created = accepted(
        &router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": AUTHORIZER_NAME,
            "type": "COGNITO_USER_POOLS",
            "providerARNs": [home.arn],
            "identitySource": format!("method.request.header.{IDENTITY_HEADER}")
        })),
        201,
    )
    .await;
    let authorizer = as_str("CreateAuthorizer", &created, "id");

    // The minted token with its SIGNATURE segment rewritten and everything else left as the pool
    // signed it: a value claiming a pool the authorizer trusts that pool never signed.
    let tampered = {
        let (head, signature) = home
            .id_token
            .rsplit_once('.')
            .expect("a compact JWS has a signature segment");
        let flipped: String = signature
            .chars()
            .map(|c| if c == 'A' { 'B' } else { 'A' })
            .collect();
        format!("{head}.{flipped}")
    };

    let rows = vec![
        Row {
            case: "a value that is not a signed token",
            presented: Some("not-a-token".to_string()),
            answered_through: Some((UNAUTHORIZED_TYPE, UNAUTHORIZED_STATUS)),
        },
        Row {
            case: "a token another pool minted",
            presented: Some(foreign.id_token.clone()),
            answered_through: Some((UNAUTHORIZED_TYPE, UNAUTHORIZED_STATUS)),
        },
        Row {
            case: "nothing at the identity source",
            presented: None,
            answered_through: Some((UNAUTHORIZED_TYPE, UNAUTHORIZED_STATUS)),
        },
        Row {
            case: "the pool's token with its signature rewritten",
            presented: Some(tampered),
            answered_through: Some((DENIED_TYPE, DENIED_STATUS)),
        },
        Row {
            case: "the pool's own identity token",
            presented: Some(home.id_token.clone()),
            answered_through: None,
        },
    ];

    for row in rows {
        let case = row.case;
        let answered = simulate(&router, &api, &authorizer, row.presented.as_deref()).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: expected the simulation to be answered HTTP 200, got {} with {:?}",
            answered.status,
            answered.text()
        );
        let reported = answered.json();
        let log = reported
            .get("log")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the simulation reports a log, got {reported}"))
            .to_string();
        let request_id = logged_request_id(case, &log);
        let unauthorized = format!("Unauthorized request: {request_id}");

        match row.answered_through {
            Some((response_type, status)) => {
                assert!(
                    log.contains(&unauthorized),
                    "case {case:?}: expected the log to state {unauthorized:?}, got {log:?}"
                );
                let event = format!(
                    "Gateway response type: {response_type} with status code: {status}"
                );
                assert!(
                    log.contains(&event),
                    "case {case:?}: expected the log to state {event:?}, got {log:?}"
                );
                assert!(
                    !log.contains("Successfully completed execution"),
                    "case {case:?}: expected no completed execution for a refused request, got \
                     {log:?}"
                );
                // The authorizer's verdict on what it EVALUATED: a request that presented a
                // value is stated as the authorizer not accepting it, and one that presented
                // nothing at the identity source carries no such event at all, because no
                // token was evaluated.
                let verdict = verdict_event(&authorizer, false);
                if row.presented.is_some() {
                    assert!(
                        log.contains(&verdict),
                        "case {case:?}: expected the log to state {verdict:?}, got {log:?}"
                    );
                } else {
                    assert!(
                        !log.contains("the presented identity token"),
                        "case {case:?}: expected no verdict on a token nothing presented, got \
                         {log:?}"
                    );
                }
            }
            None => {
                assert!(
                    !log.contains("Unauthorized request:"),
                    "case {case:?}: expected no unauthorized-request event for an accepted \
                     token, got {log:?}"
                );
                assert!(
                    !log.contains("Gateway response type:"),
                    "case {case:?}: expected no gateway response for an admitted request, got \
                     {log:?}"
                );
                assert!(
                    log.contains("Successfully completed execution"),
                    "case {case:?}: expected the completed execution, got {log:?}"
                );
                // ...and the same verdict event, on the other outcome: the token was accepted.
                let verdict = verdict_event(&authorizer, true);
                assert!(
                    log.contains(&verdict),
                    "case {case:?}: expected the log to state {verdict:?}, got {log:?}"
                );
            }
        }

        // No line of the log is the emulator's own account of the value presented, and the value
        // itself never travels into a log either.
        for prose in EMULATOR_PROSE {
            assert!(
                !log.contains(prose),
                "case {case:?}: expected no {prose:?} in an execution log, got {log:?}"
            );
        }
        if let Some(value) = row.presented.as_deref() {
            assert!(
                !log.contains(value),
                "case {case:?}: expected the presented value to stay out of the execution log, \
                 got {log:?}"
            );
        }
    }
}
