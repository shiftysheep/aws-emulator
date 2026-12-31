// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the PAGE SIZES a paginated read of this API serves beyond the `@range`
//! its `MaxResults` member publishes, driven over the wire the service speaks: `ec2Query`, an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`, answered
//! with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test are:
//!
//! 1. a page size the read SERVES although the published range refuses it is answered with a
//!    page — the read's own result element, present and empty for an account that holds
//!    nothing — and never with a refusal. Which end of which read's range that covers is the
//!    service's own record
//!    ([`service_com_amazonaws_ec2_amazonec2::service::page_size_window::PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE`]),
//!    so the table below is read from it rather than written out twice;
//! 2. the OTHER end of the same read's range still refuses, so the record widens one end of a
//!    window rather than removing it — and a read recorded at BOTH ends, which has no other end
//!    left, still refuses a value that is no page size at all;
//! 3. a page size the published range admits is served, and a value that is no page size at all
//!    — a negative one — is still refused, so neither the rewriting the rule needs nor the
//!    clamp changes what a well-formed request is answered.
//!
//! Each row is a distinct input along what the rule generalises over — which read answers,
//! which end of its published range the page size misses, and by how much — so no one row is
//! the specification.

use service_com_amazonaws_ec2_amazonec2::service::page_size_window::{
    served_page_size, PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE,
};
use service_com_amazonaws_ec2_amazonec2::state::PageSizeBound;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, member};

/// The Region every call here is signed for. None of these reads carries a Region member of its
/// own, so nothing asserted here is derived from it — it is only the scope the ec2Query
/// envelope is selected by.
const REGION: &str = "us-east-1";

/// The element each read carries its result set in, as the model's own `@xmlName` spells it
/// (`smithy_query(query="operation",operation="<the read>")`), beside the end of the published
/// page-size range that read serves beyond.
///
/// Every read the service records a served page size for must appear here, which
/// [`every_recorded_read_is_covered`] is what checks.
const RESULT_ELEMENT: &[(&str, &str)] = &[
    (
        "DescribeInstanceEventWindows",
        "instanceEventWindowSet",
    ),
    ("DescribeRouteServerEndpoints", "routeServerEndpointSet"),
    (
        "DescribeServiceLinkVirtualInterfaces",
        "serviceLinkVirtualInterfaceSet",
    ),
    ("DescribeAddressTransfers", "addressTransferSet"),
    ("DescribeReplaceRootVolumeTasks", "replaceRootVolumeTaskSet"),
    ("DescribeStoreImageTasks", "storeImageTaskResultSet"),
    (
        "DescribeTransitGatewayAttachments",
        "transitGatewayAttachments",
    ),
    (
        "DescribeVpcEndpointAssociations",
        "vpcEndpointAssociationSet",
    ),
    (
        "DescribeCapacityManagerDataExports",
        "capacityManagerDataExportSet",
    ),
    (
        "DescribeNetworkingFlexCostAllocationPolicies",
        "flexCostAllocationPolicies",
    ),
    ("DescribeDeclarativePoliciesReports", "reportSet"),
    ("GetImageFindings", "imageFindingSet"),
    ("GetManagedPrefixListEntries", "entrySet"),
    (
        "DescribeIamInstanceProfileAssociations",
        "iamInstanceProfileAssociationSet",
    ),
];

/// The result element `operation` carries its page in.
fn result_element(operation: &str) -> &'static str {
    RESULT_ELEMENT
        .iter()
        .find(|(name, _)| *name == operation)
        .map(|(_, element)| *element)
        .unwrap_or_else(|| panic!("no result element recorded for {operation}"))
}

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `operation` call asking for a page of `max_results`, as its status and body.
async fn page_of(
    router: &MultiServiceRouter,
    operation: &str,
    max_results: i64,
) -> (u16, String) {
    let mut params = extra_params(router, operation).await;
    params.push(("MaxResults".to_string(), max_results.to_string()));
    call(router, REGION, operation, &params).await
}

/// The fields a read needs BESIDE its page size to get as far as the page size it was asked for,
/// each created in the account the call is answered for.
///
/// A read that resolves a resource is refused for the resource before its page size is looked at,
/// so the page-size rule is only observable for such a read once the request names one the account
/// holds. Every other read here carries nothing but its page size.
async fn extra_params(router: &MultiServiceRouter, operation: &str) -> Vec<(String, String)> {
    // The report of an AMI's Inspector findings resolves the AMI first, so it is given one the
    // account can see — read off the catalogue rather than written here.
    if operation == "GetImageFindings" {
        let (status, body) = call(router, REGION, "DescribeImages", &[]).await;
        assert_eq!(
            status, 200,
            "the account's images must be readable, got {status} with body {body}"
        );
        let image_id = elements(&body, "imageId")
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("the account must hold an AMI: {body}"));
        return vec![("ImageId".to_string(), image_id)];
    }
    if operation != "GetManagedPrefixListEntries" {
        return Vec::new();
    }
    let params = vec![
        (
            "PrefixListName".to_string(),
            "served-page-sizes".to_string(),
        ),
        ("AddressFamily".to_string(), "IPv4".to_string()),
        ("MaxEntries".to_string(), "5".to_string()),
    ];
    let (status, body) = call(router, REGION, "CreateManagedPrefixList", &params).await;
    assert_eq!(
        status, 200,
        "the fixture prefix list must be created, got {status} with body {body}"
    );
    let prefix_list_id = element(&body, "prefixListId")
        .unwrap_or_else(|| panic!("the create must report a prefixListId: {body}"));
    vec![("PrefixListId".to_string(), prefix_list_id)]
}

#[tokio::test]
async fn a_page_size_the_read_serves_is_answered_with_a_page() {
    let router = emulator();
    for served in PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE {
        let element = result_element(served.operation);
        // One page size past the end of the published range the read serves beyond, and —
        // for a floor, where the interval is bounded on both sides — the far end of it too,
        // so the row is not the single value the recording carried.
        let asked: Vec<i64> = match served.bound {
            PageSizeBound::Smallest => {
                let floor = i64::from(served.published);
                if floor > 1 {
                    vec![floor - 1, 0]
                } else {
                    vec![0]
                }
            }
            PageSizeBound::Largest => {
                let ceiling = i64::from(served.published);
                vec![ceiling + 1, ceiling * 2]
            }
        };
        for max_results in asked {
            let case = format!("{} with MaxResults={max_results}", served.operation);
            let (status, body) = page_of(&router, served.operation, max_results).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            assert_eq!(
                member(&body, element).as_deref(),
                Some(""),
                "case {case:?}: expected <{element}> present and empty, got body {body}"
            );
        }
    }
}

#[tokio::test]
async fn the_other_end_of_the_published_range_still_refuses() {
    let router = emulator();
    for served in PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE {
        // A read whose service holds a request to NEITHER end of its published range carries one
        // entry per end, so it has no other end left: what it still refuses is a value that is no
        // page size at all.
        let served_at_both_ends = PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE
            .iter()
            .filter(|other| other.operation == served.operation)
            .count()
            > 1;
        // The end of the range the record does NOT cover is the one a request still has to
        // stay inside. The bound itself comes from the model, so each read states its own.
        let (max_results, published) = match (served_at_both_ends, served.bound) {
            (true, _) => (-1_i64, "window"),
            // A read whose FLOOR is served beyond is still held to its published ceiling,
            // which this suite reads off the model through the request it sends: a page size
            // far above any page EC2 serves is outside every one of them.
            (false, PageSizeBound::Smallest) => (1_000_001_i64, "ceiling"),
            // A read whose CEILING is served beyond is still held to its published floor, and
            // a negative page size is no page size at all for any of them.
            (false, PageSizeBound::Largest) => (-1_i64, "floor"),
        };
        let case = format!(
            "{} with MaxResults={max_results} past its published {published}",
            served.operation
        );
        let (status, body) = page_of(&router, served.operation, max_results).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert!(
            !error_code(&body).is_empty(),
            "case {case:?}: the refusal must carry an error code, got body {body}"
        );
    }
}

#[tokio::test]
async fn a_page_size_the_published_range_admits_is_served_unchanged() {
    let router = emulator();
    for served in PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE {
        // The bound itself is inside the published range, so it is served whether or not the
        // read serves beyond it: the record widens a window rather than moving it.
        let element = result_element(served.operation);
        let max_results = i64::from(served.published);
        let case = format!("{} with MaxResults={max_results}", served.operation);
        let (status, body) = page_of(&router, served.operation, max_results).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );
        assert_eq!(
            member(&body, element).as_deref(),
            Some(""),
            "case {case:?}: expected <{element}> present and empty, got body {body}"
        );
    }
}

#[tokio::test]
async fn a_page_below_the_floor_is_answered_with_the_smallest_page_the_read_serves() {
    let router = emulator();
    // `DescribeInstanceEventWindows` publishes 20..500 and serves a page below 20, so with ONE
    // window more than that floor the page a request for 19 gets is the floor-sized page the read
    // has to give — never more than the published window admits — and a token follows it.
    let floor: usize = 20;
    let mut created = Vec::new();
    for ordinal in 0..=floor {
        let params = vec![
            ("Name".to_string(), format!("window-{ordinal:02}")),
            ("CronExpression".to_string(), "* 0-4 * * 1".to_string()),
        ];
        let (status, body) = call(&router, REGION, "CreateInstanceEventWindow", &params).await;
        assert_eq!(
            status, 200,
            "case \"window {ordinal}\": expected HTTP 200 from the create, got {status} with \
             body {body}"
        );
        created.push(element(&body, "instanceEventWindowId").unwrap_or_default());
    }
    created.sort();

    let (status, body) = page_of(&router, "DescribeInstanceEventWindows", 19).await;
    assert_eq!(
        status, 200,
        "case \"a page of 19\": expected HTTP 200, got {status} with body {body}"
    );
    let reported = elements(&body, "instanceEventWindowId");
    assert_eq!(
        reported,
        created[..floor].to_vec(),
        "case \"a page of 19\": expected the first {floor} windows in id order, got {reported:?}"
    );
    let token = element(&body, "nextToken").unwrap_or_default();
    assert!(
        !token.is_empty(),
        "case \"a page of 19\": a window follows the page, so a token must be answered: {body}"
    );
}

#[tokio::test]
async fn a_read_held_to_its_whole_published_range_still_refuses_a_page_below_it() {
    let router = emulator();
    // A read the record does NOT name is held to the whole range its member publishes, so the
    // rewriting the rule needs reaches no other operation. `DescribeApplicationStatusChecks`
    // publishes 5..100 (`DescribeApplicationStatusChecksMaxResults`) and is recorded refusing
    // a page below it.
    let operation = "DescribeApplicationStatusChecks";
    assert!(
        served_page_size(operation).is_none(),
        "case {operation:?}: this read is held to its whole published range"
    );
    let (status, body) = page_of(&router, operation, 4).await;
    assert_eq!(
        status, 400,
        "case {operation:?}: expected HTTP 400 for a page below the published floor, \
         got {status} with body {body}"
    );
}
