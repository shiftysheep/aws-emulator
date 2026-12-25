// SPDX-License-Identifier: CC0-1.0

//! The ONE rule that decides how a call addressed by an `EndpointId` the live
//! `AppInstanceUser` it names holds no endpoint under is refused.
//!
//! `DescribeAppInstanceUserEndpoint`, `UpdateAppInstanceUserEndpoint` and
//! `DeregisterAppInstanceUserEndpoint` are the operations addressed by an `EndpointId`, and
//! once the user is resolved the question they each have to answer is the same one: that
//! live user holds no endpoint under this id, so which error class and which sentence does
//! the refusal carry. What those handlers cannot share is the error ENUM — each operation's
//! generated enum is its own type — so the decision is stated here once and each handler
//! only wraps it in the variant of its own enum. A change to the rule is then made in one
//! place and the three answers cannot drift apart.
//!
//! An `EndpointId` is minted by the service and opaque to the caller, so an endpoint the
//! live user does not hold — deregistered, or never registered, or registered under another
//! user — is nothing this caller may read, write to or act on: the answer is the modelled
//! permanent refusal ([`unheld_endpoint_refusal`] — HTTP 403, naming no endpoint and no
//! reason) rather than a report on whether that endpoint ever existed, so a caller learns
//! nothing from it about which ids the service has minted.
//!
//! The class, the `Code` and the sentence are the crate's one permanent refusal, read from
//! where it is already stated ([`super::FORBIDDEN_CODE`], which every other handler serving
//! that refusal reads too, and [`super::FORBIDDEN_REQUEST_MESSAGE`]), so this rule states no
//! code and no sentence of its own: an endpoint-keyed call and a call addressed by an ARN
//! this store holds no live resource under cannot answer with different `Code`s, which is
//! the member a client branches on.
//!
//! The rule covers the `EndpointId` and nothing before it: the owning `AppInstanceUserArn`
//! is the caller's own choice rather than anything this service minted, so each of the three
//! operations resolves that ARN FIRST, through the crate's unresolved-ARN rule
//! ([`super::unresolved_arn`]), and reaches this one only for a user it does hold.
//!
//! Reads only: the rule itself asks the store nothing and writes nothing; which endpoints a
//! user holds is read by the handler, through the accessor its own call needs.

use super::{FORBIDDEN_CODE, FORBIDDEN_REQUEST_MESSAGE};

/// The modelled `ForbiddenException` (HTTP 403) an `EndpointId` the addressed live
/// `AppInstanceUser` holds no endpoint under earns, as the two members it carries.
///
/// The `Code` and the `Message` rather than an error value: each operation's generated error
/// enum is its own type, so the handler that serves the call wraps these in the forbidden
/// variant of its OWN enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnheldEndpointRefusal {
    /// The refusal's `Code` member, which is what a client branches on.
    pub code: &'static str,
    /// The refusal's `Message` member.
    pub message: &'static str,
}

/// THE statement of the rule: how every endpoint-keyed operation of this service answers an
/// `EndpointId` the live `AppInstanceUser` it was addressed to holds no endpoint under.
#[must_use]
pub fn unheld_endpoint_refusal() -> UnheldEndpointRefusal {
    UnheldEndpointRefusal {
        code: FORBIDDEN_CODE,
        message: FORBIDDEN_REQUEST_MESSAGE,
    }
}
