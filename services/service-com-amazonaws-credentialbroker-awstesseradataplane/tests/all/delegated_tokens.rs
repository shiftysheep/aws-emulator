// SPDX-License-Identifier: CC0-1.0

//! The DELEGATED grants of `GetOAuthToken`, end to end: the grants that obtain a token on
//! behalf of somebody else rather than for the workload itself.
//!
//! The rule under test, over a table of inputs rather than one case: a grant that acts on
//! behalf of an end user — `TOKEN_EXCHANGE`, which "returns a token that preserves the identity
//! of the caller the workload is acting for", and `JWT_AUTHORIZATION_GRANT`, the same
//! on-behalf-of delegation in the spelling the one vendor that accepts it uses — exchanges the
//! user token the named provider's completed consent flow holds, so
//!
//! * the token it mints carries, as its subject, the identity that stored user token
//!   represents, while `CLIENT_CREDENTIALS` is the grant whose token represents the workload;
//! * a provider holding no such token cannot serve it at all: the modelled
//!   `AccessDeniedException` with `SUBJECT_TOKEN_MISSING`, whether no consent flow was ever
//!   started, one is still waiting for consent, one completed for ANOTHER provider, or the
//!   token one left behind has expired;
//! * a token held for one identity is never handed to a request for another.

use std::time::SystemTime;

use serde_json::{json, Value};

use super::consent_flow::{
    consent_provider, delegating_provider, workload_provider, Answer, Broker, AUTHORIZATION_CODE,
    CLIENT_CREDENTIALS, JWT_AUTHORIZATION_GRANT, TOKEN_EXCHANGE,
};

/// Both grants the model declares for on-behalf-of delegation
/// (`smithy_query(query="shape",shape="GrantType")`): RFC 8693 token exchange and the RFC 7523
/// JWT bearer grant Entra uses for it. The rule holds for each of them.
const DELEGATED_GRANTS: [&str; 2] = [TOKEN_EXCHANGE, JWT_AUTHORIZATION_GRANT];

/// The `reason` the model declares for a delegated grant with nothing to exchange.
const SUBJECT_TOKEN_MISSING: &str = "SUBJECT_TOKEN_MISSING";

/// The subject the token in `answered` names, read out of its own claim set.
fn subject_of(answered: &Answer) -> String {
    let token = answered.text("accessToken");
    let segments: Vec<&str> = token.split('.').collect();
    assert_eq!(
        segments.len(),
        3,
        "the token must be a compact JOSE value, got {token:?}"
    );
    let decoded = service_common::jwt::decode_base64url(segments[1])
        .expect("the claim set segment must be base64url");
    let claims: Value =
        serde_json::from_slice(&decoded).expect("the claim set segment must be JSON");
    claims
        .get("sub")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Complete a consent flow on `provider` for `scopes`, and report the `sessionUri` the broker
/// now holds a user token under — the subject token a delegated grant exchanges.
async fn consent_completed_for(broker: &Broker, provider: &str, scopes: &[&str]) -> String {
    let started = broker
        .start_session(&json!({
            "credentialProviderArn": provider,
            "sessionBindingUrl": "https://example.com/cb",
            "scopes": scopes,
        }))
        .await;
    assert_eq!(
        started.status, 200,
        "the set-up start for {provider:?} must answer 200, got {started:?}"
    );
    let session_uri = started.text("sessionUri");
    assert!(
        !session_uri.is_empty(),
        "the set-up start for {provider:?} must report a session, got {started:?}"
    );
    let bound = broker.complete_binding(&session_uri).await;
    assert_eq!(
        bound.status, 200,
        "the set-up binding for {provider:?} must answer 200, got {bound:?}"
    );
    session_uri
}

/// RULE: a delegated grant mints a token for the identity the provider's stored user token
/// represents, while the workload's own grant mints one for the workload — so the two differ in
/// whom they represent and not only in the grant they name.
#[tokio::test]
async fn a_delegated_grant_preserves_the_identity_the_stored_user_token_represents() {
    let broker = Broker::new().await;
    let provider = delegating_provider();
    let session_uri = consent_completed_for(&broker, &provider, &["openid", "profile"]).await;

    // Whom the stored user token itself represents, as the consent grant reports it.
    let consented = broker
        .get_token(&json!({
            "credentialProviderArn": provider,
            "grantType": AUTHORIZATION_CODE,
            "sessionUri": session_uri,
        }))
        .await;
    assert_eq!(
        consented.status, 200,
        "the consent grant must vend the stored user token, got {consented:?}"
    );
    let stored_subject = subject_of(&consented);
    assert_eq!(
        stored_subject, session_uri,
        "the stored user token must represent the end user who consented, got \
         {stored_subject:?}"
    );

    // The workload's own grant, on the SAME provider: its token represents the workload.
    let workload = broker
        .get_token(&json!({
            "credentialProviderArn": provider,
            "grantType": CLIENT_CREDENTIALS,
        }))
        .await;
    assert_eq!(
        workload.status, 200,
        "the workload grant must answer 200, got {workload:?}"
    );
    assert_eq!(
        subject_of(&workload),
        provider,
        "the workload grant's token must represent the workload, got {workload:?}"
    );

    for grant in DELEGATED_GRANTS {
        let request = json!({
            "credentialProviderArn": provider,
            "grantType": grant,
        });
        let delegated = broker.get_token(&request).await;
        assert_eq!(
            delegated.status, 200,
            "case {grant:?}: a delegated grant with a stored user token must answer 200, got \
             {delegated:?}"
        );
        assert_eq!(
            subject_of(&delegated),
            stored_subject,
            "case {grant:?}: the exchanged token must preserve the identity the stored user \
             token represents, got {delegated:?}"
        );
        assert_ne!(
            delegated.text("accessToken"),
            workload.text("accessToken"),
            "case {grant:?}: a delegated token must not be the workload's own token, got \
             {delegated:?}"
        );
        assert!(
            !delegated.has("sessionStatus"),
            "case {grant:?}: a request naming no consent session has no session status to \
             report, got {delegated:?}"
        );

        // The held token is returned to the next call, and a forced exchange obtains another
        // token for that same identity.
        let again = broker.get_token(&request).await;
        assert_eq!(
            again.text("accessToken"),
            delegated.text("accessToken"),
            "case {grant:?}: the exchanged token must itself be held, got {again:?}"
        );
        let mut forced = request.clone();
        forced
            .as_object_mut()
            .expect("the request body is a JSON object")
            .insert("forceAuthentication".to_string(), json!(true));
        let fresh = broker.get_token(&forced).await;
        assert_ne!(
            fresh.text("accessToken"),
            delegated.text("accessToken"),
            "case {grant:?}: a forced exchange must obtain a new token, got {fresh:?}"
        );
        assert_eq!(
            subject_of(&fresh),
            stored_subject,
            "case {grant:?}: a forced exchange must still preserve the stored identity, got \
             {fresh:?}"
        );
    }
}

/// RULE: a delegated grant on a provider holding no user token to exchange is refused with the
/// modelled `AccessDeniedException` and `SUBJECT_TOKEN_MISSING`, and holds no token — whatever
/// leaves the provider without one.
#[tokio::test]
async fn a_delegated_grant_with_no_stored_user_token_is_refused() {
    /// What a case does before the delegated call, each a state that is NOT a stored user
    /// token of the provider the call names.
    #[derive(Clone, Copy)]
    enum SetUp {
        /// No consent flow of any provider.
        Nothing,
        /// A consent flow of this provider that is still waiting for the end user.
        ConsentWaiting,
        /// A consent flow completed for ANOTHER provider.
        ConsentElsewhere,
        /// A consent flow of this provider whose user token has expired.
        ConsentExpired,
    }

    let cases: &[(&str, SetUp)] = &[
        ("no consent flow at all", SetUp::Nothing),
        ("a consent flow still waiting for consent", SetUp::ConsentWaiting),
        (
            "a consent flow completed for another provider",
            SetUp::ConsentElsewhere,
        ),
        ("a stored user token past its expiry", SetUp::ConsentExpired),
    ];

    for (name, set_up) in cases {
        for grant in DELEGATED_GRANTS {
            let broker = Broker::new().await;
            let provider = delegating_provider();
            match set_up {
                SetUp::Nothing => {}
                SetUp::ConsentWaiting => {
                    let started = broker
                        .start_session(&json!({
                            "credentialProviderArn": provider,
                            "sessionBindingUrl": "https://example.com/cb",
                        }))
                        .await;
                    assert_eq!(
                        started.text("sessionStatus"),
                        "IN_PROGRESS",
                        "case {name:?}/{grant:?}: the set-up session must be waiting, got \
                         {started:?}"
                    );
                }
                SetUp::ConsentElsewhere => {
                    consent_completed_for(&broker, &consent_provider(), &["openid"]).await;
                }
                SetUp::ConsentExpired => {
                    let session_uri =
                        consent_completed_for(&broker, &provider, &["openid"]).await;
                    // The clock has carried the stored user token past its own expiry: the
                    // session still holds it, and it is no longer a token to exchange.
                    let store = broker.state();
                    let mut store = store.lock();
                    let session = store
                        .session_mut(&session_uri)
                        .expect("the completed session is held");
                    session.expires_at = Some(SystemTime::now() - std::time::Duration::from_secs(1));
                }
            }
            let held_before = broker.state().lock().cached_token_count();

            let refused = broker
                .get_token(&json!({
                    "credentialProviderArn": provider,
                    "grantType": grant,
                }))
                .await;
            assert_eq!(
                refused.status, 403,
                "case {name:?}/{grant:?}: a delegated grant with nothing to exchange must be \
                 refused with 403, got {refused:?}"
            );
            assert_eq!(
                refused.error_code(),
                "AccessDeniedException",
                "case {name:?}/{grant:?}: the refusal must be an AccessDeniedException, got \
                 {refused:?}"
            );
            assert_eq!(
                refused.text("reason"),
                SUBJECT_TOKEN_MISSING,
                "case {name:?}/{grant:?}: the refusal must state why, got {refused:?}"
            );
            assert_eq!(
                refused.text("message"),
                format!(
                    "No stored user token is available to exchange for credential provider \
                     {provider}. The end user must complete the consent flow for this provider \
                     before a token can be issued on their behalf."
                ),
                "case {name:?}/{grant:?}: the refusal must name the provider consent is owed \
                 for, got {refused:?}"
            );
            assert!(
                !refused.has("accessToken"),
                "case {name:?}/{grant:?}: a refusal carries no token, got {refused:?}"
            );
            assert_eq!(
                broker.state().lock().cached_token_count(),
                held_before,
                "case {name:?}/{grant:?}: a refused request must hold no token"
            );
        }
    }
}

/// RULE: a delegated grant the provider does not allow is refused BEFORE anything is looked up
/// for it — the grant list is the provider's own, so a provider that allows no delegation
/// refuses it as a grant rather than as a missing user token.
#[tokio::test]
async fn a_delegated_grant_the_provider_disallows_is_refused_as_a_grant() {
    let broker = Broker::new().await;
    // `workload_provider` allows TOKEN_EXCHANGE but not the JWT grant, and `consent_provider`
    // allows neither — so the rows span a provider allowing one delegated grant and none.
    let cases: &[(&str, String, &str)] = &[
        (
            "the JWT grant on a provider that allows only token exchange",
            workload_provider(),
            JWT_AUTHORIZATION_GRANT,
        ),
        (
            "token exchange on a provider that allows no delegation",
            consent_provider(),
            TOKEN_EXCHANGE,
        ),
        (
            "the JWT grant on a provider that allows no delegation",
            consent_provider(),
            JWT_AUTHORIZATION_GRANT,
        ),
    ];

    for (name, provider, grant) in cases {
        let refused = broker
            .get_token(&json!({
                "credentialProviderArn": provider,
                "grantType": grant,
            }))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {name:?}: a grant the provider does not allow must be refused with 400, got \
             {refused:?}"
        );
        assert_eq!(
            refused.text("reason"),
            "GRANT_TYPE_NOT_ALLOWED",
            "case {name:?}: the refusal must state why, got {refused:?}"
        );
    }
}

/// RULE: a token held for one identity is never handed to a request for another — once the
/// provider's stored user token is a different end user's, the exchange is made again rather
/// than answered from what is held.
#[tokio::test]
async fn a_held_delegated_token_is_not_handed_to_another_identity() {
    let broker = Broker::new().await;
    let provider = delegating_provider();
    let request = json!({
        "credentialProviderArn": provider,
        "grantType": TOKEN_EXCHANGE,
    });

    let first_user = consent_completed_for(&broker, &provider, &["openid"]).await;
    let for_first = broker.get_token(&request).await;
    assert_eq!(
        for_first.status, 200,
        "the first exchange must answer 200, got {for_first:?}"
    );
    assert_eq!(
        subject_of(&for_first),
        first_user,
        "the first exchange must represent the user who consented, got {for_first:?}"
    );

    // That user's token is carried past its expiry, and ANOTHER user completes consent — for
    // other scopes, so the start is not served from what the first consent left held.
    {
        let store = broker.state();
        let mut store = store.lock();
        let session = store
            .session_mut(&first_user)
            .expect("the first session is held");
        session.expires_at = Some(SystemTime::now() - std::time::Duration::from_secs(1));
    }
    let second_user = consent_completed_for(&broker, &provider, &["profile"]).await;
    assert_ne!(
        second_user, first_user,
        "the fixture must complete a SECOND consent session, got {second_user:?}"
    );

    let for_second = broker.get_token(&request).await;
    assert_eq!(
        for_second.status, 200,
        "the second exchange must answer 200, got {for_second:?}"
    );
    assert_eq!(
        subject_of(&for_second),
        second_user,
        "the exchange must represent the user the broker now holds a token for, got \
         {for_second:?}"
    );
    assert_ne!(
        for_second.text("accessToken"),
        for_first.text("accessToken"),
        "the token held for one identity must not be handed to a request for another, got \
         {for_second:?}"
    );
}
