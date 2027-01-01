// SPDX-License-Identifier: CC0-1.0

//! Which values of a request this service reads for itself, and how it refuses one outside
//! a bound of its own — before the framework's boundary walk reaches the request.
//!
//! The values of this API that are not judged the way the generated schema binds them, so the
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
//! * **The MONITOR-SIDE listings' page size.** `ListMonitors` and `ListHealthEvents` bind
//!   theirs under the member name itself, so the framework reads it — but it would refuse a
//!   size outside the published range as the generic input-validation failure, where Internet
//!   Monitor states the bound that size broke under each listing's own modelled
//!   `ValidationException` ([`crate::state::page_size_above_maximum_message`],
//!   [`crate::state::page_size_below_minimum_message`]). So those sizes are measured here
//!   too, against the range their own page-size member publishes; the handlers still page by
//!   the value the framework bound, since a size this layer serves is one inside that range.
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
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Refused, Service};

/// The error code every refusal this module states carries: the modelled 400 of the
/// operations it covers (`ListInternetEvents`, `ListMonitors` and `ListHealthEvents` each
/// declare `ValidationException`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// How a listing states the page size it will not serve.
enum PageSizeWording {
    /// ONE fixed sentence for every size the listing will not serve, whichever bound it
    /// broke and whether or not it reads as a whole number at all.
    Fixed(&'static str),
    /// The sentence names the bound the size broke and the value of that bound, as the
    /// listing's own page-size member publishes it. A value that is no whole number breaks
    /// neither bound, so it is left to the framework, which answers it as the malformed
    /// value it is.
    StatedBound,
}

/// One listing's page size: the operation it belongs to, the query parameter this service
/// reads it from, the query parameters it reads for nothing, the range its own page-size
/// member publishes, and how that listing words a size outside that range.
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
    /// How the listing words a size outside `min..=max`.
    wording: PageSizeWording,
}

/// The listings whose page size this service measures for itself.
///
/// `ListInternetEvents`' page-size member is the only one of this model whose `@httpQuery`
/// name is not the member's own name, and Internet Monitor reads the member's name, so that
/// listing's size is READ here as well as measured. `ListMonitors` and `ListHealthEvents`
/// bind theirs under the member name itself, so the framework reads those and the handlers
/// page by what it bound; what this layer adds for them is the WORDING of a size outside the
/// range, which the framework cannot state.
///
/// Each range is the one that listing's own page-size member publishes:
/// `InternetEventMaxResults`' 1..100 and the `MaxResults` shape's 1..25
/// (`smithy_query(query="shape",shape="InternetEventMaxResults,MaxResults")`), which the two
/// monitor-side listings share.
///
/// `GetQueryResults` is NOT here: its page size targets `QueryMaxResults` (1..1000), a member
/// no recording of this service covers, so a size outside it keeps the input-validation
/// refusal this service words the whole class with rather than a sentence invented for it.
const PAGE_SIZE_RULES: &[PageSizeRule] = &[
    PageSizeRule {
        operation: "ListInternetEvents",
        name: "MaxResults",
        unread: &["InternetEventMaxResults"],
        min: 1,
        max: 100,
        wording: PageSizeWording::Fixed(crate::state::INVALID_MAX_RESULTS_MESSAGE),
    },
    PageSizeRule {
        operation: "ListMonitors",
        name: "MaxResults",
        unread: &[],
        min: 1,
        max: 25,
        wording: PageSizeWording::StatedBound,
    },
    PageSizeRule {
        operation: "ListHealthEvents",
        name: "MaxResults",
        unread: &[],
        min: 1,
        max: 25,
        wording: PageSizeWording::StatedBound,
    },
];

/// The query string of `uri`, empty for a request carrying none.
fn query_of(uri: &str) -> &str {
    uri.split('?').nth(1).unwrap_or("")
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
///
/// Only `ListInternetEvents`' handler asks: every other listing's page size is bound by the
/// framework from the member's own query name, so its handler pages by the member it was
/// handed.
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
/// names a size that listing admits, names none at all, or names one that listing leaves to
/// the framework.
///
/// Which sizes a listing states for itself is its [`PageSizeRule::wording`]: a listing with
/// one FIXED sentence states every size it will not serve, a size it cannot read as a whole
/// number inside the range included — to a caller both are a page size the listing will not
/// serve — while a listing that states the BOUND a size broke has no bound to state for a
/// value that is no number at all, so that request keeps the refusal the framework words a
/// malformed value with.
fn page_size_refusal(query: &str, operation: &str) -> Option<String> {
    let rule = page_size_rule(operation)?;
    let named = named_page_size(query, rule)?;
    let size = named.parse::<i64>().ok();
    if size.is_some_and(|size| size >= rule.min && size <= rule.max) {
        return None;
    }
    match (&rule.wording, size) {
        (PageSizeWording::Fixed(sentence), _) => Some((*sentence).to_string()),
        (PageSizeWording::StatedBound, Some(size)) if size < rule.min => {
            Some(crate::state::page_size_below_minimum_message(rule.min))
        }
        (PageSizeWording::StatedBound, Some(_)) => {
            Some(crate::state::page_size_above_maximum_message(rule.max))
        }
        (PageSizeWording::StatedBound, None) => None,
    }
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
    let message = page_size_refusal(query_of(req.uri()), operation)?;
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
/// The rebuild is the shared one (`::service_common::request_with_kept_query_pairs`), so the
/// method, the path, the body, the headers and every other query parameter are the request's
/// own and this layer cannot disagree with another about what survives a narrowed query.
fn without_unread_parameters(req: &RtRequest, operation: &str) -> Option<RtRequest> {
    let unread = page_size_rule(operation)?.unread;
    ::service_common::request_with_kept_query_pairs(req, |pair| {
        !unread
            .iter()
            .any(|parameter| ::service_common::query_pair_value(pair, parameter).is_some())
    })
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
    use ::aws_smithy_types::body::SdkBody;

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

    /// RULE: a monitor-side listing states the BOUND a page size broke and the value that
    /// bound has in its own page-size member — one sentence for the ceiling, one for the
    /// floor — and leaves a size that is no whole number to the framework. The rows span
    /// both published bounds, one past each, and the forms a size can arrive in; both
    /// listings are driven, because one rule words them.
    #[test]
    fn a_monitor_side_page_size_states_the_bound_it_broke() {
        let above = crate::state::page_size_above_maximum_message(25);
        let below = crate::state::page_size_below_minimum_message(1);
        for operation in ["ListMonitors", "ListHealthEvents"] {
            // (case, query, the sentence the listing states)
            for (case, query, expected) in [
                ("no page size at all", "", None),
                ("the published minimum", "MaxResults=1", None),
                ("the published maximum", "MaxResults=25", None),
                ("inside the range", "MaxResults=7", None),
                (
                    "beside another parameter",
                    "EventStatus=ACTIVE&MaxResults=7",
                    None,
                ),
                ("one below the minimum", "MaxResults=0", Some(below.clone())),
                ("a negative size", "MaxResults=-5", Some(below.clone())),
                ("one past the maximum", "MaxResults=26", Some(above.clone())),
                (
                    "far past the maximum",
                    "MaxResults=1000",
                    Some(above.clone()),
                ),
                (
                    "past the maximum, beside another parameter",
                    "NextToken=t&MaxResults=26",
                    Some(above.clone()),
                ),
                // No bound is broken by a value that is no whole number, so the framework
                // answers that request as the malformed value it is.
                ("a size that is not a whole number", "MaxResults=12.5", None),
                ("a size that is not a number", "MaxResults=all", None),
                ("an empty size", "MaxResults=", None),
            ] {
                let actual = page_size_refusal(query, operation);
                assert_eq!(
                    actual, expected,
                    "case {operation} / {case:?}: expected {expected:?}, got {actual:?}"
                );
            }
        }
        assert_eq!(
            above, "PageSize must be less than or equal to 25",
            "the ceiling sentence must name the page size and the modelled maximum, got \
             {above:?}"
        );
        assert_eq!(
            below, "PageSize must be greater than 0",
            "the floor sentence must name the page size and state its floor strictly, got \
             {below:?}"
        );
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

    /// RULE: an operation whose page size this service does not measure for itself has none
    /// read here — the framework binds and range-checks those against their own members.
    #[test]
    fn only_the_listing_this_service_reads_a_page_size_for_has_one_read_here() {
        for operation in ["GetQueryResults", "GetMonitor", "GetHealthEvent"] {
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
