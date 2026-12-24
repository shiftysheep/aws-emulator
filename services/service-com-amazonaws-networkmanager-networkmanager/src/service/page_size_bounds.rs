// SPDX-License-Identifier: CC0-1.0

//! How a listing serves the PAGE SIZE it was asked for, where the surface serving it reads
//! that page size other than as the model's own bound on the member.
//!
//! # Why a seam in front of the walk
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and the validate step
//! enforces the `@range` the model declares on `MaxResults` before any handler runs. So no
//! handler can serve a page size that bound has refused, and none can refuse one it admits;
//! and what the walk refuses is rendered through
//! [`smithy_server_runtime::Service::override_refusal`], which is a CODE and a MESSAGE and can
//! carry neither the `Reason` nor the `Fields` list the network-scope surface's refusal is
//! read through. The one seam that runs AHEAD of the walk is the operation
//! [`crate::service::EmulatedService::override_operation`] hands back, which is handed the
//! request itself — so both readings are applied here:
//!
//! * a listing whose page size is read off the request line against its own cap is either
//!   refused, served with that member dropped (a value naming no page at all is no page size,
//!   so the request the walk sees carries none) or handed on untouched;
//! * a listing of the network-scope slice that broke its page size's declared range is
//!   answered in the modelled shape, over the violations the tree's shared collector
//!   ([`service_common::validation::refusing_violations`]) finds — the protocol's own
//!   deserializer and `constraints::validate` over the built input, so this front cannot refuse
//!   a different set of requests than the walk behind it, only state them as the service does.
//!
//! Nothing else about a request changes: the path, the method, the headers, the body and every
//! other query pair are carried over byte for byte.
//!
//! WHICH listings those are, the bound each pages by and the words each refusal carries are not
//! here: they are the service's rule, stated once in [`crate::state`]'s page-size module, so
//! the reading applied here and the sentences it states cannot drift apart.

use std::marker::PhantomData;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use service_common::validation::refusing_violations;
use service_common::validation_message::declared_range;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Service, Violation, ViolationKind,
};

use crate::ops::types::{ValidationException, SCHEMA_VALIDATION_EXCEPTION};
use crate::state::{CappedPageSize, FIELD_MAX_RESULTS};

/// The HTTP status a `ValidationException` carries: the `@httpError 400` the model declares on
/// it, restated here because this front serializes the error itself rather than returning it
/// through an operation's error channel.
const VALIDATION_STATUS: u16 = 400;

/// What this front does with one request, before the generated walk sees it.
enum Served {
    /// Refuse it with this body, in the modelled shape.
    Refused(ValidationException),
    /// Run the walk over this request instead of the one that arrived. Boxed because a
    /// request is much the largest of the three, and the other two are what nearly every call
    /// answers.
    Rewritten(Box<RtRequest>),
    /// Nothing to do: the walk serves the request as it arrived.
    AsItArrived,
}

/// How the CAPPED listing serves `req`: the page size is read off the request line, since that
/// is where that listing reads it ([`crate::state::read_capped_page_size`]).
///
/// A page size the member's modelled type cannot read is no page size in any form, and stays
/// the walk's own refusal; so does a request this emulator cannot rebuild, which is traced
/// because it is the one path where the reading is not applied.
fn capped_page_size(operation: &str, req: &RtRequest) -> Served {
    let Some((path, query)) = req.uri().split_once('?') else {
        return Served::AsItArrived;
    };
    let Some(asked) = service_common::bound_query_parameter(query, FIELD_MAX_RESULTS) else {
        return Served::AsItArrived;
    };
    // Read exactly as wide as the Smithy `integer` the request is deserialized into: text that
    // is no value of that type is no page size, and stays the walk's refusal.
    let Ok(asked) = asked.parse::<i32>() else {
        return Served::AsItArrived;
    };
    match crate::state::read_capped_page_size(asked) {
        CappedPageSize::AsAsked => Served::AsItArrived,
        CappedPageSize::AboveTheCap => Served::Refused(crate::state::sse_page_size_refusal()),
        CappedPageSize::NoPageSize => {
            let served = query_without(query, FIELD_MAX_RESULTS);
            let Some(mut rebuilt) = req.try_clone() else {
                ::tracing::warn!(
                    operation,
                    "a page size was left as the caller asked for it: the request cannot be \
                     rebuilt"
                );
                return Served::AsItArrived;
            };
            let target = if served.is_empty() {
                path.to_string()
            } else {
                format!("{path}?{served}")
            };
            match rebuilt.set_uri(target) {
                Ok(()) => Served::Rewritten(Box::new(rebuilt)),
                Err(_) => {
                    ::tracing::warn!(
                        operation,
                        "a page size was left as the caller asked for it: the rewritten URI does \
                         not parse"
                    );
                    Served::AsItArrived
                }
            }
        }
    }
}

/// `query` with every pair that binds `member` left out, and every other pair byte for byte as
/// the client wrote it.
///
/// The NAME is compared decoded, the way the protocol's own query deserializer binds a member
/// ([`service_common::bound_query_parameter`]), so whichever spelling the client wrote the
/// parameter in is the one dropped.
fn query_without(query: &str, member: &str) -> String {
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let (name, _value) = pair.split_once('=').unwrap_or((pair, ""));
            ::smithy_server_runtime::percent_decode(name) != member
        })
        .collect();
    kept.join("&")
}

/// Whether `kind` is a value outside the `@range` its member declares — the only constraint
/// class the network-scope half of this front answers. On the listings it serves, the one
/// member carrying a `@range` is the page size (`smithy_query query="operation"`: every other
/// member of their request shapes is a string or a list), so a range violation there IS the
/// page size.
///
/// [`ViolationKind`] is `#[non_exhaustive]`, so a class added upstream falls through to the
/// generated walk rather than being swept into this refusal.
fn is_out_of_range(kind: &ViolationKind) -> bool {
    matches!(kind, ViolationKind::MinValue(_) | ViolationKind::MaxValue(_))
}

/// The modelled `ValidationException` for the first page size of a NETWORK-SCOPE listing the
/// request carried outside the range it declares, or `None` when it carried none — in which
/// case the generated walk answers, as it does for every other refusal.
///
/// `input_schema` is the operation's own, so the member name and the interval the sentence
/// states are read off the MODEL rather than written here; a member declaring only one bound
/// (which no `MaxResults` of this service does) falls through to the walk rather than being
/// stated as an interval it does not have.
fn out_of_range_page_size(
    input_schema: &Schema,
    violations: &[Violation],
) -> Option<ValidationException> {
    violations.iter().find_map(|violation| {
        if !is_out_of_range(&violation.kind) {
            return None;
        }
        let range = declared_range(input_schema, &violation.path)?;
        Some(crate::state::page_size_range_refusal(
            &range.member,
            range.min.as_deref()?,
            range.max.as_deref()?,
        ))
    })
}

/// What this front makes of `req` for the operation `O`, before the walk sees it.
fn served_request<O: Operation>(svc: &dyn Service, req: &RtRequest) -> Served {
    if crate::state::caps_page_size(O::NAME) {
        return capped_page_size(O::NAME, req);
    }
    // The protocol the service answers in — its own `override_protocol` where it states one,
    // falling back to the model's for a service that overrides none.
    let protocol = svc
        .override_protocol()
        .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
    let violations = refusing_violations::<O>(protocol, req);
    match out_of_range_page_size(O::INPUT_SCHEMA, &violations) {
        Some(refusal) => Served::Refused(refusal),
        None => Served::AsItArrived,
    }
}

/// Serves `O` the way the surface serving it reads a page size, and hands every other request
/// to the generated walk.
///
/// Generic over the OPERATION, not over this service: the input shape to read, the schema to
/// validate against and the name the reading is keyed by are the operation's own, read off its
/// `impl Operation` (`O::INPUT_SCHEMA`, `O::NAME`) rather than spelled out here, so this front
/// validates exactly what the generated walk would and cannot drift from the model.
pub(crate) struct PageSizeBounds<O>(pub(crate) PhantomData<O>);

impl<O: Operation> ErasedOperation for PageSizeBounds<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let served = served_request::<O>(svc, req);
            if let Served::Refused(exception) = &served {
                let protocol = svc
                    .override_protocol()
                    .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
                return protocol
                    .serialize_error(
                        exception,
                        &SCHEMA_VALIDATION_EXCEPTION,
                        ValidationException::shape_name(),
                        VALIDATION_STATUS,
                    )
                    .unwrap_or_else(|error| svc.definition().framework_error_response(error, req));
            }
            let walked = match &served {
                Served::Rewritten(rebuilt) => rebuilt,
                _ => req,
            };
            // Nothing this front refuses: run the generated deserialize -> validate -> handle
            // -> serialize walk, which also renders a refusal this front declined through
            // `override_refusal`. Reached through the routing table rather than through
            // `override_operation`, which would route straight back here.
            match svc.definition().routing_table().get(O::NAME) {
                Some(op) => op.run(svc, walked, ctx).await,
                None => svc.definition().routing_error_response(req),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::body::SdkBody;

    /// A request for `uri`, as the router hands one to an operation.
    fn request(uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_uri(uri).expect("a target the test states");
        req
    }

    /// How a case was served, as a string the assertion can name.
    fn served_as(served: &Served) -> String {
        match served {
            Served::Refused(exception) => format!("refused: {}", exception.message),
            Served::Rewritten(req) => format!("rewritten: {}", req.uri()),
            Served::AsItArrived => "as it arrived".to_string(),
        }
    }

    /// RULE: on the capped listing a page size above the cap is refused in that listing's own
    /// sentence, one naming no page at all is served with the member dropped, and everything
    /// else — a page size the listing pages by, one the member's type cannot read, a request
    /// binding none — is served exactly as it arrived. The rows span each bound, the other
    /// query pairs a request carries, and the forms a value can take.
    #[test]
    fn the_capped_listing_reads_the_page_size_off_the_request_line() {
        // (case, the target, how it is served)
        let rows: Vec<(&str, String, String)> = vec![
            (
                "one above the cap",
                "/sse-connects?maxResults=101".to_string(),
                format!("refused: {}", crate::state::sse_page_size_message()),
            ),
            (
                "at the modelled maximum, above the cap",
                "/sse-connects?maxResults=500".to_string(),
                format!("refused: {}", crate::state::sse_page_size_message()),
            ),
            (
                "at the cap",
                "/sse-connects?maxResults=100".to_string(),
                "as it arrived".to_string(),
            ),
            (
                "no page at all",
                "/sse-connects?maxResults=0".to_string(),
                "rewritten: /sse-connects".to_string(),
            ),
            (
                "below no page at all",
                "/sse-connects?maxResults=-1".to_string(),
                "rewritten: /sse-connects".to_string(),
            ),
            (
                "no page at all, beside the pairs the request carries",
                "/sse-connects?nextToken=a&maxResults=0&x=%20".to_string(),
                "rewritten: /sse-connects?nextToken=a&x=%20".to_string(),
            ),
            (
                "a page size the member's type cannot read",
                "/sse-connects?maxResults=abc".to_string(),
                "as it arrived".to_string(),
            ),
            (
                "a page size wider than the member's type",
                "/sse-connects?maxResults=2147483648".to_string(),
                "as it arrived".to_string(),
            ),
            (
                "no page size bound at all",
                "/sse-connects?nextToken=a".to_string(),
                "as it arrived".to_string(),
            ),
            (
                "no query at all",
                "/sse-connects".to_string(),
                "as it arrived".to_string(),
            ),
        ];

        for (case, uri, expected) in rows {
            let served = served_as(&capped_page_size("ListSseConnects", &request(&uri)));
            assert_eq!(
                served, expected,
                "case {case:?}: expected the request served as {expected:?}, got {served:?}"
            );
        }
    }

    /// RULE: a network-scope listing's page size outside its declared range is answered in the
    /// modelled shape naming the member and that range, and nothing else this front is handed
    /// is answered at all. The rows differ along the bound that broke, the listing and the
    /// constraint class.
    #[test]
    fn an_out_of_range_page_size_is_the_modelled_validation_exception() {
        // (case, input schema, violation, the expected Message or None)
        let rows: Vec<(&str, &Schema, Violation, Option<String>)> = vec![
            (
                "above the declared maximum",
                crate::ops::types::LIST_NETWORK_SCOPES_INPUT_SCHEMA,
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("500".to_string()),
                    value: Some("501".to_string()),
                    sensitive: false,
                },
                Some(crate::state::page_size_range_message("MaxResults", "1", "500")),
            ),
            (
                "below the declared minimum, on the other listing of that surface",
                crate::ops::types::LIST_NETWORK_SCOPE_PRINCIPALS_INPUT_SCHEMA,
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MinValue("1".to_string()),
                    value: Some("0".to_string()),
                    sensitive: false,
                },
                Some(crate::state::page_size_range_message("MaxResults", "1", "500")),
            ),
            (
                "a length violation is not this refusal",
                crate::ops::types::LIST_NETWORK_SCOPES_INPUT_SCHEMA,
                Violation {
                    path: "nextToken".to_string(),
                    kind: ViolationKind::MaxLength(2048),
                    value: Some("a token".to_string()),
                    sensitive: false,
                },
                None,
            ),
        ];

        for (case, schema, broken, expected) in rows {
            let answered = out_of_range_page_size(schema, std::slice::from_ref(&broken));
            assert_eq!(
                answered.as_ref().map(|refusal| refusal.message.clone()),
                expected,
                "case {case:?}: expected the refusal {expected:?}, got {answered:?}"
            );
        }
    }
}
