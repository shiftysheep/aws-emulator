// SPDX-License-Identifier: CC0-1.0

//! WHO an integration's backend call is made as when the api's record asks for the CALLER's
//! own identity, and what that identity's own permissions make of it.
//!
//! `Integration$credentials` words three choices: "to specify an IAM role, specify the role's
//! Amazon Resource Name (ARN). To require that the caller's identity be passed through from the
//! request, specify the string `arn:aws:iam::*:user/*`. To use resource-based permissions on
//! supported Amazon Web Services services, specify null". The first and the third are read
//! where the call is placed — a role is assumed ([`super::aws_integration`]) and a record naming
//! none has the call made as this service's own principal, which the BACKEND's own resource
//! policy admits. This module owns the middle one.
//!
//! A passthrough makes the backend call AS THE REQUEST'S OWN PRINCIPAL, so what admits it is
//! that principal's own permissions: the identity-based policy documents in force on it, the
//! scope its credential was minted with and the boundary that caps them — never a role (there
//! is none to assume) and never the grant the backend's resource policy carries this SERVICE
//! (the call is not made as this service). That is one question, asked through the one
//! evaluation order this crate has for a caller
//! ([`super::execute_api_authorization::refusing_reason`]), so the identity gate at the api's
//! own front door and the gate on the call its integration then makes cannot read one document
//! differently.
//!
//! Nothing is refused on evidence this emulator does not have. A call whose request
//! AUTHENTICATED NO PRINCIPAL — every method whose `authorizationType` is not `AWS_IAM`, and
//! every invocation simulated through `TestInvokeMethod` — has no identity for this module to
//! decide about, so the call is made exactly as it was before: such a request is not evidence
//! that the caller may not make it.

use ::service_common::iam_authorization::{self as iam, Decision};

use super::execute_api_authorization::{published_keys, refusing_reason, SigningCaller};

/// The `credentials` spelling that asks for the caller's identity to be passed through, read
/// from the operation that STORES the member (`crate::ops::put_integration::CALLER_CREDENTIALS`)
/// rather than spelled again here.
const CALLER_CREDENTIALS: &str = crate::ops::put_integration::CALLER_CREDENTIALS;

/// Whether `credentials` asks for the CALLER's own identity to be passed through.
///
/// Surrounding space is not part of the value, the same reading the role beside it takes
/// (`super::lambda_proxy::stated_role`), so one record is read one way whichever of the two
/// questions is put to it.
pub(super) fn passes_the_caller_through(credentials: Option<&str>) -> bool {
    credentials.map(str::trim) == Some(CALLER_CREDENTIALS)
}

/// Why the identity this request speaks for may not perform `action` on `resource`, or `None`
/// when the call is admitted.
///
/// `caller` is the principal the request was authenticated as, and `None` for a request that
/// authenticated nobody — which refuses nothing, for the reason the module docs give.
/// `resource_said` is what the BACKEND resource's own policy states about this principal, where
/// the plane placing the call reads one at all; a backend whose document is not read passes
/// [`Decision::NotStated`], exactly as the role check beside it decides on the identity's
/// documents alone.
///
/// The sentence is this emulator's diagnosis for its own log, not an answer a caller is served:
/// every plane that asks words its caller's refusal itself.
pub(super) fn withholds(
    caller: Option<&SigningCaller>,
    action: &str,
    resource: &str,
    resource_said: Decision,
) -> Option<String> {
    let caller = caller?;
    let context = caller.conditions();
    let published = published_keys(&context);
    let request = iam::Request::new(action, resource, caller.spellings())
        .with_context(&context)
        .with_published_keys(&published);
    let reason = refusing_reason(caller, &request, action, resource_said)?;
    Some(format!(
        "the caller {principal} the integration passes through is allowed no {action} on \
         {resource}: {reason}",
        principal = caller.arn
    ))
}

/// The principal a refusal of such a call NAMES: the caller's own ARN, as
/// `sts:GetCallerIdentity` reports it, because the call would have been made as that principal
/// rather than as a session of a role ([`super::aws_integration::acting_principal`] names the
/// role's).
///
/// Empty for a request that authenticated nobody, which names no principal at all.
pub(super) fn acting_principal(caller: Option<&SigningCaller>) -> String {
    caller
        .map(|caller| caller.arn.clone())
        .unwrap_or_default()
}
