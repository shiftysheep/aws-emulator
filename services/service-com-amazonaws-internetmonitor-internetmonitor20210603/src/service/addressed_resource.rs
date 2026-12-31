// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request that ADDRESSES a resource by an identifier no
//! resource of this service can carry.
//!
//! Every operation of this service but `CreateMonitor` and the tag plane names the resource
//! it is about in the request URI — `/v20210603/Monitors/{MonitorName}` and the paths under
//! it, and `/v20210603/InternetEvents/{EventId}` (`smithy_query(query="digest")` lists each
//! one's `http.uri`). That identifier is the ADDRESS of the resource the call is about,
//! read off the request line before any body is, and one carrying a character the model's
//! pattern for it does not admit addresses no resource at all. Internet Monitor refuses
//! such a request with the `ValidationException` (HTTP 400) every one of those operations
//! models, stating the class of the failure in the sentence it words THAT identifier with
//! and naming neither the rejected value nor the pattern.
//!
//! This module owns the rule itself; each identifier it covers states its own half in its
//! own module ([`super::addressed_monitor`], [`super::addressed_internet_event`]), so a
//! new addressed identifier is one more [`AddressedIdentifier`] in [`RULES`] rather than a
//! second copy of the walk.
//!
//! A value outside a modelled constraint in the request BODY is a different refusal, and
//! stays one: it is answered with HTTP 400, `BadRequestException` and
//! [`crate::state::INVALID_REQUEST_BODY_MESSAGE`] — the wording `crate::service`'s refusal
//! seam gives that whole class. `CreateMonitor`, the one operation carrying `MonitorName`
//! in its body rather than its URI, therefore keeps that body refusal for a name outside
//! the same pattern: what it carries is a value of the body, not the address of the call.
//! So does a LENGTH bound on an addressed identifier, which rejects no character the
//! identifier cannot carry.
//!
//! An identifier that IS admissible and names nothing is a third thing again: the request
//! is well-formed and the lookup MISSES, which the operation's own handler reports as the
//! not-found condition it is (`crate::state::internet_event_not_found_message`,
//! `crate::state::monitor_not_found_message`).
//!
//! What this module does NOT decide: the pattern, which it reads off the model-derived
//! member schema rather than restating, and the status and envelope of the refusal, which
//! stay with the framework's own refusal renderer (`refusal_response`) — the same one
//! `Service::override_refusal` words the body refusal through. Only the error code and the
//! message are this service's choice.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Refused, Service};

/// The error code this service refuses an unaddressable identifier with: the modelled 400
/// of every operation that addresses a resource by one.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One identifier a request URI addresses a resource by: where it sits in the path, how the
/// model constrains it, and the sentence this service refuses a value no resource can carry
/// with.
pub struct AddressedIdentifier {
    /// The path segments that precede the identifier, from the model's `http.uri`.
    pub prefix: &'static [&'static str],
    /// The identifier's validation path, as the framework's constraint walk spells one: the
    /// lowerCamel of the Smithy member name.
    pub member_path: &'static str,
    /// Every constraint the model declares on the identifier that the value fails, measured
    /// through the member's own generated schema rather than a pattern restated here.
    pub violations: fn(&str) -> Vec<Violation>,
    /// The sentence this service refuses a value outside the identifier's pattern with.
    pub message: &'static str,
}

/// The identifiers this service's URIs address a resource by.
///
/// `MonitorName` is addressed by every monitor-side operation (`/v20210603/Monitors/…`) and
/// `EventId` by `GetInternetEvent` (`/v20210603/InternetEvents/…`). A health event is
/// addressed THROUGH its monitor, so its path's first segments are the monitor's and the
/// monitor's own name is what this layer measures there.
pub const RULES: &[AddressedIdentifier] = &[
    super::addressed_monitor::RULE,
    super::addressed_internet_event::RULE,
];

/// The identifier `path` addresses a resource by — the rule it falls under and the value it
/// carries, percent-escapes resolved — or `None` when the path addresses no single resource
/// (a collection itself, the tag plane).
fn addressed_identifier(path: &str) -> Option<(&'static AddressedIdentifier, String)> {
    RULES.iter().find_map(|rule| {
        for (index, declared) in rule.prefix.iter().enumerate() {
            if ::service_common::nth_path_segment(path, index) != Some(*declared) {
                return None;
            }
        }
        let segment = ::service_common::nth_path_segment(path, rule.prefix.len())?;
        (!segment.is_empty()).then(|| (rule, ::service_common::percent_decode_path_label(segment)))
    })
}

/// The violations that make `value` unaddressable under `rule`: the ones reporting a
/// character the model's pattern for that identifier does not admit.
///
/// A value that fails a different constraint — a length bound — is not this refusal: it
/// stays the input-validation class the framework's own refusal answers.
pub fn unaddressable(rule: &AddressedIdentifier, value: &str) -> Vec<Violation> {
    (rule.violations)(value)
        .into_iter()
        .filter(|violation| {
            violation.path == rule.member_path
                && matches!(violation.kind, ViolationKind::Pattern(_))
        })
        .collect()
}

/// This service's refusal of `req`, when the identifier its URI addresses a resource by
/// carries a character no such identifier can; `None` for every other request, which is
/// served.
///
/// The envelope and the status come from the framework's refusal renderer, so this refusal
/// is rendered exactly as the one `Service::override_refusal` words.
pub fn refusal(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let (rule, value) = addressed_identifier(::service_common::uri_path(req.uri()))?;
    let violations = unaddressable(rule, &value);
    if violations.is_empty() {
        return None;
    }
    Some(svc.definition().refusal_response(
        ProtocolError::Invalid(violations),
        Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message: rule.message.to_string(),
        }),
        req,
    ))
}

/// Serves a request through the service's envelope — so the framework still owns the whole
/// deserialize → validate → handle → serialize sequence — unless the resource its URI
/// addresses cannot be named at all, in which case it is refused on its address before the
/// operation it names runs.
pub struct AddressedResourceOperation {
    /// The wrapper this one delegates to, held in a field because
    /// [`ErasedOperation::run`] borrows the operation it runs for the whole call.
    envelope: super::enforced_bounds::EnforcedBoundsOperation,
}

impl AddressedResourceOperation {
    /// The wrapper, built once by the service that hands it back from
    /// `Service::override_operation`.
    pub fn new() -> Self {
        Self {
            envelope: super::enforced_bounds::EnforcedBoundsOperation::new(),
        }
    }
}

impl Default for AddressedResourceOperation {
    fn default() -> Self {
        Self::new()
    }
}

impl ErasedOperation for AddressedResourceOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The refusal goes through the envelope's own rewrite too, so it names its
            // exception in `code` exactly as every other failure of this service does.
            match refusal(svc, req) {
                Some(refused) => super::error_code::with_error_code(refused),
                None => self.envelope.run(svc, req, ctx).await,
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", which is the
        // operation the envelope this wrapper delegates to serves, so its model-declared
        // schemes decide and this wrapper cannot weaken them.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The member path of the identifier `path` addresses, with the value it carries.
    fn addressed(path: &str) -> Option<(&'static str, String)> {
        addressed_identifier(path).map(|(rule, value)| (rule.member_path, value))
    }

    /// RULE: the identifier a request addresses is the segment after the collection its
    /// model binds, percent-escapes resolved — and a path that addresses no single resource
    /// has none. One row per addressed collection, plus the paths under one.
    #[test]
    fn the_addressed_identifier_is_the_segment_after_the_collection() {
        for (case, path, expected) in [
            (
                "a monitor",
                "/v20210603/Monitors/probe-1",
                Some(("monitorName", "probe-1")),
            ),
            (
                "a monitor's queries",
                "/v20210603/Monitors/probe-1/Queries",
                Some(("monitorName", "probe-1")),
            ),
            (
                "a query of a monitor",
                "/v20210603/Monitors/probe-1/Queries/abc/Status",
                Some(("monitorName", "probe-1")),
            ),
            (
                "an escaped monitor name",
                "/v20210603/Monitors/probe%7Ex",
                Some(("monitorName", "probe~x")),
            ),
            ("the monitor collection", "/v20210603/Monitors", None),
            (
                "the monitor collection, trailing slash",
                "/v20210603/Monitors/",
                None,
            ),
            (
                "an internet event",
                "/v20210603/InternetEvents/e-1",
                Some(("eventId", "e-1")),
            ),
            (
                "an escaped internet event id",
                "/v20210603/InternetEvents/e%7E1",
                Some(("eventId", "e~1")),
            ),
            ("the internet-event feed", "/v20210603/InternetEvents", None),
            (
                "the internet-event feed, trailing slash",
                "/v20210603/InternetEvents/",
                None,
            ),
            ("the tag plane", "/tags/arn%3Aaws%3A", None),
            ("the root", "/", None),
        ] {
            let actual = addressed(path);
            let actual = actual
                .as_ref()
                .map(|(member, value)| (*member, value.as_str()));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: each identifier this service addresses a resource by states its own sentence,
    /// so no two of them are refused in the same voice.
    #[test]
    fn each_addressed_identifier_states_its_own_sentence() {
        let sentences: Vec<&str> = RULES.iter().map(|rule| rule.message).collect();
        for (index, sentence) in sentences.iter().enumerate() {
            assert!(
                !sentence.is_empty(),
                "case {:?}: the sentence must not be empty",
                RULES[index].member_path
            );
            assert!(
                sentences.iter().filter(|other| *other == sentence).count() == 1,
                "case {:?}: {sentence:?} is stated by more than one identifier",
                RULES[index].member_path
            );
        }
    }
}
