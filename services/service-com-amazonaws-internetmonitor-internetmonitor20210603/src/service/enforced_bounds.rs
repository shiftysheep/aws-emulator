// SPDX-License-Identifier: CC0-1.0

//! Which values of a request this service reads for itself, and how it refuses one outside
//! a bound of its own — before the framework's boundary walk reaches the request.
//!
//! One value of this API is not read the way the generated schema binds it, so the
//! framework either never sees the value, would refuse a value this service
//! serves, or would word the refusal as the generic input-validation failure
//! ([`crate::state::INVALID_REQUEST_BODY_MESSAGE`]) rather than as the operation's own
//! modelled `ValidationException`:
//!
//! * **`ListInternetEvents`' page size.** Internet Monitor reads that listing's page size
//!   from the `MaxResults` query parameter — the member's own name — and range-checks it
//!   against the range its page-size member publishes, refusing a size outside it with the
//!   one sentence this listing states for the class
//!   ([`crate::state::INVALID_MAX_RESULTS_MESSAGE`]); the handler pages by the size
//!   [`page_size_in_request`] reports. The `@httpQuery` name the model binds that member to
//!   (`InternetEventMaxResults`,
//!   `smithy_query(query="operation",operation="ListInternetEvents")`) is NOT read: a
//!   request carrying it is answered exactly as one carrying any other unknown query
//!   parameter, so it is dropped here before the framework binds and bounds it
//!   ([`PageSizeRule::unread`]).
//!
//! A monitor's health-event percentages are NOT refused here, although this service stores
//! one below the whole 100% — a bound inside the published range, which the framework's walk
//! therefore cannot apply. They are judged inside the handler of each operation whose body
//! carries that configuration ([`crate::state::health_events_percentage_violation`]), because
//! the resource a request is ADDRESSED to is resolved before the value of any body member is
//! judged: refusing them here would answer an `UpdateMonitor` naming a monitor this endpoint
//! holds no record of about a percentage instead of about that absence.
//!
//! What this module does NOT decide: the status and the envelope of the refusal, which stay
//! with the framework's own refusal renderer (`refusal_response`), and the `code` member of
//! the body, which [`super::error_code`] adds as it does to every other failure of this
//! service. Only the error code and the sentence are this service's choice here.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Refused, Service};

/// The error code every refusal this module states carries: the modelled 400 of the
/// operation it covers (`ListInternetEvents` declares `ValidationException`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One listing's page size: the operation it belongs to, the query parameter this service
/// reads it from, the query parameters it reads for nothing, the range its own page-size
/// member publishes, and the sentence that listing refuses a size outside that range with.
struct PageSizeRule {
    /// The operation's own shape name, which is the routing key a request for it resolves
    /// to (see `smithy_server_runtime::OperationRoutingTable`).
    operation: &'static str,
    /// The query parameter the page size arrives under.
    name: &'static str,
    /// The query parameters this service reads for nothing — bound to a member by the model
    /// and read by the service from [`Self::name`] instead — which are therefore dropped
    /// from the request before the framework binds them, so a value under one of them
    /// neither sets a page size nor is measured against a bound.
    unread: &'static [&'static str],
    /// The least page size the listing's page-size member admits.
    min: i64,
    /// The greatest page size it admits.
    max: i64,
    /// The sentence the listing refuses a size outside `min..=max` with.
    message: &'static str,
}

/// The listings whose page size this service reads for itself.
///
/// `ListInternetEvents` alone: its page-size member is the only one of this model whose
/// `@httpQuery` name is not the member's own name, and Internet Monitor reads the member's
/// name. `ListMonitors` and `ListHealthEvents` bind theirs under the member name itself, so
/// the framework reads and range-checks those against the ranges their own members publish
/// (1..25 for both).
///
/// The range is `InternetEventMaxResults`' published 1..100
/// (`smithy_query(query="shape",shape="InternetEventMaxResults")`) — this listing's own
/// range, not the 1..25 of the `MaxResults` shape the monitor-side listings target.
const PAGE_SIZE_RULES: &[PageSizeRule] = &[PageSizeRule {
    operation: "ListInternetEvents",
    name: "MaxResults",
    unread: &["InternetEventMaxResults"],
    min: 1,
    max: 100,
    message: crate::state::INVALID_MAX_RESULTS_MESSAGE,
}];

/// The query string of `uri`, empty for a request carrying none.
fn query_of(uri: &str) -> &str {
    uri.split('?').nth(1).unwrap_or("")
}

/// The name one `name=value` query pair carries.
fn pair_name(pair: &str) -> &str {
    pair.split('=').next().unwrap_or(pair)
}

/// The rule for `operation`, or `None` for an operation whose page size this service does
/// not read for itself.
fn page_size_rule(operation: &str) -> Option<&'static PageSizeRule> {
    PAGE_SIZE_RULES
        .iter()
        .find(|rule| rule.operation == operation)
}

/// The page size `query` names for `rule`, as the text the request wrote it as, or `None`
/// when the request names that rule's parameter nowhere.
fn named_page_size<'q>(query: &'q str, rule: &PageSizeRule) -> Option<&'q str> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .find_map(|pair| {
            let (named, value) = pair.split_once('=')?;
            (named == rule.name).then_some(value)
        })
}

/// The page size the request names for `operation`, for the handler that pages by it.
///
/// `None` when the request names none, so the listing takes its own full page. A size
/// outside the listing's range never reaches a handler: [`refusal`] answers that request
/// ahead of the walk, so what this reports is always a size the listing admits.
pub fn page_size_in_request(parts: &::http::request::Parts, operation: &str) -> Option<i32> {
    let rule = page_size_rule(operation)?;
    let size: i64 = named_page_size(parts.uri.query().unwrap_or(""), rule)?
        .parse()
        .ok()?;
    (size >= rule.min && size <= rule.max)
        .then(|| i32::try_from(size).ok())
        .flatten()
}

/// The sentence refusing the page size `query` names for `operation`, or `None` when it
/// names a size that listing admits — or names none at all.
///
/// A size this service cannot read as a whole number inside the range is refused with the
/// same sentence as one it reads and finds outside it: to a caller both are a page size the
/// listing will not serve.
fn page_size_refusal(query: &str, operation: &str) -> Option<&'static str> {
    let rule = page_size_rule(operation)?;
    let named = named_page_size(query, rule)?;
    let admitted = named
        .parse::<i64>()
        .is_ok_and(|size| size >= rule.min && size <= rule.max);
    (!admitted).then_some(rule.message)
}

/// This service's refusal of `req`, when it carries a value outside a bound this service
/// enforces itself; `None` for every other request, which is served.
///
/// The envelope and the status come from the framework's refusal renderer, so this refusal
/// is rendered exactly as the ones `Service::override_refusal` words. The violation list is
/// empty because the boundary walk refused nothing — the request is refused ahead of it —
/// and the code and the sentence, which the renderer states instead, are this service's.
pub fn refusal(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let definition = svc.definition();
    let operation = definition.protocol().routing_key(req).ok()?;
    let message = page_size_refusal(query_of(req.uri()), operation)?.to_string();
    Some(definition.refusal_response(
        ProtocolError::Invalid(Vec::new()),
        Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message,
        }),
        req,
    ))
}

/// `req` with every query parameter this service reads for nothing dropped, or `None` when
/// it carries none of them — in which case the request is served exactly as it arrived.
///
/// The method, the path, the body, the headers and every other query parameter are the
/// request's own, so each binding of the route reads what the request carried for it.
fn without_unread_parameters(req: &RtRequest, operation: &str) -> Option<RtRequest> {
    let unread = page_size_rule(operation)?.unread;
    let query = query_of(req.uri());
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty() && !unread.contains(&pair_name(pair)))
        .collect();
    if kept.len() == query.split('&').filter(|pair| !pair.is_empty()).count() {
        return None;
    }
    let path = req.uri().split('?').next().unwrap_or("");
    let uri = if kept.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", kept.join("&"))
    };
    let mut read = RtRequest::new(SdkBody::from(
        req.body().bytes().unwrap_or_default().to_vec(),
    ));
    read.set_method(req.method()).ok()?;
    read.set_uri(uri).ok()?;
    for (name, value) in req.headers().iter() {
        read.headers_mut().insert(name.to_string(), value.to_string());
    }
    Some(read)
}

/// Serves a request through the service's envelope — so the framework still owns the whole
/// deserialize → validate → handle → serialize sequence — unless it carries a value outside
/// a bound this service enforces itself, in which case it is refused before the operation it
/// names runs. A query parameter this service reads for nothing is dropped from the request
/// it serves, so the framework does not bind or bound a value the service never reads.
pub struct EnforcedBoundsOperation {
    /// The wrapper this one delegates to, held in a field because
    /// [`ErasedOperation::run`] borrows the operation it runs for the whole call.
    envelope: super::error_code::ErrorCodeOperation,
}

impl EnforcedBoundsOperation {
    /// The wrapper, built once by the wrapper that delegates to it.
    pub fn new() -> Self {
        Self {
            envelope: super::error_code::ErrorCodeOperation,
        }
    }
}

impl Default for EnforcedBoundsOperation {
    fn default() -> Self {
        Self::new()
    }
}

impl ErasedOperation for EnforcedBoundsOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The refusal goes through the envelope's own rewrite too, so it names its
            // exception in `code` exactly as every other failure of this service does.
            if let Some(refused) = refusal(svc, req) {
                return super::error_code::with_error_code(refused);
            }
            let operation = svc.definition().protocol().routing_key(req).ok();
            let read = operation.and_then(|operation| without_unread_parameters(req, operation));
            match read {
                Some(read) => self.envelope.run(svc, &read, ctx).await,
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

    /// RULE: the page size a request names is read from the parameter this service reads it
    /// from, and only a size inside the listing's own published range reaches a handler.
    #[test]
    fn a_page_size_is_read_from_the_parameter_the_service_reads() {
        // (case, query, the size a handler pages by, whether the request is refused)
        for (case, query, paged, refused) in [
            ("no page size at all", "", None, false),
            ("the parameter this service reads", "MaxResults=7", Some(7), false),
            (
                "beside another parameter",
                "EventType=AVAILABILITY&MaxResults=3",
                Some(3),
                false,
            ),
            ("the published minimum", "MaxResults=1", Some(1), false),
            ("the published maximum", "MaxResults=100", Some(100), false),
            (
                "past the monitor-side ceiling but inside this one",
                "MaxResults=26",
                Some(26),
                false,
            ),
            ("one below the minimum", "MaxResults=0", None, true),
            ("one past the maximum", "MaxResults=101", None, true),
            ("far past the maximum", "MaxResults=1000", None, true),
            ("a negative size", "MaxResults=-5", None, true),
            ("a size that is not a whole number", "MaxResults=12.5", None, true),
            ("a size that is not a number", "MaxResults=all", None, true),
            ("an empty size", "MaxResults=", None, true),
            // The name the model binds the member to is read for nothing, so a value under
            // it sets no page size and is measured against no bound.
            (
                "the modelled query name, inside the range",
                "InternetEventMaxResults=7",
                None,
                false,
            ),
            (
                "the modelled query name, past the maximum",
                "InternetEventMaxResults=101",
                None,
                false,
            ),
        ] {
            let parts = ::http::Request::builder()
                .uri(format!("https://host/v20210603/InternetEvents?{query}"))
                .body(())
                .expect("a well-formed request")
                .into_parts()
                .0;
            let actual = page_size_in_request(&parts, "ListInternetEvents");
            assert_eq!(
                actual, paged,
                "case {case:?}: expected the handler to page by {paged:?}, got {actual:?}"
            );
            let sentence = page_size_refusal(query, "ListInternetEvents");
            assert_eq!(
                sentence.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {sentence:?}"
            );
            if let Some(sentence) = sentence {
                assert_eq!(
                    sentence,
                    crate::state::INVALID_MAX_RESULTS_MESSAGE,
                    "case {case:?}: unexpected sentence {sentence:?}"
                );
            }
        }
    }

    /// RULE: a parameter this service reads for nothing is dropped from the request it
    /// serves, and every other parameter is carried through exactly as it arrived.
    #[test]
    fn a_parameter_the_service_reads_for_nothing_is_dropped_from_the_request() {
        // (case, query, the query the served request carries, or `None` for "served as it
        // arrived")
        for (case, query, served) in [
            ("nothing to drop", "MaxResults=7", None),
            ("no query at all", "", None),
            ("the parameter alone", "InternetEventMaxResults=101", Some("")),
            (
                "the parameter first",
                "InternetEventMaxResults=101&MaxResults=7",
                Some("MaxResults=7"),
            ),
            (
                "the parameter last",
                "EventType=AVAILABILITY&InternetEventMaxResults=101",
                Some("EventType=AVAILABILITY"),
            ),
        ] {
            let uri = if query.is_empty() {
                "https://host/v20210603/InternetEvents".to_string()
            } else {
                format!("https://host/v20210603/InternetEvents?{query}")
            };
            let mut req = RtRequest::new(SdkBody::empty());
            req.set_method("GET").expect("a valid method");
            req.set_uri(uri).expect("a valid uri");
            let actual = without_unread_parameters(&req, "ListInternetEvents");
            match served {
                None => assert!(
                    actual.is_none(),
                    "case {case:?}: expected the request to be served as it arrived"
                ),
                Some(expected) => {
                    let read = actual
                        .unwrap_or_else(|| panic!("case {case:?}: expected a rewritten request"));
                    assert_eq!(
                        query_of(read.uri()),
                        expected,
                        "case {case:?}: unexpected query {:?}",
                        read.uri()
                    );
                    assert_eq!(
                        read.uri().split('?').next(),
                        Some("https://host/v20210603/InternetEvents"),
                        "case {case:?}: the path must not move, got {:?}",
                        read.uri()
                    );
                }
            }
        }
    }

    /// RULE: an operation whose page size this service does not read for itself has none
    /// read here — the framework binds and range-checks those against their own members.
    #[test]
    fn only_the_listing_this_service_reads_a_page_size_for_has_one_read_here() {
        for operation in ["ListMonitors", "ListHealthEvents", "GetMonitor"] {
            let refused = page_size_refusal("MaxResults=1000", operation);
            assert!(
                refused.is_none(),
                "operation {operation:?}: expected no refusal here, got {refused:?}"
            );
        }
    }

    /// RULE: a health-event percentage is refused here exactly when the range the model
    /// publishes admits it and this service will not store it, whichever member of the
    /// configuration carries it; the refusal names that member's path, the interval that
    /// member's values lie in and the rejected value. It is the HANDLERS that apply it, so
    /// this layer states nothing about a percentage at all.
    #[test]
    fn a_health_event_percentage_is_not_refused_ahead_of_the_handler() {
        for (case, query) in [
            ("no page size at all", ""),
            ("a page size this listing serves", "MaxResults=7"),
        ] {
            let refused = page_size_refusal(query, "UpdateMonitor");
            assert!(
                refused.is_none(),
                "case {case:?}: this layer refuses nothing about UpdateMonitor, got {refused:?}"
            );
        }
    }
}
