// SPDX-License-Identifier: CC0-1.0

//! The downscoping rule, read against every grant this service spends.
//!
//! One rule decides which scopes a token may be issued for: a grant naming no scope
//! restricts nothing, and otherwise every requested scope must already be carried by the
//! grant being spent. The same table runs through the two grants that each used to state
//! that rule for themselves — `CreateTokenWithIAM`'s token exchange, against the subject
//! token's scopes, and the refresh rotation, against the refresh grant's scopes (reached
//! from `CreateTokenWithIAM` and from `CreateToken` alike) — so a row that holds for one
//! grant holds for all of them.
//!
//! The harness (the emulator, `registered_client`, `assert_failure`) is the one the
//! device-flow suite beside this file already builds.

use std::collections::HashSet;

use serde_json::{json, Value};

use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;
use ssooidc::state::{GRANT_TYPE_DEVICE_CODE, GRANT_TYPE_REFRESH_TOKEN, GRANT_TYPE_TOKEN_EXCHANGE};

use crate::device_authorization_flow::{assert_failure, start_url, text, Emulator, REGION};

/// The route `CreateTokenWithIAM` is bound to: the `/token` path with the `aws_iam=t`
/// query literal the model's `@http` URI carries.
const IAM_TOKEN_PATH: &str = "/token?aws_iam=t";

/// One row of the table: the scopes the GRANT being spent carries, the scopes the request
/// asks for (`None` for a request that names no `scope` member at all), and the scopes the
/// service must grant — `None` when the request must be refused as too broad.
///
/// The scope strings themselves are opaque to the rule; `openid`, `aws` and
/// `sts:identity_context` are the ones `DEFAULT_IDENTITY_SCOPES` names from
/// `CreateTokenWithIAMRequest$scope`, and the rest are further scopes an application can
/// be registered with.
struct Row {
    case: &'static str,
    granted: &'static [&'static str],
    requested: Option<&'static [&'static str]>,
    expected: Option<&'static [&'static str]>,
}

/// The rule over the cases it generalises across: whether the grant carries scopes at all,
/// whether the request names a `scope` member, how many scopes it asks for, in which
/// order, and whether they are all, some or none of them carried by the grant.
const ROWS: &[Row] = &[
    Row {
        case: "a grant naming no scope restricts nothing",
        granted: &[],
        requested: Some(&["sso:account:access"]),
        expected: Some(&["sso:account:access"]),
    },
    Row {
        case: "a grant naming no scope, asked for several scopes",
        granted: &[],
        requested: Some(&["sso:account:access", "codewhisperer:completions"]),
        expected: Some(&["sso:account:access", "codewhisperer:completions"]),
    },
    Row {
        case: "a grant naming no scope and a request naming none",
        granted: &[],
        requested: None,
        expected: Some(&[]),
    },
    Row {
        case: "a request naming none keeps the grant's own scopes",
        granted: &["openid", "aws"],
        requested: None,
        expected: Some(&["openid", "aws"]),
    },
    Row {
        case: "an empty scope list names no scope",
        granted: &["openid"],
        requested: Some(&[]),
        expected: Some(&["openid"]),
    },
    Row {
        case: "a subset of the grant's scopes",
        granted: &["openid", "aws", "sts:identity_context"],
        requested: Some(&["openid", "aws"]),
        expected: Some(&["openid", "aws"]),
    },
    Row {
        case: "the grant's only scope",
        granted: &["openid"],
        requested: Some(&["openid"]),
        expected: Some(&["openid"]),
    },
    Row {
        case: "every scope the grant carries, in the other order",
        granted: &["openid", "aws"],
        requested: Some(&["aws", "openid"]),
        expected: Some(&["aws", "openid"]),
    },
    Row {
        case: "one scope the grant does not carry",
        granted: &["openid", "aws"],
        requested: Some(&["sts:identity_context"]),
        expected: None,
    },
    Row {
        case: "one carried scope and one the grant does not carry",
        granted: &["openid", "aws"],
        requested: Some(&["aws", "codewhisperer:completions"]),
        expected: None,
    },
    Row {
        case: "several scopes, none of them carried",
        granted: &["openid"],
        requested: Some(&["aws", "sts:identity_context"]),
        expected: None,
    },
];

/// `scopes` as a JSON list of strings.
pub(crate) fn scope_list(scopes: &[&str]) -> Value {
    Value::Array(scopes.iter().map(|scope| json!(scope)).collect())
}

/// `scopes` as a set, which is how a granted set is compared: the granted list carries no
/// order contract.
pub(crate) fn scope_set(scopes: &[&str]) -> HashSet<String> {
    scopes.iter().map(|scope| (*scope).to_string()).collect()
}

/// The scopes a response reports it granted. An absent `scope` is the empty set: the
/// member is written only for a token that carries scopes.
pub(crate) fn granted_scopes(case: &str, body: &Value) -> HashSet<String> {
    match &body["scope"] {
        Value::Null => HashSet::new(),
        Value::Array(scopes) => scopes
            .iter()
            .map(|scope| {
                scope
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: expected scope strings in {body}"))
                    .to_string()
            })
            .collect(),
        other => panic!("case {case:?}: expected a `scope` list, got {other} in {body}"),
    }
}

/// The scopes the access token `access_token` is recorded with, for the operation whose
/// response carries no `scope` member of its own.
pub(crate) fn persisted_scopes(
    emulator: &Emulator,
    case: &str,
    access_token: &str,
) -> HashSet<String> {
    let state = emulator.state();
    let store = state.lock();
    let token = store
        .access_tokens
        .get(access_token)
        .unwrap_or_else(|| panic!("case {case:?}: the minted access token must be on record"));
    token.scopes.iter().cloned().collect()
}

/// Merge `extra` over a request body.
fn with_scope(mut body: Value, requested: Option<&[&str]>) -> Value {
    if let Some(requested) = requested {
        body["scope"] = scope_list(requested);
    }
    body
}

/// Register a client and run the device flow for it, bounding the token it ends in by
/// `scope` when one is named: start -> the user approves the user code -> poll.
///
/// Returns the registration's `clientId`/`clientSecret` and the token response.
async fn flow_token(
    emulator: &Emulator,
    registration: Value,
    scope: Option<&[&str]>,
) -> (String, String, Value) {
    let (client_id, client_secret) = emulator.registered_client(registration).await;
    let (status, started) = emulator
        .start_device_authorization(&json!({
            "clientId": client_id,
            "clientSecret": client_secret,
            "startUrl": start_url(),
        }))
        .await;
    assert_eq!(status, 200, "StartDeviceAuthorization answered {started}");
    emulator.approve(&text(&started, "userCode"));
    let poll = with_scope(
        json!({
            "clientId": client_id,
            "clientSecret": client_secret,
            "grantType": GRANT_TYPE_DEVICE_CODE,
            "deviceCode": text(&started, "deviceCode"),
        }),
        scope,
    );
    let (status, token) = emulator.create_token(&poll).await;
    assert_eq!(status, 200, "the approved poll answered {token}");
    (client_id, client_secret, token)
}

/// A grant carrying exactly `granted`, held by a registration that allows `allowed`, so
/// what the request is measured against is the GRANT and not the registration.
///
/// A grant carrying no scope is minted by a registration that names none and a poll that
/// asks for none; a grant carrying some is narrowed at the poll.
async fn grant_carrying(
    emulator: &Emulator,
    client_name: &str,
    granted: &[&str],
    allowed: &[&str],
) -> (String, String, Value) {
    if granted.is_empty() {
        flow_token(emulator, json!({"clientName": client_name}), None).await
    } else {
        flow_token(
            emulator,
            json!({"clientName": client_name, "scopes": scope_list(allowed)}),
            Some(granted),
        )
        .await
    }
}

/// The registration a refresh row needs: every scope the grant carries plus every scope
/// the request asks for, so the registration restricts nothing the row is about.
fn allowed_for(row: &Row) -> Vec<&'static str> {
    let mut allowed: Vec<&'static str> = row.granted.to_vec();
    for scope in row.requested.unwrap_or(&[]) {
        if !allowed.contains(scope) {
            allowed.push(scope);
        }
    }
    allowed
}

/// Assert a refusal of a too-broad request: `InvalidScopeException` with the OAuth 2.0
/// `invalid_scope` code, the one refusal both grants answer with.
fn assert_too_broad(case: &str, status: u16, body: &Value) {
    assert_failure(
        case,
        status,
        body,
        400,
        "InvalidScopeException",
        "invalid_scope",
    );
}

/// RULE: a token exchange is granted only scopes the subject token being spent already
/// carries, a subject token carrying no scope restricts nothing, and a request naming no
/// scope keeps the subject token's own scopes.
#[tokio::test]
async fn a_token_exchange_is_bounded_by_the_subject_tokens_scopes() {
    for row in ROWS {
        let emulator = Emulator::new();
        // The subject's registration fixes what its access token carries.
        let (_, _, subject) =
            grant_carrying(&emulator, "subject-app", row.granted, row.granted).await;
        // The requester restricts nothing of its own, so the subject token's scopes are
        // what the request is measured against.
        let (requester_id, _) = emulator
            .registered_client(json!({"clientName": "requesting-app"}))
            .await;

        let body = with_scope(
            json!({
                "clientId": requester_id,
                "grantType": GRANT_TYPE_TOKEN_EXCHANGE,
                "subjectToken": text(&subject, "accessToken"),
            }),
            row.requested,
        );
        let (status, response) = emulator.post(IAM_TOKEN_PATH, REGION, &body).await;

        match row.expected {
            Some(expected) => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected HTTP 200, got {status} with {response}",
                    row.case
                );
                assert_eq!(
                    granted_scopes(row.case, &response),
                    scope_set(expected),
                    "case {:?}: expected the scopes {expected:?} to be granted, got {response}",
                    row.case
                );
            }
            None => assert_too_broad(row.case, status, &response),
        }
    }
}

/// RULE: the same rule, against the refresh grant being rotated by `CreateTokenWithIAM`:
/// a rotation is granted only scopes the grant carries, a grant carrying no scope
/// restricts nothing, and a request naming no scope keeps the grant's own scopes.
#[tokio::test]
async fn a_refresh_through_create_token_with_iam_is_bounded_by_its_grant() {
    for row in ROWS {
        let emulator = Emulator::new();
        let allowed = allowed_for(row);
        let (client_id, _, held) =
            grant_carrying(&emulator, "refreshing-cli", row.granted, &allowed).await;

        let body = with_scope(
            json!({
                "clientId": client_id,
                "grantType": GRANT_TYPE_REFRESH_TOKEN,
                "refreshToken": text(&held, "refreshToken"),
            }),
            row.requested,
        );
        let (status, response) = emulator.post(IAM_TOKEN_PATH, REGION, &body).await;

        match row.expected {
            Some(expected) => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected HTTP 200, got {status} with {response}",
                    row.case
                );
                assert_eq!(
                    granted_scopes(row.case, &response),
                    scope_set(expected),
                    "case {:?}: expected the scopes {expected:?} to be granted, got {response}",
                    row.case
                );
            }
            None => assert_too_broad(row.case, status, &response),
        }
    }
}

/// RULE: the same rule again, against the refresh grant being rotated by `CreateToken` —
/// the other caller of the one rotation path — whose response carries no `scope`, so the
/// scopes it granted are read off the token it minted.
#[tokio::test]
async fn a_refresh_through_create_token_is_bounded_by_its_grant() {
    for row in ROWS {
        let emulator = Emulator::new();
        let allowed = allowed_for(row);
        let (client_id, client_secret, held) =
            grant_carrying(&emulator, "refreshing-cli", row.granted, &allowed).await;

        let body = with_scope(
            json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "grantType": GRANT_TYPE_REFRESH_TOKEN,
                "refreshToken": text(&held, "refreshToken"),
            }),
            row.requested,
        );
        let (status, response) = emulator.create_token(&body).await;

        match row.expected {
            Some(expected) => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected HTTP 200, got {status} with {response}",
                    row.case
                );
                assert_eq!(
                    persisted_scopes(&emulator, row.case, &text(&response, "accessToken")),
                    scope_set(expected),
                    "case {:?}: expected the scopes {expected:?} to be granted, got {response}",
                    row.case
                );
            }
            None => assert_too_broad(row.case, status, &response),
        }
    }
}
