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
//! is not uniform here: most of the very same reads refuse a page size outside the OTHER end of
//! the published range, which is why each entry names the end it covers rather than widening a
//! read's window at both — a read whose service holds a request to neither end carries one entry
//! per end.
//!
//! A page size the read serves is answered by paging with the nearest size the read does page
//! with — the smallest page it serves for one below the published floor, the largest for one
//! above the published ceiling. So a request asking for FEWER rows than the smallest page the
//! read serves is answered with that smallest page, which is the page the read has to give, and
//! one asking for more than the ceiling is answered with the ceiling: a caller is never served
//! more than the published window admits, and never refused for naming a page size outside it
//! that the read serves.
//!
//! The widening itself can be BOUNDED: a read whose own refusal states the limit the service
//! behind it holds a page size to serves every page size up to that limit and refuses one past it
//! ([`ServedPageSize::served_to`]), so such a read's real window is wider than the model publishes
//! and still a window.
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
    /// The FARTHEST page size the read serves beyond that published bound, or `None` where every
    /// page size beyond it is served.
    ///
    /// A read whose own refusal states the limit the service behind it holds a page size to
    /// serves the page sizes between its published bound and that limit, and REFUSES one past the
    /// limit — the window it really pages with is wider than the model publishes but still
    /// bounded, so a request past the limit is refused rather than served a page the read does not
    /// serve.
    pub served_to: Option<i32>,
}

impl ServedPageSize {
    /// Is `asked` a page size this read serves although the published range refuses it?
    ///
    /// A page size that is no page size at all — a negative one — is not served at either end:
    /// what is recorded is a page SMALLER than the published floor (zero included, which asks
    /// for the smallest page there is) and a page LARGER than the published ceiling.
    fn serves(self, asked: i32) -> bool {
        let outside_the_published_bound = match self.bound {
            PageSizeBound::Smallest => (0..self.published).contains(&asked),
            PageSizeBound::Largest => asked > self.published,
        };
        outside_the_published_bound
            && self.served_to.is_none_or(|farthest| match self.bound {
                PageSizeBound::Smallest => asked >= farthest,
                PageSizeBound::Largest => asked <= farthest,
            })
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
        served_to: None,
    },
    // `RouteServerMaxResults` publishes 5..1000
    // (`smithy_query(query="operation",operation="DescribeRouteServerEndpoints")`); a page of 4
    // is served.
    ServedPageSize {
        operation: "DescribeRouteServerEndpoints",
        bound: PageSizeBound::Smallest,
        published: 5,
        served_to: None,
    },
    // `ServiceLinkMaxResults` publishes 5..1000
    // (`smithy_query(query="operation",operation="DescribeServiceLinkVirtualInterfaces")`); a
    // page of 4 is served.
    ServedPageSize {
        operation: "DescribeServiceLinkVirtualInterfaces",
        bound: PageSizeBound::Smallest,
        published: 5,
        served_to: None,
    },
    // `DescribeAddressTransfersMaxResults` publishes 5..1000
    // (`smithy_query(query="operation",operation="DescribeAddressTransfers")`); a page of 4 is
    // served. Its CEILING is not only published but enforced below the published one
    // ([`crate::state::ENFORCED_PAGE_SIZE_MAXIMUMS`]), so only the floor sits here.
    ServedPageSize {
        operation: "DescribeAddressTransfers",
        bound: PageSizeBound::Smallest,
        published: 5,
        served_to: None,
    },
    // `DescribeReplaceRootVolumeTasksMaxResults` publishes 1..50
    // (`smithy_query(query="operation",operation="DescribeReplaceRootVolumeTasks")`); a page of
    // 0 is served.
    ServedPageSize {
        operation: "DescribeReplaceRootVolumeTasks",
        bound: PageSizeBound::Smallest,
        published: 1,
        served_to: None,
    },
    // `TransitGatewayMaxResults` publishes 5..1000
    // (`smithy_query(query="operation",operation="DescribeTransitGatewayAttachments")`); a page
    // of 4 is served. Its CEILING is enforced: the same read refuses a page above 1000.
    ServedPageSize {
        operation: "DescribeTransitGatewayAttachments",
        bound: PageSizeBound::Smallest,
        published: 5,
        served_to: None,
    },
    // `DescribeStoreImageTasksRequestMaxResults` publishes 1..200
    // (`smithy_query(query="operation",operation="DescribeStoreImageTasks")`); a page of 0 is
    // served. Its CEILING is enforced: the same read refuses a page above 200.
    ServedPageSize {
        operation: "DescribeStoreImageTasks",
        bound: PageSizeBound::Smallest,
        published: 1,
        served_to: None,
    },
    // `MaxResults2` publishes 1..100
    // (`smithy_query(query="operation",operation="DescribeVpcEndpointAssociations")`); a page of
    // 101 is served.
    ServedPageSize {
        operation: "DescribeVpcEndpointAssociations",
        bound: PageSizeBound::Largest,
        published: 100,
        served_to: None,
    },
    // `DescribeFlexCostAllocationPoliciesMaxResults` publishes 5..1000
    // (`smithy_query(query="operation",operation="DescribeNetworkingFlexCostAllocationPolicies")`);
    // a page above 1000 is served. Its FLOOR is enforced: the same read refuses a page of 4.
    ServedPageSize {
        operation: "DescribeNetworkingFlexCostAllocationPolicies",
        bound: PageSizeBound::Largest,
        published: 1000,
        served_to: None,
    },
    // `DescribeCapacityManagerDataExportsRequestMaxResults` publishes 1..1000
    // (`smithy_query(query="operation",operation="DescribeCapacityManagerDataExports")`); a page
    // above 1000 is served. Its FLOOR is enforced: the same read refuses a page of 0.
    ServedPageSize {
        operation: "DescribeCapacityManagerDataExports",
        bound: PageSizeBound::Largest,
        published: 1000,
        served_to: None,
    },
    // `DeclarativePoliciesMaxResults` publishes 1..1000
    // (`smithy_query(query="operation",operation="DescribeDeclarativePoliciesReports")`); a page
    // above 1000 is served. Its FLOOR is enforced, and the only sentence recorded for this read
    // is the one it answers BELOW that floor, naming the parameter, the value and the smallest
    // page it serves (`crate::state::RECORDED_PAGE_SIZE_WORDINGS`).
    ServedPageSize {
        operation: "DescribeDeclarativePoliciesReports",
        bound: PageSizeBound::Largest,
        published: 1000,
        served_to: None,
    },
    // `GetImageFindingsMaxResults` publishes 1..1000
    // (`smithy_query(query="operation",operation="GetImageFindings")`); a page above 1000 is
    // served. Its FLOOR is enforced, and the only sentence recorded for this read is the one it
    // answers BELOW that floor, which states the smallest page it serves and names no ceiling
    // (`crate::state::RECORDED_PAGE_SIZE_WORDINGS`).
    ServedPageSize {
        operation: "GetImageFindings",
        bound: PageSizeBound::Largest,
        published: 1000,
        served_to: None,
    },
    // `PrefixListMaxResults` publishes 1..100
    // (`smithy_query(query="operation",operation="GetManagedPrefixListEntries")`) while this
    // read's own refusal states the limit the service behind it holds a page size to
    // ([`crate::state::MANAGED_PREFIX_LIST_ENTRY_STATED_PAGE_SIZE_LIMIT`]): every page size up to
    // that limit is served, and one past it is refused in that sentence.
    ServedPageSize {
        operation: "GetManagedPrefixListEntries",
        bound: PageSizeBound::Largest,
        published: 100,
        served_to: Some(crate::state::MANAGED_PREFIX_LIST_ENTRY_STATED_PAGE_SIZE_LIMIT),
    },
    // `DescribeIamInstanceProfileAssociationsMaxResults` publishes 5..1000
    // (`smithy_query(query="operation",operation="DescribeIamInstanceProfileAssociations")`); the
    // service behind this read holds a request to NEITHER end of that range — a page above 1000
    // and a page below 5 are both answered with a page — so it carries one entry per end, each
    // answered with the nearest page size the read pages with.
    ServedPageSize {
        operation: "DescribeIamInstanceProfileAssociations",
        bound: PageSizeBound::Largest,
        published: 1000,
        served_to: None,
    },
    ServedPageSize {
        operation: "DescribeIamInstanceProfileAssociations",
        bound: PageSizeBound::Smallest,
        published: 5,
        served_to: None,
    },
];

/// The end of `operation`'s published page-size range the read does not hold a request to, or
/// `None` for every operation that is held to the whole range its member publishes.
///
/// A read recorded serving beyond BOTH ends of its published range has one entry per end, so this
/// answers the first of them; the gate itself asks for the end a page size actually fell outside
/// ([`serving_page_size`]).
#[must_use]
pub fn served_page_size(operation: &str) -> Option<ServedPageSize> {
    PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE
        .iter()
        .copied()
        .find(|served| served.operation == operation)
}

/// The entry that covers a request to `operation` asking for a page of `asked`, or `None` when
/// that page size is one the read is held to.
///
/// Keyed by the operation AND the page size, because the record is per END of a published range: a
/// read whose service holds a request to neither end carries one entry for each, and a page size
/// is answered by the end it fell outside rather than by whichever entry comes first.
#[must_use]
pub fn serving_page_size(operation: &str, asked: i32) -> Option<ServedPageSize> {
    PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE
        .iter()
        .copied()
        .find(|served| served.operation == operation && served.serves(asked))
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
    // Nothing is read off a request to a read that is held to its whole published range.
    served_page_size(operation)?;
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
    let served = serving_page_size(operation, asked)?;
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
