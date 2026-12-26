// SPDX-License-Identifier: CC0-1.0

//! The seam that lets THIS SERVICE read the page size each of its listings was asked
//! for.
//!
//! # Why a seam in front of the walk
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and two of
//! its steps answer a page size before any handler runs: the deserializer reports a
//! value it cannot read as the member's type in its own words, and the validate step
//! enforces the `@range` the model declares on `MaxResults`. Both answer through the
//! refusal channel, which carries a code and a sentence and NO member — so neither
//! can name `maxResults` in `BadRequestException$InvalidParameter`, which is what
//! Amazon MSK names in every refusal of that parameter, and neither can serve a page
//! size the service itself does not bound.
//!
//! So a page size a listing does not serve AS ASKED is taken off the request line
//! this seam hands the walk — refused here, naming the member, or bounded into the
//! interval the member declares for the listings the service applies no interval to
//! ([`crate::state::PageSizeAdmission`]). Nothing else about the request changes: the
//! path, the method, the headers, the body and every other query pair are carried
//! over byte for byte, and a request whose page size the listing serves as asked is
//! handed to the walk exactly as it arrived.
//!
//! WHICH page sizes each listing serves, and the sentence a refused one earns, are
//! not here: they are the service's rule, stated once in [`crate::state`]'s page-size
//! module, so this seam and the listings behind it cannot drift apart.

use std::marker::PhantomData;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::serde::SerializableStruct;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationError, Service,
};

use crate::ops::types::{BadRequestException, SCHEMA_BAD_REQUEST_EXCEPTION};
use crate::state::{PageSizeAdmission, SubmittedPageSize, MAX_RESULTS_MEMBER};

/// The status this service's `BadRequestException` is answered with: the one its own
/// shape declares (`smithy_query(query="shape",shape="BadRequestException")` ->
/// `@httpError 400`), which is the status every other refusal of it leaves through.
const BAD_REQUEST_STATUS: u16 = 400;

/// A page size refusal of this service, as the wire carries it: the modelled
/// `BadRequestException` naming the page-size member, type-erased so it renders in
/// the protocol the request is served in.
///
/// One wrapper for every listing rather than one per operation: the error shape, the
/// status it declares and the body it renders are the SHAPE's, not any one
/// operation's, and the member the refusal names is the same query parameter
/// whichever listing carried it.
#[derive(Debug)]
struct RefusedPageSize(BadRequestException);

impl std::fmt::Display for RefusedPageSize {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for RefusedPageSize {}

impl OperationError for RefusedPageSize {
    fn as_serializable(&self) -> &dyn SerializableStruct {
        &self.0
    }

    fn variant_schema(&self) -> &'static ::aws_smithy_schema::Schema {
        &SCHEMA_BAD_REQUEST_EXCEPTION
    }

    fn shape_name(&self) -> &'static str {
        BadRequestException::shape_name()
    }

    fn http_status(&self) -> u16 {
        BAD_REQUEST_STATUS
    }
}

/// The request the walk is handed for one call.
enum Served {
    /// This one instead of the one that arrived: its page size is one the listing
    /// does not serve as asked, so the member is rewritten to the page size the
    /// listing does serve. Boxed because a request is much the larger of the two.
    Rewritten(Box<RtRequest>),
    /// The walk is not reached at all: the listing refuses this page size, with the
    /// sentence stating why.
    Refused(String),
    /// Nothing to do: the walk serves the request as it arrived.
    AsItArrived,
}

/// What this seam makes of `req` for a listing reading its page size by `admission`,
/// before the walk sees it.
///
/// `input_schema` and `operation` are the listing's own (`O::INPUT_SCHEMA`,
/// `O::NAME`), so the member read and the interval it is read against are the model's.
/// A request this emulator cannot rebuild is traced and left as it arrived, because
/// it is the one path where the reading is not applied.
fn served_request(
    req: &RtRequest,
    input_schema: &'static ::aws_smithy_schema::Schema,
    operation: &'static str,
    admission: PageSizeAdmission,
) -> Served {
    let Some((path, query)) = req.uri().split_once('?') else {
        return Served::AsItArrived;
    };
    let bounded = match crate::state::submitted_page_size(Some(query), input_schema, admission) {
        SubmittedPageSize::AsAsked => return Served::AsItArrived,
        SubmittedPageSize::Refused(message) => return Served::Refused(message),
        SubmittedPageSize::BoundedTo(page_size) => page_size,
    };
    let served = query_with(query, MAX_RESULTS_MEMBER, &bounded);
    let Some(mut rebuilt) = req.try_clone() else {
        ::tracing::warn!(
            operation,
            "a page size was left for the modelled walk to read: the request cannot be rebuilt"
        );
        return Served::AsItArrived;
    };
    match rebuilt.set_uri(format!("{path}?{served}")) {
        Ok(()) => Served::Rewritten(Box::new(rebuilt)),
        Err(_) => {
            ::tracing::warn!(
                operation,
                "a page size was left for the modelled walk to read: the rewritten URI does not \
                 parse"
            );
            Served::AsItArrived
        }
    }
}

/// `query` with every pair that binds `member` replaced by one binding it to `value`,
/// and every other pair byte for byte as the client wrote it.
///
/// The NAME is compared decoded, the way the protocol's own query deserializer binds
/// a member (`service_common::bound_query_parameter`), so whichever spelling the
/// client wrote the parameter in is the one replaced.
fn query_with(query: &str, member: &str, value: &str) -> String {
    let mut kept: Vec<String> = query
        .split('&')
        .filter(|pair| {
            let (name, _value) = pair.split_once('=').unwrap_or((pair, ""));
            !pair.is_empty() && ::smithy_server_runtime::percent_decode(name) != member
        })
        .map(str::to_string)
        .collect();
    kept.push(format!("{member}={value}"));
    kept.join("&")
}

/// The refusal `message` as this service's wire carries it, or `None` for a protocol
/// it cannot be rendered in — in which case the request is left to the modelled walk,
/// which refuses the page size in the service's own wording minus the member.
fn refused_page_size(svc: &dyn Service, req: &RtRequest, message: &str) -> Option<RtResponse> {
    let refusal = RefusedPageSize(BadRequestException {
        invalid_parameter: Some(MAX_RESULTS_MEMBER.to_string()),
        message: Some(message.to_string()),
    });
    svc.definition()
        .wire_protocol(req)
        .protocol()
        .serialize_error(
            refusal.as_serializable(),
            refusal.variant_schema(),
            refusal.shape_name(),
            refusal.http_status(),
        )
        .ok()
}

/// Serve one listing with its page size read by this service, and hand every other
/// request to the generated walk untouched.
///
/// Generic over the OPERATION, not over this service: the member to read, the
/// interval to read it against and the name the dispatch is keyed by are the
/// operation's own, read off its `impl Operation` (`O::INPUT_SCHEMA`, `O::NAME`),
/// so this seam reads exactly what the generated walk would and cannot drift from
/// the model. The body behind it is NOT generic — one copy serves every listing.
pub(crate) struct PageSizeOrder<O> {
    /// Which page sizes this listing admits.
    admission: PageSizeAdmission,
    /// The listing served, named by its type alone.
    operation: PhantomData<O>,
}

impl<O> PageSizeOrder<O> {
    /// Serve the listing `O`, reading its page size by `admission`.
    pub(crate) const fn new(admission: PageSizeAdmission) -> Self {
        Self {
            admission,
            operation: PhantomData,
        }
    }
}

impl<O: Operation> ErasedOperation for PageSizeOrder<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        served(
            svc,
            req,
            ctx,
            O::INPUT_SCHEMA,
            O::NAME,
            self.admission,
        )
    }

    /// No scheme of its own, so the router verifies the request against the MODELLED
    /// operation's schemes: this seam changes which request line the walk reads, not
    /// how the request is authenticated.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// Serve one call of the listing `operation`: refuse the page size it asked for, or
/// hand the walk the request line that listing serves.
///
/// Takes the listing's model data as values rather than as a type parameter, so the
/// whole body is compiled ONCE for this service however many listings are served
/// through it.
fn served<'r>(
    svc: &'r dyn Service,
    req: &'r RtRequest,
    ctx: &'r OperationContext<'r>,
    input_schema: &'static ::aws_smithy_schema::Schema,
    operation: &'static str,
    admission: PageSizeAdmission,
) -> BoxFuture<'r, RtResponse> {
    Box::pin(async move {
        let served = served_request(req, input_schema, operation, admission);
        let walked = match &served {
            Served::Rewritten(rebuilt) => rebuilt,
            Served::Refused(message) => match refused_page_size(svc, req, message) {
                Some(response) => return response,
                // Unreachable for this service's one protocol; left to the walk,
                // which refuses the same page size in the same sentence.
                None => req,
            },
            Served::AsItArrived => req,
        };
        // Reached through the routing table rather than through
        // `override_operation`, which would route straight back here — and that
        // table is the AUDITED one, so the call is recorded exactly as every
        // other call of this service is.
        match svc.definition().routing_table().get(operation) {
            Some(operation) => operation.run(svc, walked, ctx).await,
            // Unreachable: the generated table holds every modelled operation of
            // this service under its own name.
            None => svc.definition().routing_error_response(req),
        }
    })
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
            Served::Rewritten(req) => format!("rewritten: {}", req.uri()),
            Served::Refused(message) => format!("refused: {message}"),
            Served::AsItArrived => "as it arrived".to_string(),
        }
    }

    /// RULE: a page size a listing does not serve AS ASKED is taken off the request
    /// line the walk reads — refused here, or rewritten to the page size the listing
    /// serves — and every other request line is handed on byte for byte.
    ///
    /// The rows differ along where the asked-for size sits relative to the declared
    /// interval, the form the value takes, the other pairs the request carries, and
    /// the admission the listing reads it by.
    #[test]
    fn only_a_page_size_the_listing_does_not_serve_as_asked_is_taken_off_the_request_line() {
        let findings = "/v1/clusters/c/assessments/a/findings";
        let clusters = "/v1/clusters";
        let stated = format!("refused: {}", crate::state::page_size_range_message("1", "500"));
        let generic = format!("refused: {}", crate::state::BAD_REQUEST_MESSAGE);
        // (case, the target, the schema, the admission, how it is served)
        let rows: Vec<(
            &str,
            String,
            &::aws_smithy_schema::Schema,
            PageSizeAdmission,
            String,
        )> = vec![
            (
                "above the declared maximum, with the interval stated",
                format!("{findings}?maxResults=501"),
                crate::ops::types::LIST_ASSESSMENT_FINDINGS_INPUT_SCHEMA,
                PageSizeAdmission::TheStatedInterval,
                stated.clone(),
            ),
            (
                "zero, with the interval stated",
                format!("{findings}?maxResults=0"),
                crate::ops::types::LIST_ASSESSMENT_FINDINGS_INPUT_SCHEMA,
                PageSizeAdmission::TheStatedInterval,
                stated.clone(),
            ),
            (
                "a value that is no page size at all",
                format!("{findings}?maxResults=abc"),
                crate::ops::types::LIST_ASSESSMENT_FINDINGS_INPUT_SCHEMA,
                PageSizeAdmission::TheStatedInterval,
                stated.clone(),
            ),
            (
                "at the declared maximum",
                format!("{findings}?maxResults=500"),
                crate::ops::types::LIST_ASSESSMENT_FINDINGS_INPUT_SCHEMA,
                PageSizeAdmission::TheStatedInterval,
                "as it arrived".to_string(),
            ),
            (
                "above the maximum, refused in the generic sentence",
                format!("{clusters}?maxResults=101"),
                crate::ops::types::LIST_CLUSTERS_INPUT_SCHEMA,
                PageSizeAdmission::TheGenericSentence,
                generic.clone(),
            ),
            (
                "above the interval the service does not apply",
                format!("{clusters}?maxResults=101"),
                crate::ops::types::LIST_CLUSTERS_INPUT_SCHEMA,
                PageSizeAdmission::BoundedIntoTheInterval,
                format!("rewritten: {clusters}?maxResults=100"),
            ),
            (
                "below it, beside the pairs the listing binds",
                format!("{clusters}?clusterNameFilter=a&maxResults=0&nextToken=t"),
                crate::ops::types::LIST_CLUSTERS_INPUT_SCHEMA,
                PageSizeAdmission::BoundedIntoTheInterval,
                format!("rewritten: {clusters}?clusterNameFilter=a&nextToken=t&maxResults=1"),
            ),
            (
                "no page size at all, which no listing pages by",
                format!("{clusters}?maxResults=abc"),
                crate::ops::types::LIST_CLUSTERS_INPUT_SCHEMA,
                PageSizeAdmission::BoundedIntoTheInterval,
                generic.clone(),
            ),
            (
                "inside the interval",
                format!("{clusters}?maxResults=10"),
                crate::ops::types::LIST_CLUSTERS_INPUT_SCHEMA,
                PageSizeAdmission::BoundedIntoTheInterval,
                "as it arrived".to_string(),
            ),
            (
                "no page size bound at all",
                format!("{clusters}?nextToken=t"),
                crate::ops::types::LIST_CLUSTERS_INPUT_SCHEMA,
                PageSizeAdmission::BoundedIntoTheInterval,
                "as it arrived".to_string(),
            ),
            (
                "no query at all",
                clusters.to_string(),
                crate::ops::types::LIST_CLUSTERS_INPUT_SCHEMA,
                PageSizeAdmission::BoundedIntoTheInterval,
                "as it arrived".to_string(),
            ),
        ];

        for (case, uri, schema, admission, expected) in rows {
            let served = served_as(&served_request(&request(&uri), schema, "ListTest", admission));
            assert_eq!(
                served, expected,
                "case {case:?} read as {admission:?}: expected the request served as \
                 {expected:?}, got {served:?}"
            );
        }
    }
}
