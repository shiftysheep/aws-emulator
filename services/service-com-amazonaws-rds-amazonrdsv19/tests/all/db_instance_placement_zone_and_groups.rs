// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHERE a DB instance is placed, as the service that owns the network
//! answers for it.
//!
//! Two rules, each asserted over a table spanning what it generalises over:
//!
//! * A DB instance is created in a SUBNET of the DB subnet group it is placed in, and a subnet
//!   lies in exactly one Availability Zone — so an `AvailabilityZone` a create names has to be
//!   one of the zones that group's subnets lie in, and a zone the group covers no subnet in
//!   leaves the instance with no address to come up on, which is the modelled
//!   `InvalidVPCNetworkStateFault` (HTTP 400) naming the class and the zone. A create that
//!   names no zone is placed by the service, in a zone the group covers.
//! * `VpcSecurityGroupIds` names Amazon EC2 security groups, so every id a create carries is
//!   resolved against the service that owns them: an id the account holds no group for is
//!   refused (`InvalidParameterValue`, HTTP 400) whichever position it sits in, and the groups
//!   the account does hold are the memberships the instance reports.
//!
//! Amazon EC2 — the service that mints the VPC, its subnets, their Availability Zones and its
//! security groups — is mounted beside Amazon RDS on ONE engine and driven through the AWS SDK
//! over the router's own in-process callback (`crate::db_subnet_group_ec2_zones::Account`),
//! which is the very seam the resolution under test reaches EC2 through. Every zone and every
//! group id in an assertion is one EC2 answered with, so no expected value here is computed the
//! way the code under test computes it, and a refused create is shown to have stored nothing by
//! reading the identifier back through `DescribeDBInstances`.
//!
//! Sources: `smithy_query(query="operation", operation="CreateDBInstance")` and
//! `smithy_query(query="doc", shape="CreateDBInstanceMessage", member="AvailabilityZone")` on
//! this crate's model.

use crate::db_instances::{call_in, expect_error, expect_ok, texts, REGION};
use crate::db_subnet_group_ec2_zones::Account;

/// The engine and the DB instance class every instance below is created with: the subject is
/// the placement, which no engine of the catalogue changes.
const ENGINE: &str = "mysql";
const CLASS: &str = "db.t3.medium";

/// The CIDR block of the VPC this suite builds, outside the blocks its sibling suites take so
/// every network can exist beside the others.
const VPC_CIDR: &str = "10.74.0.0/16";

/// The DB subnet group every placement row names.
const SUBNET_GROUP: &str = "emu-instance-placement-group";

/// A zone of ANOTHER Region, which no group of this Region covers a subnet in.
const ZONE_OF_ANOTHER_REGION: &str = "eu-west-1a";

/// A security group id of the form EC2 mints one in that the account holds no group for.
const UNMINTED_SECURITY_GROUP: &str = "sg-00000000000000bad";

/// The wire error `<Code>` of `InvalidVPCNetworkStateFault`, as its `awsQueryError` trait
/// declares it.
const INVALID_VPC_NETWORK_STATE: &str = "InvalidVPCNetworkStateFault";

/// The Query API common error a value outside what its own member admits is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The wire error `<Code>` of `DBInstanceNotFoundFault`, which is what proves a refused create
/// stored nothing.
const DB_INSTANCE_NOT_FOUND: &str = "DBInstanceNotFound";

/// The network every row runs against: a VPC, one subnet in each of the first two zones EC2
/// reports for the Region, and the DB subnet group over them.
///
/// Hands back the account, the VPC id EC2 minted, the zones the group COVERS and the zones of
/// the Region it covers no subnet in — all read off EC2 rather than written here.
async fn network() -> (Account, String, Vec<String>, Vec<String>) {
    let account = Account::new();
    let zones = account.zones().await;
    let covered: Vec<String> = zones.iter().take(2).cloned().collect();
    let uncovered: Vec<String> = zones.iter().skip(2).take(2).cloned().collect();
    let vpc = account.create_vpc(VPC_CIDR).await;
    let mut subnets: Vec<String> = Vec::new();
    for (index, zone) in covered.iter().enumerate() {
        subnets.push(
            account
                .create_subnet(&vpc, &format!("10.74.{index}.0/24"), zone)
                .await,
        );
    }
    expect_ok(
        "the DB subnet group every placement row names",
        account.create_group(SUBNET_GROUP, &subnets).await,
    );
    (account, vpc, covered, uncovered)
}

/// `CreateDBInstance` with the three required members, plus `extra`.
async fn create_instance(
    account: &Account,
    identifier: &str,
    extra: &[(String, String)],
) -> (u16, String) {
    let mut members: Vec<(String, String)> = vec![
        ("DBInstanceIdentifier".to_string(), identifier.to_string()),
        ("Engine".to_string(), ENGINE.to_string()),
        ("DBInstanceClass".to_string(), CLASS.to_string()),
    ];
    members.extend_from_slice(extra);
    call_in(&account.router, REGION, "CreateDBInstance", &members).await
}

/// Assert `identifier` names no DB instance of this account: what a create this service
/// refused has to leave behind.
async fn assert_nothing_stored(account: &Account, case: &str, identifier: &str) {
    expect_error(
        case,
        call_in(
            &account.router,
            REGION,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier".to_string(), identifier.to_string())],
        )
        .await,
        404,
        DB_INSTANCE_NOT_FOUND,
    );
}

/// RULE: an `AvailabilityZone` a create names has to be one the DB subnet group it is placed
/// in covers a subnet in; a zone it covers none in is the modelled `InvalidVPCNetworkStateFault`
/// and stores nothing, and a create naming no zone is placed in a zone the group covers.
#[tokio::test]
async fn an_availability_zone_the_db_subnet_group_covers_no_subnet_in_is_refused() {
    let (account, _vpc, covered, uncovered) = network().await;
    assert!(
        !uncovered.is_empty(),
        "setup: the Region must report a zone beside the two the group covers, got \
         covered {covered:?} and uncovered {uncovered:?}"
    );

    // One row per shape of the placement: the `AvailabilityZone` the create names, and whether
    // the group it is placed in covers that zone. The rows span both zones the group covers,
    // each zone of the Region it covers no subnet in, a zone of another Region entirely, and a
    // create that names no zone at all — which the service places itself.
    let mut rows: Vec<(String, Option<String>, bool)> = Vec::new();
    for (position, zone) in covered.iter().enumerate() {
        rows.push((
            format!("zone {position} of the ones the group covers"),
            Some(zone.clone()),
            true,
        ));
    }
    for zone in &uncovered {
        rows.push((
            format!("the zone {zone} of this Region, which the group covers no subnet in"),
            Some(zone.clone()),
            false,
        ));
    }
    rows.push((
        "a zone of another Region".to_string(),
        Some(ZONE_OF_ANOTHER_REGION.to_string()),
        false,
    ));
    rows.push(("no zone at all".to_string(), None, true));

    for (index, (case, zone, is_covered)) in rows.iter().enumerate() {
        let identifier = format!("emu-placement-{index}");
        let mut extra: Vec<(String, String)> = vec![(
            "DBSubnetGroupName".to_string(),
            SUBNET_GROUP.to_string(),
        )];
        if let Some(zone) = zone {
            extra.push(("AvailabilityZone".to_string(), zone.clone()));
        }
        let response = create_instance(&account, &identifier, &extra).await;
        if !is_covered {
            let refused =
                expect_error(case, response, 400, INVALID_VPC_NETWORK_STATE);
            let message = crate::db_instances::text(&refused, "Message");
            let zone = zone.as_ref().expect("a refused row names a zone");
            assert!(
                message.contains(zone.as_str()) && message.contains(CLASS),
                "case {case:?}: expected the refusal to name the zone the group covers no \
                 subnet in and the class the instance would have run, got {message:?}"
            );
            assert_nothing_stored(&account, case, &identifier).await;
            continue;
        }
        let created = expect_ok(case, response);
        let reported = texts(&created, "AvailabilityZone");
        match zone {
            Some(zone) => assert_eq!(
                reported,
                vec![zone.clone()],
                "case {case:?}: expected the instance to report the zone it was placed in, \
                 got {created}"
            ),
            // A create that names none is placed in a zone the service chooses, which has to
            // be one the group covers all the same.
            None => {
                let placed = reported.first().cloned().unwrap_or_else(|| {
                    panic!("case {case:?}: expected the instance to report a zone, got {created}")
                });
                assert!(
                    covered.contains(&placed),
                    "case {case:?}: expected an instance the service placed to sit in a zone \
                     its DB subnet group covers ({covered:?}), got {placed:?}"
                );
            }
        }
    }
}

/// RULE: every `VpcSecurityGroupIds` entry is resolved against the service that owns security
/// groups — an id the account holds no group for is refused whichever position it sits in, and
/// the groups it does hold are the memberships the instance reports.
#[tokio::test]
async fn a_vpc_security_group_the_account_holds_none_of_is_refused_and_the_rest_are_reported() {
    let (account, vpc, _covered, _uncovered) = network().await;
    // Two groups EC2 minted in that VPC: the ids below are the ones it handed out, never values
    // this suite chose.
    let mut minted: Vec<String> = Vec::new();
    for name in ["emu-placement-sg-one", "emu-placement-sg-two"] {
        let created = account
            .ec2
            .create_security_group()
            .group_name(name)
            .description("a group a DB instance is placed in")
            .vpc_id(&vpc)
            .send()
            .await
            .unwrap_or_else(|error| panic!("EC2 must create the group {name}: {error:?}"));
        minted.push(
            created
                .group_id()
                .expect("CreateSecurityGroup must report the group it minted")
                .to_string(),
        );
    }

    // One row per shape of the membership: one group the account holds, both of them, an id
    // nothing minted, and a list mixing a minted id with one nothing minted at either position
    // — refused as a whole, since a membership the account cannot resolve cannot be stored.
    let rows: Vec<(&str, Vec<String>, bool)> = vec![
        ("one group the account holds", vec![minted[0].clone()], true),
        (
            "both groups the account holds",
            vec![minted[0].clone(), minted[1].clone()],
            true,
        ),
        (
            "an id nothing minted",
            vec![UNMINTED_SECURITY_GROUP.to_string()],
            false,
        ),
        (
            "a minted id beside one nothing minted",
            vec![minted[1].clone(), UNMINTED_SECURITY_GROUP.to_string()],
            false,
        ),
        (
            "an id nothing minted beside a minted one",
            vec![UNMINTED_SECURITY_GROUP.to_string(), minted[0].clone()],
            false,
        ),
    ];

    for (index, (case, groups, resolved)) in rows.iter().enumerate() {
        let identifier = format!("emu-placement-sg-{index}");
        let extra: Vec<(String, String)> = groups
            .iter()
            .enumerate()
            .map(|(position, group)| {
                (
                    format!("VpcSecurityGroupIds.VpcSecurityGroupId.{}", position + 1),
                    group.clone(),
                )
            })
            .collect();
        let response = create_instance(&account, &identifier, &extra).await;
        if !resolved {
            let refused = expect_error(case, response, 400, INVALID_PARAMETER_VALUE);
            let message = crate::db_instances::text(&refused, "Message");
            assert!(
                message.contains(UNMINTED_SECURITY_GROUP),
                "case {case:?}: expected the refusal to name the group id it could not \
                 resolve, got {message:?}"
            );
            assert_nothing_stored(&account, case, &identifier).await;
            continue;
        }
        let created = expect_ok(case, response);
        assert_eq!(
            texts(&created, "VpcSecurityGroupId"),
            *groups,
            "case {case:?}: expected one membership per id the create named, got {created}"
        );
    }
}
