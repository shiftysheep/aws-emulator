// SPDX-License-Identifier: CC0-1.0

//! `GetApiKey`, end to end: the key it reports, where that key comes from, and the fact that
//! reporting it changes nothing.
//!
//! The rules under test, each over a TABLE of inputs rather than one case:
//!
//! * "retrieves the API key held by an API key credential provider. The broker reads the key
//!   from the AWS Secrets Manager secret the provider was configured with and returns it" —
//!   the key reported is the value that secret holds under the provider's own JSON key,
//!   whatever that value is and however the secret is sourced;
//! * the secret is read on EVERY call: a secret its owner has rotated is answered with its new
//!   value, and no key is invented for a secret that holds none;
//! * the operation is `@readonly`: two reads answer the same key and neither records a session
//!   nor holds a token;
//! * a provider that holds no API key has no key to retrieve, which is the modelled
//!   `ResourceNotFoundException` echoing the identifier from the request, worded about the
//!   state the owning plane really holds: a provider of another kind about its kind, and an
//!   API key provider naming no secret about the absent KEY;
//! * a provider whose secret reference leads to no readable key — a secret nothing holds, a
//!   value carrying no string, a value that is no JSON document, a document stating nothing
//!   under the reference's own JSON key — is the modelled `ValidationException` carrying
//!   `INVALID_SECRET_REFERENCE`, never a retryable server error;
//! * a `credentialProviderArn` the plane that OWNS credential providers holds no `READY`
//!   provider under — one never created, one it is still creating, one it has deleted — is
//!   the modelled 404, worded as AWS words it.

use super::consent_flow::{
    consent_provider, long_api_key, long_key_provider, provider_arn, restricted_provider,
    short_key_provider, unseeded_provider, workload_provider, Broker, API_KEY_JSON_KEY,
    SHORT_API_KEY,
};
use service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane as control;

/// The fixed text AWS words a credential provider it holds none of with, which the
/// `credentialProviderArn` from the request follows verbatim. Spelled out here rather than
/// read off the emulator, so the assertion states the expectation instead of restating the
/// code.
const PROVIDER_NOT_FOUND_PREFIX: &str = "Credential provider not found: ";

/// RULE: the key reported is the value the provider's own secret holds — over keys spanning
/// the modelled `ApiKey` length range (1..65536) and the character shapes a key carries, and
/// over both ways a provider's secret is sourced.
#[tokio::test]
async fn the_reported_api_key_is_the_value_the_providers_secret_holds() {
    let broker = Broker::new().await;
    // Rows beyond the fixture's own two, held here so the rule is tested on keys and secret
    // sources the fixture did not fix: the longest key the model admits, keys of other
    // shapes, and a secret the SERVICE manages rather than one the caller owns.
    let extra: Vec<(&str, String, String)> = vec![
        (
            // The longest key a secret's own value can carry: the key goes into the secret as
            // one member of a JSON document, and that DOCUMENT is what has to fit inside
            // `SecretStringType`'s own `@length` maximum of 65536, so the overhead of the
            // document is subtracted from it.
            "the longest key a secret can hold",
            provider_arn("pool3", "maxkey"),
            "x".repeat(65_536 - json_document_overhead(API_KEY_JSON_KEY)),
        ),
        (
            "a key with punctuation",
            provider_arn("pool3", "punctkey"),
            "sk-live_9f8e.7d6c/5b4a+3=".to_string(),
        ),
        (
            "a key of non-ASCII text",
            provider_arn("pool3", "textkey"),
            "clé-d'accès-日本語".to_string(),
        ),
    ];
    for (_case, arn, key) in &extra {
        broker
            .hold_api_key_provider(arn.clone(), &format!("held/{}", provider_id_of(arn)), key)
            .await;
    }
    // One more row whose secret is one the service manages: its document has the layout that
    // service writes, which the provider reports no `jsonKey` for.
    let managed_arn = provider_arn("pool3", "managedkey");
    let managed_key = "mk-0000-managed";
    broker
        .hold_managed_api_key_provider(managed_arn.clone(), "held/managed", managed_key)
        .await;

    let mut cases: Vec<(&str, String, String)> = vec![
        (
            "the shortest key the model admits",
            short_key_provider(),
            SHORT_API_KEY.to_string(),
        ),
        ("a long key", long_key_provider(), long_api_key()),
        (
            "a secret the service manages",
            managed_arn,
            managed_key.to_string(),
        ),
    ];
    cases.extend(extra);

    for (name, arn, expected) in cases {
        let answered = broker.get_api_key(&arn).await;
        assert_eq!(
            answered.status, 200,
            "case {name:?}: GetApiKey must answer 200, got {answered:?}"
        );
        assert_eq!(
            answered.text("apiKey"),
            expected,
            "case {name:?}: GetApiKey must report the value the secret of {arn:?} holds"
        );

        // `@readonly`: reading it again answers the same key, and nothing was recorded.
        let again = broker.get_api_key(&arn).await;
        assert_eq!(
            again.text("apiKey"),
            expected,
            "case {name:?}: a second read must answer the same key, got {again:?}"
        );
        let store = broker.state();
        let store = store.lock();
        assert_eq!(
            store.session_count(),
            0,
            "case {name:?}: a read must record no consent session"
        );
        assert_eq!(
            store.cached_token_count(),
            0,
            "case {name:?}: a read must hold no token"
        );
    }
}

/// RULE: the secret is read on every call, so a key its owner has rotated is the key the next
/// call answers — the broker holds no copy of it.
#[tokio::test]
async fn a_rotated_secret_is_what_the_next_call_answers() {
    let broker = Broker::new().await;
    let arn = provider_arn("pool5", "rotating");
    let secret_arn = broker
        .hold_api_key_provider(arn.clone(), "rotating/key", "rk-first")
        .await;

    // Rows: each new value the secret's owner puts into it, including one of another length
    // and one of non-ASCII text, so what is followed is the value and not its shape.
    for (case, rotated) in [
        ("the value the secret was created with", "rk-first"),
        ("a rotated value", "rk-second-0000000000"),
        ("a shorter value", "r"),
        ("a value of non-ASCII text", "clé-rotada"),
    ] {
        if rotated != "rk-first" {
            broker
                .rotate_secret(&secret_arn, API_KEY_JSON_KEY, rotated)
                .await;
        }
        let answered = broker.get_api_key(&arn).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: GetApiKey must answer 200, got {answered:?}"
        );
        assert_eq!(
            answered.text("apiKey"),
            rotated,
            "case {case:?}: GetApiKey must answer the value the secret holds now"
        );
    }
}

/// RULE: a provider whose secret reference leads to no readable key is refused as the modelled
/// invalid reference — the 400 `ValidationException` carrying `INVALID_SECRET_REFERENCE` — for
/// every way that reference can fail: a secret nothing holds, a value carrying no string at
/// all, a value that is no JSON document, and a document stating nothing under the JSON key the
/// reference names. Nothing about it is retryable, so it is never the 500.
#[tokio::test]
async fn a_provider_whose_secret_holds_no_key_is_refused_as_an_invalid_reference() {
    let broker = Broker::new().await;
    let mut cases: Vec<(&str, String, String)> = Vec::new();

    // A provider referencing a secret this emulator does not hold at all.
    let absent = provider_arn("pool6", "absent");
    let absent_secret = format!(
        "arn:aws:secretsmanager:us-east-1:{}:secret:held-by-nobody-AbCdEf",
        ::engine::emulator_account_id()
    );
    broker.hold_api_key_secret(
        absent.clone(),
        external_secret(absent_secret.clone(), API_KEY_JSON_KEY),
    );
    cases.push((
        "a secret this emulator does not hold",
        absent,
        format!(
            "The API key of credential provider {} cannot be read from the AWS Secrets Manager \
             secret {absent_secret}: AWS Secrets Manager holds no such secret in this account \
             and Region.",
            provider_arn("pool6", "absent")
        ),
    ));

    // Rows whose secret this emulator DOES hold, each with a value that carries no key: the
    // ways a secret's own value fails to state one.
    for (case, provider, json_key, value, stated) in [
        (
            "a secret stating no value under that key",
            "othermember",
            API_KEY_JSON_KEY,
            serde_json::json!({ "someOtherMember": "not-the-key" }).to_string(),
            format!("the secret's value states no value under the JSON key {API_KEY_JSON_KEY}"),
        ),
        (
            "a secret stating an empty value under that key",
            "emptyvalue",
            API_KEY_JSON_KEY,
            serde_json::json!({ API_KEY_JSON_KEY: "" }).to_string(),
            format!("the secret's value states no value under the JSON key {API_KEY_JSON_KEY}"),
        ),
        (
            "a secret whose value under that key is no string",
            "nestedvalue",
            API_KEY_JSON_KEY,
            serde_json::json!({ API_KEY_JSON_KEY: { "nested": "x" } }).to_string(),
            format!("the secret's value states no value under the JSON key {API_KEY_JSON_KEY}"),
        ),
        (
            "a secret whose value is no JSON document",
            "notjson",
            API_KEY_JSON_KEY,
            "not-a-json-document".to_string(),
            "the secret's value is not valid JSON".to_string(),
        ),
        (
            "a secret whose value is a JSON array",
            "jsonarray",
            API_KEY_JSON_KEY,
            "[\"fixtureKey\"]".to_string(),
            format!("the secret's value states no value under the JSON key {API_KEY_JSON_KEY}"),
        ),
        (
            // A secret the SERVICE manages reports no `jsonKey`, so the key is looked for
            // under that layout's own member — which this document does not state.
            "a managed secret stating another member",
            "managedother",
            MANAGED_JSON_KEY_ABSENT,
            serde_json::json!({ "someOtherMember": "not-the-key" }).to_string(),
            format!(
                "the secret's value states no value under the JSON key {}",
                control::state::managed_secrets::MANAGED_API_KEY_JSON_KEY
            ),
        ),
    ] {
        let arn = provider_arn("pool6", provider);
        let secret_arn = broker
            .raw_secret(&format!("held/{provider}"), Some(value), None)
            .await;
        let secret = if json_key == MANAGED_JSON_KEY_ABSENT {
            control::ops::types::ApiKeySecretOutput {
                api_key_secret_arn: secret_arn.clone(),
                api_key_secret_source: control::state::managed_secrets::SECRET_SOURCE_MANAGED
                    .to_string(),
                api_key_secret_json_key: None,
            }
        } else {
            external_secret(secret_arn.clone(), json_key)
        };
        broker.hold_api_key_secret(arn.clone(), secret);
        cases.push((
            case,
            arn.clone(),
            format!(
                "The API key of credential provider {arn} cannot be read from the AWS Secrets \
                 Manager secret {secret_arn}: {stated}."
            ),
        ));
    }

    // One secret holding only binary content, so its value carries no string for a key to sit
    // in at all.
    let binary = provider_arn("pool6", "binaryonly");
    let binary_secret = broker
        .raw_secret(
            "held/binaryonly",
            None,
            Some("ZmFrZS1iaW5hcnktY29udGVudA=="),
        )
        .await;
    broker.hold_api_key_secret(
        binary.clone(),
        external_secret(binary_secret.clone(), API_KEY_JSON_KEY),
    );
    cases.push((
        "a secret holding only binary content",
        binary.clone(),
        format!(
            "The API key of credential provider {binary} cannot be read from the AWS Secrets \
             Manager secret {binary_secret}: the secret holds no string value."
        ),
    ));

    for (case, arn, expected_message) in cases {
        let refused = broker.get_api_key(&arn).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: an unreadable secret reference must be refused with 400, got \
             {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            "ValidationException",
            "case {case:?}: must be a ValidationException, got {refused:?}"
        );
        assert_eq!(
            refused.text("reason"),
            "INVALID_SECRET_REFERENCE",
            "case {case:?}: must carry the reason the model declares for a secret reference \
             that cannot be read, got {refused:?}"
        );
        assert_eq!(
            refused.text("message"),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {refused:?}"
        );
        assert!(
            !refused.has("apiKey"),
            "case {case:?}: no key may be invented, got {refused:?}"
        );
    }
}

/// Marks the row whose provider records a secret the SERVICE manages, which names no JSON key
/// of its own: not a JSON key any secret is read under.
const MANAGED_JSON_KEY_ABSENT: &str = "";

/// An API key secret reference of the `EXTERNAL` source — a secret the caller owns, read under
/// the JSON key the reference names.
fn external_secret(secret_arn: String, json_key: &str) -> control::ops::types::ApiKeySecretOutput {
    control::ops::types::ApiKeySecretOutput {
        api_key_secret_arn: secret_arn,
        api_key_secret_source: control::state::managed_secrets::SECRET_SOURCE_EXTERNAL.to_string(),
        api_key_secret_json_key: Some(json_key.to_string()),
    }
}

/// RULE: a provider that holds no API key has no key to retrieve — the modelled 404, echoing
/// the provider from the request — and the refusal states the state the owning plane really
/// holds: a provider of another kind is told it is not an API key provider, while a provider
/// held as an API key provider whose configuration names no secret is told about the KEY it
/// holds none of, never that it is of another kind.
#[tokio::test]
async fn a_provider_holding_no_api_key_has_none_to_retrieve() {
    let broker = Broker::new().await;
    // API key providers whose configuration names no secret at all: each one IS held, under a
    // pool and a provider id of its own, so the refusal is about the key and not about the
    // provider, and the ARN the sentence names is the one the request carried.
    let mut keyless: Vec<(&str, String)> = Vec::new();
    for (case, pool, provider) in [
        ("an API key provider naming no secret", "pool6", "keyless"),
        (
            "another pool's API key provider naming no secret",
            "pool9",
            "keylesstoo",
        ),
    ] {
        let arn = provider_arn(pool, provider);
        broker.hold_keyless_api_key_provider(arn.clone());
        keyless.push((case, arn));
    }

    let mut cases: Vec<(&str, String, String)> = vec![
        (
            "an OAuth provider allowing consent and workload grants",
            consent_provider(),
            not_an_api_key_provider(&consent_provider()),
        ),
        (
            "an OAuth provider allowing only workload grants",
            workload_provider(),
            not_an_api_key_provider(&workload_provider()),
        ),
        (
            "an OAuth provider allowing only the consent grant",
            restricted_provider(),
            not_an_api_key_provider(&restricted_provider()),
        ),
    ];
    cases.extend(
        keyless
            .into_iter()
            .map(|(case, arn)| (case, arn.clone(), api_key_not_configured(&arn))),
    );

    for (name, arn, expected_message) in cases {
        let refused = broker.get_api_key(&arn).await;
        assert_eq!(
            refused.status, 404,
            "case {name:?}: must be refused with 404, got {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            "ResourceNotFoundException",
            "case {name:?}: must be a ResourceNotFoundException, got {refused:?}"
        );
        assert_eq!(
            refused.text("resourceId"),
            arn,
            "case {name:?}: the refusal must echo the provider from the request, got {refused:?}"
        );
        assert_eq!(
            refused.text("message"),
            expected_message,
            "case {name:?}: expected {expected_message:?}, got {refused:?}"
        );
        assert!(
            !refused.has("apiKey"),
            "case {name:?}: a refusal carries no key, got {refused:?}"
        );
    }
}

/// How a provider of another KIND is refused: an assertion about the record the owning plane
/// holds, said only where that record really is of another kind. Spelled out here rather than
/// read off the emulator, so the assertion states the expectation instead of restating the
/// code.
fn not_an_api_key_provider(arn: &str) -> String {
    format!("Credential provider {arn} is not an API key credential provider.")
}

/// How a provider the owning plane holds as an API key provider, with no secret named in its
/// configuration, is refused: about the key the call wanted, which is what is absent.
fn api_key_not_configured(arn: &str) -> String {
    format!(
        "Credential provider {arn} holds no API key: its configuration names no AWS Secrets \
         Manager secret to read a key from."
    )
}

/// RULE: an ARN the owning plane holds no `READY` provider under is the modelled 404, worded
/// with AWS's fixed text followed by that ARN — for a provider nobody created, one still
/// being created, and one the control plane has deleted.
#[tokio::test]
async fn an_unresolvable_provider_is_refused_in_aws_wording() {
    let broker = Broker::new().await;

    // A provider the owning plane holds, but not yet READY: every status a create or a delete
    // passes through before (or instead of) READY.
    let mut transitional: Vec<(&str, String)> = Vec::new();
    for status in [
        control::state::STATUS_CREATING,
        control::state::STATUS_UPDATING,
        control::state::STATUS_DELETING,
    ] {
        let arn = provider_arn("pool7", &status.to_lowercase());
        broker
            .hold_api_key_provider(arn.clone(), &format!("transitional/{status}"), "tk-0001")
            .await;
        broker.set_provider_status(&arn, status);
        transitional.push((status, arn));
    }

    // One the fixture holds and the control plane then loses, as a finished delete leaves it.
    let deleted = provider_arn("pool7", "deleted");
    broker
        .hold_api_key_provider(deleted.clone(), "transitional/deleted", "tk-0002")
        .await;
    assert_eq!(
        broker.get_api_key(&deleted).await.status,
        200,
        "the fixture provider must resolve before it is deleted"
    );
    broker.forget_provider(&deleted);

    let mut cases: Vec<(&str, String)> = vec![
        ("a provider nobody created", unseeded_provider()),
        ("a provider of a pool nobody created", provider_arn("pool8", "nowhere")),
        ("a provider the control plane deleted", deleted),
    ];
    cases.extend(transitional);

    for (case, arn) in cases {
        let refused = broker.get_api_key(&arn).await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: must be refused with 404, got {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: must be a ResourceNotFoundException, got {refused:?}"
        );
        let message = refused.text("message");
        assert_eq!(
            message,
            format!("{PROVIDER_NOT_FOUND_PREFIX}{arn}"),
            "case {case:?}: the refusal must carry AWS's wording, got {message:?}"
        );
        assert!(
            message.ends_with(&format!("/credentialprovider/{}", provider_id_of(&arn))),
            "case {case:?}: the message must end with the provider's own id, got {message:?}"
        );
        assert!(
            !refused.has("apiKey"),
            "case {case:?}: a refusal carries no key, got {refused:?}"
        );
    }
}

/// The provider id a credential provider ARN ends in.
fn provider_id_of(arn: &str) -> String {
    arn.rsplit('/').next().unwrap_or_default().to_string()
}

/// How many characters a one-member JSON document spends on everything but the value:
/// `{"<json_key>":""}`.
fn json_document_overhead(json_key: &str) -> usize {
    serde_json::json!({ json_key: "" }).to_string().chars().count()
}
