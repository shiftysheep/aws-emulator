// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `DescribeNetworkingFlexCostAllocationPolicies`, driven over the wire the
//! service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test are:
//!
//! 1. the describe REPORTS THE STORE: a policy `CreateNetworkingFlexCostAllocationPolicy` minted
//!    is read back under its own id, with the members the create derived (the id, the ARN, the
//!    managing entity) as it stored them, and an account that holds no policy is answered with
//!    the result element present and empty rather than a refusal;
//! 2. it narrows by every filter it documents and by the TAG FILTER FAMILY every EC2 describe of
//!    a taggable resource answers — `tag:<key>`, `tag-key` and `tag-value` — whether or not the
//!    operation's own `Filters` member enumerates it, while a name outside both is refused;
//! 3. it pages in `FcaPolicyId` order, answering a `NextToken` only while a policy follows the
//!    page.
//!
//! Each row of the filter table is a distinct input along what rule 2 generalises over — which
//! attribute is selected on, whether the filter is a documented name or one of the tag family,
//! and whether the value matches — so no one row is the specification.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, member};
use super::wire::{param, Param};

/// The Region every call here is signed for: a policy's ARN carries the Region it was created
/// in, which is the one member of what is read back that depends on it.
const REGION: &str = "us-west-2";

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `DescribeNetworkingFlexCostAllocationPolicies` call, as its status and XML body.
async fn describe(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(
        router,
        REGION,
        "DescribeNetworkingFlexCostAllocationPolicies",
        params,
    )
    .await
}

/// Create one NAT gateway policy carrying `tags`, and answer its id.
async fn create_policy(
    router: &MultiServiceRouter,
    case: &str,
    tags: &[(&str, &str)],
) -> String {
    let mut params = vec![
        param("NetworkResourceType", "natgw"),
        param("NatFcaPolicyDocument.ReportingGranularity.1", "vpc"),
        param("NatFcaPolicyDocument.Dimensions.1", "data-transfer"),
    ];
    if !tags.is_empty() {
        params.push(param(
            "TagSpecifications.1.ResourceType",
            ec2::state::FLEX_COST_ALLOCATION_POLICY_RESOURCE,
        ));
    }
    for (index, (key, value)) in tags.iter().enumerate() {
        let position = index + 1;
        params.push(param(
            &format!("TagSpecifications.1.Tag.{position}.Key"),
            key,
        ));
        params.push(param(
            &format!("TagSpecifications.1.Tag.{position}.Value"),
            value,
        ));
    }
    let (status, body) = super::ec2_query::call(
        router,
        REGION,
        "CreateNetworkingFlexCostAllocationPolicy",
        &params,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the create, got {status} with body {body}"
    );
    let id = element(&body, "fcaPolicyId").unwrap_or_default();
    assert!(
        id.starts_with(ec2::state::FLEX_COST_ALLOCATION_POLICY_ID_PREFIX),
        "case {case:?}: expected a minted policy id, got {id:?} in body {body}"
    );
    id
}

/// The policy ids the describe reports for `params`, in the order it reported them.
async fn described_ids(router: &MultiServiceRouter, case: &str, params: &[Param]) -> Vec<String> {
    let (status, body) = describe(router, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    elements(&body, "fcaPolicyId")
}

#[tokio::test]
async fn an_account_with_no_policy_is_answered_an_empty_set() {
    let router = emulator();
    let (status, body) = describe(&router, &[]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 for an account with no policy, got {status} with body {body}"
    );
    assert_eq!(
        member(&body, "flexCostAllocationPolicies").as_deref(),
        Some(""),
        "expected <flexCostAllocationPolicies> present and empty, got body {body}"
    );
    assert_eq!(
        member(&body, "nextToken"),
        None,
        "nothing follows an empty page, so no token may be answered: {body}"
    );
}

#[tokio::test]
async fn a_created_policy_is_read_back_by_id() {
    let router = emulator();
    let created = create_policy(&router, "a NAT gateway policy", &[("Owner", "net")]).await;

    let reported = described_ids(
        &router,
        "the created policy by id",
        &[param("FcaPolicyIds.1", &created)],
    )
    .await;
    assert_eq!(
        reported,
        vec![created.clone()],
        "the describe must report the policy the create stored"
    );

    let (status, body) = describe(&router, &[param("FcaPolicyIds.1", &created)]).await;
    assert_eq!(status, 200, "expected HTTP 200, got body {body}");
    assert_eq!(
        element(&body, "managedBy").as_deref(),
        Some("account"),
        "the account's own call created the policy, so it is account-managed: {body}"
    );
    assert!(
        element(&body, "fcaPolicyArn")
            .unwrap_or_default()
            .contains(&created),
        "the policy's ARN must name the policy: {body}"
    );

    // An id the account holds no policy for is an error, not an absent row.
    let unknown = format!("fcap-{}", "0".repeat(17));
    let (status, body) = describe(&router, &[param("FcaPolicyIds.1", &unknown)]).await;
    assert_eq!(
        status, 400,
        "case \"an id the account holds no policy for\": expected HTTP 400, got {status} \
         with body {body}"
    );
    assert_eq!(
        error_code(&body),
        ec2::state::INVALID_FLEX_COST_ALLOCATION_POLICY_ID_NOT_FOUND,
        "expected the not-found code, got body {body}"
    );
}

#[tokio::test]
async fn the_describe_narrows_by_every_filter_it_answers() {
    let router = emulator();
    let created = create_policy(&router, "a tagged policy", &[("Owner", "net")]).await;

    // `(case, filter name, filter value, whether the policy is selected)` — the documented
    // names (`DescribeNetworkingFlexCostAllocationPoliciesRequest$Filters`) and the tag filter
    // family every EC2 describe of a taggable resource answers, each with a value that holds
    // and one that does not.
    let rows: Vec<(&str, &str, String, bool)> = vec![
        ("the policy's own id", "fca-policy-id", created.clone(), true),
        (
            "another policy's id",
            "fca-policy-id",
            format!("fcap-{}", "0".repeat(17)),
            false,
        ),
        ("the managing entity", "managed-by", "account".to_string(), true),
        (
            "an entity nothing is managed by here",
            "managed-by",
            "declarative-policy".to_string(),
            false,
        ),
        (
            "the network resource type",
            "network-resource-type",
            "natgw".to_string(),
            true,
        ),
        (
            "another network resource type",
            "network-resource-type",
            "pcx".to_string(),
            false,
        ),
        (
            "the showback default the create filled in",
            "showback-enabled",
            "true".to_string(),
            true,
        ),
        (
            "showback off",
            "showback-enabled",
            "false".to_string(),
            false,
        ),
        ("one tag by key and value", "tag:Owner", "net".to_string(), true),
        (
            "one tag by key and a value it does not carry",
            "tag:Owner",
            "other".to_string(),
            false,
        ),
        ("a tag key, whatever its value", "tag-key", "Owner".to_string(), true),
        (
            "a tag key nothing carries",
            "tag-key",
            "Absent".to_string(),
            false,
        ),
        (
            "a tag value, whatever its key",
            "tag-value",
            "net".to_string(),
            true,
        ),
    ];
    for (case, name, value, selected) in rows {
        let params = vec![
            param("Filters.1.Name", name),
            param("Filters.1.Value.1", &value),
        ];
        let reported = described_ids(&router, case, &params).await;
        let expected: Vec<String> = if selected {
            vec![created.clone()]
        } else {
            Vec::new()
        };
        assert_eq!(
            reported, expected,
            "case {case:?} on the filter {name:?}={value:?}: expected {expected:?}, \
             got {reported:?}"
        );
    }

    // A name outside both the documented list and the tag family is refused, so the allowance
    // is the tag family rather than a hole in the filter table.
    let params = vec![
        param("Filters.1.Name", "fca-policy-name"),
        param("Filters.1.Value.1", "anything"),
    ];
    let (status, body) = describe(&router, &params).await;
    assert_eq!(
        status, 400,
        "case \"an undocumented filter name\": expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidParameterValue",
        "expected InvalidParameterValue, got body {body}"
    );
}

#[tokio::test]
async fn the_describe_pages_in_id_order() {
    let router = emulator();
    // The smallest page the published range admits is 5 ("The range is 5 to 1000"), so one
    // policy more than that is what it takes to need a second page.
    let page_size: usize = 5;
    let mut created = Vec::new();
    for _ in 0..=page_size {
        created.push(create_policy(&router, "a page of policies", &[("Ordinal", "1")]).await);
    }
    created.sort();

    let first = vec![param("MaxResults", &page_size.to_string())];
    let (status, body) = describe(&router, &first).await;
    assert_eq!(status, 200, "expected HTTP 200, got body {body}");
    assert_eq!(
        elements(&body, "fcaPolicyId"),
        created[..page_size].to_vec(),
        "the first page must be the first {page_size} policies in id order: {body}"
    );
    let token = element(&body, "nextToken").unwrap_or_default();
    assert!(
        !token.is_empty(),
        "a policy follows the first page, so a token must be answered: {body}"
    );

    let second = vec![
        param("MaxResults", &page_size.to_string()),
        param("NextToken", &token),
    ];
    let (status, body) = describe(&router, &second).await;
    assert_eq!(status, 200, "expected HTTP 200, got body {body}");
    assert_eq!(
        elements(&body, "fcaPolicyId"),
        created[page_size..].to_vec(),
        "the token must resume at the policy after the first page: {body}"
    );
    assert_eq!(
        member(&body, "nextToken"),
        None,
        "nothing follows the last page, so no token may be answered: {body}"
    );

    // A token this service did not mint is refused rather than read as a position.
    let forged = vec![param("NextToken", "not-a-token")];
    let (status, body) = describe(&router, &forged).await;
    assert_eq!(
        status, 400,
        "case \"a token this service never minted\": expected HTTP 400, got {status} \
         with body {body}"
    );
}
