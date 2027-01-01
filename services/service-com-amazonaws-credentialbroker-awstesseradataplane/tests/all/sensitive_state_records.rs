// SPDX-License-Identifier: CC0-1.0

//! What a RECORD of this plane's own state carries, end to end: a value the model marks
//! `@sensitive` reaches the store only through a request, so this suite drives the whole path —
//! `StartOAuthSession` stores what the request carried, `CompleteOAuthSessionBinding` obtains
//! the token the session then holds — and then formats the records a log or a trace would.
//!
//! The rule under test, over a table of requests: a record of this store reports THAT it holds
//! a value the model marks `@sensitive` and never the value itself, so neither a single
//! session nor the whole store renders the state the caller round-trips through the consent
//! flow, the custom parameters it carries for the authorization server, or the token the
//! binding obtained — while every value the model marks otherwise stays readable.

use serde_json::{json, Value};

use service_com_amazonaws_credentialbroker_awstesseradataplane::state::REDACTED;

use super::consent_flow::{consent_provider, Broker, AUTHORIZATION_CODE};

/// The session-binding URL these requests name; [`consent_provider`] constrains none.
const BINDING_URL: &str = "https://handler.example.com/oauth/return";

/// One request's sensitive payload: the `customState` it carries and the custom parameters it
/// asks the authorization server for.
struct Carried {
    name: &'static str,
    /// The scope this case asks for. Each case asks for its OWN, so no case is served the
    /// token a previous one left in the cache instead of a session of its own.
    scope: &'static str,
    custom_state: Option<&'static str>,
    custom_parameters: &'static [(&'static str, &'static str)],
}

impl Carried {
    /// The `StartOAuthSession` body this case sends.
    fn request(&self) -> Value {
        let mut request = json!({
            "credentialProviderArn": consent_provider(),
            "sessionBindingUrl": BINDING_URL,
            "scopes": [self.scope],
        });
        let object = request
            .as_object_mut()
            .expect("the request body is a JSON object");
        if let Some(custom_state) = self.custom_state {
            object.insert("customState".to_string(), Value::from(custom_state));
        }
        if !self.custom_parameters.is_empty() {
            let parameters: serde_json::Map<String, Value> = self
                .custom_parameters
                .iter()
                .map(|(key, value)| ((*key).to_string(), Value::from(*value)))
                .collect();
            object.insert("customParameters".to_string(), Value::Object(parameters));
        }
        request
    }

    /// Every value this case expects a record to keep OUT: the state and each parameter value.
    fn secrets(&self) -> Vec<&'static str> {
        self.custom_state
            .into_iter()
            .chain(self.custom_parameters.iter().map(|(_, value)| *value))
            .collect()
    }
}

/// RULE: no record of a stored consent session — the session on its own or the whole store —
/// carries a value the model marks `@sensitive`, whatever the request carried.
#[tokio::test]
async fn no_record_of_a_stored_session_carries_a_sensitive_value() {
    let broker = Broker::new().await;
    // Rows span what a consent request can carry: nothing sensitive at all, the state alone,
    // the parameters alone, both together, and a long state value.
    let rows: &[Carried] = &[
        Carried {
            name: "neither state nor parameters",
            scope: "scope.plain",
            custom_state: None,
            custom_parameters: &[],
        },
        Carried {
            name: "custom state alone",
            scope: "scope.state",
            custom_state: Some("tie-me-to-request-42"),
            custom_parameters: &[],
        },
        Carried {
            name: "custom parameters alone",
            scope: "scope.parameters",
            custom_state: None,
            custom_parameters: &[("vendorFlow", "parameter-value-beta")],
        },
        Carried {
            name: "state and several parameters",
            scope: "scope.both",
            custom_state: Some("state-value-alpha"),
            custom_parameters: &[
                ("vendorFlow", "parameter-value-gamma"),
                ("tenant.hint", "parameter-value-delta"),
            ],
        },
        Carried {
            name: "a long custom state",
            scope: "scope.long",
            custom_state: Some(
                "state-value-epsilon-state-value-epsilon-state-value-epsilon-state-value-epsilon",
            ),
            custom_parameters: &[],
        },
    ];

    for case in rows {
        let name = case.name;
        let started = broker.start_session(&case.request()).await;
        assert_eq!(
            started.status, 200,
            "case {name:?}: StartOAuthSession must answer 200, got {started:?}"
        );
        let session_uri = started.text("sessionUri");
        assert!(
            !session_uri.is_empty(),
            "case {name:?}: the start must report the session it stored, got {started:?}"
        );

        // Bind it, so the session also holds the token the binding obtained — the other
        // `@sensitive` value one record carries.
        let bound = broker.complete_binding(&session_uri).await;
        assert_eq!(
            bound.status, 200,
            "case {name:?}: CompleteOAuthSessionBinding must answer 200, got {bound:?}"
        );
        let vended = broker
            .get_token(&json!({
                "credentialProviderArn": consent_provider(),
                "grantType": AUTHORIZATION_CODE,
                "sessionUri": session_uri,
            }))
            .await;
        let access_token = vended.text("accessToken");
        assert!(
            !access_token.is_empty(),
            "case {name:?}: a bound session must vend a token, got {vended:?}"
        );

        // What a log or a trace would carry: the session's own record, and the record of the
        // store that holds every caller's session.
        let (session_record, store_record, parameter_keys) = {
            let store = broker.state();
            let held = store.lock();
            let session = held
                .session(&session_uri)
                .unwrap_or_else(|| panic!("case {name:?}: the session must be stored"));
            let keys: Vec<String> = session.custom_parameters.keys().cloned().collect();
            (format!("{session:?}"), format!("{:?}", *held), keys)
        };

        for secret in case
            .secrets()
            .into_iter()
            .map(str::to_string)
            .chain(std::iter::once(access_token.clone()))
        {
            for (record, rendered) in [
                ("the session", &session_record),
                ("the whole store", &store_record),
            ] {
                assert!(
                    !rendered.contains(secret.as_str()),
                    "case {name:?} record={record:?}: a record must not carry the sensitive \
                     value {secret:?}, got {rendered:?}"
                );
            }
        }

        // The record still says WHICH session it is, which provider it belongs to, which
        // parameters it carries and that it holds a token — only the values the model marks
        // `@sensitive` are dropped.
        for kept in [session_uri.as_str(), BINDING_URL, case.scope]
            .into_iter()
            .map(str::to_string)
            .chain(parameter_keys)
        {
            assert!(
                session_record.contains(kept.as_str()),
                "case {name:?}: a record keeps {kept:?}, got {session_record:?}"
            );
        }
        assert!(
            session_record.contains(&format!("access_token: Some(\"{REDACTED}\")")),
            "case {name:?}: a record states that the session holds a token, got \
             {session_record:?}"
        );
        let expected_state = if case.custom_state.is_some() {
            format!("custom_state: Some(\"{REDACTED}\")")
        } else {
            "custom_state: None".to_string()
        };
        assert!(
            session_record.contains(&expected_state),
            "case {name:?}: expected the record to carry {expected_state:?}, got \
             {session_record:?}"
        );
    }
}
