// SPDX-License-Identifier: CC0-1.0

//! `ModifyReplicationSubnetGroup`: which subnet lists DMS will re-make a replication subnet
//! group out of, and what the group then reports.
//!
//! The rules under test:
//!
//! 1. The operation modifies a group the account HOLDS: an identifier that names none is
//!    refused `ResourceNotFoundFault`, naming the identifier as the caller sent it, and
//!    creates nothing.
//! 2. The subnets a request names are EC2's resources, so the accepted list is the one EC2
//!    places: an identifier the account holds no subnet for, and a subnet outside the ONE VPC
//!    the group belongs to, are each refused as a parameter value DMS cannot use — the same
//!    readings `CreateReplicationSubnetGroup` holds a new group's list to.
//! 3. A group's subnets have to cover at least two distinct Availability Zones — "The VPC
//!    needs to have at least one subnet in at least two availability zones in the Amazon Web
//!    Services Region, otherwise the service will throw a
//!    ReplicationSubnetGroupDoesNotCoverEnoughAZs exception"
//!    (`CreateReplicationSubnetGroup`'s own doc, which states the rule a group's subnet list
//!    is held to).
//! 4. An accepted modify REPLACES the group's subnets and leaves every member the request
//!    does not carry as the group holds it ("A description for the replication instance
//!    subnet group" is optional), and every refused one leaves the group exactly as it was.
//!
//! The rows span what the rules generalise over: how many subnets a request names (one, two,
//! three), how those subnets are distributed over zones (one zone, two subnets of one zone,
//! two zones, three zones), where a named value fails to resolve (an id no subnet carries, a
//! value that is no subnet id at all, a subnet EC2 has since deleted), whether the subnets
//! belong to the group's VPC, and whether the request carries a description. Nothing here
//! reaches into either store: a subnet exists only because EC2 answered for it, and a group's
//! membership is only what a later DMS read reports.

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    invalid_subnets_message, subnets_in_different_vpcs_message,
    MIN_SUBNET_GROUP_AVAILABILITY_ZONES,
};

use crate::migration_task_slice::{error_code, text, Emulator, REGION};
use crate::subnet_group_placement::{create_subnet, create_vpc, Subnet};

/// The error code DMS answers a parameter value it cannot use with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error code DMS answers a resource it does not hold with.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundFault";

/// The error code DMS answers a subnet list that does not span enough zones with.
const NOT_ENOUGH_AZS: &str = "ReplicationSubnetGroupDoesNotCoverEnoughAZs";

/// The CIDRs of the two VPCs the rows draw subnets from.
const VPC_CIDR: &str = "10.52.0.0/16";
const OTHER_VPC_CIDR: &str = "10.53.0.0/16";

/// The description the group is created with, which a modify that omits the member keeps.
const ORIGINAL_DESCRIPTION: &str = "the subnets payments replicates in";

/// The account's network, created through EC2 itself.
struct Network {
    /// The VPC the group and all but one of the subnets below belong to.
    vpc: String,
    /// A second VPC, for the row naming a subnet outside the group's.
    other_vpc: String,
    /// The Availability Zones of [`REGION`], as EC2 reports them.
    zones: Vec<String>,
    /// One subnet per zone in `vpc`, in zone order.
    per_zone: Vec<Subnet>,
    /// A SECOND subnet in the first zone, so a two-subnet list can still cover one zone.
    twin_in_first_zone: Subnet,
    /// A subnet of `other_vpc`, in the second zone.
    in_other_vpc: Subnet,
}

/// How many zones the fixture spreads subnets over: enough for a list covering one, two and
/// three of them.
const FIXTURE_ZONES: usize = 3;

/// Create the network the rows are built from, through EC2's own operations.
async fn create_network(ec2: &::aws_sdk_ec2::Client) -> Network {
    let zones: Vec<String> = ec2
        .describe_availability_zones()
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: EC2 must report {REGION}'s zones: {error:?}"))
        .availability_zones()
        .iter()
        .filter_map(|zone| zone.zone_name().map(str::to_string))
        .collect();
    assert!(
        zones.len() >= FIXTURE_ZONES,
        "setup: expected {REGION} to have at least {FIXTURE_ZONES} zones, got {zones:?}"
    );

    let vpc = create_vpc(ec2, VPC_CIDR).await;
    let other_vpc = create_vpc(ec2, OTHER_VPC_CIDR).await;
    let mut per_zone: Vec<Subnet> = Vec::with_capacity(FIXTURE_ZONES);
    for (index, zone) in zones.iter().take(FIXTURE_ZONES).enumerate() {
        per_zone.push(create_subnet(ec2, &vpc, &format!("10.52.{index}.0/24"), zone).await);
    }
    let twin_in_first_zone = create_subnet(ec2, &vpc, "10.52.100.0/24", &zones[0]).await;
    let in_other_vpc = create_subnet(ec2, &other_vpc, "10.53.0.0/24", &zones[1]).await;

    Network {
        vpc,
        other_vpc,
        zones,
        per_zone,
        twin_in_first_zone,
        in_other_vpc,
    }
}

/// What a row expects the modify to answer.
enum Expect {
    /// HTTP 200, with the group re-made over the named subnets.
    Accepted,
    /// HTTP 400 with this error code and this message.
    Refused(&'static str, String),
}

/// One modify the rules are asserted over.
struct Row {
    /// What this row varies.
    case: &'static str,
    /// The subnets the modify names, as `(id, zone)` — a zone of `None` for a value the
    /// account holds no subnet for, which a group can therefore not be made of.
    named: Vec<(String, Option<String>)>,
    /// The description the modify carries, or `None` when it omits the member.
    description: Option<&'static str>,
    /// What the modify must answer.
    expect: Expect,
}

/// The `(SubnetIdentifier, SubnetAvailabilityZone.Name)` pairs a group reports, sorted so two
/// readings of one group compare regardless of order.
fn reported_subnets(group: &Value) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = group
        .pointer("/Subnets")
        .and_then(Value::as_array)
        .map(|subnets| {
            subnets
                .iter()
                .map(|subnet| {
                    (
                        text(subnet, "/SubnetIdentifier"),
                        text(subnet, "/SubnetAvailabilityZone/Name"),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    pairs.sort();
    pairs
}

/// The group `identifier` as `DescribeReplicationSubnetGroups` reports it, read back through
/// the implemented describe rather than out of any store.
async fn read_back(emulator: &Emulator, case: &str, identifier: &str) -> Value {
    let described = emulator
        .ok(
            case,
            "DescribeReplicationSubnetGroups",
            &json!({
                "Filters": [{
                    "Name": "replication-subnet-group-id",
                    "Values": [identifier],
                }],
            }),
        )
        .await;
    let groups = described
        .pointer("/ReplicationSubnetGroups")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        groups.len(),
        1,
        "case {case:?}: expected the describe to report the one group {identifier}, got \
         {described}"
    );
    groups.into_iter().next().unwrap_or(Value::Null)
}

/// Create the group every row modifies: two subnets covering the minimum, in `network.vpc`.
async fn create_group(emulator: &Emulator, network: &Network, identifier: &str) -> Vec<String> {
    let subnet_ids: Vec<String> = network
        .per_zone
        .iter()
        .take(MIN_SUBNET_GROUP_AVAILABILITY_ZONES)
        .map(|subnet| subnet.id.clone())
        .collect();
    emulator
        .ok(
            "setup",
            "CreateReplicationSubnetGroup",
            &json!({
                "ReplicationSubnetGroupIdentifier": identifier,
                "ReplicationSubnetGroupDescription": ORIGINAL_DESCRIPTION,
                "SubnetIds": subnet_ids,
            }),
        )
        .await;
    subnet_ids
}

/// Every row, built from the network EC2 answered for.
fn rows(network: &Network) -> Vec<Row> {
    let placed = |subnet: &Subnet| (subnet.id.clone(), Some(subnet.zone.clone()));
    let first = &network.per_zone[0];
    let second = &network.per_zone[1];
    let third = &network.per_zone[2];
    vec![
        Row {
            case: "a swap onto two other zones, with the description omitted",
            named: vec![placed(second), placed(third)],
            description: None,
            expect: Expect::Accepted,
        },
        Row {
            case: "a swap that also carries a new description",
            named: vec![placed(first), placed(third)],
            description: Some("the subnets payments replicates in, after the swap"),
            expect: Expect::Accepted,
        },
        Row {
            case: "a widening onto three subnets in three zones",
            named: vec![placed(first), placed(second), placed(third)],
            description: None,
            expect: Expect::Accepted,
        },
        Row {
            case: "three subnets over two zones",
            named: vec![
                placed(first),
                placed(&network.twin_in_first_zone),
                placed(second),
            ],
            description: None,
            expect: Expect::Accepted,
        },
        Row {
            case: "one subnet, so one zone",
            named: vec![placed(first)],
            description: None,
            expect: Expect::Refused(NOT_ENOUGH_AZS, String::new()),
        },
        Row {
            case: "two subnets of the SAME zone, so still one zone",
            named: vec![placed(first), placed(&network.twin_in_first_zone)],
            description: None,
            expect: Expect::Refused(NOT_ENOUGH_AZS, String::new()),
        },
        Row {
            case: "no subnets at all, so no zone",
            named: Vec::new(),
            description: None,
            expect: Expect::Refused(NOT_ENOUGH_AZS, String::new()),
        },
        Row {
            case: "an id no subnet of the account carries",
            named: vec![
                placed(first),
                ("subnet-0ffffffffffffffff".to_string(), None),
            ],
            description: None,
            expect: Expect::Refused(
                INVALID_PARAMETER_VALUE,
                invalid_subnets_message(&[first.id.clone(), "subnet-0ffffffffffffffff".to_string()]),
            ),
        },
        Row {
            case: "a value that is no subnet id at all",
            named: vec![placed(first), ("not-a-subnet".to_string(), None)],
            description: None,
            expect: Expect::Refused(
                INVALID_PARAMETER_VALUE,
                invalid_subnets_message(&[first.id.clone(), "not-a-subnet".to_string()]),
            ),
        },
        Row {
            case: "a subnet of ANOTHER VPC than the group's",
            named: vec![placed(first), placed(&network.in_other_vpc)],
            description: None,
            // The group reports ONE VpcId, so the refusal names the group's VPC and the one
            // the subnet outside it belongs to.
            expect: Expect::Refused(
                INVALID_PARAMETER_VALUE,
                subnets_in_different_vpcs_message(&network.vpc, &network.other_vpc),
            ),
        },
        Row {
            case: "only subnets of another VPC, so the group would move",
            named: vec![placed(&network.in_other_vpc)],
            description: None,
            expect: Expect::Refused(
                INVALID_PARAMETER_VALUE,
                subnets_in_different_vpcs_message(&network.vpc, &network.other_vpc),
            ),
        },
    ]
}

#[tokio::test]
async fn a_subnet_group_is_re_made_only_out_of_subnets_of_its_own_vpc_covering_two_zones() {
    let (emulator, ec2, _iam) = Emulator::with_network();
    let network = create_network(&ec2).await;

    for (index, row) in rows(&network).into_iter().enumerate() {
        // Each row modifies a group of its own, created over the same two subnets, so a row
        // is judged against the membership the create stored rather than a sibling's.
        let identifier = format!("modify-{index}");
        let created = create_group(&emulator, &network, &identifier).await;
        let subnet_ids: Vec<String> = row.named.iter().map(|(id, _)| id.clone()).collect();
        let mut request = json!({
            "ReplicationSubnetGroupIdentifier": identifier,
            "SubnetIds": subnet_ids,
        });
        if let Some(description) = row.description {
            request["ReplicationSubnetGroupDescription"] = json!(description);
        }
        let (status, response) = emulator
            .call("ModifyReplicationSubnetGroup", &request)
            .await;

        match row.expect {
            Expect::Accepted => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the modify to be accepted, got {status} {response}",
                    row.case
                );
                let answered = response
                    .pointer("/ReplicationSubnetGroup")
                    .unwrap_or(&Value::Null)
                    .clone();
                let mut expected: Vec<(String, String)> = row
                    .named
                    .iter()
                    .map(|(id, zone)| (id.clone(), zone.clone().unwrap_or_default()))
                    .collect();
                expected.sort();
                let reported = reported_subnets(&answered);
                assert_eq!(
                    reported, expected,
                    "case {:?}: expected the group to be re-made over the named subnets, got \
                     {reported:?}",
                    row.case
                );
                // "A description for the replication instance subnet group" is optional, so
                // a modify that omits it leaves the group's own description standing.
                let expected_description = row.description.unwrap_or(ORIGINAL_DESCRIPTION);
                assert_eq!(
                    text(&answered, "/ReplicationSubnetGroupDescription"),
                    expected_description,
                    "case {:?}: expected the description {expected_description:?}, got \
                     {answered}",
                    row.case
                );
                // The VPC is still the group's: a modify re-lists subnets of it.
                assert_eq!(
                    text(&answered, "/VpcId"),
                    network.vpc,
                    "case {:?}: expected the group to keep its VPC, got {answered}",
                    row.case
                );
                // The ROUND TRIP: the membership the modify answered with is the one every
                // later reading of the group reports.
                let described = read_back(&emulator, row.case, &identifier).await;
                assert_eq!(
                    described, answered,
                    "case {:?}: expected the describe to report the modified group, got \
                     {described}",
                    row.case
                );
            }
            Expect::Refused(expected_code, expected_message) => {
                let code = error_code(&response);
                assert_eq!(
                    (status, code.as_str()),
                    (400, expected_code),
                    "case {:?}: expected the modify to be refused with {expected_code}, got \
                     {status} {response}",
                    row.case
                );
                let message = text(&response, "/message");
                if expected_code == NOT_ENOUGH_AZS {
                    // The coverage the request achieved, and the zones the Region has: both
                    // read off the request and EC2's answer rather than fixed text.
                    let covered: Vec<String> = {
                        let mut zones: Vec<String> = row
                            .named
                            .iter()
                            .filter_map(|(_, zone)| zone.clone())
                            .collect();
                        zones.sort();
                        zones.dedup();
                        zones
                    };
                    assert!(
                        covered.len() < MIN_SUBNET_GROUP_AVAILABILITY_ZONES,
                        "case {:?}: this row must cover fewer than \
                         {MIN_SUBNET_GROUP_AVAILABILITY_ZONES} zones, got {covered:?}",
                        row.case
                    );
                    assert!(
                        message.contains(&format!("Current AZ coverage: {}", covered.len())),
                        "case {:?}: expected the refusal to report the coverage the request \
                         achieved, got {message:?}",
                        row.case
                    );
                    for zone in &network.zones {
                        assert!(
                            message.contains(zone.as_str()),
                            "case {:?}: expected the refusal to list the Region's zone \
                             {zone}, got {message:?}",
                            row.case
                        );
                    }
                } else {
                    assert_eq!(
                        message, expected_message,
                        "case {:?}: expected DMS's sentence for this refusal, got \
                         {message:?}",
                        row.case
                    );
                }
                // A refused modify changed NOTHING: the group still holds what the create
                // stored, read back through the describe.
                let described = read_back(&emulator, row.case, &identifier).await;
                let mut expected: Vec<(String, String)> = created
                    .iter()
                    .zip(network.per_zone.iter())
                    .map(|(id, subnet)| (id.clone(), subnet.zone.clone()))
                    .collect();
                expected.sort();
                assert_eq!(
                    reported_subnets(&described),
                    expected,
                    "case {:?}: a refused modify must leave the group's subnets alone, got \
                     {described}",
                    row.case
                );
                assert_eq!(
                    text(&described, "/ReplicationSubnetGroupDescription"),
                    ORIGINAL_DESCRIPTION,
                    "case {:?}: a refused modify must leave the group's description alone, \
                     got {described}",
                    row.case
                );
            }
        }
    }
}

#[tokio::test]
async fn modifying_a_group_the_account_does_not_hold_is_refused_and_creates_nothing() {
    let (emulator, ec2, _iam) = Emulator::with_network();
    let network = create_network(&ec2).await;
    let subnet_ids: Vec<String> = network
        .per_zone
        .iter()
        .take(MIN_SUBNET_GROUP_AVAILABILITY_ZONES)
        .map(|subnet| subnet.id.clone())
        .collect();

    // The identifier is reported as the CALLER sent it, whatever case that is, and a group
    // the account does not hold is unknown however it is spelled.
    for identifier in ["absent-group", "Absent-Group", "ABSENT.GROUP_2"] {
        let (status, response) = emulator
            .call(
                "ModifyReplicationSubnetGroup",
                &json!({
                    "ReplicationSubnetGroupIdentifier": identifier,
                    "ReplicationSubnetGroupDescription": "a group nobody created",
                    "SubnetIds": subnet_ids,
                }),
            )
            .await;
        let code = error_code(&response);
        assert_eq!(
            (status, code.as_str()),
            (400, RESOURCE_NOT_FOUND),
            "case {identifier:?}: expected the modify to be refused, got {status} {response}"
        );
        assert_eq!(
            text(&response, "/message"),
            format!("Replication Subnet Group '{identifier}' does not exist."),
            "case {identifier:?}: expected the identifier as the caller sent it, got \
             {response}"
        );
        // Refusing is not creating: the describe holds no group under that identifier.
        let described = emulator
            .ok(
                identifier,
                "DescribeReplicationSubnetGroups",
                &json!({
                    "Filters": [{
                        "Name": "replication-subnet-group-id",
                        "Values": [identifier],
                    }],
                }),
            )
            .await;
        assert_eq!(
            described
                .pointer("/ReplicationSubnetGroups")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(0),
            "case {identifier:?}: a refused modify must create no group, got {described}"
        );
    }

    // A group the account DOES hold resolves whatever case the modify names it in, because
    // its identifier "is stored as a lowercase string".
    create_group(&emulator, &network, "held-group").await;
    let answered = emulator
        .ok(
            "a held group named in another case",
            "ModifyReplicationSubnetGroup",
            &json!({
                "ReplicationSubnetGroupIdentifier": "HELD-GROUP",
                "SubnetIds": [network.per_zone[1].id, network.per_zone[2].id],
            }),
        )
        .await;
    assert_eq!(
        text(&answered, "/ReplicationSubnetGroup/ReplicationSubnetGroupIdentifier"),
        "held-group",
        "expected the folded identifier, got {answered}"
    );
}

#[tokio::test]
async fn a_subnet_ec2_has_deleted_is_no_subnet_the_group_can_be_re_made_out_of() {
    let (emulator, ec2, _iam) = Emulator::with_network();
    let network = create_network(&ec2).await;
    let created = create_group(&emulator, &network, "deleted-subnet-group").await;

    // The subnet leaves the account through its OWNER, so DMS learns of it the same way a
    // caller would: by asking EC2 for it.
    let gone = created.first().expect("setup: a subnet to delete").clone();
    ec2.delete_subnet()
        .subnet_id(gone.clone())
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: EC2 must delete the subnet {gone}: {error:?}"));

    let (status, response) = emulator
        .call(
            "ModifyReplicationSubnetGroup",
            &json!({
                "ReplicationSubnetGroupIdentifier": "deleted-subnet-group",
                "SubnetIds": created,
            }),
        )
        .await;
    let code = error_code(&response);
    assert_eq!(
        (status, code.as_str()),
        (400, INVALID_PARAMETER_VALUE),
        "expected a list naming a deleted subnet to be refused, got {status} {response}"
    );
    assert_eq!(
        text(&response, "/message"),
        invalid_subnets_message(&created),
        "expected DMS's sentence for a list carrying a subnet the account no longer holds, \
         got {response}"
    );

    // The refusal changed nothing: the group still reports the membership the create stored,
    // the subnet EC2 has deleted included, and is still the account's.
    let described = read_back(&emulator, "a deleted subnet", "deleted-subnet-group").await;
    let reported: Vec<String> = reported_subnets(&described)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let mut expected = created.clone();
    expected.sort();
    assert_eq!(
        reported, expected,
        "expected the group to keep the subnets the create stored, got {described}"
    );
    // The IP addressing a group offers follows from its subnets' own address families, which
    // EC2 reports: a group over subnets with an IPv4 range offers IPv4.
    assert_eq!(
        described
            .pointer("/SupportedNetworkTypes")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1),
        "expected the group to report the addressing of its subnets, got {described}"
    );

    // And the list is accepted again once it names only subnets the account still holds.
    let answered = emulator
        .ok(
            "a list of the surviving subnets",
            "ModifyReplicationSubnetGroup",
            &json!({
                "ReplicationSubnetGroupIdentifier": "deleted-subnet-group",
                "SubnetIds": [network.per_zone[1].id, network.per_zone[2].id],
            }),
        )
        .await;
    let reported: Vec<String> = reported_subnets(
        answered
            .pointer("/ReplicationSubnetGroup")
            .unwrap_or(&Value::Null),
    )
    .into_iter()
    .map(|(id, _)| id)
    .collect();
    let mut expected = vec![network.per_zone[1].id.clone(), network.per_zone[2].id.clone()];
    expected.sort();
    assert_eq!(
        reported, expected,
        "expected the group re-made over the surviving subnets, got {answered}"
    );
}
