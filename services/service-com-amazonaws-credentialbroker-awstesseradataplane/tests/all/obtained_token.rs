// SPDX-License-Identifier: CC0-1.0

//! The ONE sequence every operation that obtains a token runs, driven through both operations
//! that obtain one.
//!
//! "The broker obtained a token" is one rule — draw the store's sequence, stamp the expiry at
//! the provider's cached lifetime after the call, mint the claims of the grant, and hold the
//! token where the identity it represents says it belongs: on the consent session, for a token
//! an end user's consent granted — and `CompleteOAuthSessionBinding` and `GetOAuthToken` both
//! run it. So for ONE consent session the token the binding obtained and the token a forced
//! token request obtains agree on everything that sequence decides: the same claim set apart
//! from what makes each token its own (`jti`, and the instants the second one was issued at),
//! the same lifetime window, and the same session holding it with nothing held beside it.

use serde_json::{json, Value};
use service_com_amazonaws_credentialbroker_awstesseradataplane::state::MAX_CACHED_TOKEN_LIFETIME;

use super::consent_flow::{
    consent_provider, restricted_provider, Broker, ALLOWED_BINDING_URL, AUTHORIZATION_CODE,
};

/// What the obtained-for value lists of one case look like: the rule generalises over them, so
/// each row is a different shape of them, and over the provider the session is started on.
struct Case {
    name: &'static str,
    provider: String,
    binding_url: &'static str,
    scopes: Option<Vec<&'static str>>,
    audiences: Option<Vec<&'static str>>,
    resources: Option<Vec<&'static str>>,
}

impl Case {
    /// The `StartOAuthSession` request this case starts its consent flow with.
    fn start_request(&self) -> Value {
        let mut request = json!({
            "credentialProviderArn": self.provider,
            "sessionBindingUrl": self.binding_url,
        });
        let body = request
            .as_object_mut()
            .expect("the request body is a JSON object");
        for (member, values) in [
            ("scopes", self.scopes.as_ref()),
            ("audiences", self.audiences.as_ref()),
            ("resources", self.resources.as_ref()),
        ] {
            if let Some(values) = values {
                body.insert(member.to_string(), json!(values));
            }
        }
        request
    }

    /// The `GetOAuthToken` request naming the session this case bound.
    fn token_request(&self, session_uri: &str, forced: bool) -> Value {
        let mut request = json!({
            "credentialProviderArn": self.provider,
            "grantType": AUTHORIZATION_CODE,
            "sessionUri": session_uri,
        });
        if forced {
            request
                .as_object_mut()
                .expect("the request body is a JSON object")
                .insert("forceAuthentication".to_string(), json!(true));
        }
        request
    }
}

/// Each row differs in the value lists a token is obtained for — none of them, one scope, all
/// three lists at once — and in the provider the session is started on, so no two rows are held
/// under one cache entry.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "obtained for nothing in particular",
            provider: consent_provider(),
            binding_url: "https://example.com/cb",
            scopes: None,
            audiences: None,
            resources: None,
        },
        Case {
            name: "obtained for one scope",
            provider: consent_provider(),
            binding_url: "https://example.com/cb",
            scopes: Some(vec!["openid"]),
            audiences: None,
            resources: None,
        },
        Case {
            name: "obtained for scopes, audiences and resources",
            provider: consent_provider(),
            binding_url: "https://example.com/cb",
            scopes: Some(vec!["openid", "profile", "offline_access"]),
            audiences: Some(vec!["https://api.example.com"]),
            resources: Some(vec!["https://api.example.com/orders"]),
        },
        Case {
            // A provider of another configuration: it allows the consent grant alone and
            // constrains the session-binding URLs it accepts.
            name: "obtained on a provider that constrains its binding URLs",
            provider: restricted_provider(),
            binding_url: ALLOWED_BINDING_URL,
            scopes: Some(vec!["openid"]),
            audiences: None,
            resources: None,
        },
    ]
}

/// RULE: both operations that obtain a token obtain it the same way, so for one consent session
/// the token the binding obtained and the token a forced token request obtains carry the same
/// claims apart from what makes each token its own, span the same lifetime, and are held on that
/// session alone.
#[tokio::test]
async fn both_operations_that_obtain_a_token_obtain_it_the_same_way() {
    let broker = Broker::new().await;

    for case in cases() {
        let name = case.name;
        let start_request = case.start_request();
        // Read BEFORE the flow, so the assertion below sees everything the two obtains wrote
        // into the shared cache.
        let entries_before = broker.state().lock().cached_token_count();

        let started = broker.start_session(&start_request).await;
        assert_eq!(
            started.status, 200,
            "case {name:?}: starting the consent session must answer 200, got {started:?}"
        );
        let session_uri = started.text("sessionUri");
        assert!(
            !session_uri.is_empty(),
            "case {name:?}: the started session must carry a handle, got {started:?}"
        );

        // The first operation that obtains a token: the binding, which "obtains the token and
        // holds it for later retrieval".
        let bound = broker.complete_binding(&session_uri).await;
        assert_eq!(
            bound.status, 200,
            "case {name:?}: binding the consent session must answer 200, got {bound:?}"
        );

        let held = broker
            .get_token(&case.token_request(&session_uri, false))
            .await;
        assert_eq!(
            held.status, 200,
            "case {name:?}: the bound session must vend its token, got {held:?}"
        );
        let bound_token = held.text("accessToken");
        let bound_claims = claims(&bound_token, name);

        // The second operation that obtains one: a token request told to bypass what is held.
        let forced = broker
            .get_token(&case.token_request(&session_uri, true))
            .await;
        assert_eq!(
            forced.status, 200,
            "case {name:?}: a forced token request must answer 200, got {forced:?}"
        );
        let forced_token = forced.text("accessToken");
        let forced_claims = claims(&forced_token, name);
        assert_ne!(
            forced_token, bound_token,
            "case {name:?}: the forced request must obtain a token of its own, got {forced:?}"
        );

        // Drawn from the store's own sequence, so the two tokens are told apart by their `jti`
        // and by nothing else about what they were obtained for.
        assert_ne!(
            bound_claims["jti"], forced_claims["jti"],
            "case {name:?}: each obtained token carries its own identifier, got \
             {bound_claims} and {forced_claims}"
        );
        assert_eq!(
            what_it_was_obtained_for(&bound_claims),
            what_it_was_obtained_for(&forced_claims),
            "case {name:?}: both operations must mint the same claims for one session, got \
             {bound_claims} and {forced_claims}"
        );

        // Stamped at the provider's cached lifetime after the call that obtained it, by both.
        for (which, token_claims) in [("binding", &bound_claims), ("forced", &forced_claims)] {
            let issued_at = token_claims["iat"].as_i64().unwrap_or_default();
            let expires_at = token_claims["exp"].as_i64().unwrap_or_default();
            assert_eq!(
                expires_at - issued_at,
                i64::try_from(MAX_CACHED_TOKEN_LIFETIME.as_secs()).unwrap_or(i64::MAX),
                "case {name:?}: the token the {which} obtained must expire a cached lifetime \
                 after it was issued, got {token_claims}"
            );
        }
        assert_eq!(
            forced.expires_at(),
            forced_claims["exp"].as_i64(),
            "case {name:?}: the reported expiry must be the token's own, got {forced:?}"
        );

        // Held on the session and nowhere else: obtaining a token for one end user's consent
        // writes no entry another request could be answered from.
        assert_eq!(
            broker.state().lock().cached_token_count(),
            entries_before,
            "case {name:?}: a token an end user's consent granted is held on its session alone"
        );

        // Held ON the session: the next call naming it is answered with the token last obtained
        // for that session, and with the status of a session whose consent is complete.
        let after = broker
            .get_token(&case.token_request(&session_uri, false))
            .await;
        assert_eq!(
            after.text("accessToken"),
            forced_token,
            "case {name:?}: the session must hold the token last obtained for it, got {after:?}"
        );
        assert_eq!(
            after.text("sessionStatus"),
            "COMPLETED",
            "case {name:?}: a session holding an obtained token is complete, got {after:?}"
        );

        // Held ON the session and in no shared entry: a start call, which names no end user,
        // begins a consent session of its own rather than being answered with this user's
        // token.
        let next = broker.start_session(&start_request).await;
        assert!(
            !next.has("accessToken"),
            "case {name:?}: a start names no end user, so no held token answers it, got {next:?}"
        );
        let next_session = next.text("sessionUri");
        assert!(
            !next_session.is_empty() && next_session != session_uri,
            "case {name:?}: the start must begin a consent session of its own, got {next:?}"
        );
    }
}

/// The claim set of `token`, which is a compact JOSE value whose second segment is the
/// base64url-encoded claims (RFC 7515 §3.1).
fn claims(token: &str, case: &str) -> Value {
    let segments: Vec<&str> = token.split('.').collect();
    assert_eq!(
        segments.len(),
        3,
        "case {case:?}: the token must be a compact JOSE value, got {token:?}"
    );
    let decoded = service_common::jwt::decode_base64url(segments[1])
        .unwrap_or_else(|| panic!("case {case:?}: the claim set must be base64url: {token:?}"));
    serde_json::from_slice(&decoded)
        .unwrap_or_else(|error| panic!("case {case:?}: the claim set must be JSON: {error}"))
}

/// `claims` without what makes one minted token its own — its identifier and the window it was
/// issued for — which is what two tokens obtained for the same thing must agree on.
fn what_it_was_obtained_for(claims: &Value) -> Value {
    let mut compared = claims.clone();
    let object = compared
        .as_object_mut()
        .expect("a claim set is a JSON object");
    for unique in ["jti", "iat", "exp"] {
        object.remove(unique);
    }
    compared
}
