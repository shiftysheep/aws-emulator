// SPDX-License-Identifier: CC0-1.0

//! How this plane words a refusal about a member ANOTHER member's value makes required —
//! a requirement the model cannot express, so a handler states it — driven over the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! The rules under test, each over a TABLE of inputs rather than one case:
//!
//! * a refusal about an absent member states the member and the requirement with the SAME value
//!   half the framework's own refusal of that member states: no value at all for a member whose
//!   value this plane withholds because it is credential material (`sessionUri`), and the
//!   framework's `Value null` for a member whose value it does not withhold — so one member,
//!   absent, reads one way whichever route refused it and whoever rendered the clause;
//! * the condition that made the member required is stated after the requirement, so a client
//!   is told what made it required and not only that it was.

use serde_json::{json, Value};

use super::consent_flow::{
    consent_provider, delegating_provider, restricted_provider, Broker, AUTHORIZATION_CODE,
};

/// The route `GetOAuthToken` is bound to (`POST /oauth2/token`).
const TOKEN_ROUTE: &str = "/oauth2/token";

/// The route the binding call is bound to, whose refusal of the same absent member is rendered
/// by the framework rather than authored by a handler.
const BINDING_ROUTE: &str = "/CompleteOAuthSessionBinding";

/// The route `GetApiKey` is bound to, which requires a member that is NOT credential material.
const API_KEY_ROUTE: &str = "/GetApiKey";

/// The error shape a request this plane will not act on is reported as.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `reason` a request missing a member it had to carry is refused under
/// (`smithy_query(query="shape", shape="ValidationExceptionReason")`).
const MISSING_REQUIRED_FIELD: &str = "MISSING_REQUIRED_FIELD";

/// The value half the framework writes for an absent member, and the one a clause about a
/// member this plane withholds the value of never carries.
const ABSENT_VALUE_HALF: &str = "Value null";

/// RULE: `AUTHORIZATION_CODE` with no `sessionUri` is refused with the modelled 400 and
/// `MISSING_REQUIRED_FIELD`, in a clause naming the member, the requirement and the condition
/// that imposed it — and stating NO value, exactly as the framework's own refusal of that
/// absent member does.
#[tokio::test]
async fn the_conditional_refusal_about_a_session_handle_states_no_value() {
    let broker = Broker::new().await;

    // Rows span what the rule generalises over: which provider the request names (one allowing
    // the consent grant beside workload grants, one allowing only it, one allowing every
    // modelled grant), whether the absent member is left out or sent as an explicit null, and
    // which other optional members the request carries.
    let cases: Vec<(&str, Value)> = vec![
        (
            "the consent grant with no session named",
            json!({
                "credentialProviderArn": consent_provider(),
                "grantType": AUTHORIZATION_CODE,
            }),
        ),
        (
            "a provider that allows only the consent grant",
            json!({
                "credentialProviderArn": restricted_provider(),
                "grantType": AUTHORIZATION_CODE,
            }),
        ),
        (
            "a provider that allows every modelled grant",
            json!({
                "credentialProviderArn": delegating_provider(),
                "grantType": AUTHORIZATION_CODE,
            }),
        ),
        (
            "the scopes and audiences the token is asked for as well",
            json!({
                "credentialProviderArn": consent_provider(),
                "grantType": AUTHORIZATION_CODE,
                "scopes": ["openid", "profile"],
                "audiences": ["https://api.example.com"],
            }),
        ),
        (
            "the cache bypass asked for as well",
            json!({
                "credentialProviderArn": consent_provider(),
                "grantType": AUTHORIZATION_CODE,
                "forceAuthentication": true,
            }),
        ),
    ];

    let expected = format!(
        "1 validation error detected: Value at 'sessionUri' failed to satisfy constraint: \
         Member must not be null when grantType is {AUTHORIZATION_CODE}"
    );

    for (case, request) in cases {
        let refused = broker.get_token(&request).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a request missing a required member must be refused with 400, got \
             {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected a {VALIDATION_EXCEPTION} body, got {refused:?}"
        );
        assert_eq!(
            refused.text("reason"),
            MISSING_REQUIRED_FIELD,
            "case {case:?}: expected the reason {MISSING_REQUIRED_FIELD}, got {refused:?}"
        );
        let message = refused.text("message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(ABSENT_VALUE_HALF),
            "case {case:?}: the clause about this member must state no value, got {message:?}"
        );
    }
}

/// RULE: the clause a handler authors about that member opens exactly as the clause the
/// FRAMEWORK renders about the same member, absent, on another route — so a client matching
/// the refusal of this plane reads one shape from both routes.
#[tokio::test]
async fn both_routes_word_the_same_absent_member_the_same_way() {
    let broker = Broker::new().await;

    // The one opening both clauses share: the member and the constraint marker, with no value
    // between them.
    let opening = "Value at 'sessionUri' failed to satisfy constraint: Member must not be null";

    let authored = broker
        .get_token(&json!({
            "credentialProviderArn": consent_provider(),
            "grantType": AUTHORIZATION_CODE,
        }))
        .await;
    let rendered = broker.post(BINDING_ROUTE, &json!({})).await;

    for (case, refused) in [
        ("the clause a handler authored", &authored),
        ("the clause the framework rendered", &rendered),
    ] {
        assert_eq!(
            refused.status, 400,
            "case {case:?}: an absent required member must be refused with 400, got {refused:?}"
        );
        let message = refused.text("message");
        assert!(
            message.contains(opening),
            "case {case:?}: expected the clause {opening:?}, got {message:?}"
        );
        assert!(
            !message.contains(ABSENT_VALUE_HALF),
            "case {case:?}: the clause about this member must state no value, got {message:?}"
        );
    }
}

/// RULE: a member whose value this plane does NOT withhold keeps the `Value null` half the
/// framework writes for an absent one — so the withheld half above is about what a session
/// handle IS, not about this plane's refusals in general.
#[tokio::test]
async fn an_absent_member_that_is_not_credential_material_keeps_the_framework_value_half() {
    let broker = Broker::new().await;

    // Every route of this plane that requires `credentialProviderArn`, called with no member at
    // all: the member is not credential material, so each refusal states the framework's value
    // half for an absent member. (The binding route takes no provider ARN; its own absent member
    // is covered by the test above.)
    let routes = [TOKEN_ROUTE, API_KEY_ROUTE, "/StartOAuthSession"];
    let clause = "Value null at 'credentialProviderArn' failed to satisfy constraint: Member \
                  must not be null";

    for route in routes {
        let refused = broker.post(route, &json!({})).await;
        assert_eq!(
            refused.status, 400,
            "case {route:?}: an absent required member must be refused with 400, got {refused:?}"
        );
        let message = refused.text("message");
        assert!(
            message.contains(clause),
            "case {route:?}: expected the clause {clause:?}, got {message:?}"
        );
    }
}
