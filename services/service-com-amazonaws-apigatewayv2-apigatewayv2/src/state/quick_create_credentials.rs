// SPDX-License-Identifier: CC0-1.0

//! WHAT the quick-create `CredentialsArn` of an api may name, and the sentence a value that
//! names something else is refused with.
//!
//! "This property is part of quick create. It specifies the credentials required for the
//! integration, if any… To specify an IAM Role for API Gateway to assume, use the role's
//! Amazon Resource Name (ARN). To require that the caller's identity be passed through from
//! the request, specify arn:aws:iam::*:user/*" (`CreateApi$CredentialsArn`). So the member
//! names an IAM ROLE, and the one other value it may carry is the fixed pass-through form the
//! member documents — a value that names no role but states that the integration is invoked as
//! whoever called it.
//!
//! That pass-through is a property of the INTEGRATION quick create builds, not of the member:
//! it is the form a Lambda proxy integration admits, and quick create builds one for an HTTP
//! api alone ("Supported only for HTTP APIs"). An api of another protocol synthesizes no
//! integration at all ([`crate::ops::create_api`]), so the only thing its credentials value can
//! be is the name of a role, and a pass-through form there states a behaviour nothing would
//! perform.
//!
//! A module of its own under [`crate::state`], because the form is read where an api is minted
//! and where a quick-created integration's credentials are replaced, and both have to refuse
//! the same values with the same words. WHETHER the member configures anything on this api is
//! quick create's own question — on an api of another protocol it configures nothing — and the
//! FORM is weighed either way, because a malformed name is a malformed name whatever the service
//! would have done with it.

use super::*;

/// The fixed value `CreateApi$CredentialsArn` documents for "require that the caller's identity
/// be passed through from the request": a wildcard name of every caller rather than the name of
/// one role, which is why it is a literal here and not an ARN this service parses.
pub const CALLER_PASS_THROUGH_CREDENTIALS: &str = "arn:aws:iam::*:user/*";

/// How API Gateway words the refusal of a credentials value that is not the name of a role.
///
/// Fixed text in full: it echoes neither the value the request sent nor the form a role ARN
/// takes — what the caller is told is that the member names a role.
pub const INVALID_ROLE_ARN: &str = "Invalid role ARN";

/// `Ok(())`, or why the credentials this request names cannot be stored — the message for the
/// writing operation's `BadRequestException`.
///
/// `credentials_arn` is the value the request carried. A member the request left out, and one
/// carried with nothing in it, names no credentials at all: an integration may carry none ("To
/// use resource-based permissions on supported AWS services, specify null"), so neither is
/// weighed here.
///
/// A value that IS carried names a role ([`::service_common::iam_role::is_role_arn`], the
/// tree's one reading of that form, which accepts a role of any account because whether IAM
/// holds it is that account's question). The documented pass-through form is admitted beside it
/// only where quick create builds the integration that admits it, which is an HTTP api.
pub fn validate_quick_create_credentials(
    protocol_type: &str,
    credentials_arn: Option<&str>,
) -> Result<(), String> {
    let Some(credentials_arn) = credentials_arn.filter(|arn| !arn.trim().is_empty()) else {
        return Ok(());
    };
    if ::service_common::iam_role::is_role_arn(credentials_arn) {
        return Ok(());
    }
    if protocol_type == HTTP_PROTOCOL_TYPE && credentials_arn == CALLER_PASS_THROUGH_CREDENTIALS {
        return Ok(());
    }
    Err(INVALID_ROLE_ARN.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the member names an IAM role, and the documented pass-through form beside it only
    /// on the api whose quick create builds an integration that admits one.
    #[test]
    fn only_a_role_name_and_the_documented_pass_through_are_admitted() {
        let account = ::emulator_server::emulator_account_id();
        let role = format!("arn:aws:iam::{account}:role/apigw-quick-create");
        let path_role = format!("arn:aws:iam::{account}:role/service-role/apigw");
        let other_account_role = "arn:aws:iam::123456789012:role/apigw".to_string();
        let rows: &[(&str, Option<&str>, bool, bool)] = &[
            ("no credentials at all", None, true, true),
            ("credentials carried empty", Some(""), true, true),
            ("a role of this account", Some(&role), true, true),
            ("a role under a path", Some(&path_role), true, true),
            ("a role of another account", Some(&other_account_role), true, true),
            (
                "the documented caller pass-through form",
                Some(CALLER_PASS_THROUGH_CREDENTIALS),
                true,
                false,
            ),
            (
                "an IAM user",
                Some("arn:aws:iam::123456789012:user/engineer"),
                false,
                false,
            ),
            (
                "a resource of another service",
                Some("arn:aws:lambda:us-west-2:123456789012:function:handler"),
                false,
                false,
            ),
            ("a bare role name", Some("apigw-quick-create"), false, false),
            ("a value that is no ARN", Some("role"), false, false),
        ];
        for (case, credentials, admitted_for_http, admitted_for_websocket) in rows {
            for (protocol, admitted) in [
                (HTTP_PROTOCOL_TYPE, *admitted_for_http),
                (WEBSOCKET_PROTOCOL_TYPE, *admitted_for_websocket),
            ] {
                let answer = validate_quick_create_credentials(protocol, *credentials);
                assert_eq!(
                    answer.is_ok(),
                    admitted,
                    "case {case:?} on a {protocol} api: expected admitted={admitted}, got \
                     {answer:?}"
                );
                if !admitted {
                    assert_eq!(
                        answer.err().as_deref(),
                        Some(INVALID_ROLE_ARN),
                        "case {case:?} on a {protocol} api: the refusal states the member names \
                         a role"
                    );
                }
            }
        }
    }
}
