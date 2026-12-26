// SPDX-License-Identifier: CC0-1.0

//! What this endpoint reports for a LOGIN PROVIDER value outside a bound the model states —
//! the provider NAMES `UnlinkIdentity` unlinks, and the TOKEN a `Logins` entry presents.
//!
//! Two rules, each read off this endpoint's recorded refusals:
//!
//! * a provider NAME is admitted by the length this endpoint enforces on one — 1 to 2048
//!   characters, wider than the 128 `IdentityProviderName` declares
//!   (`smithy_query(query="shape",shape="LoginsList,IdentityProviderName")`) — and a name
//!   WITHIN it reaches the operation, which answers it for what it names: a name no provider
//!   could be known by is the modelled `InvalidParameterException`, "Please provide a valid
//!   public provider". Only a name OUTSIDE that length is a constraint violation: HTTP 400
//!   `ValidationException` with ONE clause at the list member, quoting the list the request
//!   carried and the bounds its entries were held to. The same spread the one other member
//!   whose provider names run long is admitted by
//!   (`crate::role_mapping_provider_key_length`), which is why the figure is one and not two.
//! * a constraint a `Logins` TOKEN broke is stated at the MAP member, quoting the map the
//!   request carried — the entries as the caller sent them — and listing every requirement
//!   `IdentityProviderToken` declares. The clause reports the caller's own input back to that
//!   same caller, which is the one place an AWS constraint refusal states it.
//!
//! The rows span what each rule generalises over: the LENGTH of the name (on each bound of the
//! enforced length, one character past each, well past the maximum, and empty), whether the
//! name is one the pool federates, and for the token the SIZE of the value and how many
//! entries the map carries.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use serde_json::{json, Map, Value};

use crate::identity_pool_flow::{error_code, Emulator};

/// The length this endpoint enforces on a login provider NAME, as `(min, max)` — wider than
/// the `length 1..128` `IdentityProviderName` declares, and the one figure every member a
/// provider name reaches is held to (`provider_name_key_length`, which states it).
const ENFORCED_NAME_LENGTH: (usize, usize) =
    crate::provider_name_key_length::ENFORCED_PROVIDER_NAME_LENGTH;

/// The maximum the element SHAPE of the provider-name list declares, which this endpoint
/// admits names past.
const MODELLED_NAME_MAX: usize = 128;

/// The modelled maximum of `IdentityProviderToken`, the value shape of `LoginsMap`
/// (`smithy_query(query="shape",shape="LoginsMap")`: value `length 1..50000`).
const TOKEN_MAX: usize = 50_000;

/// The public provider the fixture pool federates and the identity below is linked through.
const PROVIDER: &str = "graph.facebook.com";

/// The token that login presents.
const TOKEN: &str = "provider-token";

/// How AWS words the refusal of a call that names no public provider it can act for.
const NO_PUBLIC_PROVIDER: &str = "Please provide a valid public provider";

/// The `message` member of a response body.
fn message(case: &str, body: &Value) -> String {
    body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a response carries a message: {body}"))
        .to_string()
}

/// A provider-shaped name of exactly `length` characters that names no provider of any pool: a
/// host, padded in its path segment, through the one helper every suite spells one with.
fn unfederated_name(length: usize) -> String {
    crate::provider_name_key_length::padded_provider_name("login.example.com/", length)
}

/// The clause a refusal states at the provider-name list for `rendered`, the list the request
/// carried: the bounds its entries were really held to, which are the ones this endpoint
/// enforces.
fn list_clause(rendered: &str) -> String {
    let (min, max) = ENFORCED_NAME_LENGTH;
    format!(
        "1 validation error detected: Value '[{rendered}]' at 'loginsToRemove' failed to satisfy \
         constraint: Member must satisfy constraint: [Member must have length less than or equal \
         to {max}, Member must have length greater than or equal to {min}]"
    )
}

/// The `UnlinkIdentity` request for `identity_id` presenting the fixture login and asking for
/// `logins_to_remove`.
fn unlink_request(identity_id: &str, logins_to_remove: Value) -> Value {
    json!({
        "IdentityId": identity_id,
        "Logins": { PROVIDER: TOKEN },
        "LoginsToRemove": logins_to_remove,
    })
}

/// What one row expects of the answer.
enum Answered {
    /// Served: the call reached the operation, which unlinked nothing.
    Served,
    /// Refused by the operation for the name it carries.
    NotAPublicProvider,
    /// Refused ahead of the operation, with the clause at the list member.
    OutsideTheEnforcedLength,
}

/// RULE: a provider name within the length this endpoint enforces reaches the operation, which
/// answers it for what it names; only a name outside that length is a constraint violation, and
/// the clause then states the bounds the name was held to.
#[tokio::test]
async fn a_provider_name_within_the_enforced_length_reaches_the_operation() {
    let emulator = Emulator::new();
    let pool_id = emulator
        .pool_with_providers("enforced-provider-name-length", true, &[PROVIDER])
        .await;
    let identity_id = emulator
        .identity(&pool_id, Some(json!({ PROVIDER: TOKEN })))
        .await;
    let (enforced_min, enforced_max) = ENFORCED_NAME_LENGTH;

    // (case, the names the call asks to unlink, what it earns)
    let rows: Vec<(&str, Vec<String>, Answered)> = vec![
        (
            "a federated provider the identity is not linked through",
            vec!["accounts.google.com".to_string()],
            Answered::Served,
        ),
        (
            "a name exactly on the maximum the element shape declares",
            vec![unfederated_name(MODELLED_NAME_MAX)],
            Answered::Served,
        ),
        (
            "a name one character past the element shape's maximum",
            vec![unfederated_name(MODELLED_NAME_MAX + 1)],
            Answered::NotAPublicProvider,
        ),
        (
            "a name well inside the enforced maximum",
            vec![unfederated_name(MODELLED_NAME_MAX * 4)],
            Answered::NotAPublicProvider,
        ),
        (
            "a name one character short of the enforced maximum",
            vec![unfederated_name(enforced_max - 1)],
            Answered::NotAPublicProvider,
        ),
        (
            "a name exactly on the enforced maximum",
            vec![unfederated_name(enforced_max)],
            Answered::NotAPublicProvider,
        ),
        (
            "a federated provider beside a name past the element shape's maximum",
            vec![
                PROVIDER.to_string(),
                unfederated_name(MODELLED_NAME_MAX + 1),
            ],
            Answered::NotAPublicProvider,
        ),
        (
            "a name one character past the enforced maximum",
            vec![unfederated_name(enforced_max + 1)],
            Answered::OutsideTheEnforcedLength,
        ),
        (
            "a name far past the enforced maximum",
            vec![unfederated_name(enforced_max * 2)],
            Answered::OutsideTheEnforcedLength,
        ),
        (
            "an empty name, under the enforced minimum",
            vec![String::new()],
            Answered::OutsideTheEnforcedLength,
        ),
    ];

    for (case, names, answered) in &rows {
        let (status, body) = emulator
            .call("UnlinkIdentity", &unlink_request(&identity_id, json!(names)))
            .await;
        let (expected_status, expected_code) = match answered {
            Answered::Served => (200, String::new()),
            Answered::NotAPublicProvider => (400, "InvalidParameterException".to_string()),
            Answered::OutsideTheEnforcedLength => (400, "ValidationException".to_string()),
        };
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {}",
            summarised(&body)
        );
        if !expected_code.is_empty() {
            assert!(
                error_code(&body).contains(&expected_code),
                "case {case:?}: expected {expected_code}, got {}",
                summarised(&body)
            );
        }
        match answered {
            Answered::Served => {}
            Answered::NotAPublicProvider => assert_eq!(
                message(case, &body),
                NO_PUBLIC_PROVIDER,
                "case {case:?}: expected AWS's sentence for a name no provider answers to"
            ),
            Answered::OutsideTheEnforcedLength => assert_eq!(
                message(case, &body),
                list_clause(&names.join(", ")),
                "case {case:?}: expected one clause at the list member, got {}",
                summarised(&body)
            ),
        }
    }

    // The enforced minimum is a bound on the NAME and not on the list: a call asking to remove
    // nothing is served, which is what makes the clauses above about the names themselves.
    let (status, body) = emulator
        .call("UnlinkIdentity", &unlink_request(&identity_id, json!([])))
        .await;
    assert_eq!(
        (status, enforced_min),
        (200, 1),
        "case \"an empty list\": expected HTTP 200, got {status} with {}",
        summarised(&body)
    );

    // Every call above left the identity's own login alone: the provider it is linked through
    // still resolves to it.
    let resolved = emulator
        .identity(&pool_id, Some(json!({ PROVIDER: TOKEN })))
        .await;
    assert_eq!(
        resolved, identity_id,
        "the fixture login still resolves to {identity_id}, got {resolved}"
    );
}

/// `body` with any quoted value cut to a length a failure message can carry, so a row probing a
/// long value does not print it whole.
fn summarised(body: &Value) -> String {
    cut(&body.to_string())
}

/// `text` cut to a length a failure message can carry, with what was cut named.
fn cut(text: &str) -> String {
    let held = 200;
    let characters = text.chars().count();
    if characters <= held * 2 {
        return text.to_string();
    }
    let head: String = text.chars().take(held).collect();
    let tail: String = text.chars().skip(characters - held).collect();
    format!("{head}…[{characters} characters]…{tail}")
}

/// Assert that `stated` is the clause `expected`, naming the case and printing both cut to a
/// length a failure message can carry — a row probes a value tens of thousands of characters
/// long, which no assertion should print whole.
fn assert_stated(case: &str, stated: &str, expected: &str) {
    assert!(
        stated == expected,
        "case {case:?}: expected {}, got {}",
        cut(expected),
        cut(stated)
    );
}

/// The requirements `IdentityProviderToken` declares, in the order a clause states them.
fn token_requirements() -> String {
    format!(
        "[Member must have length less than or equal to {TOKEN_MAX}, Member must have length \
         greater than or equal to 1]"
    )
}

/// The `Logins` map as a clause quotes it, in the order the table holding its entries is walked
/// — the shared rendering every clause of this service states a map through.
fn quoted_map(entries: &[(&str, &str)]) -> String {
    let rendered: Vec<String> = service_common::submitted_collections::hashed_entry_order(entries)
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// RULE: a constraint one of a `Logins` TOKEN broke is stated ONCE at the map member, quoting
/// the map the request carried and listing every requirement the token shape declares — the
/// caller's own entries, which is what an AWS constraint clause reports back.
#[tokio::test]
async fn a_constraint_a_login_token_broke_is_stated_at_the_map() {
    let emulator = Emulator::new();
    let pool_id = emulator
        .pool_with_providers("login-token-clause", true, &[PROVIDER, "accounts.google.com"])
        .await;

    let past_maximum = "z".repeat(TOKEN_MAX + 1);
    let far_past_maximum = "z".repeat(TOKEN_MAX * 2);
    let also_past_maximum = "y".repeat(TOKEN_MAX + 2);
    // The rows differ along what the rule generalises over: HOW FAR outside the shape the token
    // is (one character past the maximum, twice it, and empty, which is under the minimum), how
    // many entries the map carries and how many of them broke the shape.
    let rows: Vec<(&str, Vec<(&str, &str)>)> = vec![
        (
            "a token one character past its maximum",
            vec![(PROVIDER, past_maximum.as_str())],
        ),
        (
            "a token far past its maximum",
            vec![(PROVIDER, far_past_maximum.as_str())],
        ),
        (
            "an empty token, under its minimum",
            vec![(PROVIDER, "")],
        ),
        (
            "a token past its maximum beside an admitted one",
            vec![
                ("accounts.google.com", TOKEN),
                (PROVIDER, past_maximum.as_str()),
            ],
        ),
        (
            "two tokens past the maximum, which is still one validation error",
            vec![
                ("accounts.google.com", also_past_maximum.as_str()),
                (PROVIDER, past_maximum.as_str()),
            ],
        ),
    ];

    for (case, entries) in &rows {
        let mut logins = Map::new();
        for (provider, token) in entries {
            logins.insert((*provider).to_string(), json!(token));
        }
        let (status, body) = emulator
            .call(
                "GetId",
                &json!({"IdentityPoolId": &pool_id, "Logins": Value::Object(logins)}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {}",
            summarised(&body)
        );
        assert!(
            error_code(&body).contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {}",
            summarised(&body)
        );
        assert_stated(
            case,
            &message(case, &body),
            &format!(
                "1 validation error detected: Value '{}' at 'logins' failed to satisfy \
                 constraint: Map value must satisfy constraint: {}",
                quoted_map(entries),
                token_requirements()
            ),
        );
    }

    // A token INSIDE the bounds is served, so the clauses above are about the broken bound and
    // not about every token.
    let at_maximum = "z".repeat(TOKEN_MAX);
    let (status, body) = emulator
        .call(
            "GetId",
            &json!({"IdentityPoolId": &pool_id, "Logins": { PROVIDER: at_maximum }}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a token at its maximum\": expected HTTP 200, got {status} with {}",
        summarised(&body)
    );
}
