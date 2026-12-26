// SPDX-License-Identifier: CC0-1.0

//! The page sizes a paginated read SERVES beyond the `@range` its `MaxResults` member
//! publishes.
//!
//! ## The rule this implements
//!
//! A `MaxResults` member's `@range` is what the MODEL publishes; the window a read is really
//! held to is the one the service behind it checks, and for several of this API's paginated
//! reads that window is WIDER at one end: a request asking for a page size just outside the
//! published range is answered with a page — the first page of the read, empty when the
//! account holds nothing — rather than refused. That is recorded on each read named in
//! [`PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE`], and it is recorded per read because EC2
//! is not uniform here: the very same reads refuse a page size outside the OTHER end of the
//! published range, which is why each entry names the end it covers rather than widening a
//! read's window at both.
//!
//! A page size the read serves is answered by paging with the nearest size the read does page
//! with — the smallest page it serves for one below the published floor, the largest for one
//! above the published ceiling. So a request asking for FEWER rows than the smallest page the
//! read serves is answered with that smallest page, which is the page the read has to give, and
//! one asking for more than the ceiling is answered with the ceiling: a caller is never served
//! more than the published window admits, and never refused for naming a page size outside it
//! that the read serves.
//!
//! ## Where it falls in the sequence
//!
//! In front of dispatch, with the other gates that decide a fact of the REQUEST rather than of
//! one operation's input, because the member's `@range` is enforced by the framework's own
//! constraint walk while it builds the input: by the time a handler runs, a request asking for
//! one of these page sizes has already been refused. The gate reads the request's own parameter
//! list ([`super::request_parameters`]) and hands dispatch the SAME request with that one
//! parameter held to the window, so everything else about it — every other parameter, its
//! headers, its URI — reaches the operation exactly as the caller sent it.
//!
//! ## What it costs a request it is not about
//!
//! One comparison of the routing key for every operation but the reads named here, and for
//! those a single pass over the request's parameter list; nothing is rebuilt unless the page
//! size really is one the published range refuses and the read serves.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;

use crate::state::PageSizeBound;

/// The parameter a paginated read of this API carries its page size in, as the ec2Query wire
/// spells the member. Matched without regard to case, the way this front door reads every
/// request key.
const MAX_RESULTS_PARAMETER: &str = "MaxResults";

/// One END of one read's published page-size range that the service behind it does not hold a
/// request to.
#[derive(Debug, Clone, Copy)]
pub struct ServedPageSize {
    /// The read, by the operation name the request's routing key names.
    pub operation: &'static str,
    /// Which end of the published range this entry is about.
    pub bound: PageSizeBound,
    /// The bound the member's own `@range` publishes at that end, which is also the nearest
    /// page size the read pages with — what a request outside it is served as.
    pub published: i32,
}

impl ServedPageSize {
    /// Is `asked` a page size this read serves although the published range refuses it?
    ///
    /// A page size that is no page size at all — a negative one — is not served at either end:
    /// what is recorded is a page SMALLER than the published floor (zero included, which asks
    /// for the smallest page there is) and a page LARGER than the published ceiling.
    fn serves(self, asked: i32) -> bool {
        match self.bound {
            PageSizeBound::Smallest => (0..self.published).contains(&asked),
            PageSizeBound::Largest => asked > self.published,
        }
    }
}

/// The page sizes each read of this API serves although the `@range` its `MaxResults` publishes
/// refuses them, one entry per read and per END of the published range.
///
/// Every entry is one recorded answer: the read was called with the page size named beside it
/// and answered with a page, where the published range would have refused the call.
pub const PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE: &[ServedPageSize] = &[
    // `ResultRange` publishes 20..500 ("This value can be between 20 and 500",
    // `DescribeInstanceEventWindowsRequest$MaxResults`); a page of 19 is served. The ceiling is
    // NOT one of these: the same read refuses a page above 500.
    ServedPageSize {
        operation: "DescribeInstanceEventWindows",
        bound: PageSizeBound::Smallest,
        published: 20,
    },
    // `RouteServerMaxResults` publishes 5..1000
    // (`smithy_query(query="operation",operation="DescribeRouteServerEndpoints")`); a page of 4
    // is served.
    ServedPageSize {
        operation: "DescribeRouteServerEndpoints",
        bound: PageSizeBound::Smallest,
        published: 5,
    },
    // `ServiceLinkMaxResults` publishes 5..1000
    // (`smithy_query(query="operation",operation="DescribeServiceLinkVirtualInterfaces")`); a
    // page of 4 is served.
    ServedPageSize {
        operation: "DescribeServiceLinkVirtualInterfaces",
        bound: PageSizeBound::Smallest,
        published: 5,
    },
    // `DescribeAddressTransfersMaxResults` publishes 5..1000
    // (`smithy_query(query="operation",operation="DescribeAddressTransfers")`); a page of 4 is
    // served. Its CEILING is not only published but enforced below the published one
    // ([`crate::state::ENFORCED_PAGE_SIZE_MAXIMUMS`]), so only the floor sits here.
    ServedPageSize {
        operation: "DescribeAddressTransfers",
        bound: PageSizeBound::Smallest,
        published: 5,
    },
    // `DescribeReplaceRootVolumeTasksMaxResults` publishes 1..50
    // (`smithy_query(query="operation",operation="DescribeReplaceRootVolumeTasks")`); a page of
    // 0 is served.
    ServedPageSize {
        operation: "DescribeReplaceRootVolumeTasks",
        bound: PageSizeBound::Smallest,
        published: 1,
    },
    // `TransitGatewayMaxResults` publishes 5..1000
    // (`smithy_query(query="operation",operation="DescribeTransitGatewayAttachments")`); a page
    // of 4 is served. Its CEILING is enforced: the same read refuses a page above 1000.
    ServedPageSize {
        operation: "DescribeTransitGatewayAttachments",
        bound: PageSizeBound::Smallest,
        published: 5,
    },
    // `DescribeStoreImageTasksRequestMaxResults` publishes 1..200
    // (`smithy_query(query="operation",operation="DescribeStoreImageTasks")`); a page of 0 is
    // served. Its CEILING is enforced: the same read refuses a page above 200.
    ServedPageSize {
        operation: "DescribeStoreImageTasks",
        bound: PageSizeBound::Smallest,
        published: 1,
    },
    // `MaxResults2` publishes 1..100
    // (`smithy_query(query="operation",operation="DescribeVpcEndpointAssociations")`); a page of
    // 101 is served.
    ServedPageSize {
        operation: "DescribeVpcEndpointAssociations",
        bound: PageSizeBound::Largest,
        published: 100,
    },
    // `DescribeFlexCostAllocationPoliciesMaxResults` publishes 5..1000
    // (`smithy_query(query="operation",operation="DescribeNetworkingFlexCostAllocationPolicies")`);
    // a page above 1000 is served. Its FLOOR is enforced: the same read refuses a page of 4.
    ServedPageSize {
        operation: "DescribeNetworkingFlexCostAllocationPolicies",
        bound: PageSizeBound::Largest,
        published: 1000,
    },
    // `DescribeCapacityManagerDataExportsRequestMaxResults` publishes 1..1000
    // (`smithy_query(query="operation",operation="DescribeCapacityManagerDataExports")`); a page
    // above 1000 is served. Its FLOOR is enforced: the same read refuses a page of 0.
    ServedPageSize {
        operation: "DescribeCapacityManagerDataExports",
        bound: PageSizeBound::Largest,
        published: 1000,
    },
];

/// The end of `operation`'s published page-size range the read does not hold a request to, or
/// `None` for every operation that is held to the whole range its member publishes.
#[must_use]
pub fn served_page_size(operation: &str) -> Option<ServedPageSize> {
    PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE
        .iter()
        .copied()
        .find(|served| served.operation == operation)
}

/// `req` with its page size held to the window `operation` really serves, or `None` when the
/// request asks for a page size that read is held to — which is every request to every other
/// operation, and every request whose page size the published range already admits.
///
/// The one place a request is rewritten in front of dispatch, and it rewrites ONE parameter:
/// the page size, to the nearest size the read pages with. A page size that is not an integer
/// at all, or one no `Integer` member can carry, is left exactly as sent — such a value is
/// refused for its FORM rather than for the window it misses.
///
/// The list read is the one the request is DECODED from, through this front door's own reading
/// of which presentation states it ([`super::request_parameters::parameter_list`]), so a request
/// that sends its parameters in the URI is served on the same terms as one that `POST`s a body;
/// the list it is handed on with is the body, which is the presentation that reading takes first.
#[must_use]
pub fn held_to_the_served_window(operation: &str, req: &RtRequest) -> Option<RtRequest> {
    let served = served_page_size(operation)?;
    // ONE walk over the list, under the bound every gate of this front door reads a request
    // under: the list is rebuilt whole — dropping a pair would change the request the operation
    // reads — so a list longer than that bound is left as sent rather than rewritten past it.
    let list = super::request_parameters::parameter_list(req)?;
    let most = super::request_parameters::MAX_PARAMETERS_READ;
    let pairs: Vec<(::std::borrow::Cow<'_, str>, ::std::borrow::Cow<'_, str>)> =
        ::form_urlencoded::parse(list).take(most + 1).collect();
    if pairs.len() > most {
        return None;
    }
    let asked = pairs
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(MAX_RESULTS_PARAMETER))
        .and_then(|(_, value)| value.trim().parse::<i32>().ok())?;
    if !served.serves(asked) {
        return None;
    }
    let page_size = served.published.to_string();
    let mut rewritten = ::form_urlencoded::Serializer::new(String::new());
    for (name, value) in &pairs {
        if name.eq_ignore_ascii_case(MAX_RESULTS_PARAMETER) {
            rewritten.append_pair(name, &page_size);
        } else {
            rewritten.append_pair(name, value);
        }
    }
    let body = rewritten.finish();
    let mut request = req.try_clone()?;
    let length = body.len();
    *request.body_mut() = SdkBody::from(body);
    // The framing of the body this front door hands on, so the reader behind it is told the
    // length of the list it is given rather than of the one the caller sent.
    request
        .headers_mut()
        .insert("content-length", length.to_string());
    Some(request)
}
