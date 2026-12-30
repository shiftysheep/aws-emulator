// SPDX-License-Identifier: CC0-1.0

//! The IAM Identity Center application a registration was entitled by, and what it
//! restricts that registration to.
//!
//! `entitledApplicationArn` "is used to define administrator-managed configuration for
//! public client access to resources. At authorization, the scopes, grants, and redirect
//! URI available to this client will be restricted by this application resource"
//! (`RegisterClientRequest$entitledApplicationArn`). The registration records the ARN it
//! was given ([`super::OidcClient::entitled_application_arn`]); the application itself is
//! IAM Identity Center's own record, with its own access scopes, grants and authentication
//! methods, so nothing of it is copied here — it is read where it lives, in this same
//! process, at the moment the restriction is applied, which is how a configuration an
//! administrator changes after the registration still governs the next authorization.
//!
//! Of the three things that sentence restricts, the SCOPES are the one this API computes:
//! a token this service issues carries scopes, and the scopes it may carry are read here.
//! The grants and the redirect URI are restricted where a user agent is sent and a code is
//! redeemed — the authorization endpoint, which is not an operation of this API — so there
//! is nothing of them here to restrict.
//!
//! An in-process read: no listener, no outbound connection, nothing off the host.

use std::time::SystemTime;

use ::service_com_amazonaws_ssoadmin_swbexternalservice as identity_center;

/// The access scopes the registration `client_id` is restricted to by the application it
/// was entitled by, or no scope at all when nothing restricts it: a registration that named
/// no `entitledApplicationArn`, an ARN that names no application of this account, or an
/// application an administrator configured no access scope on. An empty set restricts
/// nothing, the reading [`super::scopes_within_grant`] gives every other granted set.
///
/// This store's lock is taken only to read the registration's ARN and is RELEASED before
/// IAM Identity Center's own records are: this service reads other services' state and none
/// of them reads this one, so no request ever holds two of these locks at once.
pub fn registration_entitled_scopes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsSsooidcAwsssooidcserviceState>,
    client_id: &str,
    region: &str,
    now: SystemTime,
) -> Vec<String> {
    // The registration is resolved through the one reader that applies its own expiry
    // ([`super::ComAmazonawsSsooidcAwsssooidcserviceState::live_client`]): a `clientId`
    // past the instant it was stated to become invalid names no registration here, so
    // there is no `entitledApplicationArn` of it to read.
    let entitled_by = state
        .lock()
        .live_client(client_id, now)
        .and_then(|client| client.entitled_application_arn.clone());
    match entitled_by {
        Some(application_arn) => {
            entitled_application_scopes(engine, &application_arn, region, now)
        }
        None => Vec::new(),
    }
}

/// The access scopes the IAM Identity Center application `application_arn` is configured
/// with, in the order that service holds them, or no scope at all when the ARN names no
/// application of this account — or when IAM Identity Center is not reachable, which
/// restricts nothing rather than refusing an authorization for a fact this service could
/// not read.
pub fn entitled_application_scopes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    application_arn: &str,
    region: &str,
    now: SystemTime,
) -> Vec<String> {
    let Some(identity_center) = identity_center::state::service_state(engine) else {
        return Vec::new();
    };
    let mut identity_center = identity_center.lock();
    // The account's IAM Identity Center enablement is decided by the first request that
    // needs an instance — an application belongs to one — and the same call applies every
    // transition the clock already owes those instances, so this resolves the same
    // application a read at this instant would.
    identity_center.on_request(region, now);
    identity_center
        .application(application_arn)
        .map(|application| application.access_scopes.keys().cloned().collect())
        .unwrap_or_default()
}

/// `scopes` restricted to those `restricted_to` allows: a restriction naming no scope
/// restricts nothing, and otherwise only the scopes it carries are kept.
///
/// The companion of [`super::scopes_within_grant`], which decides whether a REQUESTED set
/// is within a restriction; this one narrows a set that was not requested scope by scope.
pub fn scopes_restricted_to(scopes: Vec<String>, restricted_to: &[String]) -> Vec<String> {
    if restricted_to.is_empty() {
        return scopes;
    }
    scopes
        .into_iter()
        .filter(|scope| restricted_to.contains(scope))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A set as the helper takes it.
    fn owned(scopes: &[&str]) -> Vec<String> {
        scopes.iter().map(|scope| (*scope).to_string()).collect()
    }

    /// One row: the case, the set, the restriction, and what is left of the set.
    struct Row {
        case: &'static str,
        scopes: &'static [&'static str],
        restricted_to: &'static [&'static str],
        expected: &'static [&'static str],
    }

    /// RULE: a restriction naming no scope restricts nothing, and otherwise a set is
    /// narrowed to exactly the scopes the restriction carries.
    #[test]
    fn a_set_is_narrowed_to_what_the_restriction_carries() {
        let rows: &[Row] = &[
            Row {
                case: "no restriction at all",
                scopes: &["openid", "aws"],
                restricted_to: &[],
                expected: &["openid", "aws"],
            },
            Row {
                case: "nothing to narrow",
                scopes: &[],
                restricted_to: &["openid"],
                expected: &[],
            },
            Row {
                case: "every scope allowed",
                scopes: &["openid", "aws"],
                restricted_to: &["aws", "openid"],
                expected: &["openid", "aws"],
            },
            Row {
                case: "one scope allowed",
                scopes: &["openid", "aws"],
                restricted_to: &["aws"],
                expected: &["aws"],
            },
            Row {
                case: "no scope allowed",
                scopes: &["openid", "aws"],
                restricted_to: &["sts:identity_context"],
                expected: &[],
            },
            Row {
                case: "a restriction wider than the set",
                scopes: &["openid"],
                restricted_to: &["openid", "aws"],
                expected: &["openid"],
            },
        ];
        for row in rows {
            let narrowed = scopes_restricted_to(owned(row.scopes), &owned(row.restricted_to));
            assert_eq!(
                narrowed,
                owned(row.expected),
                "case {:?}: expected {:?}, got {narrowed:?}",
                row.case,
                row.expected
            );
        }
    }
}
