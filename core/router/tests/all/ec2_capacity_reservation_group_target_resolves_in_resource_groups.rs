// SPDX-License-Identifier: CC0-1.0

//! What a launch that targets a Capacity Reservation RESOURCE GROUP is served, across the two
//! services such a target spans.
//!
//! RULE: "the ARN of the Capacity Reservation resource group in which to run the instance"
//! (`smithy_query(query="shape",shape="CapacityReservationTarget")`) names a group that Resource
//! Groups — which OWNS groups — holds the Amazon EC2 Capacity Reservation pool configuration on,
//! so Amazon EC2 resolves that ARN against Resource Groups before anything is minted:
//!
//! 1. an ARN that names no such group — no group of the account at all, or a group defined by a
//!    resource query, or one whose service configuration associates it with something else — is no
//!    reservation group, and the launch is refused HTTP 400 `InvalidParameterValue` carrying `The
//!    given resource group arn ` + the ARN the request supplied + ` does not exist.`, with no
//!    instance left behind;
//! 2. an ARN that names a pool places the instance in the member reservation that reserves
//!    capacity for exactly it — "has matching attributes (instance type, platform, Availability
//!    Zone, and tenancy)" (`smithy_query(query="shape",shape="CapacityReservationPreference")`) —
//!    so the instance reports that reservation as its `Instance$CapacityReservationId` and the
//!    GROUP as its `CapacityReservationSpecification$CapacityReservationTarget`, and the
//!    reservation's own remaining capacity falls by the launch and returns when the instance stops
//!    running. A pool that holds no such member still EXISTS, so the launch naming it is served
//!    and the instance simply runs in no reservation — and in no other reservation of the account
//!    either, having named where it wanted to run.
//!
//! The REPORT is the other half of rule 2, and the model states it: "the action returns the
//! `capacityReservationPreference` response element if the instance is configured to run in
//! On-Demand capacity, or if it is configured in run in any `open` Capacity Reservation …. The
//! action returns the `capacityReservationTarget` response element if the instance explicily
//! targets a specific Capacity Reservation or Capacity Reservation group"
//! (`smithy_query(query="doc",shape="CapacityReservationSpecificationResponse")`) — the two
//! members are the two halves of one fact, so an instance that targeted a group reports the target
//! alone.
//!
//! This suite lives beside the router because the group is Resource Groups' resource and the
//! reservation is Amazon EC2's: every group below is created through Resource Groups' own
//! `CreateGroup` and filled through its own `GroupResources` on the SAME engine that serves EC2,
//! so what EC2 resolves is the record that service persisted rather than a copy, and every
//! reservation ARN added to a group is one EC2 minted.
//!
//! The rows differ along what the rule generalises over: for rule 1, WHAT the ARN names (a tag
//! query over the reservation type and over another type, a stack query, a group configured for
//! another EC2 service configuration, no group at all, and a pool group's name in another case);
//! for rule 2, WHERE the target is named (the launch template version, the request itself), the
//! member's own `InstanceMatchCriteria`, and how many members the pool holds.
//!
//! Nothing here waits for a fixed span: the `pending -> running` move is owed by the clock, so the
//! loop below looks again for the CONDITION under a generous deadline and no assertion is made
//! about elapsed time.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The percent-encoder that builds a form body and the readers that pull an element's text out of
// an XML answer are the test crate's own, written once in `all/query_wire.rs`.
use crate::query_wire::{authorization, block_of, element, elements, form_encode, opt_element};

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The Availability Zone every subnet and every reservation below sits in — the Region's first,
/// which offers the current-generation instance type these launches ask for.
const ZONE: &str = "us-west-2a";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The instance type the launches below ask for, and another type of the same family — the two
/// values rule 2's "instance type" attribute is generalised over.
const INSTANCE_TYPE: &str = "m5.large";
const OTHER_INSTANCE_TYPE: &str = "m5.xlarge";

/// The member of the modelled `CapacityReservationInstancePlatform` catalog a Linux AMI reports as
/// its `PlatformDetails` (`smithy_query(query="shape",shape="CapacityReservationInstancePlatform")`).
const LINUX: &str = "Linux/UNIX";

/// The two members of the modelled `InstanceMatchCriteria` catalog
/// (`smithy_query(query="shape",shape="InstanceMatchCriteria")`).
const TARGETED: &str = "targeted";
const OPEN: &str = "open";

/// The service configuration type that makes a resource group a Capacity Reservation pool, and the
/// other EC2 one `GroupResources` serves — both named in that operation's own documentation
/// (`smithy_query(query="doc",shape="GroupResources")`).
const POOL_CONFIGURATION: &str = "AWS::EC2::CapacityReservationPool";
const HOST_MANAGEMENT_CONFIGURATION: &str = "AWS::EC2::HostManagement";

/// The configuration type that carries a group's own parameters rather than associating it with a
/// service, and the parameter that limits which resource types a group admits (the AWS "Service
/// configurations for Resource Groups" reference, the vocabulary
/// `GroupConfigurationParameter$Name` is documented in).
const GENERIC_CONFIGURATION: &str = "AWS::ResourceGroups::Generic";
const ALLOWED_RESOURCE_TYPES: &str = "allowed-resource-types";

/// The CloudFormation-style name of the resource type a reservation pool holds
/// (`smithy_query(query="doc",shape="ResourceIdentifier",member="ResourceType")`), and another
/// type a tag query may name.
const CAPACITY_RESERVATION_TYPE: &str = "AWS::EC2::CapacityReservation";
const INSTANCE_TYPE_NAME: &str = "AWS::EC2::Instance";

/// The two values the modelled `QueryType` declares
/// (`smithy_query(query="shape",shape="QueryType")`).
const TAG_QUERY: &str = "TAG_FILTERS_1_0";
const STACK_QUERY: &str = "CLOUDFORMATION_STACK_1_0";

/// EC2's documented code for a parameter whose VALUE it cannot use.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The request member that carries the group a launch targets, on the request itself and inside a
/// launch template's data.
const GROUP_TARGET: &str =
    "CapacityReservationSpecification.CapacityReservationTarget.CapacityReservationResourceGroupArn";
const TEMPLATE_GROUP_TARGET: &str = "LaunchTemplateData.CapacityReservationSpecification.\
     CapacityReservationTarget.CapacityReservationResourceGroupArn";

/// The tag key every launch below puts on the instances it mints, so one launch's instances are
/// discoverable through `DescribeInstances`' own `tag:` filter.
const MARKER_KEY: &str = "Name";

/// How long one poll waits before looking again, and how many times it looks: the
/// `pending -> running` move is owed by the clock, so the loop waits for the CONDITION under a
/// deadline far longer than the move takes.
const POLL_INTERVAL: Duration = Duration::from_millis(100);
const POLL_ATTEMPTS: usize = 300;

/// One emulator carrying Amazon EC2 and Resource Groups over ONE shared engine, as the production
/// router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the front door's concern: the `Authorization` header below is what
    // routes a request and tells a handler its Region.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_resourcegroups_ardi::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// One ec2Query action, answered with its HTTP status and its XML body — a refusal included.
async fn ec2_answer(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2", REGION))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One ec2Query action that must be served, answered with its XML body.
async fn ec2(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = ec2_answer(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: EC2 {action} must be served, got {status} with {body}"
    );
    body
}

/// One Resource Groups call over its restJson1 wire, as its status and parsed body.
async fn rg_answer(router: &MultiServiceRouter, path: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", format!("resource-groups.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("resource-groups", REGION))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Resource Groups call that must be served, as its parsed body.
async fn rg(router: &MultiServiceRouter, case: &str, path: &str, body: &Value) -> Value {
    let (status, parsed) = rg_answer(router, path, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Resource Groups POST {path} must be served, got {status} with {parsed}"
    );
    parsed
}

/// The `Code` of an EC2 refusal, and its `Message`.
fn error_code(body: &str) -> String {
    opt_element(body, "Code").unwrap_or_else(|| "<no Code>".to_string())
}

fn error_message(body: &str) -> String {
    opt_element(body, "Message").unwrap_or_else(|| "<no Message>".to_string())
}

/// An AMI of the published catalog this account can already see, read off `DescribeImages` rather
/// than written down here: a launch must name an image the account can resolve.
async fn visible_image(router: &MultiServiceRouter) -> String {
    let body = ec2(router, "the published catalog", "DescribeImages", &[]).await;
    element(&body, "imageId")
}

/// A subnet of a VPC this account holds, in [`ZONE`], created through EC2's own operations.
async fn subnet(router: &MultiServiceRouter, case: &str) -> String {
    let vpc = element(
        &ec2(router, case, "CreateVpc", &[("CidrBlock", "10.9.0.0/16")]).await,
        "vpcId",
    );
    element(
        &ec2(
            router,
            case,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.9.1.0/24"),
                ("AvailabilityZone", ZONE),
            ],
        )
        .await,
        "subnetId",
    )
}

/// Reserve `count` instances of `instance_type` in [`ZONE`] under `criteria`, answering the
/// reservation's id and its own ARN as EC2 minted them.
async fn reserve(
    router: &MultiServiceRouter,
    case: &str,
    instance_type: &str,
    criteria: &str,
    count: &str,
) -> (String, String) {
    let body = ec2(
        router,
        case,
        "CreateCapacityReservation",
        &[
            ("AvailabilityZone", ZONE),
            ("InstanceType", instance_type),
            ("InstancePlatform", LINUX),
            ("InstanceCount", count),
            ("InstanceMatchCriteria", criteria),
        ],
    )
    .await;
    (
        element(&body, "capacityReservationId"),
        element(&body, "capacityReservationArn"),
    )
}

/// What `DescribeCapacityReservations` reports as the remaining capacity of one reservation.
async fn available(router: &MultiServiceRouter, case: &str, id: &str) -> i64 {
    let body = ec2(
        router,
        case,
        "DescribeCapacityReservations",
        &[("CapacityReservationId.1", id)],
    )
    .await;
    element(&body, "availableInstanceCount")
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: the remaining capacity must be a number"))
}

/// Create the Resource Groups group `name` with `configuration`, answering its ARN.
async fn group_with_configuration(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    configuration: Value,
) -> String {
    let created = rg(
        router,
        case,
        "/groups",
        &json!({ "Name": name, "Configuration": configuration }),
    )
    .await;
    created["Group"]["GroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create must report the group's ARN"))
        .to_string()
}

/// Create the Resource Groups group `name` from `document` as a resource query, answering its ARN.
async fn group_with_query(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    query_type: &str,
    document: Value,
) -> String {
    let created = rg(
        router,
        case,
        "/groups",
        &json!({
            "Name": name,
            "ResourceQuery": { "Type": query_type, "Query": document.to_string() }
        }),
    )
    .await;
    created["Group"]["GroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create must report the group's ARN"))
        .to_string()
}

/// The Capacity Reservation pool group `name`, as AWS documents one: the pool configuration
/// beside the group's own parameters limiting it to the reservation type.
async fn pool_group(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    group_with_configuration(
        router,
        case,
        name,
        json!([
            { "Type": POOL_CONFIGURATION },
            {
                "Type": GENERIC_CONFIGURATION,
                "Parameters": [
                    { "Name": ALLOWED_RESOURCE_TYPES, "Values": [CAPACITY_RESERVATION_TYPE] }
                ]
            }
        ]),
    )
    .await
}

/// Add `arns` to the group `group_arn` names, asserting the service recorded each membership.
async fn fill_group(router: &MultiServiceRouter, case: &str, group_arn: &str, arns: &[&str]) {
    let grouped = rg(
        router,
        case,
        "/group-resources",
        &json!({ "Group": group_arn, "ResourceArns": arns }),
    )
    .await;
    let succeeded: Vec<&str> = grouped["Succeeded"]
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert_eq!(
        succeeded, arns,
        "case {case:?}: expected GroupResources to record {arns:?}, got {grouped}"
    );
    // Read the membership back through the service's own listing: the round trip is what proves
    // the grouping was persisted rather than echoed.
    let listed = rg(
        router,
        case,
        "/list-group-resources",
        &json!({ "Group": group_arn }),
    )
    .await;
    let mut members: Vec<&str> = listed["Resources"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["Identifier"]["ResourceArn"].as_str())
                .collect()
        })
        .unwrap_or_default();
    members.sort_unstable();
    let mut expected = arns.to_vec();
    expected.sort_unstable();
    assert_eq!(
        members, expected,
        "case {case:?}: expected the group to hold {expected:?}, got {listed}"
    );
}

/// The instances the marker tag `marker` selects, through `DescribeInstances`' own `tag:` filter.
async fn marked_instances(router: &MultiServiceRouter, case: &str, marker: &str) -> Vec<String> {
    let body = ec2(
        router,
        case,
        "DescribeInstances",
        &[
            ("Filter.1.Name", &format!("tag:{MARKER_KEY}")),
            ("Filter.1.Value.1", marker),
        ],
    )
    .await;
    elements(&body, "instanceId")
}

/// The form parameters of a launch of one instance into `subnet_id`, marked with `marker`.
fn launch_params<'a>(
    image_id: &'a str,
    subnet_id: &'a str,
    marker: &'a str,
) -> Vec<(&'a str, &'a str)> {
    vec![
        ("ImageId", image_id),
        ("InstanceType", INSTANCE_TYPE),
        ("MinCount", "1"),
        ("MaxCount", "1"),
        ("SubnetId", subnet_id),
        ("TagSpecification.1.ResourceType", "instance"),
        ("TagSpecification.1.Tag.1.Key", MARKER_KEY),
        ("TagSpecification.1.Tag.1.Value", marker),
    ]
}

/// RULE 1: a launch whose Capacity Reservation target names an ARN that is no Capacity Reservation
/// pool is refused `InvalidParameterValue` with the fixed sentence naming that ARN, and leaves no
/// instance behind — while the IDENTICAL launch naming a pool group that holds a matching
/// reservation is served.
#[tokio::test]
async fn a_target_that_is_no_reservation_pool_is_refused_and_launches_nothing() {
    let case = "the estate";
    let router = emulator();
    let image_id = visible_image(&router).await;
    let subnet_id = subnet(&router, case).await;
    let (reservation_id, reservation_arn) =
        reserve(&router, case, INSTANCE_TYPE, TARGETED, "1").await;

    // The group every refusal below is measured against: a real reservation pool holding the
    // reservation, so the rows differ from it in nothing but what their own ARN names.
    let pool = pool_group(&router, case, "sim2real-pool").await;
    fill_group(&router, case, &pool, &[reservation_arn.as_str()]).await;

    // An ARN of the same form that names no group of this account at all, built off the pool's own
    // ARN so the account and the Region are this emulator's rather than invented.
    let absent = pool.replace("sim2real-pool", "sim2real-no-such-group");
    // And the pool's own name in another case: a group identifier is the name as created, so this
    // names no group either.
    let miscased = pool.replace("sim2real-pool", "SIM2REAL-POOL");

    let rows: Vec<(&str, String)> = vec![
        (
            "a tag query over the reservation type",
            group_with_query(
                &router,
                case,
                "sim2real-tag-query",
                TAG_QUERY,
                json!({
                    "ResourceTypeFilters": [CAPACITY_RESERVATION_TYPE],
                    "TagFilters": [{ "Key": "pool", "Values": ["alpha"] }]
                }),
            )
            .await,
        ),
        (
            "a tag query over another resource type",
            group_with_query(
                &router,
                case,
                "sim2real-other-query",
                TAG_QUERY,
                json!({ "ResourceTypeFilters": [INSTANCE_TYPE_NAME] }),
            )
            .await,
        ),
        (
            "a stack query",
            group_with_query(
                &router,
                case,
                "sim2real-stack-query",
                STACK_QUERY,
                json!({ "StackIdentifier": "demo-stack" }),
            )
            .await,
        ),
        (
            "a group configured for another Amazon EC2 service configuration",
            group_with_configuration(
                &router,
                case,
                "sim2real-hosts",
                json!([{ "Type": HOST_MANAGEMENT_CONFIGURATION }]),
            )
            .await,
        ),
        ("no group of the account at all", absent),
        ("the pool's name in another case", miscased),
    ];

    for (label, group_arn) in &rows {
        let marker = format!("sim2real-refused-{}", label.replace(' ', "-"));
        let mut params = launch_params(&image_id, &subnet_id, &marker);
        params.push((GROUP_TARGET, group_arn.as_str()));
        let (status, body) = ec2_answer(&router, "RunInstances", &params).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, INVALID_PARAMETER_VALUE),
            "case {label:?}: expected 400 {INVALID_PARAMETER_VALUE}, got {status} with {body}"
        );
        let expected = format!("The given resource group arn {group_arn} does not exist.");
        assert_eq!(
            error_message(&body),
            expected,
            "case {label:?}: expected the message {expected:?}, got {}",
            error_message(&body)
        );
        let left_behind = marked_instances(&router, label, &marker).await;
        assert!(
            left_behind.is_empty(),
            "case {label:?}: expected the refused launch to mint nothing, got {left_behind:?}"
        );
    }

    // The reservation the pool holds was never touched by any refusal above.
    assert_eq!(
        available(&router, case, &reservation_id).await,
        1,
        "case {case:?}: expected the pool's reservation to keep its free seat through every refusal"
    );

    // And the identical launch naming the POOL is served, which is what makes the refusals above a
    // statement about the ARN rather than about the member.
    let marker = "sim2real-served";
    let mut params = launch_params(&image_id, &subnet_id, marker);
    params.push((GROUP_TARGET, pool.as_str()));
    let served = ec2(&router, case, "RunInstances", &params).await;
    assert_eq!(
        elements(&served, "instanceId").len(),
        1,
        "case {case:?}: expected the pool-targeted launch to mint one instance, got {served}"
    );

    // A pool holding NOTHING is still a pool, so the launch naming it is served too — the group
    // exists, and the instance simply runs in no reservation of it.
    let empty_case = "an empty pool group";
    let empty = pool_group(&router, empty_case, "sim2real-empty-pool").await;
    let marker = "sim2real-served-empty";
    let mut params = launch_params(&image_id, &subnet_id, marker);
    params.push((GROUP_TARGET, empty.as_str()));
    let served = ec2(&router, empty_case, "RunInstances", &params).await;
    let launched = elements(&served, "instanceId");
    assert_eq!(
        launched.len(),
        1,
        "case {empty_case:?}: expected the launch to mint one instance, got {served}"
    );
    let reported = ec2(
        &router,
        empty_case,
        "DescribeInstances",
        &[("InstanceId.1", launched[0].as_str())],
    )
    .await;
    assert_eq!(
        opt_element(&reported, "capacityReservationId"),
        None,
        "case {empty_case:?}: expected the instance to run in no reservation, got {reported}"
    );
    let specification = block_of(&reported, "capacityReservationSpecification")
        .unwrap_or_else(|| panic!("case {empty_case:?}: no capacity specification in {reported}"));
    let target = block_of(specification, "capacityReservationTarget")
        .unwrap_or_else(|| panic!("case {empty_case:?}: no target in {specification}"));
    assert_eq!(
        opt_element(target, "capacityReservationResourceGroupArn").as_deref(),
        Some(empty.as_str()),
        "case {empty_case:?}: expected the instance to report the group it targeted, got {target}"
    );
    // The pool's own reservation is untouched by it: an instance the empty pool could not place
    // is not put in some other reservation of the account instead.
    assert_eq!(
        available(&router, empty_case, &reservation_id).await,
        0,
        "case {empty_case:?}: expected only the pool-targeted launch above to have taken a seat"
    );
}

/// One row of rule 2: where the target is named, what the pool holds, and under which match
/// criteria the member that must take the launch reserves its capacity.
struct PoolRow {
    case: &'static str,
    /// The `InstanceMatchCriteria` of the member that must take the launch.
    criteria: &'static str,
    /// Whether a member reservation of ANOTHER instance type is added to the pool first, so the
    /// launch has to choose the matching one out of two.
    decoy: bool,
    /// Whether the target is named on the launch TEMPLATE version rather than on the request.
    through_template: bool,
}

/// The rows rule 2 is asserted over.
const POOL_ROWS: &[PoolRow] = &[
    PoolRow {
        case: "a targeted member named through the launch template",
        criteria: TARGETED,
        decoy: false,
        through_template: true,
    },
    PoolRow {
        case: "an open member named on the request, chosen out of two members",
        criteria: OPEN,
        decoy: true,
        through_template: false,
    },
    PoolRow {
        case: "a targeted member named on the request, chosen out of two members",
        criteria: TARGETED,
        decoy: true,
        through_template: false,
    },
];

/// RULE 2: a launch that targets a Capacity Reservation pool runs IN the member reservation whose
/// attributes match it — reporting that reservation and the GROUP it targeted, and nothing about a
/// preference — and the member's remaining capacity falls by the launch and returns when the
/// instance stops running.
#[tokio::test]
async fn a_group_targeted_launch_runs_in_the_pools_matching_reservation() {
    for row in POOL_ROWS {
        let case = row.case;
        let router = emulator();
        let image_id = visible_image(&router).await;
        let subnet_id = subnet(&router, case).await;

        let mut members: Vec<String> = Vec::new();
        if row.decoy {
            let (_, decoy_arn) =
                reserve(&router, case, OTHER_INSTANCE_TYPE, row.criteria, "1").await;
            members.push(decoy_arn);
        }
        let (reservation_id, reservation_arn) =
            reserve(&router, case, INSTANCE_TYPE, row.criteria, "1").await;
        members.push(reservation_arn);

        let pool = pool_group(&router, case, "sim2real-pool").await;
        let member_arns: Vec<&str> = members.iter().map(String::as_str).collect();
        fill_group(&router, case, &pool, &member_arns).await;
        assert_eq!(
            available(&router, case, &reservation_id).await,
            1,
            "case {case:?}: expected the member to report its one free seat before the launch"
        );

        // The launch template every row launches from: the target sits in its data for the row
        // that names it there, and on the request for the row that does not.
        let mut template_params: Vec<(&str, &str)> = vec![
            ("LaunchTemplateName", "sim2real-template"),
            ("LaunchTemplateData.ImageId", image_id.as_str()),
            ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
        ];
        if row.through_template {
            template_params.push((TEMPLATE_GROUP_TARGET, pool.as_str()));
        }
        let template =
            ec2(&router, case, "CreateLaunchTemplate", &template_params).await;
        let template_id = element(&template, "launchTemplateId");

        let marker = "sim2real-pool-launch";
        let mut params: Vec<(&str, &str)> = vec![
            ("LaunchTemplate.LaunchTemplateId", template_id.as_str()),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("SubnetId", subnet_id.as_str()),
            ("TagSpecification.1.ResourceType", "instance"),
            ("TagSpecification.1.Tag.1.Key", MARKER_KEY),
            ("TagSpecification.1.Tag.1.Value", marker),
        ];
        if !row.through_template {
            params.push((GROUP_TARGET, pool.as_str()));
        }
        let launched = ec2(&router, case, "RunInstances", &params).await;
        let instance_id = element(&launched, "instanceId");

        // The instance reaches `running` because the clock owes it, so the condition is polled for
        // rather than waited out.
        let mut reported = String::new();
        let mut state = String::new();
        for _ in 0..POLL_ATTEMPTS {
            reported = ec2(
                &router,
                case,
                "DescribeInstances",
                &[("InstanceId.1", instance_id.as_str())],
            )
            .await;
            state = block_of(&reported, "instanceState")
                .and_then(|held| opt_element(held, "name"))
                .unwrap_or_default();
            if state == "running" {
                break;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        assert_eq!(
            state, "running",
            "case {case:?}: expected the instance to reach running, last read {reported}"
        );
        assert_eq!(
            opt_element(&reported, "capacityReservationId").as_deref(),
            Some(reservation_id.as_str()),
            "case {case:?}: expected the instance to run in {reservation_id}, got {reported}"
        );
        let specification = block_of(&reported, "capacityReservationSpecification")
            .unwrap_or_else(|| panic!("case {case:?}: no capacity specification in {reported}"));
        let target = block_of(specification, "capacityReservationTarget")
            .unwrap_or_else(|| panic!("case {case:?}: no target in {specification}"));
        assert_eq!(
            opt_element(target, "capacityReservationResourceGroupArn").as_deref(),
            Some(pool.as_str()),
            "case {case:?}: expected the instance to report the group it targeted, got {target}"
        );
        assert_eq!(
            opt_element(specification, "capacityReservationPreference"),
            None,
            "case {case:?}: a targeted instance must report no preference, got {specification}"
        );
        assert_eq!(
            available(&router, case, &reservation_id).await,
            0,
            "case {case:?}: expected the launch to take the member's one seat"
        );

        // And the seat comes back when the instance stops running.
        ec2(
            &router,
            case,
            "TerminateInstances",
            &[("InstanceId.1", instance_id.as_str())],
        )
        .await;
        assert_eq!(
            available(&router, case, &reservation_id).await,
            1,
            "case {case:?}: expected the terminated instance to give its seat back"
        );
    }
}

/// RULE 1 and RULE 2 again, on the OTHER operation that takes a `CapacityReservationTarget`: a
/// stopped instance pointed at a group is held to the same resolution — an ARN that is no pool
/// refuses the modify and changes nothing, and the pool's matching member is the reservation the
/// instance then runs in, reported as the group it targets.
#[tokio::test]
async fn pointing_a_stopped_instance_at_a_group_resolves_the_same_way() {
    let case = "a stopped instance pointed at a pool";
    let router = emulator();
    let image_id = visible_image(&router).await;
    let subnet_id = subnet(&router, case).await;
    // A `targeted` member, so the plain launch below is not placed in it: "the Capacity
    // Reservation only accepts instances that … explicitly target the Capacity Reservation"
    // (`CapacityReservation$InstanceMatchCriteria`).
    let (reservation_id, reservation_arn) =
        reserve(&router, case, INSTANCE_TYPE, TARGETED, "1").await;
    let pool = pool_group(&router, case, "sim2real-pool").await;
    fill_group(&router, case, &pool, &[reservation_arn.as_str()]).await;
    let not_a_pool = group_with_query(
        &router,
        case,
        "sim2real-tag-query",
        TAG_QUERY,
        json!({ "ResourceTypeFilters": [CAPACITY_RESERVATION_TYPE] }),
    )
    .await;

    let launched = ec2(
        &router,
        case,
        "RunInstances",
        &launch_params(&image_id, &subnet_id, "sim2real-modify"),
    )
    .await;
    let instance_id = element(&launched, "instanceId");
    ec2(
        &router,
        case,
        "StopInstances",
        &[("InstanceId.1", instance_id.as_str())],
    )
    .await;
    // The `stopping -> stopped` move is owed by the clock, so the condition is polled for.
    let mut state = String::new();
    let mut reported = String::new();
    for _ in 0..POLL_ATTEMPTS {
        reported = ec2(
            &router,
            case,
            "DescribeInstances",
            &[("InstanceId.1", instance_id.as_str())],
        )
        .await;
        state = block_of(&reported, "instanceState")
            .and_then(|held| opt_element(held, "name"))
            .unwrap_or_default();
        if state == "stopped" {
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert_eq!(
        state, "stopped",
        "case {case:?}: expected the instance to reach stopped, last read {reported}"
    );

    let (status, body) = ec2_answer(
        &router,
        "ModifyInstanceCapacityReservationAttributes",
        &[
            ("InstanceId", instance_id.as_str()),
            (GROUP_TARGET, not_a_pool.as_str()),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, INVALID_PARAMETER_VALUE),
        "case {case:?}: expected 400 {INVALID_PARAMETER_VALUE}, got {status} with {body}"
    );
    let expected = format!("The given resource group arn {not_a_pool} does not exist.");
    assert_eq!(
        error_message(&body),
        expected,
        "case {case:?}: expected the message {expected:?}, got {}",
        error_message(&body)
    );
    assert_eq!(
        available(&router, case, &reservation_id).await,
        1,
        "case {case:?}: expected the refused modify to take no seat"
    );

    ec2(
        &router,
        case,
        "ModifyInstanceCapacityReservationAttributes",
        &[
            ("InstanceId", instance_id.as_str()),
            (GROUP_TARGET, pool.as_str()),
        ],
    )
    .await;
    let reported = ec2(
        &router,
        case,
        "DescribeInstances",
        &[("InstanceId.1", instance_id.as_str())],
    )
    .await;
    assert_eq!(
        opt_element(&reported, "capacityReservationId").as_deref(),
        Some(reservation_id.as_str()),
        "case {case:?}: expected the instance to run in {reservation_id}, got {reported}"
    );
    let specification = block_of(&reported, "capacityReservationSpecification")
        .unwrap_or_else(|| panic!("case {case:?}: no capacity specification in {reported}"));
    let target = block_of(specification, "capacityReservationTarget")
        .unwrap_or_else(|| panic!("case {case:?}: no target in {specification}"));
    assert_eq!(
        opt_element(target, "capacityReservationResourceGroupArn").as_deref(),
        Some(pool.as_str()),
        "case {case:?}: expected the instance to report the group it targets, got {target}"
    );
    assert_eq!(
        available(&router, case, &reservation_id).await,
        0,
        "case {case:?}: expected the modify to take the member's one seat"
    );
}
