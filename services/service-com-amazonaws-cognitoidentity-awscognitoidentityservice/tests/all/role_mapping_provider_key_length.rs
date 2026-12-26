// SPDX-License-Identifier: CC0-1.0

//! How LONG a `SetIdentityPoolRoles` role-mapping key may be, and what refuses one that is
//! longer.
//!
//! RULE: a `RoleMappings` key is admitted by the length this endpoint enforces on a role-mapping
//! provider name — 1 to 2048 characters, wider than the 128 its key shape declares — and a key
//! WITHIN that length is then decided by the operation's own rule about which provider a mapping
//! may be keyed by: stored when the pool is configured with that provider, and otherwise refused
//! with the modelled `InvalidParameterException` (HTTP 400) over the key the request sent. Only a
//! key OUTSIDE that length is a constraint violation: HTTP 400 `ValidationException` with one
//! clause at the map member quoting the map the request carried and the bounds the key was held
//! to.
//!
//! That the enforced length is the wider one is what a client depends on: the role-mapping
//! spelling of an Amazon Cognito user pool appends the app client the token was issued to
//! ("cognito-idp.us-east-1.amazonaws.com/us-east-1_abcdefghi:app_client_id",
//! `SetIdentityPoolRolesInput$RoleMappings`), and such a name runs past 128 characters, so a pool
//! really configured with that provider has to be able to carry its mapping.
//!
//! The rows span what the rule generalises over: the LENGTH of the key (on each bound, one
//! character past each, and well past the maximum), whether the pool is configured with the
//! provider the key names, and the error class each length earns.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same `MultiServiceRouter`
//! the production router builds.

use serde_json::{json, Value};

use crate::identity_pool_flow::{error_code, member, Emulator};
use crate::identity_pool_roles::role_arn;

/// The length this endpoint enforces on a `RoleMappings` key, as `(min, max)` — wider than the
/// `length 1..128` its key shape `IdentityProviderName` declares
/// (`smithy_query(query="shape",shape="RoleMappingMap,IdentityProviderName")`), and the one figure
/// every member a provider name reaches is held to (`provider_name_key_length`, which states it).
const ENFORCED_KEY_LENGTH: (usize, usize) =
    crate::provider_name_key_length::ENFORCED_PROVIDER_NAME_LENGTH;

/// The maximum the key SHAPE declares, which this endpoint admits keys past.
const MODELLED_KEY_MAX: usize = 128;

/// The class the validation layer in front of this service prints a `RoleMappings` value as,
/// which a clause quoting that map states in place of each mapping.
const PRINTED_VALUE_CLASS: &str = "com.amazonaws.cognito.identity.model.RoleMapping";

/// The Amazon Cognito user pool the fixture pool is fronted by, named as this map spells a user
/// pool (`cognito-idp.<region>.amazonaws.com/<UserPoolId>`).
const USER_POOL_PROVIDER: &str = "cognito-idp.us-east-1.amazonaws.com/us-east-1_keylength1";

/// An app client id long enough that the provider key naming it runs past the key shape's
/// maximum: the case a client really meets, since the app client is part of which provider a
/// user pool's mapping is for.
fn long_client_id() -> String {
    "c".repeat(MODELLED_KEY_MAX)
}

/// The role-mapping key of the fixture user pool's long app client — a key the pool IS configured
/// with, and one past the maximum its key shape declares.
fn configured_long_key() -> String {
    format!("{USER_POOL_PROVIDER}:{}", long_client_id())
}

/// A provider-shaped key of exactly `length` characters that names no provider of any pool: a
/// host, padded in its path segment, through the one helper every suite spells one with.
fn unconfigured_key(length: usize) -> String {
    crate::provider_name_key_length::padded_provider_name("example.com/", length)
}

/// A complete `Token` mapping: the type that reads the token's own role claims, with the
/// `AmbiguousRoleResolution` the model requires for it — so no row is refused for what the
/// mapping itself is missing.
fn mapping() -> Value {
    json!({"Type": "Token", "AmbiguousRoleResolution": "Deny"})
}

/// The `RoleMappings` map carrying one complete mapping under `provider`.
fn one_mapping(provider: &str) -> Value {
    json!({provider: mapping()})
}

/// The `Roles` map every call below carries: one role of this account, so no row is refused for
/// the roles beside its mappings.
fn roles() -> Value {
    json!({"authenticated": role_arn("Cognito_keyLengthAuth_Role")})
}

/// The message an error response carries.
fn message(case: &str, body: &Value) -> String {
    body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an error response carries a message: {body}"))
        .to_string()
}

/// How AWS words the refusal of a key that names no provider the pool is configured with.
fn not_a_mapping_provider(provider: &str) -> String {
    format!("({provider}) is not a valid RoleMapping ProviderName or is not a configured provider.")
}

/// A pool fronted by the fixture user pool with the long app client, so the one key the rows
/// below expect to be STORED names a provider it is configured with.
async fn pool(emulator: &Emulator, name: &str) -> String {
    emulator
        .ok(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": false,
                "CognitoIdentityProviders": [
                    {
                        "ProviderName": USER_POOL_PROVIDER,
                        "ClientId": long_client_id(),
                        "ServerSideTokenCheck": false,
                    },
                ],
            }),
        )
        .await["IdentityPoolId"]
        .as_str()
        .expect("CreateIdentityPool answers an IdentityPoolId")
        .to_string()
}

/// Set `pool_id`'s roles with one mapping keyed by `provider`, answering the status and body.
async fn set_mapping(emulator: &Emulator, pool_id: &str, provider: &str) -> (u16, Value) {
    emulator
        .call(
            "SetIdentityPoolRoles",
            &json!({
                "IdentityPoolId": pool_id,
                "Roles": roles(),
                "RoleMappings": one_mapping(provider),
            }),
        )
        .await
}

/// What `GetIdentityPoolRoles` reports `pool_id`'s `RoleMappings` as.
async fn stored_mappings(emulator: &Emulator, pool_id: &str) -> Option<Value> {
    let read = emulator
        .ok("GetIdentityPoolRoles", &json!({"IdentityPoolId": pool_id}))
        .await;
    member(&read, "RoleMappings")
}

/// RULE: a key inside the length this endpoint enforces reaches the operation, which decides it
/// against the pool's own providers — so a long key of a provider the pool carries is STORED, and
/// one naming no provider of it is the modelled `InvalidParameterException` rather than a
/// constraint violation.
#[tokio::test]
async fn a_key_within_the_enforced_length_is_decided_by_the_pools_providers() {
    let emulator = Emulator::new();
    let pool_id = pool(&emulator, "role-mapping-key-length").await;
    let (_, enforced_max) = ENFORCED_KEY_LENGTH;

    // The long key of the provider the pool IS configured with is stored and read back, though it
    // is past the maximum its key shape declares.
    let configured = configured_long_key();
    assert!(
        configured.len() > MODELLED_KEY_MAX,
        "case \"the configured provider key\": this suite needs a key past {MODELLED_KEY_MAX}, \
         got {}",
        configured.len()
    );
    let (status, body) = set_mapping(&emulator, &pool_id, &configured).await;
    assert_eq!(
        status, 200,
        "case \"a configured provider key of {} characters\": expected HTTP 200, got {status} with \
         {body}",
        configured.len()
    );
    assert_eq!(
        stored_mappings(&emulator, &pool_id).await,
        Some(one_mapping(&configured)),
        "case \"a configured provider key of {} characters\": the read reports the stored mapping",
        configured.len()
    );

    // (case, the key the request sends)
    let rows: Vec<(&str, String)> = vec![
        (
            "one character past the key shape's maximum",
            unconfigured_key(MODELLED_KEY_MAX + 1),
        ),
        (
            "well inside the enforced maximum",
            unconfigured_key(MODELLED_KEY_MAX * 4),
        ),
        (
            "one character short of the enforced maximum",
            unconfigured_key(enforced_max - 1),
        ),
        (
            "exactly on the enforced maximum",
            unconfigured_key(enforced_max),
        ),
        (
            "a single character, exactly on the enforced minimum",
            "k".to_string(),
        ),
    ];

    for (case, key) in rows {
        let (status, body) = set_mapping(&emulator, &pool_id, &key).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidParameterException"),
            "case {case:?} ({} characters): expected (400, InvalidParameterException), got \
             ({status}, {body})",
            key.chars().count()
        );
        assert_eq!(
            message(case, &body),
            not_a_mapping_provider(&key),
            "case {case:?} ({} characters): expected AWS's sentence over the key, got {body}",
            key.chars().count()
        );
        // A refused call stores nothing: the pool still reports the mapping it was given.
        assert_eq!(
            stored_mappings(&emulator, &pool_id).await,
            Some(one_mapping(&configured)),
            "case {case:?}: a refused call leaves the stored RoleMappings alone"
        );
    }
}

/// RULE, the other side: a key OUTSIDE the enforced length is the constraint violation it is —
/// HTTP 400 `ValidationException`, one clause at the map member quoting the map the request
/// carried against the printed class of a mapping, and the bounds the key was held to.
#[tokio::test]
async fn a_key_outside_the_enforced_length_is_a_constraint_refusal() {
    let emulator = Emulator::new();
    let pool_id = pool(&emulator, "role-mapping-key-length-refused").await;
    let (enforced_min, enforced_max) = ENFORCED_KEY_LENGTH;

    // (case, the key the request sends)
    let rows: Vec<(&str, String)> = vec![
        (
            "one character past the enforced maximum",
            unconfigured_key(enforced_max + 1),
        ),
        (
            "far past the enforced maximum",
            unconfigured_key(enforced_max * 2),
        ),
        ("an empty key, under the minimum", String::new()),
    ];

    for (case, key) in rows {
        let (status, body) = set_mapping(&emulator, &pool_id, &key).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({} characters): expected (400, ValidationException), got ({status}, \
             {body})",
            key.chars().count()
        );
        let stated = message(case, &body);

        // The clause quotes the map the request carried: the key it sent against the printed
        // class of a mapping, whose trailing object identity is one run's own.
        let opening = format!("1 validation error detected: Value '{{{key}={PRINTED_VALUE_CLASS}@");
        let closing = format!(
            "}}' at 'roleMappings' failed to satisfy constraint: Map keys must satisfy \
             constraint: [Member must have length less than or equal to {enforced_max}, Member \
             must have length greater than or equal to {enforced_min}]"
        );
        let identity = stated
            .strip_prefix(&opening)
            .and_then(|rest| rest.strip_suffix(&closing))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {opening}<identity>{closing}, got {stated:?}")
            });
        assert!(
            !identity.is_empty() && identity.chars().all(|held| held.is_ascii_hexdigit()),
            "case {case:?}: expected an object identity, got {identity:?}"
        );
        assert!(
            !stated.contains("Token") && !stated.contains("Deny"),
            "case {case:?}: the clause carries nothing of the mapping, got {stated:?}"
        );

        // A refused call stores nothing: the pool is configured with no mapping at all.
        assert_eq!(
            stored_mappings(&emulator, &pool_id).await,
            None,
            "case {case:?}: a refused call configures no mapping"
        );
    }
}
