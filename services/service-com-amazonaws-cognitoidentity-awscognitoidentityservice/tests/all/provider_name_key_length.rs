// SPDX-License-Identifier: CC0-1.0

//! How LONG a map key that names an IDENTITY PROVIDER may be, over the operations of this
//! service that take one.
//!
//! RULE: a map key naming an identity provider is admitted by the length this endpoint enforces
//! on a provider NAME — 1 to 2048 characters, wider than the `length 1..128` its key shape
//! `IdentityProviderName` declares — so a key WITHIN that length passes the constraint layer and
//! is decided by the operation's own rules (stored as the pool's login provider on a write,
//! answered over the token presented beside it on a login), and only a key OUTSIDE it is a
//! constraint violation: HTTP 400 `ValidationException` with one clause at the map member
//! quoting the map the request carried and the bounds the key was really held to.
//!
//! That the enforced length is the wider one is what a client depends on: a provider spelled the
//! way this endpoint spells one — an Amazon Cognito user pool carrying the app client the token
//! was issued to appended to its issuer
//! ("cognito-idp.us-east-1.amazonaws.com/us-east-1_abcdefghi:app_client_id") — runs past 128
//! characters, so a pool really fronted by such a provider has to be configurable with it and a
//! login presented under its name has to reach the login check at all.
//!
//! The members this covers, each keyed by `IdentityProviderName`
//! (`smithy_query(query="shape",shape="IdentityProviders,LoginsMap,IdentityProviderName")`):
//! `CreateIdentityPool$SupportedLoginProviders` and `UpdateIdentityPool$SupportedLoginProviders`
//! (`IdentityProviders`), and the `Logins` (`LoginsMap`) of `GetId`, `GetOpenIdToken`,
//! `GetCredentialsForIdentity` and `UnlinkIdentity`. `SetIdentityPoolRoles$RoleMappings` is the
//! same rule at the one member whose values are modelled structures, covered by
//! `role_mapping_provider_key_length`.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same `MultiServiceRouter`
//! the production router builds.

use serde_json::{json, Map, Value};

use crate::identity_pool_flow::{error_code, member, Emulator};

/// The length this endpoint enforces on a provider NAME, as `(min, max)` — wider than the
/// `length 1..128` `IdentityProviderName` declares, and the SAME figure wherever a provider name
/// is carried: a map key here, the element of the provider-name list `UnlinkIdentity` takes
/// (`login_provider_constraint_refusals`) and a role-mapping key
/// (`role_mapping_provider_key_length`). `pub(crate)` so those suites state this one rather than a
/// second copy of it, and the three cannot drift.
pub(crate) const ENFORCED_PROVIDER_NAME_LENGTH: (usize, usize) = (1, 2048);

/// The maximum this endpoint enforces on a provider NAME. `pub(crate)` for the sibling suite
/// about the map keys held to their key shape's OWN bounds.
pub(crate) const PROVIDER_NAME_KEY_MAX: usize = ENFORCED_PROVIDER_NAME_LENGTH.1;

/// The minimum, which is the key shape's own.
const PROVIDER_NAME_KEY_MIN: usize = ENFORCED_PROVIDER_NAME_LENGTH.0;

/// The maximum the key SHAPE declares, which this endpoint admits provider names past.
const MODELLED_KEY_MAX: usize = 128;

/// The error code the constraint layer ahead of every handler refuses with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A provider id a `SupportedLoginProviders` entry carries: a value inside `IdentityProviderId`'s
/// `@pattern ^[\w.;_/-]+$` (`smithy_query(query="shape",shape="IdentityProviderId")`).
const PROVIDER_ID: &str = "app-1234567890";

/// A provider-shaped name of exactly `length` characters that names no provider of any pool: a
/// host, padded in its path segment. `pub(crate)` so every suite that needs a provider name of a
/// given length spells one the same way, under its own `prefix`.
pub(crate) fn padded_provider_name(prefix: &str, length: usize) -> String {
    assert!(
        length >= prefix.len(),
        "case \"a provider name of {length} characters\": this helper spells one as a host with a \
         path"
    );
    format!("{prefix}{}", "k".repeat(length - prefix.len()))
}

/// This suite's own provider names.
fn provider_name(length: usize) -> String {
    padded_provider_name("provider.example.com/", length)
}

/// The message an error response carries.
fn message(case: &str, body: &Value) -> String {
    body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an error response carries a message: {body}"))
        .to_string()
}

/// The whole message a refusal of `member` states for a map carrying the single entry
/// `key` -> `value`: AWS's counted envelope over the clause at that member, quoting the map the
/// request carried and the bounds a key of it was held to.
fn refusal_message(member: &str, key: &str, value: &str) -> String {
    format!(
        "1 validation error detected: Value '{{{key}={value}}}' at '{member}' failed to satisfy \
         constraint: Map keys must satisfy constraint: [Member must have length less than or \
         equal to {PROVIDER_NAME_KEY_MAX}, Member must have length greater than or equal to \
         {PROVIDER_NAME_KEY_MIN}]"
    )
}

/// RULE, the admitting side on a WRITE: a provider name inside the enforced length is stored as
/// the pool's login provider and read back, though it is past the maximum its key shape declares.
///
/// The rows differ along the LENGTH of the name: on each bound of the key shape, one character
/// past its maximum, well past it, and exactly on the maximum the endpoint enforces.
#[tokio::test]
async fn a_provider_name_within_the_enforced_length_is_stored_on_a_pool() {
    let emulator = Emulator::new();

    // (case, the provider name the request sends)
    let rows: Vec<(&str, String)> = vec![
        ("a single character, exactly on the minimum", "k".to_string()),
        ("exactly on the key shape's maximum", provider_name(MODELLED_KEY_MAX)),
        (
            "one character past the key shape's maximum",
            provider_name(MODELLED_KEY_MAX + 1),
        ),
        (
            "well past the key shape's maximum",
            provider_name(MODELLED_KEY_MAX * 4),
        ),
        (
            "exactly on the maximum the endpoint enforces",
            provider_name(PROVIDER_NAME_KEY_MAX),
        ),
    ];

    for (index, (case, name)) in rows.into_iter().enumerate() {
        let providers = json!({ name.clone(): PROVIDER_ID });
        let (status, created) = emulator
            .call(
                "CreateIdentityPool",
                &json!({
                    "IdentityPoolName": format!("provider-key-length-{index}"),
                    "AllowUnauthenticatedIdentities": false,
                    "SupportedLoginProviders": providers.clone(),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?} ({} characters): expected HTTP 200, got {status} with {created}",
            name.chars().count()
        );
        assert_eq!(
            member(&created, "SupportedLoginProviders"),
            Some(providers.clone()),
            "case {case:?} ({} characters): the create echoes the map it stored",
            name.chars().count()
        );

        // The round trip: what the create stored is what the read reports.
        let pool_id = created["IdentityPoolId"]
            .as_str()
            .expect("CreateIdentityPool answers an IdentityPoolId")
            .to_string();
        let described = emulator
            .ok("DescribeIdentityPool", &json!({ "IdentityPoolId": &pool_id }))
            .await;
        assert_eq!(
            member(&described, "SupportedLoginProviders"),
            Some(providers),
            "case {case:?} ({} characters): the read reports the stored provider",
            name.chars().count()
        );
    }
}

/// RULE, the admitting side on a LOGIN: a `Logins` key inside the enforced length passes the
/// constraint layer, so the call is decided by the login it presented — the modelled
/// authorization refusal of a login the identity does not hold, not a constraint violation.
///
/// The rows differ along the length of the key and along the operation the login is presented to.
#[tokio::test]
async fn a_login_provider_within_the_enforced_length_reaches_the_login_check() {
    let emulator = Emulator::new();
    let pool_id = emulator.pool("provider-key-length-login", true).await;
    let identity_id = emulator.identity(&pool_id, None).await;
    let token = "an-opaque-provider-credential";

    // (case, operation, the rest of the request beside its `Logins`)
    let operations: Vec<(&str, &str, Value)> = vec![
        (
            "the credential exchange",
            "GetCredentialsForIdentity",
            json!({ "IdentityId": &identity_id }),
        ),
        (
            "the basic-flow mint",
            "GetOpenIdToken",
            json!({ "IdentityId": &identity_id }),
        ),
        (
            "the mint that names a pool",
            "GetId",
            json!({ "IdentityPoolId": &pool_id }),
        ),
    ];

    for (case, operation, rest) in operations {
        for name in [
            provider_name(MODELLED_KEY_MAX + 1),
            provider_name(PROVIDER_NAME_KEY_MAX),
        ] {
            let case = format!("{case}, a provider name of {} characters", name.chars().count());
            let mut request: Map<String, Value> = rest
                .as_object()
                .expect("the row's request is an object")
                .clone();
            request.insert("Logins".to_string(), json!({ name.clone(): token }));
            let (status, body) = emulator.call(operation, &Value::Object(request)).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "NotAuthorizedException"),
                "case {case:?}: expected the login to be refused as unauthorized, got ({status}, \
                 {body})"
            );
            assert!(
                !message(&case, &body).contains("validation error"),
                "case {case:?}: a key inside the enforced length is no constraint violation, got \
                 {body}"
            );
        }
    }
}

/// RULE, the refusing side: a provider name OUTSIDE the enforced length is the constraint
/// violation it is, at the map member it was carried at, quoting the map the request sent — the
/// entry's value beside its key, as a clause the validating walk states at the same member does
/// — and stating the bounds the key was held to.
///
/// The rows differ along the operation and the member, along which bound the key breaks (one
/// character past the maximum, far past it, an empty key under the minimum) and along the
/// value the entry carries (a provider id, a bearer token).
#[tokio::test]
async fn a_provider_name_outside_the_enforced_length_is_a_constraint_refusal() {
    let emulator = Emulator::new();
    let pool_id = emulator.pool("provider-key-length-refused", true).await;
    let identity_id = emulator.identity(&pool_id, None).await;
    let token = "an-opaque-provider-credential";

    // (case, operation, the wire member the map sits at, the member a clause names it at, the
    // value an entry carries, the rest of the request)
    let members: Vec<(&str, &str, &str, &str, &str, Value)> = vec![
        (
            "the create of a pool",
            "CreateIdentityPool",
            "SupportedLoginProviders",
            "supportedLoginProviders",
            PROVIDER_ID,
            json!({
                "IdentityPoolName": "provider-key-length-create",
                "AllowUnauthenticatedIdentities": false,
            }),
        ),
        (
            "the update of a pool",
            "UpdateIdentityPool",
            "SupportedLoginProviders",
            "supportedLoginProviders",
            PROVIDER_ID,
            json!({
                "IdentityPoolId": &pool_id,
                "IdentityPoolName": "provider-key-length-refused",
                "AllowUnauthenticatedIdentities": true,
            }),
        ),
        (
            "the credential exchange",
            "GetCredentialsForIdentity",
            "Logins",
            "logins",
            token,
            json!({ "IdentityId": &identity_id }),
        ),
        (
            "the unlink of a login",
            "UnlinkIdentity",
            "Logins",
            "logins",
            token,
            json!({
                "IdentityId": &identity_id,
                "LoginsToRemove": ["graph.facebook.com"],
            }),
        ),
    ];

    for (case, operation, wire_member, clause_member, value, rest) in members {
        for (bound, name) in [
            (
                "one character past the maximum",
                provider_name(PROVIDER_NAME_KEY_MAX + 1),
            ),
            ("far past the maximum", provider_name(PROVIDER_NAME_KEY_MAX * 2)),
            ("an empty name, under the minimum", String::new()),
        ] {
            let case = format!("{case}, {bound}");
            let mut request: Map<String, Value> = rest
                .as_object()
                .expect("the row's request is an object")
                .clone();
            request.insert(wire_member.to_string(), json!({ name.clone(): value }));
            let (status, body) = emulator.call(operation, &Value::Object(request)).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, VALIDATION_EXCEPTION),
                "case {case:?}: expected (400, {VALIDATION_EXCEPTION}), got ({status}, {body})"
            );
            assert_eq!(
                message(&case, &body),
                refusal_message(clause_member, &name, value),
                "case {case:?}: expected AWS's map-key envelope, got {body}"
            );
        }
    }

    // Nothing of a refused call was written: the pool the updates addressed still carries no
    // login provider, no second pool was created, and the identity still holds no login.
    let described = emulator
        .ok("DescribeIdentityPool", &json!({ "IdentityPoolId": &pool_id }))
        .await;
    assert_eq!(
        member(&described, "SupportedLoginProviders"),
        None,
        "case \"after every refusal\": a refused write configures no login provider, got \
         {described}"
    );
    let listed = emulator
        .ok("ListIdentityPools", &json!({ "MaxResults": 60 }))
        .await;
    let pools = listed["IdentityPools"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        pools.len(),
        1,
        "case \"after every refusal\": a refused create stores no pool, got {listed}"
    );
    let identity = emulator
        .ok("DescribeIdentity", &json!({ "IdentityId": &identity_id }))
        .await;
    let logins = identity["Logins"].as_array().cloned().unwrap_or_default();
    assert!(
        logins.is_empty(),
        "case \"after every refusal\": a refused call links no login, got {identity}"
    );
}
