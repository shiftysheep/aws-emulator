// SPDX-License-Identifier: CC0-1.0

//! WHOM a token the broker obtained belongs to, driven over TWO end users of one credential
//! provider.
//!
//! `CompleteOAuthSessionBinding` obtains a token "over a session carrying the same end-user
//! identity that started the flow", so the token it obtains represents the end user whose
//! consent granted it — and a consent session is the only thing this API names an end user by.
//! The rule under test, over a table of what a consent session can be started for:
//!
//! * a token one end user's consent granted answers only a request naming THAT session, so a
//!   second end user's `StartOAuthSession` for the same provider and the same scopes begins a
//!   consent session of its own, carries no token, and ends up with a token of its own;
//! * the first end user's session keeps the token its own consent granted;
//! * nothing is held for either token under what it was obtained for, since a request that
//!   names no session names no end user to hand a token to.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_credentialbroker_awstesseradataplane::state::TokenCacheKey;

use super::consent_flow::{
    consent_provider, restricted_provider, Broker, ALLOWED_BINDING_URL, AUTHORIZATION_CODE,
};

/// One shape of what two end users ask the same provider for. The rule generalises over what a
/// consent session is started for and over the provider it is started on, so that is what the
/// rows vary; the two end users of a row are told apart by nothing but their own sessions.
struct Case {
    name: &'static str,
    provider: String,
    binding_url: &'static str,
    scopes: Vec<String>,
    audiences: Vec<String>,
    resources: Vec<String>,
}

impl Case {
    /// The `StartOAuthSession` request BOTH end users of this case send — identical, since the
    /// modelled request carries nothing that names the end user it is sent for.
    fn start_request(&self) -> Value {
        let mut request = json!({
            "credentialProviderArn": self.provider,
            "sessionBindingUrl": self.binding_url,
        });
        let body = request
            .as_object_mut()
            .expect("the request body is a JSON object");
        for (member, values) in [
            ("scopes", &self.scopes),
            ("audiences", &self.audiences),
            ("resources", &self.resources),
        ] {
            // An empty list is not what "omit unless the authorization server requires them"
            // means, and `Scopes` is `len 1..20`, so a case asking for none sends none.
            if !values.is_empty() {
                body.insert(member.to_string(), json!(values));
            }
        }
        request
    }

    /// The `GetOAuthToken` request naming one end user's own consent session.
    fn token_request(&self, session_uri: &str) -> Value {
        json!({
            "credentialProviderArn": self.provider,
            "grantType": AUTHORIZATION_CODE,
            "sessionUri": session_uri,
        })
    }

    /// The entry a token obtained for this case would be held under were it held for anyone but
    /// the session that granted it — the key a request naming no session reads.
    fn obtained_for(&self) -> TokenCacheKey {
        TokenCacheKey::new(
            &self.provider,
            AUTHORIZATION_CODE,
            &self.scopes,
            &self.audiences,
            &self.resources,
        )
    }
}

/// `values` as the owned list a request and a cache key carry.
fn list(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

/// The rows span what a consent session is started for — nothing in particular, one scope,
/// several scopes, and scopes with audiences and resource indicators — and the provider it is
/// started on, including one that admits a single session-binding URL.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "nothing in particular",
            provider: consent_provider(),
            binding_url: "https://example.com/cb",
            scopes: Vec::new(),
            audiences: Vec::new(),
            resources: Vec::new(),
        },
        Case {
            name: "one scope",
            provider: consent_provider(),
            binding_url: "https://example.com/cb",
            scopes: list(&["openid"]),
            audiences: Vec::new(),
            resources: Vec::new(),
        },
        Case {
            name: "several scopes",
            provider: consent_provider(),
            binding_url: "https://example.com/cb",
            scopes: list(&["openid", "profile"]),
            audiences: Vec::new(),
            resources: Vec::new(),
        },
        Case {
            name: "scopes, audiences and resources",
            provider: consent_provider(),
            binding_url: "https://example.com/cb",
            scopes: list(&["openid", "profile", "offline_access"]),
            audiences: list(&["https://api.example.com"]),
            resources: list(&["https://api.example.com/orders"]),
        },
        Case {
            name: "a provider that admits one session-binding URL",
            provider: restricted_provider(),
            binding_url: ALLOWED_BINDING_URL,
            scopes: list(&["openid"]),
            audiences: Vec::new(),
            resources: Vec::new(),
        },
    ]
}

/// RULE: a token an end user's consent granted represents that end user, whom only their own
/// consent session names, so it answers a request naming that session and no other — a second
/// end user asking the same provider for the same scopes is prompted for consent of their own
/// and ends up with a token of their own.
#[tokio::test]
async fn one_consent_token_is_never_handed_to_another_end_user() {
    let broker = Broker::new().await;

    for case in cases() {
        let name = case.name;
        let start_request = case.start_request();
        let sessions_before = broker.state().lock().session_count();

        // The FIRST end user completes consent, so the broker holds a token obtained for them.
        let first_start = broker.start_session(&start_request).await;
        assert_eq!(
            first_start.status, 200,
            "case {name:?}: the first start must answer 200, got {first_start:?}"
        );
        let first_session = first_start.text("sessionUri");
        assert_eq!(
            broker.complete_binding(&first_session).await.status,
            200,
            "case {name:?}: binding the first end user's session must answer 200"
        );
        let first_held = broker.get_token(&case.token_request(&first_session)).await;
        let first_token = first_held.text("accessToken");
        assert!(
            !first_token.is_empty(),
            "case {name:?}: the first end user's session must vend a token, got {first_held:?}"
        );

        // The SECOND end user sends the very same request, which names them in no way: it must
        // begin a consent session of its own rather than be answered with the first user's
        // token.
        let second_start = broker.start_session(&start_request).await;
        assert_eq!(
            second_start.status, 200,
            "case {name:?}: the second start must answer 200, got {second_start:?}"
        );
        assert!(
            !second_start.has("accessToken") && !second_start.has("expiresAt"),
            "case {name:?}: a start must carry no token another end user's consent granted, \
             got {second_start:?}"
        );
        assert_eq!(
            second_start.text("sessionStatus"),
            "IN_PROGRESS",
            "case {name:?}: the second end user must be asked for consent, got {second_start:?}"
        );
        let second_session = second_start.text("sessionUri");
        assert!(
            !second_session.is_empty() && second_session != first_session,
            "case {name:?}: the second end user must get a session of their own, got \
             {second_start:?}"
        );
        assert!(
            second_start.has("authorizationUrl"),
            "case {name:?}: the second end user must be given a consent URL, got \
             {second_start:?}"
        );
        assert_eq!(
            broker.state().lock().session_count(),
            sessions_before + 2,
            "case {name:?}: both end users' sessions must be recorded"
        );

        // Each end user's token is the one their OWN consent granted.
        assert_eq!(
            broker.complete_binding(&second_session).await.status,
            200,
            "case {name:?}: binding the second end user's session must answer 200"
        );
        let second_held = broker.get_token(&case.token_request(&second_session)).await;
        let second_token = second_held.text("accessToken");
        assert!(
            !second_token.is_empty(),
            "case {name:?}: the second end user's session must vend a token, got {second_held:?}"
        );
        assert_ne!(
            second_token, first_token,
            "case {name:?}: two consents of one provider must not resolve to one token, got \
             {second_held:?}"
        );
        let first_again = broker.get_token(&case.token_request(&first_session)).await;
        assert_eq!(
            first_again.text("accessToken"),
            first_token,
            "case {name:?}: the first end user's session must keep its own token, got \
             {first_again:?}"
        );

        // And neither token is held under what it was obtained for, which is the entry a
        // request naming no session would read.
        let key = case.obtained_for();
        let now = SystemTime::now();
        let store = broker.state();
        let store = store.lock();
        for session in [&first_session, &second_session] {
            assert!(
                store.cached_token(&key, now, session).is_none(),
                "case {name:?}: a token an end user's consent granted is held on their session \
                 alone, but one is held under {key:?} for {session:?}"
            );
        }
    }
}
