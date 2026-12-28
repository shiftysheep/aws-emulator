// SPDX-License-Identifier: CC0-1.0

//! The EC2 network a directory's create provisioned LEAVES with the directory, driven end to
//! end over HTTP with the owner of security groups mounted beside this service.
//!
//! RULE: a resource this service creates in another service FOR a directory's servers exists
//! exactly as long as those servers do — so the teardown `DeleteDirectory` starts deletes the
//! domain controller security group the create was given
//! (`DirectoryVpcSettingsDescription$SecurityGroupId`, "the domain controller security group
//! identifier for the directory", and `DirectoryConnectSettingsDescription$SecurityGroupId`
//! for an AD Connector) in the service that OWNS security groups, and the directory stops
//! naming a group that owner no longer holds. A directory that was given no group has nothing
//! to release, and one directory's teardown touches no other directory's group.
//!
//! The rows differ along what the rule generalises over: the create that provisioned the group
//! and therefore the placement member it is reported in (Managed Microsoft AD, Simple AD, AD
//! Connector), the subnets the servers were placed in and the blocks they carry, the order the
//! create named them in, whether they are a client's own or the account's default ones, and
//! whether the account has them at all.
//!
//! A security group is an Amazon EC2 resource, so EC2 is mounted beside this service on ONE
//! engine (`crate::directory_dns_addresses::network`, the account network this crate's
//! placement suites share) and every assertion about a group is READ BACK from EC2 itself: a
//! group this service only pretended to delete would still be in EC2's own listing and could
//! not pass. Nothing reaches into either store.
//!
//! The same rule from the CALLER's side closes the suite: what a create places on the caller's
//! network HOLDS that network, so while the directory is there the owner of subnets and VPCs
//! refuses the caller's own `DeleteSubnet` and `DeleteVpc` in its dependency class, and once
//! `DeleteDirectory` has released everything the create was given those same deletes are served
//! — the caller has its VPC back. That is the end-to-end form of the per-resource assertions
//! above: a release this service only recorded would leave the caller's network unreclaimable.

use std::collections::BTreeSet;

use aws_sdk_ec2::error::ProvideErrorMetadata as _;
use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::ad_connector::connect_directory;
use crate::directory_dns_addresses::{
    ec2_client, lend_network, network, AccountSubnet, ABSENT_SUBNET,
};
use crate::directory_lifecycle::{create_directory, descriptions, ok, PASSWORD};
use crate::directory_security_group::provisioned_group;
use crate::directory_server_interfaces::directory_interfaces_settling_at;
use crate::microsoft_ad::create_microsoft_ad;

/// How long a reconciliation against the owner of security groups may take to settle before a
/// case fails: far longer than any span this service publishes, and well inside what a client's
/// waiter allows, so a loaded or faster host changes nothing.
const POLL_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(20);

/// How often such a reconciliation asks again.
const POLL_INTERVAL: ::std::time::Duration = ::std::time::Duration::from_millis(25);

/// The account's groups, polled until the owner of security groups HOLDS `group_id`.
///
/// The group a directory's servers sit behind is made in the window that directory's build
/// owes, so a client reconciling the account against its owner asks again until it is there.
async fn group_settling_in_ec2(
    ec2: &::aws_sdk_ec2::Client,
    group_id: &str,
    case: &str,
) -> BTreeSet<String> {
    poll_groups(ec2, case, "hold", |held| held.contains(group_id)).await
}

/// The account's groups, polled until the owner of security groups holds `group_id` NO LONGER:
/// the teardown releases it in the window it reports, so the reconciliation asks again.
async fn group_released_in_ec2(
    ec2: &::aws_sdk_ec2::Client,
    group_id: &str,
    case: &str,
) -> BTreeSet<String> {
    poll_groups(ec2, case, "release", |held| !held.contains(group_id)).await
}

/// THE one polling loop of this suite: the account's groups, read again until `settled` holds
/// of them, or a generous deadline passes.
async fn poll_groups(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    awaited: &str,
    settled: impl Fn(&BTreeSet<String>) -> bool,
) -> BTreeSet<String> {
    let started = ::std::time::Instant::now();
    loop {
        let held = groups_held_by_ec2(ec2, case).await;
        if settled(&held) {
            return held;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected EC2 to {awaited} the directory's group within \
             {POLL_DEADLINE:?}, last observed {held:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `CustomerDnsIps` an AD Connector forwards to: addresses of a self-managed network this
/// emulator does not hold, which is what a connector's create names.
const CUSTOMER_DNS_IPS: [&str; 2] = ["10.9.0.10", "10.9.1.10"];

/// Every security group identifier EC2 — the service that owns security groups — reports the
/// account holding, so a case can assert what is there and what is gone without naming an id
/// EC2 would refuse to describe.
///
/// `pub(crate)` because the sibling suite `directory_security_group` asserts over the same
/// account network that a refused create adds none, rather than keeping a second copy.
pub(crate) async fn groups_held_by_ec2(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
) -> BTreeSet<String> {
    let described = ec2
        .describe_security_groups()
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the account's security groups: {error:?}")
        });
    described
        .security_groups()
        .iter()
        .filter_map(|group| group.group_id().map(str::to_string))
        .collect()
}

/// The identifiers of `subnets`, in the order a create names them.
fn subnet_ids(subnets: &[AccountSubnet]) -> Vec<String> {
    subnets.iter().map(|subnet| subnet.id.clone()).collect()
}

/// Which create a row drives, and so which placement member the directory reports the group
/// its servers sit behind in.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// `CreateMicrosoftAD`, reported as `VpcSettings`.
    MicrosoftAd,
    /// `CreateDirectory` (Simple AD), reported as `VpcSettings`.
    SimpleAd,
    /// `ConnectDirectory` (AD Connector), reported as `ConnectSettings`.
    Connector,
}

impl Kind {
    /// The member of the description this kind of directory reports its placement — and so
    /// its security group — in.
    fn placement(self) -> &'static str {
        match self {
            Kind::MicrosoftAd | Kind::SimpleAd => "VpcSettings",
            Kind::Connector => "ConnectSettings",
        }
    }
}

/// Create a directory of `kind` named `name`, whose settings block names `vpc_id` and places
/// its servers in `subnets`, and return its id.
async fn create_in(
    router: &MultiServiceRouter,
    kind: Kind,
    name: &str,
    vpc_id: &str,
    subnets: &[AccountSubnet],
    case: &str,
) -> String {
    let ids = subnet_ids(subnets);
    let body = match kind {
        Kind::MicrosoftAd => json!({
            "Name": name,
            "Password": PASSWORD,
            "VpcSettings": { "VpcId": vpc_id, "SubnetIds": ids }
        }),
        Kind::SimpleAd => json!({
            "Name": name,
            "Password": PASSWORD,
            "Size": "Small",
            "VpcSettings": { "VpcId": vpc_id, "SubnetIds": ids }
        }),
        Kind::Connector => json!({
            "Name": name,
            "Password": PASSWORD,
            "Size": "Small",
            "ConnectSettings": {
                "VpcId": vpc_id,
                "SubnetIds": ids,
                "CustomerDnsIps": CUSTOMER_DNS_IPS,
                "CustomerUserName": "ad-connector-svc",
            }
        }),
    };
    match kind {
        Kind::MicrosoftAd => create_microsoft_ad(router, body, case).await,
        Kind::SimpleAd => create_directory(router, body, case).await,
        Kind::Connector => connect_directory(router, body, case).await,
    }
}

/// The description `DescribeDirectories` reports for `directory_id`, or `None` once the
/// teardown has taken the record away.
///
/// `Option` rather than a required description: a directory the clock has finished tearing
/// down is one this service no longer holds, and a case that reads one AFTER its delete must
/// not depend on how fast the host got there.
async fn described_if_held(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) -> Option<Value> {
    let answer = ok(
        router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [directory_id] }),
        case,
    )
    .await;
    let page = descriptions(&answer, case);
    assert!(
        page.len() <= 1,
        "case {case:?}: expected at most one description for {directory_id}, got {page:?}"
    );
    page.first().cloned()
}

/// `DeleteDirectory`, asserting it answers 200 with the id it was asked about.
async fn delete(router: &MultiServiceRouter, directory_id: &str, case: &str) {
    let answer = ok(
        router,
        "DeleteDirectory",
        json!({ "DirectoryId": directory_id }),
        case,
    )
    .await;
    assert_eq!(
        answer["DirectoryId"],
        json!(directory_id),
        "case {case:?}: expected the delete to report the id it was asked about, got {answer}"
    );
}

/// One directory a row created, and the group EC2 minted for its servers.
struct Provisioned {
    case: &'static str,
    directory_id: String,
    placement: &'static str,
    group_id: String,
}

/// RULE: the security group the create was given in EC2 is deleted THERE when the directory
/// is deleted, only that directory's group goes, and the directory stops naming it.
#[tokio::test]
async fn the_security_group_a_create_provisioned_leaves_with_the_directory() {
    let network = network().await;
    let router = &network.router;
    let ec2 = ec2_client(&EmbeddedEmulator::from_router(router.clone()));
    let case = "the account's groups before any directory";
    let before = groups_held_by_ec2(&ec2, case).await;

    // The rows differ in the create that provisioned the group (and so in the placement
    // member it is reported in), in the blocks of the chosen subnets, in the order the create
    // named them, and in whether the subnets are the client's own or the account's default
    // ones.
    let rows: [(&'static str, Kind, Vec<AccountSubnet>); 5] = [
        (
            "a Managed Microsoft AD in two /24 subnets",
            Kind::MicrosoftAd,
            vec![network.client[0].clone(), network.client[1].clone()],
        ),
        (
            "a Managed Microsoft AD in a /28 and a /20, named in that order",
            Kind::MicrosoftAd,
            vec![network.client[2].clone(), network.client[3].clone()],
        ),
        (
            "a Managed Microsoft AD in the account's default subnets",
            Kind::MicrosoftAd,
            vec![network.default[0].clone(), network.default[1].clone()],
        ),
        (
            "a Simple AD in two /24 subnets, named in the other order",
            Kind::SimpleAd,
            vec![network.client[1].clone(), network.client[0].clone()],
        ),
        (
            "an AD Connector in a /20 and a /28",
            Kind::Connector,
            vec![network.client[3].clone(), network.client[2].clone()],
        ),
    ];

    // Every row's directory is created first, so each delete below runs with the OTHER
    // directories' groups still in EC2: a teardown that took the account's groups with it
    // rather than its own could not pass.
    let mut provisioned: Vec<Provisioned> = Vec::with_capacity(rows.len());
    for (index, (case, kind, subnets)) in rows.iter().enumerate() {
        let name = format!("release{index}.example.com");
        // The VPC a row names is the VPC its own subnets sit in, as EC2 reports it: a
        // directory's servers are placed in subnets OF the VPC the create names.
        let directory_id = create_in(router, *kind, &name, &subnets[0].vpc, subnets, case).await;
        let placement = kind.placement();
        // The group is made in the window the directory's BUILD owes, so it is read off the
        // directory by asking again rather than off the create's own answer.
        let group_id = provisioned_group(router, &directory_id, placement, case).await;
        let held = group_settling_in_ec2(&ec2, &group_id, case).await;
        assert!(
            held.contains(&group_id),
            "case {case:?}: expected EC2 to hold the group {group_id} the directory reported, \
             got {held:?}"
        );
        provisioned.push(Provisioned {
            case,
            directory_id,
            placement,
            group_id,
        });
    }

    // The account's own groups — the ones that were there before any directory — are not
    // this service's to touch, and every directory got its own.
    let groups: BTreeSet<&String> = provisioned.iter().map(|row| &row.group_id).collect();
    assert_eq!(
        groups.len(),
        provisioned.len(),
        "case \"every provisioned group\": expected each directory a group of its own, got \
         {groups:?}"
    );

    for (index, row) in provisioned.iter().enumerate() {
        let case = row.case;
        delete(router, &row.directory_id, case).await;

        // The group is GONE from the owner of security groups: the teardown released it there,
        // not just in this service's own record — in the window that teardown reports, so the
        // reconciliation asks again until it is.
        let held = group_released_in_ec2(&ec2, &row.group_id, case).await;
        assert!(
            !held.contains(&row.group_id),
            "case {case:?}: expected EC2 to have released the group {group}, got {held:?}",
            group = row.group_id
        );

        // ...and only that one: every directory not yet deleted still has its group, and so
        // does the account.
        for other in &provisioned[index + 1..] {
            assert!(
                held.contains(&other.group_id),
                "case {case:?}: expected the group {group} of {directory} to be untouched, \
                 got {held:?}",
                group = other.group_id,
                directory = other.directory_id
            );
        }
        for group_id in &before {
            assert!(
                held.contains(group_id),
                "case {case:?}: expected the account's own group {group_id} to be untouched, \
                 got {held:?}"
            );
        }

        // While the teardown is still being reported — a directory the clock has finished
        // tearing down is gone, which is this service's own lifecycle and not what this row
        // is about — the directory names no group, because there is none to name.
        if let Some(described) = described_if_held(router, &row.directory_id, case).await {
            assert!(
                described[row.placement]["SecurityGroupId"].is_null(),
                "case {case:?}: expected a directory whose group has been released to name \
                 none, got {described}"
            );
        }
    }

    // Nothing of the account's own network was taken by any of those teardowns.
    let after = groups_held_by_ec2(&ec2, "the account's groups after every teardown").await;
    assert_eq!(
        after, before,
        "case \"after every teardown\": expected the account to hold exactly the groups it \
         held before the directories"
    );
}

/// RULE: a directory that was given no security group has none to release, so its teardown
/// asks the owner of security groups for nothing and leaves the account's network exactly as
/// it was — and a create whose placement the owner of subnets holds nothing for is refused, so
/// there is no directory and no group for it either way.
///
/// The rows differ in WHY there is no group: a directory created with no placement at all, and
/// a placement the account has no subnet for, which never gets a directory to tear down.
#[tokio::test]
async fn a_directory_that_was_given_no_security_group_releases_nothing() {
    let network = network().await;
    let router = &network.router;
    let ec2 = ec2_client(&EmbeddedEmulator::from_router(router.clone()));
    let before = groups_held_by_ec2(&ec2, "the account's groups before any directory").await;

    // A placement the account has no subnet for never becomes a directory at all: the create
    // is refused in the resource-semantics class, so no group was provisioned to release.
    let unresolved = "a Managed Microsoft AD whose subnets the account has none of";
    let (status, parsed) = crate::directory_lifecycle::call(
        router,
        "CreateMicrosoftAD",
        json!({
            "Name": "nogroup.example.com",
            "Password": PASSWORD,
            "VpcSettings": {
                "VpcId": network.vpc,
                "SubnetIds": [ABSENT_SUBNET, "subnet-0000beef"],
            }
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {unresolved:?}: expected the placement to be refused, got {status} with {parsed}"
    );
    assert_eq!(
        groups_held_by_ec2(&ec2, unresolved).await,
        before,
        "case {unresolved:?}: expected a refused create to leave the account's groups alone"
    );

    let unplaced = "a Simple AD created with no VpcSettings at all";
    let without_placement = create_directory(
        router,
        json!({ "Name": "noplacement.example.com", "Password": PASSWORD, "Size": "Small" }),
        unplaced,
    )
    .await;

    let described = described_if_held(router, &without_placement, unplaced)
        .await
        .unwrap_or_else(|| {
            panic!("case {unplaced:?}: expected {without_placement} to be described")
        });
    assert!(
        described["VpcSettings"]["SecurityGroupId"].is_null()
            && described["ConnectSettings"]["SecurityGroupId"].is_null(),
        "case {unplaced:?}: expected no SecurityGroupId to be reported at all, got {described}"
    );

    delete(router, &without_placement, unplaced).await;
    assert_eq!(
        groups_held_by_ec2(&ec2, unplaced).await,
        before,
        "case {unplaced:?}: expected a teardown with no group to release to leave the account's \
         groups alone"
    );
}

/// EC2's own code for a delete its resource's own dependencies forbid
/// (`DependencyViolation`): what a caller's delete of a subnet, or of the VPC that subnet
/// sits in, is refused with while something of the account still sits there — "If you attempt
/// to delete a security group that is associated with an instance or network interface … the
/// operation fails with `DependencyViolation`" is the same class EC2 states for the deletes of
/// a subnet and a VPC.
const DEPENDENCY_VIOLATION: &str = "DependencyViolation";

/// The network a caller LENDS a directory for one row is minted through EC2's own API by the
/// shared `crate::directory_dns_addresses::lend_network`, so this suite builds no network of its
/// own kind: a row takes the whole of it away again the way a client does.
///
/// Whether EC2 — the owner of both — still holds the VPC `vpc_id`, asked through its own
/// `DescribeVpcs` so a row reads the reclaim off the owner rather than off this service.
async fn ec2_holds_vpc(ec2: &aws_sdk_ec2::Client, vpc_id: &str, case: &str) -> bool {
    ec2.describe_vpcs()
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the account's VPCs: {error:?}")
        })
        .vpcs()
        .iter()
        .any(|vpc| vpc.vpc_id() == Some(vpc_id))
}

/// One row of the table below: the create it drives, the VPC block it mints and the subnets
/// cut out of it, each with the zone it sits in.
struct ReclaimRow {
    case: &'static str,
    kind: Kind,
    vpc_block: &'static str,
    subnets: [(&'static str, &'static str); 2],
}

/// RULE: the network presence a directory's create PLACES in the caller's own network — one
/// server interface per resolved subnet and the domain controller security group of the VPC
/// those subnets belong to — holds that network for exactly as long as the directory does. So
/// while the directory is there the owner of subnets and VPCs refuses the caller's own
/// `DeleteSubnet` and `DeleteVpc` with its dependency class, and once `DeleteDirectory` has
/// released everything the create was given, those same deletes are served and the caller has
/// its network back.
///
/// Asserted over every create that PLACES servers, each in a network minted for it alone, so
/// the reclaim is read off the owner of the resources rather than off this service's record.
/// The rows differ in the create (Managed Microsoft AD, Simple AD, AD Connector), in the
/// blocks the VPC and its subnets carry, and in the zone order the create names them in.
#[tokio::test]
async fn a_caller_gets_its_network_back_when_the_directory_in_it_is_deleted() {
    let network = network().await;
    let router = &network.router;
    let ec2 = ec2_client(&EmbeddedEmulator::from_router(router.clone()));

    // The rows differ in the create they drive, in the blocks the VPC and its subnets carry,
    // and in the zone order the create names them in.
    let rows: [ReclaimRow; 3] = [
        ReclaimRow {
            case: "a Managed Microsoft AD in two /24 subnets of its own VPC",
            kind: Kind::MicrosoftAd,
            vpc_block: "10.60.0.0/16",
            subnets: [("10.60.0.0/24", "us-east-1a"), ("10.60.1.0/24", "us-east-1b")],
        },
        ReclaimRow {
            case: "a Simple AD in two /28 subnets of its own VPC",
            kind: Kind::SimpleAd,
            vpc_block: "10.61.0.0/16",
            subnets: [
                ("10.61.0.0/28", "us-east-1b"),
                ("10.61.0.16/28", "us-east-1c"),
            ],
        },
        ReclaimRow {
            case: "an AD Connector in a /20 and a /24, named in reverse zone order",
            kind: Kind::Connector,
            vpc_block: "10.62.0.0/16",
            subnets: [
                ("10.62.16.0/20", "us-east-1c"),
                ("10.62.0.0/24", "us-east-1a"),
            ],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let ReclaimRow {
            case,
            kind,
            vpc_block,
            subnets: subnet_blocks,
        } = row;
        let lent = lend_network(&ec2, vpc_block, subnet_blocks, case).await;
        let name = format!("reclaim{index}.example.com");
        let directory_id = create_in(router, *kind, &name, &lent.vpc, &lent.subnets, case).await;
        // The interfaces the directory's servers answer on are placed in the window its build
        // owes, and they are what holds the caller's network: the case waits for the owner of
        // network interfaces to hold them before asking it to take the network back.
        let group_id = provisioned_group(router, &directory_id, kind.placement(), case).await;
        directory_interfaces_settling_at(&ec2, &directory_id, lent.subnets.len(), case).await;

        // While the directory is there, the caller cannot take back what the create was lent:
        // the owner refuses each subnet, and the VPC those subnets sit in, in its dependency
        // class rather than serving a delete that would leave the directory's servers
        // nowhere.
        for subnet in &lent.subnets {
            let refused = ec2
                .delete_subnet()
                .subnet_id(&subnet.id)
                .send()
                .await
                .expect_err("a subnet a live directory's servers sit in must not be deleted");
            assert_eq!(
                refused.code(),
                Some(DEPENDENCY_VIOLATION),
                "case {case:?}: expected {DEPENDENCY_VIOLATION} for the subnet {subnet_id} of \
                 the live {directory_id}, got {refused:?}",
                subnet_id = subnet.id
            );
        }
        let refused = ec2
            .delete_vpc()
            .vpc_id(&lent.vpc)
            .send()
            .await
            .expect_err("a VPC a live directory is placed in must not be deleted");
        assert_eq!(
            refused.code(),
            Some(DEPENDENCY_VIOLATION),
            "case {case:?}: expected {DEPENDENCY_VIOLATION} for the VPC {vpc} of the live \
             {directory_id}, got {refused:?}",
            vpc = lent.vpc
        );

        // The directory goes, and with it everything its build placed in that network — in the
        // window the teardown reports, so the caller asks the owner again until nothing of the
        // directory is left holding its network.
        delete(router, &directory_id, case).await;
        directory_interfaces_settling_at(&ec2, &directory_id, 0, case).await;
        group_released_in_ec2(&ec2, &group_id, case).await;

        // Now the caller has its network back: every subnet the directory's servers sat in,
        // and the VPC itself, are deleted by the owner rather than refused.
        for subnet in &lent.subnets {
            ec2.delete_subnet()
                .subnet_id(&subnet.id)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: expected the subnet {subnet_id} of the deleted \
                         {directory_id} to be deletable, got {error:?}",
                        subnet_id = subnet.id
                    )
                });
        }
        ec2.delete_vpc()
            .vpc_id(&lent.vpc)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: expected the VPC {vpc} of the deleted {directory_id} to be \
                     deletable, got {error:?}",
                    vpc = lent.vpc
                )
            });
        assert!(
            !ec2_holds_vpc(&ec2, &lent.vpc, case).await,
            "case {case:?}: expected EC2 to hold no VPC {vpc} once the caller reclaimed it",
            vpc = lent.vpc
        );
    }
}
