// SPDX-License-Identifier: CC0-1.0

//! How a request whose MAP KEY is outside the constraints its key shape declares is admitted
//! — or rather refused — by this endpoint.
//!
//! RULE: a constraint a map's KEY SHAPE declares is enforced by the same layer as every other
//! modelled constraint of the request: before the operation runs, with HTTP 400
//! `ValidationException`, one clause stated at the MAP MEMBER (quoting the map the request
//! carried and listing everything a key of that map has to satisfy), and counted in the SAME
//! envelope as every clause the validating walk itself found. Nothing the refused call would
//! have written is written, and nothing it would have minted is minted.
//!
//! Three things follow from "the same layer", and each is a case below:
//!
//! * a request that breaks a map's own `@length` AND its key shape's constraints is `2
//!   validation errors detected`, both clauses in one message joined by `; `;
//! * a map-key violation is answered as a VALIDATION failure even where the operation would
//!   otherwise have refused the call for the login it presented — the request never reaches
//!   the login check;
//! * a key EXACTLY on either bound is not refused at all, which is what makes the refusals
//!   refusals of the bound.
//!
//! The key shapes, from the model
//! (`smithy_query(query="shape",shape="TagKeysType,PrincipalTagID,IdentityProviderName,RoleType")`):
//! each declares `length 1..128`, and `RoleType` alone also declares
//! `@pattern ^(un)?authenticated$`. A map keyed by `IdentityProviderName` is held to the wider
//! length this endpoint enforces on a provider NAME, which `provider_name_key_length` covers;
//! the members below are the ones held to their key shape's own.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use serde_json::{json, Map, Value};

use crate::identity_pool_flow::{error_code, Emulator};
use crate::provider_name_key_length::PROVIDER_NAME_KEY_MAX;

/// The error code the constraint layer ahead of every handler refuses with — the protocol's
/// own, which no operation of this service declares.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The modelled bounds every key shape of this model declares, `length 1..128`.
const KEY_MIN: usize = 1;
const KEY_MAX: usize = 128;

/// The per-member constraint list a key of `length 1..128` has to satisfy, as the framework
/// words each requirement: the maximum first, then the minimum, then the expression where the
/// key shape declares one.
fn key_requirements(pattern: Option<&str>) -> String {
    let expression = pattern
        .map(|pattern| format!(", Member must satisfy regular expression pattern: {pattern}"))
        .unwrap_or_default();
    format!(
        "[Member must have length less than or equal to {KEY_MAX}, Member must have length \
         greater than or equal to {KEY_MIN}{expression}]"
    )
}

/// The whole map as a clause quotes one: `{<key>=<value>, …}` over the entries in the order
/// this service states a map in, through the shared renderings the emulator itself words a
/// clause with — so the assertion pins the VALUE half being the submitted map rather than one
/// hand-written order.
fn quoted_map(entries: &[(String, String)]) -> String {
    let held: Vec<(&str, &str)> = entries
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    service_common::validation::rendered_map(
        &service_common::submitted_collections::hashed_entry_order(&held),
    )
}

/// The clause a refusal states at `member` for a key outside its shape's constraints.
fn map_key_clause(member: &str, entries: &[(String, String)], pattern: Option<&str>) -> String {
    format!(
        "Value '{}' at '{member}' failed to satisfy constraint: Map keys must satisfy \
         constraint: {}",
        quoted_map(entries),
        key_requirements(pattern)
    )
}

/// The clause a refusal states at `member` for a key outside the length a PROVIDER NAME is
/// admitted by — the bounds such a key was really held to, which is the wider maximum this
/// endpoint enforces on a provider name (`provider_name_key_length`).
fn provider_key_clause(member: &str, entries: &[(String, String)]) -> String {
    format!(
        "Value '{}' at '{member}' failed to satisfy constraint: Map keys must satisfy \
         constraint: [Member must have length less than or equal to {PROVIDER_NAME_KEY_MAX}, \
         Member must have length greater than or equal to {KEY_MIN}]",
        quoted_map(entries),
    )
}

/// The whole message a refusal carries: AWS's envelope counting the clauses it states.
fn envelope(clauses: &[String]) -> String {
    let count = clauses.len();
    format!(
        "{count} validation error{} detected: {}",
        if count == 1 { "" } else { "s" },
        clauses.join("; ")
    )
}

/// `(key, value)` as owned strings.
fn entry(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// A map member as a request carries it.
fn map_member(entries: &[(String, String)]) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect(),
    )
}

/// The message a refusal states, which every refusal has to carry.
fn message(body: &Value, case: &str) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a message, got {body}"))
        .to_string()
}

/// Assert that `body` is the constraint refusal stating `clauses` and nothing else.
fn assert_refused(case: &str, status: u16, body: &Value, clauses: &[String]) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {body}"
    );
    let expected = envelope(clauses);
    assert_eq!(
        message(body, case),
        expected,
        "case {case:?}: expected {expected:?}, got {body}"
    );
}

/// One row of the refusal table: the case, the operation, the member the map sits at, the
/// entries it carries, and the rest of the request beside it.
type RefusalRow = (&'static str, &'static str, &'static str, Vec<(String, String)>, Value);

/// One row of the counted-envelope table: the case, the entries `Roles` carries, and whether
/// the map's own `@length` is broken too.
type CountedRow = (&'static str, Vec<(String, String)>, bool);

/// RULE: a key outside the bounds its shape declares is refused at the map member, over the
/// members of this model that carry a key-constrained map.
///
/// The rows differ along what the rule generalises over: the operation and the member, which
/// bound the key breaks (over the maximum, under the minimum), how far past it, how many
/// entries the map carries and how many of them are bad, and the characters the key is
/// spelled with.
#[tokio::test]
async fn a_map_key_outside_its_shape_is_refused_at_the_map_member() {
    let emulator = Emulator::new();
    let over_bound = "k".repeat(KEY_MAX + 1);
    let far_over_bound = "k".repeat(KEY_MAX * 4);
    // A key of 129 CHARACTERS spelled in a script whose characters take more than one byte: a
    // `@length` constraint is measured in characters, so this is one character past the
    // maximum like the ASCII row.
    let over_bound_unicode = "é".repeat(KEY_MAX + 1);

    // (case, operation, the member the map sits at, the entries it carries, the rest of the
    // request)
    let rows: Vec<RefusalRow> = vec![
        (
            "a tag key one character past the maximum, on the create of a pool",
            "CreateIdentityPool",
            "identityPoolTags",
            vec![entry(&over_bound, "over")],
            json!({
                "IdentityPoolName": "map-key-admission-tags",
                "AllowUnauthenticatedIdentities": true,
            }),
        ),
        (
            "a tag key far past the maximum, on the create of a pool",
            "CreateIdentityPool",
            "identityPoolTags",
            vec![entry(&far_over_bound, "over")],
            json!({
                "IdentityPoolName": "map-key-admission-far-over",
                "AllowUnauthenticatedIdentities": true,
            }),
        ),
        (
            "an empty tag key, under the minimum, beside a good one",
            "CreateIdentityPool",
            "identityPoolTags",
            vec![entry("", "under"), entry("Owner", "platform")],
            json!({
                "IdentityPoolName": "map-key-admission-empty-tag",
                "AllowUnauthenticatedIdentities": true,
            }),
        ),
        (
            "a non-ASCII principal-tag key one character past the maximum",
            "SetPrincipalTagAttributeMap",
            "principalTags",
            vec![entry(&over_bound_unicode, "sub")],
            json!({
                "IdentityPoolId": "us-east-1:00000000-0000-0000-0000-000000000000",
                "IdentityProviderName": "graph.facebook.com",
            }),
        ),
        (
            "an empty principal-tag key beside two good ones",
            "SetPrincipalTagAttributeMap",
            "principalTags",
            vec![
                entry("", "sub"),
                entry("Tenant", "custom:tenant"),
                entry("Tier", "custom:tier"),
            ],
            json!({
                "IdentityPoolId": "us-east-1:00000000-0000-0000-0000-000000000000",
                "IdentityProviderName": "graph.facebook.com",
            }),
        ),
        (
            "two tag keys outside the bounds at once, on the update of a pool",
            "UpdateIdentityPool",
            "identityPoolTags",
            vec![entry("", "under"), entry(&over_bound, "over")],
            json!({
                "IdentityPoolId": "us-east-1:00000000-0000-0000-0000-000000000000",
                "IdentityPoolName": "map-key-admission-update",
                "AllowUnauthenticatedIdentities": true,
            }),
        ),
    ];

    for (case, operation, member, entries, rest) in rows {
        let mut request: Map<String, Value> =
            rest.as_object().expect("the row's request is an object").clone();
        request.insert(member.to_string(), map_member(&entries));
        let (status, body) = emulator.call(operation, &Value::Object(request)).await;
        assert_refused(
            case,
            status,
            &body,
            &[map_key_clause(member, &entries, None)],
        );
    }

    // Nothing of a refused call was written: no pool of this account exists at all, so
    // neither create above stored one.
    let listed = emulator
        .ok("ListIdentityPools", &json!({ "MaxResults": 60 }))
        .await;
    let pools = listed["IdentityPools"].as_array().cloned().unwrap_or_default();
    assert!(
        pools.is_empty(),
        "case \"after every refusal\": a refused create stores no pool, got {listed}"
    );
}

/// RULE, the other side: a key sitting exactly ON either bound satisfies the constraint, so
/// the call is served rather than refused — over the same members the refusals above are
/// stated at.
#[tokio::test]
async fn a_map_key_on_either_bound_is_served() {
    let emulator = Emulator::new();
    let at_maximum = "k".repeat(KEY_MAX);
    let at_minimum = "k".repeat(KEY_MIN);

    for (case, key) in [
        ("a key at the maximum of 128", at_maximum.as_str()),
        ("a key at the minimum of 1", at_minimum.as_str()),
    ] {
        let created = emulator
            .ok(
                "CreateIdentityPool",
                &json!({
                    "IdentityPoolName": format!("map-key-on-bound-{}", key.len()),
                    "AllowUnauthenticatedIdentities": true,
                    "IdentityPoolTags": { key: "stored" },
                }),
            )
            .await;
        assert_eq!(
            created["IdentityPoolTags"][key].as_str(),
            Some("stored"),
            "case {case:?}: expected the tag to be stored, got {created}"
        );
    }
}

/// RULE: a request breaking a map's own `@length` AND its key shape's constraints is ONE
/// refusal counting BOTH — the walk's clause about the member's length first, then the clause
/// about its keys, joined by `; ` in the envelope that counts them.
///
/// `RolesMap` is the member both constraints meet on: `@length 0..2` with a key shape
/// declaring `length 1..128` and `@pattern ^(un)?authenticated$`
/// (`smithy_query(query="shape",shape="RolesMap")`). The rows differ along which of the two
/// constraints the request breaks: both at once, the key alone, and the length alone.
#[tokio::test]
async fn every_constraint_one_member_breaks_is_counted_in_one_envelope() {
    let emulator = Emulator::new();
    let pool_id = emulator.pool("map-key-counted-envelope", true).await;
    let authenticated = "arn:aws:iam::000000000000:role/Cognito_counted_Auth_Role";
    let unauthenticated = "arn:aws:iam::000000000000:role/Cognito_counted_Unauth_Role";
    let extra = "arn:aws:iam::000000000000:role/Cognito_counted_Extra_Role";
    // The expression as a clause of this service quotes one: unanchored, which is the
    // rendering every constraint refusal here states (`crate::service::validation`).
    let pattern = service_common::validation::unanchored(
        "^(un)?authenticated$",
    );

    // (case, the entries `Roles` carries, whether the map's own length is broken too)
    let rows: Vec<CountedRow> = vec![
        (
            "three entries whose extra key is not a role type: both constraints",
            vec![
                entry("authenticated", authenticated),
                entry("unauthenticated", unauthenticated),
                entry("guest", extra),
            ],
            true,
        ),
        (
            "three entries whose extra key is empty: both constraints",
            vec![
                entry("authenticated", authenticated),
                entry("unauthenticated", unauthenticated),
                entry("", extra),
            ],
            true,
        ),
        (
            "two entries, one keyed by a name the expression does not admit: the key alone",
            vec![
                entry("authenticated", authenticated),
                entry("guest", extra),
            ],
            false,
        ),
    ];

    for (case, entries, length_broken) in rows {
        let mut clauses: Vec<String> = Vec::new();
        if length_broken {
            clauses.push(format!(
                "Value '{}' at 'roles' failed to satisfy constraint: Member must have length \
                 less than or equal to 2",
                quoted_map(&entries)
            ));
        }
        clauses.push(map_key_clause("roles", &entries, Some(&pattern)));
        let (status, body) = emulator
            .call(
                "SetIdentityPoolRoles",
                &json!({ "IdentityPoolId": &pool_id, "Roles": map_member(&entries) }),
            )
            .await;
        assert_refused(case, status, &body, &clauses);
    }

    // Nothing of a refused call was written: the pool still carries no role configuration.
    let configured = emulator
        .ok("GetIdentityPoolRoles", &json!({ "IdentityPoolId": &pool_id }))
        .await;
    let roles = configured["Roles"].as_object().cloned().unwrap_or_default();
    assert!(
        roles.is_empty(),
        "case \"after every refusal\": a refused call configures no role, got {configured}"
    );
}

/// RULE: the constraint layer runs AHEAD of the operation, so a map-key violation is answered
/// as the validation failure it is even on a call the operation would otherwise refuse for
/// the login it presented — and the clause reports the offending entry back, the key beside
/// the value the request sent it under, as a clause stated at the same member by the walk
/// itself does.
///
/// The key here is past the length a PROVIDER NAME is admitted by
/// (`provider_name_key_length`), which is what a `Logins` key is held to.
#[tokio::test]
async fn a_login_key_outside_its_shape_is_a_validation_failure_not_an_authorization_one() {
    let emulator = Emulator::new();
    let pool_id = emulator.pool("map-key-login-admission", true).await;
    let identity_id = emulator.identity(&pool_id, None).await;
    let over_bound = format!("provider.{}", "k".repeat(PROVIDER_NAME_KEY_MAX));
    let token = "an-opaque-provider-credential";

    // (case, operation, the rest of the request beside its `Logins`)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "the credential exchange, which verifies the login it is handed",
            "GetCredentialsForIdentity",
            json!({ "IdentityId": &identity_id }),
        ),
        (
            "the basic-flow mint, which verifies it too",
            "GetOpenIdToken",
            json!({ "IdentityId": &identity_id }),
        ),
        (
            "the mint that names a pool rather than an identity",
            "GetId",
            json!({ "IdentityPoolId": &pool_id }),
        ),
        (
            "the unlink, which takes a login off an identity",
            "UnlinkIdentity",
            json!({
                "IdentityId": &identity_id,
                "LoginsToRemove": ["graph.facebook.com"],
            }),
        ),
    ];

    for (case, operation, rest) in rows {
        let entries = vec![entry(&over_bound, token)];
        let mut request: Map<String, Value> =
            rest.as_object().expect("the row's request is an object").clone();
        request.insert("Logins".to_string(), map_member(&entries));
        let (status, body) = emulator.call(operation, &Value::Object(request)).await;
        assert_refused(
            case,
            status,
            &body,
            &[provider_key_clause("logins", &entries)],
        );
    }

    // Nothing of a refused call was written or minted: the identity still holds no login at
    // all, so no refused exchange linked the provider it presented.
    let described = emulator
        .ok("DescribeIdentity", &json!({ "IdentityId": &identity_id }))
        .await;
    let logins = described["Logins"].as_array().cloned().unwrap_or_default();
    assert!(
        logins.is_empty(),
        "case \"after every refusal\": a refused call links no login, got {described}"
    );
}

/// RULE applied to the one operation whose refusal has a DOWNSTREAM: a principal-tag key
/// outside its bounds is refused before the mint runs, so no token is minted and no
/// developer-user binding is written — and a later lookup of that developer user is refused as
/// the access it does not have rather than resolved.
#[tokio::test]
async fn a_refused_mint_registers_no_developer_identity() {
    let emulator = Emulator::new();
    let developer_provider = "login.example.backend";
    let created = emulator
        .ok(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": "map-key-developer-mint",
                "AllowUnauthenticatedIdentities": true,
                "DeveloperProviderName": developer_provider,
            }),
        )
        .await;
    let pool_id = created["IdentityPoolId"]
        .as_str()
        .expect("CreateIdentityPool returns an IdentityPoolId")
        .to_string();

    let developer_user = "backend-user-1";
    let over_bound = "k".repeat(KEY_MAX + 1);
    let entries = vec![entry(&over_bound, "tier")];
    let (status, body) = emulator
        .call(
            "GetOpenIdTokenForDeveloperIdentity",
            &json!({
                "IdentityPoolId": &pool_id,
                "Logins": { developer_provider: developer_user },
                "PrincipalTags": map_member(&entries),
            }),
        )
        .await;
    assert_refused(
        "an over-long principal-tag key on the developer mint",
        status,
        &body,
        &[map_key_clause("principalTags", &entries, None)],
    );
    assert!(
        body.get("Token").is_none(),
        "case \"an over-long principal-tag key on the developer mint\": a refused mint hands \
         back no token, got {body}"
    );

    // The binding the refused mint would have written does not exist, so the lookup of that
    // developer user resolves nothing and is refused as the access it does not have.
    let (status, refused) = emulator
        .call(
            "LookupDeveloperIdentity",
            &json!({
                "IdentityPoolId": &pool_id,
                "DeveloperUserIdentifier": developer_user,
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "NotAuthorizedException"),
        "case \"the lookup after the refused mint\": expected the lookup to be refused, got \
         {status} with {refused}"
    );
    assert_eq!(
        message(&refused, "the lookup after the refused mint"),
        "You do not have access to this identity",
        "case \"the lookup after the refused mint\": expected the fixed sentence, got {refused}"
    );
}
