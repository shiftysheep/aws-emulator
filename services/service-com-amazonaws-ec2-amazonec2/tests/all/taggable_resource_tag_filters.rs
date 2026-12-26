// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the TAG FILTER FAMILY on the describes of this API that report a
//! TAGGABLE resource, driven over the wire the service speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`, answered
//! with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test is that a describe over a resource that carries tags ANSWERS the tag
//! filter family — `tag:<key>`, `tag-key` and `tag-value` — whether or not the operation's own
//! `Filters` member enumerates it, which is the family the crate resolves in one place
//! ([`service_com_amazonaws_ec2_amazonec2::state::is_tag_filter_name`]). A name that is NOT one
//! of the family and not one the operation documents stays refused with EC2's
//! `InvalidParameterValue`, so the allowance is a filter family rather than a hole in the filter
//! table.
//!
//! Each row is a distinct input along what the rule generalises over — which describe answers,
//! which member of the family is sent, and which key it names — so no one row is the
//! specification.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, error_code, member};
use super::wire::{param, Param};

/// The Region every call here is signed for. None of the resources reported here is selected by
/// Region in these assertions — the Region is only the scope the ec2Query envelope is selected
/// by.
const REGION: &str = "us-east-1";

/// `(the describe, the element it carries its result set in, the field its `Filters` list
/// flattens into)` — one row per describe of a taggable resource whose own `Filters` member does
/// not enumerate the tag family, as the model spells the element and the member
/// (`smithy_query(query="operation",operation="<the describe>")`): a member with an `@xmlName`
/// is sent under that name, one without it under the member's own.
const READS: &[(&str, &str, &str)] = &[
    (
        "DescribeTransitGatewayAttachments",
        "transitGatewayAttachments",
        "Filter",
    ),
    (
        "DescribeCapacityManagerDataExports",
        "capacityManagerDataExportSet",
        "Filter",
    ),
    (
        "DescribeNetworkingFlexCostAllocationPolicies",
        "flexCostAllocationPolicies",
        "Filters",
    ),
];

/// The members of the tag filter family a caller may send, each with a key or value of its own:
/// the family spelled out by `DescribeInstanceEventWindowsRequest$Filters`, which publishes the
/// whole of it.
const TAG_FILTERS: &[(&str, &str)] = &[
    ("tag:Environment", "production"),
    ("tag:Name", "the-one-with-a-name"),
    ("tag-key", "Environment"),
    ("tag-value", "production"),
];

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

#[tokio::test]
async fn every_describe_of_a_taggable_resource_answers_the_tag_filters() {
    let router = emulator();
    for (operation, element, field) in READS {
        for (name, value) in TAG_FILTERS {
            let params: Vec<Param> = vec![
                param(&format!("{field}.1.Name"), name),
                param(&format!("{field}.1.Value.1"), value),
            ];
            let case = format!("{operation} narrowed by {name}={value}");
            let (status, body) = call(&router, REGION, operation, &params).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            // Nothing is stored, so what the filter selects is the empty set — the point of the
            // row being that the NAME is answered rather than refused.
            assert_eq!(
                member(&body, element).as_deref(),
                Some(""),
                "case {case:?}: expected <{element}> present and empty, got body {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_name_outside_the_family_and_the_documented_list_is_still_refused() {
    let router = emulator();
    for (operation, _, field) in READS {
        // A `tag:` prefix with no key names no tag, and a misspelling of the family is no
        // member of it: both stay refused.
        for name in ["tag:", "tag_key", "tags"] {
            let params: Vec<Param> = vec![
                param(&format!("{field}.1.Name"), name),
                param(&format!("{field}.1.Value.1"), "anything"),
            ];
            let case = format!("{operation} narrowed by {name:?}");
            let (status, body) = call(&router, REGION, operation, &params).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidParameterValue",
                "case {case:?}: expected InvalidParameterValue, got body {body}"
            );
        }
    }
}
