// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request that ADDRESSES a resource by an identifier no
//! resource of this service can carry.
//!
//! Every operation of this service but `CreateMonitor` names the resource it is about in the
//! request URI — `/v20210603/Monitors/{MonitorName}` and the paths under it,
//! `/v20210603/Monitors/{MonitorName}/HealthEvents/{EventId}`,
//! `/v20210603/InternetEvents/{EventId}` and the tag plane's `/tags/{ResourceArn}`
//! (`smithy_query(query="digest")` lists each one's `http.uri`). That identifier is the
//! ADDRESS of the resource the call is about, read off the request line before any body is,
//! and one no resource of this service could carry addresses no resource at all. Internet
//! Monitor refuses such a request with the 400 the operations reached through that URI model,
//! stating the class of the failure in the sentence it words THAT identifier with and naming
//! neither the rejected value nor the rule it broke.
//!
//! This module owns the rule itself; each identifier it covers states its own half in its
//! own module ([`super::addressed_monitor`], [`super::addressed_health_event`],
//! [`super::addressed_internet_event`], [`super::addressed_tagged_resource`]), so a
//! new addressed identifier is one more [`AddressedIdentifier`] in [`RULES`] rather than a
//! second copy of the walk. One request may address resources at several depths (a health
//! event is addressed THROUGH its monitor), and it is refused on the OUTERMOST identifier it
//! cannot address, which is the order [`RULES`] lists them in: the resource a path addresses
//! through is read before the one it addresses.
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
//! What this module does NOT decide: what makes a value unaddressable, which each identifier
//! reads off the model-derived member schema (or, for an ARN, off the one parse this
//! workspace reads an ARN with) rather than restating, and the status and envelope of the
//! refusal, which stay with the framework's own refusal renderer (`refusal_response`) — the
//! same one `Service::override_refusal` words the body refusal through. Only the error code
//! and the message are this service's choice.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Refused, Service};

/// The error code the operations that address a resource by an identifier their own model
/// constrains refuse an unaddressable one with: the `ValidationException` (HTTP 400) every
/// one of them declares.
pub const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One segment of the path that precedes an addressed identifier, as the model's `http.uri`
/// writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathSegment {
    /// A literal segment the URI binds — a version segment, a collection.
    Literal(&'static str),
    /// The label of a resource this path addresses the identifier THROUGH, whatever it holds:
    /// that resource is measured by its own rule, under its own sentence.
    Through,
}

/// One identifier a request URI addresses a resource by: where it sits in the path, what
/// makes a value one no resource can carry, and the exception and sentence this service
/// refuses such a value with.
pub struct AddressedIdentifier {
    /// The path segments that precede the identifier, from the model's `http.uri`.
    pub prefix: &'static [PathSegment],
    /// Whether the resource is addressed through DEEPER paths too — a monitor is, by every
    /// path under `/v20210603/Monitors/{MonitorName}`, while an identifier that ends every
    /// URI binding it is addressed by that URI alone, so a deeper path names no operation
    /// and is left to the answer an unrouted request earns.
    pub addressed_deeper: bool,
    /// The identifier's validation path, as the framework's constraint walk spells one: the
    /// lowerCamel of the Smithy member name.
    pub member_path: &'static str,
    /// Whether a value can address a resource of this service at all — read off the model by
    /// the module that states this identifier, never from a rule restated in this walk.
    pub unaddressable: fn(&str) -> bool,
    /// The exception shape the operations reached through this URI model for the refusal,
    /// whose name a client branches on.
    pub code: &'static str,
    /// The sentence this service refuses a value no resource can carry with.
    pub message: &'static str,
}

/// The identifiers this service's URIs address a resource by, OUTERMOST FIRST: a request
/// addressing resources at several depths is refused on the first of them it cannot address.
///
/// `MonitorName` is addressed by every monitor-side operation (`/v20210603/Monitors/…`), a
/// health event THROUGH its monitor by `GetHealthEvent`, `EventId` by `GetInternetEvent`
/// (`/v20210603/InternetEvents/…`) and the tagged resource's ARN by every tagging operation
/// (`/tags/…`).
pub const RULES: &[AddressedIdentifier] = &[
    super::addressed_monitor::RULE,
    super::addressed_health_event::RULE,
    super::addressed_internet_event::RULE,
    super::addressed_tagged_resource::RULE,
];

/// Whether `path` is one the URIs binding `rule`'s identifier are written as: every segment
/// before the identifier is the literal the model binds there, or a resource the path
/// addresses through, and the identifier is the last segment unless the resource is addressed
/// through deeper paths too.
fn binds(rule: &AddressedIdentifier, path: &str) -> bool {
    let segment = |index| ::service_common::nth_path_segment(path, index);
    let prefix = rule.prefix.iter().enumerate().all(|(index, declared)| match declared {
        PathSegment::Literal(literal) => segment(index) == Some(*literal),
        PathSegment::Through => segment(index).is_some_and(|held| !held.is_empty()),
    });
    prefix && (rule.addressed_deeper || segment(rule.prefix.len() + 1).is_none_or(str::is_empty))
}

/// Every identifier `path` addresses a resource by — the rule it falls under and the value it
/// carries, percent-escapes resolved — outermost first, and none at all for a path that
/// addresses no single resource (a collection itself, the root).
fn addressed_identifiers(
    path: &str,
) -> impl Iterator<Item = (&'static AddressedIdentifier, String)> + '_ {
    RULES.iter().filter_map(move |rule| {
        if !binds(rule, path) {
            return None;
        }
        let segment = ::service_common::nth_path_segment(path, rule.prefix.len())?;
        (!segment.is_empty()).then(|| (rule, ::service_common::percent_decode_path_label(segment)))
    })
}

/// Whether `value` makes `rule`'s identifier unaddressable — a character the model's pattern
/// for it does not admit, a string the tag plane cannot read as an ARN.
///
/// A value that fails a LENGTH bound alone is not this refusal: it rejects no character the
/// identifier cannot carry, so it stays the input-validation class the framework's own
/// refusal answers.
pub fn unaddressable(rule: &AddressedIdentifier, value: &str) -> bool {
    (rule.unaddressable)(value)
}

/// This service's refusal of `req`, when an identifier its URI addresses a resource by names
/// no resource this service could hold; `None` for every other request, which is served.
///
/// The envelope and the status come from the framework's refusal renderer, so this refusal
/// is rendered exactly as the one `Service::override_refusal` words. The violation list is
/// empty because the boundary walk refused nothing — the request is refused ahead of it — and
/// the code and the sentence, which the renderer states instead, are the identifier's own.
pub fn refusal(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let path = ::service_common::uri_path(req.uri());
    let (rule, _) = addressed_identifiers(path).find(|(rule, value)| unaddressable(rule, value))?;
    Some(svc.definition().refusal_response(
        ProtocolError::Invalid(Vec::new()),
        Some(Refused {
            code: rule.code.to_string(),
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
    envelope: super::missing_query_parameter::MissingQueryParameterOperation,
}

impl AddressedResourceOperation {
    /// The wrapper, built once by the service that hands it back from
    /// `Service::override_operation`.
    pub fn new() -> Self {
        Self {
            envelope: super::missing_query_parameter::MissingQueryParameterOperation::new(),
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

    /// Every identifier `path` addresses, by member path and value, outermost first.
    fn addressed(path: &str) -> Vec<(&'static str, String)> {
        addressed_identifiers(path)
            .map(|(rule, value)| (rule.member_path, value))
            .collect()
    }

    /// RULE: the identifiers a request addresses are the segments the model's URIs bind them
    /// at, percent-escapes resolved, outermost first — and a path that addresses no single
    /// resource has none. One row per addressed collection, plus the paths under one.
    #[test]
    fn the_addressed_identifier_is_the_segment_after_the_collection() {
        for (case, path, expected) in [
            (
                "a monitor",
                "/v20210603/Monitors/probe-1",
                vec![("monitorName", "probe-1")],
            ),
            (
                "a monitor's queries",
                "/v20210603/Monitors/probe-1/Queries",
                vec![("monitorName", "probe-1")],
            ),
            (
                "a query of a monitor",
                "/v20210603/Monitors/probe-1/Queries/abc/Status",
                vec![("monitorName", "probe-1")],
            ),
            (
                "an escaped monitor name",
                "/v20210603/Monitors/probe%7Ex",
                vec![("monitorName", "probe~x")],
            ),
            ("the monitor collection", "/v20210603/Monitors", vec![]),
            (
                "the monitor collection, trailing slash",
                "/v20210603/Monitors/",
                vec![],
            ),
            (
                "a monitor's health events",
                "/v20210603/Monitors/probe-1/HealthEvents",
                vec![("monitorName", "probe-1")],
            ),
            (
                "one health event of a monitor, addressed through it",
                "/v20210603/Monitors/probe-1/HealthEvents/AWS-event-1",
                vec![("monitorName", "probe-1"), ("eventId", "AWS-event-1")],
            ),
            (
                "an escaped health event id",
                "/v20210603/Monitors/probe-1/HealthEvents/AWS%2Fevent%2F1",
                vec![("monitorName", "probe-1"), ("eventId", "AWS/event/1")],
            ),
            (
                "an internet event",
                "/v20210603/InternetEvents/e-1",
                vec![("eventId", "e-1")],
            ),
            (
                "an escaped internet event id",
                "/v20210603/InternetEvents/e%7E1",
                vec![("eventId", "e~1")],
            ),
            (
                "the internet-event feed",
                "/v20210603/InternetEvents",
                vec![],
            ),
            (
                "the internet-event feed, trailing slash",
                "/v20210603/InternetEvents/",
                vec![],
            ),
            (
                "the tag plane",
                "/tags/arn%3Aaws%3Ainternetmonitor%3Aus-east-1%3A000000000000%3Amonitor%2Fprobe",
                vec![(
                    "resourceArn",
                    "arn:aws:internetmonitor:us-east-1:000000000000:monitor/probe",
                )],
            ),
            ("the tag collection itself", "/tags", vec![]),
            ("a path the tag plane does not bind", "/tags/an-arn/keys", vec![]),
            ("the root", "/", vec![]),
        ] {
            let held = addressed(path);
            let actual: Vec<(&str, &str)> = held
                .iter()
                .map(|(member, value)| (*member, value.as_str()))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: each identifier this service addresses a resource by states its own sentence,
    /// so no two of them are refused in the same voice, and each names an exception the
    /// operations reached through its URI model.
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
            assert!(
                super::super::error_code::MODELLED_EXCEPTIONS.contains(&RULES[index].code),
                "case {:?}: {:?} is no exception this service's model declares",
                RULES[index].member_path,
                RULES[index].code
            );
        }
    }
}
