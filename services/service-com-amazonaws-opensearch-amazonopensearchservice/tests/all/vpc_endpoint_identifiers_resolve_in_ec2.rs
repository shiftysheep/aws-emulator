// SPDX-License-Identifier: CC0-1.0

//! Whether a service-managed VPC endpoint's placement names resources the account HOLDS is
//! decided from what the service that owns them ANSWERED.
//!
//! RULE: `VpcOptions$SubnetIds` and `VpcOptions$SecurityGroupIds` name resources of the
//! service that owns them, so a well-formed identifier that service answers nothing for names
//! nothing a placement could use: the call is refused synchronously with the modelled
//! `ValidationException` (HTTP 400) — a subnet with `The subnet ID '<id>' does not exist` and
//! a security group with `Invalid id: "<id>"`, each carrying the offending value from the
//! REQUEST — and nothing is written, so no endpoint is minted and a read still reports the
//! endpoint's own options and the status it was resting in. The subnets are what the placement
//! is derived from, so they are judged BEFORE the security groups and before the `DomainArn`
//! is resolved. The same call naming resources the account does hold is served and the
//! endpoint settles carrying them. Both calls that take `VpcOptions` for an endpoint are
//! judged by it: `CreateVpcEndpoint` and `UpdateVpcEndpoint`.
//!
//! A subnet and a security group are Amazon EC2's resources, so whether the account holds one
//! is EC2's to say: this suite mounts Amazon EC2 beside this service on ONE shared engine
//! ([`Emulator::with_network`]) and mints every VPC, subnet and group through that service's
//! own operations — including READING the group EC2 made with the VPC rather than naming one
//! by hand — so every refusal is grounded in what EC2 actually answered and every accepted
//! identifier is one EC2 handed out. Where no such service is mounted nothing is resolved and
//! nothing is refused, which [`super::vpc_security_groups_grounded_in_ec2`] drives; the FORM
//! an identifier has to take is decided without resolving anything and is driven there too.
//!
//! The rows differ along what the rule generalises over: WHICH member of the placement names
//! the unheld resource, which identifier width the unknown value takes (the long and the short
//! form EC2 issues), how many values the call names, where in the list the unknown one sits,
//! whether the held values are a client's own group or the default group EC2 makes with every
//! VPC, and what ELSE the same request gets wrong (an unknown group beside the unknown subnet,
//! a domain the account does not hold).

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::VPC_ENDPOINT_STATUS_ACTIVE;

use super::domain_lifecycle::{error_code, poll_until, settled_domain, Answer, Emulator};
use super::domain_vpc_network_interfaces::ec2;
use super::vpc_endpoint_updates::{read_endpoint, update_endpoint};
use super::vpc_endpoints::{create_endpoint, list_endpoints};

/// The engine release the domain below runs — one the service's catalog publishes for the
/// instance type it uses.
const ENGINE_VERSION: &str = "OpenSearch_2.11";

/// The instance type the domain below runs its data nodes on.
const INSTANCE_TYPE: &str = "t3.small.search";

/// The address prefix the suite's VPC is created with; each subnet takes one `/24` of it.
const CIDR_PREFIX: &str = "10.170";

/// The zones the suite's subnets are created in, one subnet per zone.
const ZONES: &[&str] = &["us-east-1a", "us-east-1b", "us-east-1c"];

/// The name EC2 gives the group it creates with every VPC, which is how the default group of a
/// VPC is READ here rather than assumed ("your VPC automatically comes with a default security
/// group", Amazon VPC User Guide).
const DEFAULT_GROUP_NAME: &str = "default";

/// Well-formed identifiers no create below handed out: EC2 answers for no subnet and no group
/// under any of them, in each of the two identifier widths it issues.
const UNKNOWN_SUBNET_LONG: &str = "subnet-0baadf00d00000001";
const UNKNOWN_SUBNET_SHORT: &str = "subnet-0baadf01";
const UNKNOWN_GROUP_LONG: &str = "sg-0baadf00d00000001";
const UNKNOWN_GROUP_SHORT: &str = "sg-0baadf01";

/// How AWS words a refusal of an identifier it holds no subnet for: fixed text around the
/// value from the request in single quotes. Spelled out here rather than taken from the crate,
/// so a change to either part fails this suite.
fn subnet_does_not_exist(value: &str) -> String {
    format!("The subnet ID '{value}' does not exist")
}

/// How AWS words a refusal of an identifier it holds no security group for: fixed text and the
/// value from the request in double quotes, written out here for the same reason.
fn invalid_id(value: &str) -> String {
    format!("Invalid id: \"{value}\"")
}

/// The CIDR block the `index`-th subnet of the suite's VPC is created with.
fn subnet_block(index: usize) -> String {
    format!("{CIDR_PREFIX}.{}.0/24", index + 1)
}

/// The network every call below names, minted through Amazon EC2 itself: `(the subnets, a
/// group a client created in the VPC, the group EC2 made with the VPC)`.
async fn given_network(client: &::aws_sdk_ec2::Client) -> (Vec<String>, String, String) {
    let vpc = client
        .create_vpc()
        .cidr_block(format!("{CIDR_PREFIX}.0.0/16"))
        .send()
        .await
        .expect("setup: EC2 must create the VPC")
        .vpc
        .and_then(|vpc| vpc.vpc_id)
        .expect("setup: the created VPC must carry an id");
    let mut subnets = Vec::new();
    for (index, zone) in ZONES.iter().enumerate() {
        subnets.push(
            client
                .create_subnet()
                .vpc_id(&vpc)
                .cidr_block(subnet_block(index))
                .availability_zone(*zone)
                .send()
                .await
                .expect("setup: EC2 must create the subnet")
                .subnet
                .and_then(|subnet| subnet.subnet_id)
                .expect("setup: the created subnet must carry an id"),
        );
    }
    let named = client
        .create_security_group()
        .group_name("opensearch-endpoint-identifiers")
        .description("the group an endpoint placement names")
        .vpc_id(&vpc)
        .send()
        .await
        .expect("setup: EC2 must create the security group")
        .group_id
        .expect("setup: the created group must carry an id");
    let default = client
        .describe_security_groups()
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name("vpc-id")
                .values(&vpc)
                .build(),
        )
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name("group-name")
                .values(DEFAULT_GROUP_NAME)
                .build(),
        )
        .send()
        .await
        .expect("setup: EC2 must report the VPC's groups")
        .security_groups
        .unwrap_or_default()
        .into_iter()
        .find_map(|group| group.group_id)
        .expect("setup: the VPC must come with its default group");
    (subnets, named, default)
}

/// One placement a call names, and the sentence the refusal it earns states.
struct Row {
    case: String,
    subnets: Vec<String>,
    groups: Vec<String>,
    message: String,
}

/// The `VpcOptions` a row names.
fn options(row: &Row) -> Value {
    json!({ "SubnetIds": row.subnets, "SecurityGroupIds": row.groups })
}

/// How many endpoints this account holds, read through the listing.
async fn held_endpoints(emulator: &Emulator) -> usize {
    let listed = list_endpoints(emulator, None).await;
    assert_eq!(
        listed.status, 200,
        "a listing of this account's endpoints must be served, got {} with {:?}",
        listed.status, listed.body
    );
    listed.body["VpcEndpointSummaryList"]
        .as_array()
        .map_or(0, Vec::len)
}

/// RULE: the answer is the modelled refusal, stating the row's sentence.
fn assert_refused(answer: &Answer, row: &Row) {
    assert_eq!(
        (answer.status, error_code(answer).as_str()),
        (400, "ValidationException"),
        "case {}: expected a 400 ValidationException, got {} with {:?}",
        row.case,
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(row.message.as_str()),
        "case {}: expected the sentence {:?}, got {:?}",
        row.case,
        row.message,
        answer.body
    );
}

/// The list of strings a placement member carries, in the order it carries them.
fn listed(endpoint: &Value, member: &str) -> Vec<String> {
    endpoint["VpcOptions"][member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect()
}

/// Look again until the endpoint rests active — the CONDITION a client waits for, never a
/// span — and answer the endpoint that read saw.
async fn active_endpoint(emulator: &Emulator, id: &str, case: &str) -> Value {
    poll_until(case, || async {
        read_endpoint(emulator, id).await["Status"] == json!(VPC_ENDPOINT_STATUS_ACTIVE)
    })
    .await;
    read_endpoint(emulator, id).await
}

/// The table: one row per way a placement can name a resource EC2 answers nothing for.
fn rows(subnets: &[String], named_group: &str, default_group: &str) -> Vec<Row> {
    let held_groups = vec![named_group.to_string()];
    vec![
        Row {
            case: "a subnet identifier of the long form the account holds no subnet for".into(),
            subnets: vec![UNKNOWN_SUBNET_LONG.to_string()],
            groups: held_groups.clone(),
            message: subnet_does_not_exist(UNKNOWN_SUBNET_LONG),
        },
        Row {
            case: "a subnet identifier of the short form the account holds no subnet for".into(),
            subnets: vec![UNKNOWN_SUBNET_SHORT.to_string()],
            groups: held_groups.clone(),
            message: subnet_does_not_exist(UNKNOWN_SUBNET_SHORT),
        },
        Row {
            case: "an unknown subnet after a subnet the account holds".into(),
            subnets: vec![subnets[0].clone(), UNKNOWN_SUBNET_LONG.to_string()],
            groups: held_groups.clone(),
            message: subnet_does_not_exist(UNKNOWN_SUBNET_LONG),
        },
        Row {
            case: "an unknown subnet before a subnet the account holds".into(),
            subnets: vec![UNKNOWN_SUBNET_SHORT.to_string(), subnets[1].clone()],
            groups: held_groups.clone(),
            message: subnet_does_not_exist(UNKNOWN_SUBNET_SHORT),
        },
        Row {
            case: "a group identifier of the long form the account holds no group for".into(),
            subnets: vec![subnets[0].clone()],
            groups: vec![UNKNOWN_GROUP_LONG.to_string()],
            message: invalid_id(UNKNOWN_GROUP_LONG),
        },
        Row {
            case: "a group identifier of the short form the account holds no group for".into(),
            subnets: vec![subnets[0].clone()],
            groups: vec![UNKNOWN_GROUP_SHORT.to_string()],
            message: invalid_id(UNKNOWN_GROUP_SHORT),
        },
        Row {
            case: "an unknown group after a group the account holds".into(),
            subnets: vec![subnets[0].clone()],
            groups: vec![named_group.to_string(), UNKNOWN_GROUP_LONG.to_string()],
            message: invalid_id(UNKNOWN_GROUP_LONG),
        },
        Row {
            case: "an unknown group before the VPC's own default group".into(),
            subnets: vec![subnets[0].clone()],
            groups: vec![UNKNOWN_GROUP_SHORT.to_string(), default_group.to_string()],
            message: invalid_id(UNKNOWN_GROUP_SHORT),
        },
        Row {
            // The subnets are what the placement is derived from, so they are judged first:
            // a call that gets BOTH halves wrong is told about the subnet.
            case: "an unknown subnet beside an unknown group".into(),
            subnets: vec![UNKNOWN_SUBNET_LONG.to_string()],
            groups: vec![UNKNOWN_GROUP_LONG.to_string()],
            message: subnet_does_not_exist(UNKNOWN_SUBNET_LONG),
        },
    ]
}

#[tokio::test]
async fn a_vpc_endpoint_call_refuses_a_placement_the_account_does_not_hold() {
    let emulator = Emulator::with_network();
    let client = ec2(&emulator);
    let (subnets, named_group, default_group) = given_network(&client).await;

    let domain = "endpoint-identifiers";
    let created = emulator
        .create(json!({
            "DomainName": domain,
            "EngineVersion": ENGINE_VERSION,
            "ClusterConfig": { "InstanceType": INSTANCE_TYPE, "InstanceCount": 1 },
            "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
            "VPCOptions": {
                "SubnetIds": [subnets[0].clone()],
                "SecurityGroupIds": [named_group.clone()],
            },
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateDomain({domain:?}) must be served, got {} with {:?}",
        created.status, created.body
    );
    let domain_arn = settled_domain(&emulator, domain).await["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the domain reported no ARN"))
        .to_owned();
    // An ARN of the same form naming a domain this account does not hold, built from the one
    // the service minted so only the domain name differs.
    let absent_domain_arn = domain_arn.replace(domain, "endpoint-identifiers-absent");

    let table = rows(&subnets, &named_group, &default_group);

    // THE CREATE half: every refused create mints nothing.
    let held_before = held_endpoints(&emulator).await;
    for row in &table {
        let refused = create_endpoint(
            &emulator,
            json!({ "DomainArn": domain_arn, "VpcOptions": options(row) }),
        )
        .await;
        assert_refused(&refused, row);
        assert_eq!(
            held_endpoints(&emulator).await,
            held_before,
            "case {}: a refused create must mint no endpoint",
            row.case
        );
    }

    // ... and the subnets are judged before the `DomainArn` is resolved: a call naming both an
    // unknown subnet and a domain this account does not hold is told about the subnet.
    let precedence = Row {
        case: "an unknown subnet on a domain this account does not hold".into(),
        subnets: vec![UNKNOWN_SUBNET_LONG.to_string()],
        groups: vec![named_group.clone()],
        message: subnet_does_not_exist(UNKNOWN_SUBNET_LONG),
    };
    let refused = create_endpoint(
        &emulator,
        json!({ "DomainArn": absent_domain_arn, "VpcOptions": options(&precedence) }),
    )
    .await;
    assert_refused(&refused, &precedence);
    assert_eq!(
        held_endpoints(&emulator).await,
        held_before,
        "case {}: a refused create must mint no endpoint",
        precedence.case
    );

    // ... while a create naming subnets and groups the account DOES hold is served, and the
    // endpoint settles carrying exactly them.
    let own_subnets = vec![subnets[0].clone(), subnets[1].clone()];
    let own_groups = vec![named_group.clone(), default_group.clone()];
    let case = "a create naming two subnets and two groups the account holds";
    let served = create_endpoint(
        &emulator,
        json!({
            "DomainArn": domain_arn,
            "VpcOptions": { "SubnetIds": own_subnets, "SecurityGroupIds": own_groups },
        }),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case {case}: expected the create to be served, got {} with {:?}",
        served.status, served.body
    );
    let id = served.body["VpcEndpoint"]["VpcEndpointId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: the create reported no VpcEndpointId"))
        .to_owned();
    let active = active_endpoint(&emulator, &id, case).await;
    assert_eq!(
        listed(&active, "SubnetIds"),
        own_subnets,
        "case {case}: the endpoint must carry the subnets the create named, got {active:?}"
    );
    assert_eq!(
        listed(&active, "SecurityGroupIds"),
        own_groups,
        "case {case}: the endpoint must carry the groups the create named, got {active:?}"
    );

    // THE CHANGE half of the same rule: every refused change leaves the endpoint standing —
    // its options and the status it was resting in.
    for row in &table {
        let before = read_endpoint(&emulator, &id).await;
        let answer = update_endpoint(&emulator, &id, &options(row)).await;
        assert_refused(&answer, row);
        let after = read_endpoint(&emulator, &id).await;
        assert_eq!(
            after, before,
            "case {}: a refused change must leave the endpoint standing, got {after:?}",
            row.case
        );
    }

    // ... and a change naming a third subnet of the same VPC behind the VPC's own default
    // group is served and settles in them.
    let moved_subnets = vec![subnets[2].clone()];
    let moved_groups = vec![default_group.clone()];
    let case = "a change naming a third subnet behind the default group";
    let answer = update_endpoint(
        &emulator,
        &id,
        &json!({ "SubnetIds": moved_subnets, "SecurityGroupIds": moved_groups }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the change to be served, got {} with {:?}",
        answer.status, answer.body
    );
    let settled = active_endpoint(&emulator, &id, case).await;
    assert_eq!(
        listed(&settled, "SubnetIds"),
        moved_subnets,
        "case {case}: the endpoint must carry the subnet the change named, got {settled:?}"
    );
    assert_eq!(
        listed(&settled, "SecurityGroupIds"),
        moved_groups,
        "case {case}: the endpoint must carry the group the change named, got {settled:?}"
    );
}
