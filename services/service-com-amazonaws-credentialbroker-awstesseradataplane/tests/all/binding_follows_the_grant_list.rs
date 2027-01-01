// SPDX-License-Identifier: CC0-1.0

//! The rule under test: every call that obtains a token from a credential provider for a
//! grant checks that grant against the grants the OWNING plane's record allows at the instant
//! of the call, and refuses a grant that record does not carry with `ValidationException` and
//! the reason `GRANT_TYPE_NOT_ALLOWED`, changing nothing.
//!
//! A credential provider's `allowedGrantTypes` is mutable on the plane that owns one, so the
//! list a consent session was started under is not the list that holds when the binding at the
//! end of that flow arrives. `CompleteOAuthSessionBinding` obtains a token under the consent
//! grant, so it reads the record the same way its siblings do — and a binding whose provider
//! no longer allows the consent grant is refused rather than answered with a token no later
//! call could ever hand back.
//!
//! The rows span what the rule generalises over: which of the modelled grants the provider's
//! list carries when the binding arrives. The last test drives the same rule through the
//! control plane's own `UpdateCredentialProvider` front door, which is what replaces that list
//! in practice.

use std::time::{Duration, Instant};

use serde_json::json;

use super::consent_flow::{
    consent_provider, Answer, Broker, AUTHORIZATION_CODE, CLIENT_CREDENTIALS,
    JWT_AUTHORIZATION_GRANT, TOKEN_EXCHANGE,
};
use super::control_plane_created_providers::{ready_pool, ready_provider};

/// The `ValidationExceptionReason` a grant the provider does not allow is refused with
/// (`smithy_query(query="shape", shape="ValidationExceptionReason")`).
const GRANT_TYPE_NOT_ALLOWED: &str = "GRANT_TYPE_NOT_ALLOWED";

/// The session-binding URL every start call below names. The fixture's consent provider
/// constrains none, so the URL is only the address of the handler that completes the flow.
const BINDING_URL: &str = "https://handler.example.com/oauth/return";

/// The routes of the control plane this suite drives, by its own model.
const UPDATE_PROVIDER_ROUTE: &str = "/UpdateCredentialProvider";
const GET_PROVIDER_ROUTE: &str = "/GetCredentialProvider";

/// The terminal status the plane that owns a provider reports once the clock has settled it.
const STATUS_READY: &str = "READY";

/// How long a poll waits for a condition the clock owes before giving up. Generous: it bounds
/// a CONDITION, never the speed of the host.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How long each look in such a poll loop waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The sentence the service words a refused consent grant with: the grant that was refused and
/// the grants the provider does allow, rendered in the sorted order the record keeps them in.
fn grant_type_not_allowed_message(allowed: &[&str]) -> String {
    let mut allowed: Vec<&str> = allowed.to_vec();
    allowed.sort_unstable();
    format!(
        "Grant type '{AUTHORIZATION_CODE}' is not allowed for this credential provider. \
         Allowed: [{}]",
        allowed.join(", ")
    )
}

/// A consent session of the provider `arn`, waiting to be bound. Answers its `sessionUri`.
async fn waiting_session(broker: &Broker, case: &str, arn: &str) -> String {
    let started = broker
        .start_session(&json!({
            "credentialProviderArn": arn,
            "sessionBindingUrl": BINDING_URL,
            "scopes": ["openid"],
        }))
        .await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: starting a consent session must answer 200, got {started:?}"
    );
    assert_eq!(
        started.text("sessionStatus"),
        "IN_PROGRESS",
        "case {case:?}: a session waiting for consent must report IN_PROGRESS, got {started:?}"
    );
    started.text("sessionUri")
}

/// Assert that `refused` is the modelled refusal of a consent grant the provider's list does
/// not carry, naming the grants `allowed` instead.
fn assert_grant_refusal(case: &str, refused: &Answer, allowed: &[&str]) {
    assert_eq!(
        refused.status, 400,
        "case {case:?}: a binding whose provider no longer allows the consent grant must be \
         refused with 400, got {refused:?}"
    );
    assert_eq!(
        refused.error_code(),
        "ValidationException",
        "case {case:?}: the refusal must be a ValidationException, got {refused:?}"
    );
    assert_eq!(
        refused.text("reason"),
        GRANT_TYPE_NOT_ALLOWED,
        "case {case:?}: the refusal must state why, got {refused:?}"
    );
    assert_eq!(
        refused.text("message"),
        grant_type_not_allowed_message(allowed),
        "case {case:?}: the refusal must name the refused grant and the allowed ones, got \
         {refused:?}"
    );
    assert!(
        !refused.has("sessionUri"),
        "case {case:?}: a refusal binds no session, got {refused:?}"
    );
}

/// Assert that the session `session_uri` is still waiting to be bound and that the broker
/// holds no token for it — "the request was rejected before any change was made".
fn assert_nothing_was_bound(broker: &Broker, case: &str, session_uri: &str) {
    let store = broker.state();
    let store = store.lock();
    let session = store
        .session(session_uri)
        .unwrap_or_else(|| panic!("case {case:?}: no session stored at {session_uri:?}"));
    assert_eq!(
        session.state.as_str(),
        "IN_PROGRESS",
        "case {case:?}: a refused binding must leave the session waiting to be bound"
    );
    assert!(
        session.access_token.is_none(),
        "case {case:?}: a refused binding must hold no token on the session"
    );
    assert_eq!(
        store.cached_token_count(),
        0,
        "case {case:?}: a refused binding must hold no token at all"
    );
}

/// RULE: `CompleteOAuthSessionBinding` is refused when the provider the session names does not
/// allow the consent grant at the instant the binding arrives — whichever of the modelled
/// grants its list carries instead — and nothing about the session is changed.
#[tokio::test]
async fn a_binding_reads_the_grant_list_the_provider_carries_now() {
    // Rows: the grants the provider allows when the binding arrives, from `GrantType`'s own
    // value list (`smithy_query(query="shape", shape="GrantType")`), minus the consent grant.
    let rows: &[(&str, &[&str])] = &[
        ("only the workload's own grant", &[CLIENT_CREDENTIALS]),
        (
            "only the two spellings of delegation",
            &[TOKEN_EXCHANGE, JWT_AUTHORIZATION_GRANT],
        ),
        (
            "every modelled grant but the consent one",
            &[CLIENT_CREDENTIALS, TOKEN_EXCHANGE, JWT_AUTHORIZATION_GRANT],
        ),
    ];

    for (case, allowed) in rows {
        let broker = Broker::new().await;
        let arn = consent_provider();
        let session_uri = waiting_session(&broker, case, &arn).await;

        // The owning plane's record now allows other grants than it did when the flow started,
        // which is the state an update of `allowedGrantTypes` leaves it in.
        broker.hold_oauth_provider(arn.clone(), allowed, None);

        let refused = broker.complete_binding(&session_uri).await;
        assert_grant_refusal(case, &refused, allowed);
        assert_nothing_was_bound(&broker, case, &session_uri);

        // Nothing was spent either: once the record allows the consent grant again, that same
        // session binds and the token it obtained is retrievable.
        broker.hold_oauth_provider(arn.clone(), &[AUTHORIZATION_CODE], None);
        let bound = broker.complete_binding(&session_uri).await;
        assert_eq!(
            bound.status, 200,
            "case {case:?}: a provider that allows the consent grant must bind the session, \
             got {bound:?}"
        );
        assert_eq!(
            bound.text("sessionUri"),
            session_uri,
            "case {case:?}: the binding must echo the stored handle, got {bound:?}"
        );
        let vended = broker
            .get_token(&json!({
                "credentialProviderArn": &arn,
                "grantType": AUTHORIZATION_CODE,
                "sessionUri": &session_uri,
            }))
            .await;
        assert_eq!(
            vended.status, 200,
            "case {case:?}: the bound session must vend its token, got {vended:?}"
        );
        assert!(
            !vended.text("accessToken").is_empty(),
            "case {case:?}: the bound session must carry an access token, got {vended:?}"
        );
    }
}

/// RULE, through the front door that mutates the list: a provider whose `allowedGrantTypes`
/// an update replaced is served under the list it carries NOW, so a consent session started
/// while the consent grant was allowed cannot be bound once it is not, and can be bound again
/// once it is.
#[tokio::test]
async fn an_update_that_withdraws_the_consent_grant_stops_the_binding() {
    let broker = Broker::new().await;
    let case = "a provider whose grant list an update replaced";
    let pool_id = ready_pool(&broker, case, "grant-list-pool").await;
    let provider = ready_provider(
        &broker,
        case,
        &pool_id,
        "consenting",
        &oauth_configuration(&[AUTHORIZATION_CODE, CLIENT_CREDENTIALS]),
    )
    .await;
    let arn = provider.text("credentialProviderArn");

    // Consent is asked for while the provider still allows the grant it grants.
    let session_uri = waiting_session(&broker, case, &arn).await;

    // The owner withdraws the consent grant before the end user's browser comes back.
    update_grants(&broker, case, &pool_id, &arn, &[CLIENT_CREDENTIALS]).await;
    let refused = broker.complete_binding(&session_uri).await;
    assert_grant_refusal(case, &refused, &[CLIENT_CREDENTIALS]);
    assert_nothing_was_bound(&broker, case, &session_uri);

    // And allows it again, which is what lets the waiting session be bound after all.
    update_grants(
        &broker,
        case,
        &pool_id,
        &arn,
        &[AUTHORIZATION_CODE, CLIENT_CREDENTIALS],
    )
    .await;
    let bound = broker.complete_binding(&session_uri).await;
    assert_eq!(
        bound.status, 200,
        "case {case:?}: a provider that allows the consent grant again must bind the waiting \
         session, got {bound:?}"
    );
    let vended = broker
        .get_token(&json!({
            "credentialProviderArn": &arn,
            "grantType": AUTHORIZATION_CODE,
            "sessionUri": &session_uri,
        }))
        .await;
    assert_eq!(
        vended.status, 200,
        "case {case:?}: the bound session must vend its token, got {vended:?}"
    );
    assert!(
        !vended.text("accessToken").is_empty(),
        "case {case:?}: the bound session must carry an access token, got {vended:?}"
    );
}

/// The OAuth configuration a provider of this suite is created and updated with: the grants
/// `grant_types` names, and the client the broker authenticates to the vendor as. A list
/// carrying the consent grant carries the return URLs that flow comes back to as well, which
/// the owning plane requires of such a provider.
fn oauth_configuration(grant_types: &[&str]) -> serde_json::Value {
    let mut oauth = json!({
        "allowedGrantTypes": grant_types,
        "vendorConfigurationInput": {
            "githubConfiguration": {
                "clientAuthenticationConfiguration": {
                    "clientId": "grant-list-app-client",
                    "clientSecret": {"clientSecret": "gh-secret-value"},
                }
            }
        },
    });
    if grant_types.contains(&AUTHORIZATION_CODE) {
        oauth["allowedSessionBindingUrls"] = json!([BINDING_URL]);
    }
    json!({ "oauthConfiguration": oauth })
}

/// Replace the grants the provider `provider_arn` allows through the control plane's own
/// `UpdateCredentialProvider`, and wait until the plane that owns it reports the updated
/// record settled — which is when the data plane resolves it again.
async fn update_grants(
    broker: &Broker,
    case: &str,
    pool_id: &str,
    provider_arn: &str,
    grant_types: &[&str],
) {
    let updated = broker
        .control(
            UPDATE_PROVIDER_ROUTE,
            &json!({
                "credentialProviderPoolIdentifier": pool_id,
                "credentialProviderIdentifier": provider_arn,
                "providerConfigurationInput": oauth_configuration(grant_types),
            }),
        )
        .await;
    assert_eq!(
        updated.status, 202,
        "case {case:?}: the update must be accepted, got {updated:?}"
    );
    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let read = broker
            .control(
                GET_PROVIDER_ROUTE,
                &json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "credentialProviderIdentifier": provider_arn,
                }),
            )
            .await;
        let settled = read.text("status") == STATUS_READY;
        let carries = read
            .at("providerConfiguration/oauthConfiguration/allowedGrantTypes")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|grants| grants.len() == grant_types.len());
        if settled && carries {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the updated provider must settle to {STATUS_READY} with the grants \
             {grant_types:?}, last read {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
