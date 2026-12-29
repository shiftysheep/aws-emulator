// SPDX-License-Identifier: CC0-1.0

//! WHEN a directory's network exists in the services that OWN it: the window the build owes,
//! not the call that starts it.
//!
//! A directory create is answered BEFORE the directory exists — the request is accepted
//! (`Requested`), the servers it is made of come up (`Creating`) and only once they are up is
//! it in service (`Active`) — so the resources those servers HOLD elsewhere exist because the
//! servers do: the domain controller security group they sit behind and the network interface
//! each one answers on are Amazon EC2's, created there while the directory is still being
//! built. `DeleteDirectory` is the same rule read backwards: it is accepted rather than
//! finished, so what the directory held in those services is released in the window its
//! teardown reports.
//!
//! RULE: the call that starts either window does not wait for the service that owns those
//! resources. A create is answered in the transient stage its own chain begins with, and the
//! group and the interfaces land on the record while the directory is still walking that
//! chain — so a client that does nothing but poll reads them, and the addresses the owner of
//! network interfaces ASSIGNED are the addresses the directory reports its DNS servers at. A
//! teardown releases them again, so a client reconciling the account against those owners
//! after it finds nothing of a directory that is gone — including a directory whose teardown
//! began while its build was still running, which leaves nothing behind either.
//!
//! The rows differ along what the rule generalises over: the create that places the servers
//! (Managed Microsoft AD, Simple AD, AD Connector — so also the placement member the group is
//! reported in), the blocks and zones of the chosen subnets, the order the create names them
//! in, and whether the subnets are the client's own or the account's default ones.
//!
//! EC2 is mounted beside this service on ONE engine (`crate::directory_dns_addresses::network`)
//! and every assertion about the network is READ BACK from EC2 itself: a group or an interface
//! this service only recorded would be in no listing of the owner's and could not pass, and one
//! it only pretended to release would still be there. Nothing reaches into either store.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::ad_connector::connect_directory;
use crate::directory_dns_addresses::{ec2_client, network, AccountSubnet};
use crate::directory_lifecycle::{
    call, create_directory, describe_one, string, PASSWORD, STAGE_ACTIVE, STAGE_REQUESTED,
};
use crate::directory_security_group::provisioned_group;
use crate::directory_server_interfaces::{
    addresses_of, directory_interfaces_settling_at, subnets_of,
};
use crate::microsoft_ad::create_microsoft_ad;

/// How long a polled condition may take to hold before a case fails: far longer than any span
/// this service publishes, so a loaded or a faster host does not decide the outcome.
const POLL_DEADLINE: Duration = Duration::from_secs(20);

/// How often a poll asks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `CustomerDnsIps` an AD Connector forwards to: addresses of a self-managed network this
/// emulator does not hold, which is what a connector's create names.
const CUSTOMER_DNS_IPS: [&str; 2] = ["10.11.0.10", "10.11.1.10"];

/// Which create a row drives, and so which placement member the directory reports the group its
/// servers sit behind in.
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
    /// The member of the description this kind reports its placement — and so its security
    /// group — in.
    fn placement(self) -> &'static str {
        match self {
            Kind::MicrosoftAd | Kind::SimpleAd => "VpcSettings",
            Kind::Connector => "ConnectSettings",
        }
    }
}

/// The identifiers of `subnets`, in the order a create names them.
fn subnet_ids(subnets: &[AccountSubnet]) -> Vec<String> {
    subnets.iter().map(|subnet| subnet.id.clone()).collect()
}

/// Drive the create a row names, in `subnets` of the VPC those subnets sit in, and answer the
/// id it minted.
async fn create_in(
    router: &MultiServiceRouter,
    kind: Kind,
    name: &str,
    subnets: &[AccountSubnet],
    case: &str,
) -> String {
    let vpc_id = subnets[0].vpc.clone();
    let ids = subnet_ids(subnets);
    match kind {
        Kind::MicrosoftAd => {
            create_microsoft_ad(
                router,
                json!({
                    "Name": name,
                    "Password": PASSWORD,
                    "VpcSettings": { "VpcId": vpc_id, "SubnetIds": ids },
                }),
                case,
            )
            .await
        }
        Kind::SimpleAd => {
            create_directory(
                router,
                json!({
                    "Name": name,
                    "Password": PASSWORD,
                    "Size": "Small",
                    "VpcSettings": { "VpcId": vpc_id, "SubnetIds": ids },
                }),
                case,
            )
            .await
        }
        Kind::Connector => {
            connect_directory(
                router,
                json!({
                    "Name": name,
                    "Password": PASSWORD,
                    "Size": "Small",
                    "ConnectSettings": {
                        "VpcId": vpc_id,
                        "SubnetIds": ids,
                        "CustomerUserName": "Administrator",
                        "CustomerDnsIps": CUSTOMER_DNS_IPS,
                    },
                }),
                case,
            )
            .await
        }
    }
}

/// The group EC2 holds under the name Directory Service gives a directory's controllers group,
/// or `None` when the owner of security groups holds none under that name.
///
/// Asked BY NAME rather than by the identifier the directory reports, so a case can ask about a
/// directory whose record has already gone — which is how the teardown cases below check that
/// nothing was left behind.
async fn group_named_for(
    ec2: &::aws_sdk_ec2::Client,
    directory_id: &str,
    case: &str,
) -> Option<::aws_sdk_ec2::types::SecurityGroup> {
    let expected = format!("{directory_id}_controllers");
    ec2.describe_security_groups()
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the account's security groups: {error:?}")
        })
        .security_groups()
        .iter()
        .find(|group| group.group_name() == Some(expected.as_str()))
        .cloned()
}

/// Wait until the owner of security groups holds no group of the directory `directory_id`.
async fn group_released(ec2: &::aws_sdk_ec2::Client, directory_id: &str, case: &str) {
    let started = Instant::now();
    loop {
        let held = group_named_for(ec2, directory_id, case).await;
        if held.is_none() {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected EC2 to hold no group of {directory_id} within \
             {POLL_DEADLINE:?}, last observed {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait until the owner of security groups DOES hold the group of `directory_id`, and answer it.
async fn group_settling_for(
    ec2: &::aws_sdk_ec2::Client,
    directory_id: &str,
    case: &str,
) -> ::aws_sdk_ec2::types::SecurityGroup {
    let started = Instant::now();
    loop {
        if let Some(held) = group_named_for(ec2, directory_id, case).await {
            return held;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected EC2 to hold the group of {directory_id} within \
             {POLL_DEADLINE:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The stage `directory_id` reports, or `None` once the account holds no directory under it —
/// which the read states with the modelled not-found refusal, the one answer it gives for an id
/// whose directory is gone and for one no directory was ever minted under.
async fn reported_stage(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) -> Option<String> {
    let (status, parsed) = call(
        router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [directory_id] }),
    )
    .await;
    if status == 400 {
        assert_eq!(
            parsed["__type"],
            json!("EntityDoesNotExistException"),
            "case {case:?}: expected the modelled not-found refusal for {directory_id}, got \
             {parsed}"
        );
        return None;
    }
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeDirectories to answer 200 for {directory_id}, got \
         {status} with {parsed}"
    );
    parsed["DirectoryDescriptions"]
        .as_array()
        .and_then(|page| page.first().cloned())
        .map(|described| string(&described, "Stage", case))
}

/// Wait until the stage `directory_id` reports satisfies `settled`, and answer what was read.
async fn stage_settling(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
    awaited: &str,
    settled: impl Fn(Option<&str>) -> bool,
) -> Option<String> {
    let started = Instant::now();
    loop {
        let observed = reported_stage(router, directory_id, case).await;
        if settled(observed.as_deref()) {
            return observed;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected {directory_id} to {awaited} within {POLL_DEADLINE:?}, last \
             observed {observed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The DNS addresses the directory reports, as a set compares them.
fn dns_addresses(described: &Value, case: &str) -> BTreeSet<String> {
    described["DnsIpAddrs"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected DnsIpAddrs, got {described}"))
        .iter()
        .map(|address| {
            address
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected an address, got {described}"))
                .to_string()
        })
        .collect()
}

/// RULE: a create is answered while the directory is still being built, and the network its
/// servers hold in the services that OWN it is made in that window — so a client that polls
/// reads the group and the interfaces the owners really hold, and the addresses they assigned
/// are the addresses the directory reports, by the time it is in service.
#[tokio::test]
async fn the_network_a_directorys_servers_hold_is_made_in_the_window_its_build_owes() {
    let network = network().await;
    let router = &network.router;
    let ec2 = ec2_client(&EmbeddedEmulator::from_router(router.clone()));

    let rows: [(&str, Kind, Vec<AccountSubnet>); 4] = [
        (
            "a Managed Microsoft AD in two /24 subnets of the client's VPC",
            Kind::MicrosoftAd,
            vec![network.client[0].clone(), network.client[1].clone()],
        ),
        (
            "a Managed Microsoft AD in the account's default subnets",
            Kind::MicrosoftAd,
            vec![network.default[0].clone(), network.default[1].clone()],
        ),
        (
            "a Simple AD in a /28 and a /20, named in that order",
            Kind::SimpleAd,
            vec![network.client[2].clone(), network.client[3].clone()],
        ),
        (
            "an AD Connector in two /24 subnets, named in the other order",
            Kind::Connector,
            vec![network.client[1].clone(), network.client[0].clone()],
        ),
    ];

    for (index, (case, kind, subnets)) in rows.iter().enumerate() {
        let name = format!("buildwindow{index}.example.com");
        let directory_id = create_in(router, *kind, &name, subnets, case).await;

        // The create is answered in the first stage of the chain it owes: the directory is
        // still being built, which is what makes the window below a window at all.
        let at_create = reported_stage(router, &directory_id, case).await;
        assert_eq!(
            at_create.as_deref(),
            Some(STAGE_REQUESTED),
            "case {case:?}: expected the create to answer with {directory_id} still being built"
        );

        // The group lands while the directory is still walking that chain, and it is one the
        // owner of security groups really holds — in the VPC the chosen subnets belong to.
        let reported = provisioned_group(router, &directory_id, kind.placement(), case).await;
        let group = group_settling_for(&ec2, &directory_id, case).await;
        assert_eq!(
            group.group_id(),
            Some(reported.as_str()),
            "case {case:?}: expected the directory to report the group EC2 holds for it, got \
             {reported} against {group:?}"
        );
        assert_eq!(
            group.vpc_id(),
            Some(subnets[0].vpc.as_str()),
            "case {case:?}: expected the group in the VPC of the chosen subnets, got {group:?}"
        );

        // So do the interfaces: one per chosen subnet, each in its own subnet, each carrying
        // that group.
        let chosen: BTreeSet<String> = subnet_ids(subnets).into_iter().collect();
        let interfaces =
            directory_interfaces_settling_at(&ec2, &directory_id, chosen.len(), case).await;
        assert_eq!(
            subnets_of(&interfaces),
            chosen,
            "case {case:?}: expected the interfaces of {directory_id} in the chosen subnets, got \
             {interfaces:?}"
        );

        // And by the time the directory is in service, what it reports agrees with what those
        // owners hold: for a directory whose own servers serve DNS, the addresses the owner of
        // network interfaces ASSIGNED are the addresses it answers DNS at.
        stage_settling(router, &directory_id, case, "report itself in service", |observed| {
            observed == Some(STAGE_ACTIVE)
        })
        .await;
        let described = describe_one(router, &directory_id, case).await;
        assert_eq!(
            string(&described[kind.placement()], "SecurityGroupId", case),
            reported,
            "case {case:?}: expected the group reported during the build to be the one reported \
             in service, got {described}"
        );
        if !matches!(kind, Kind::Connector) {
            assert_eq!(
                dns_addresses(&described, case),
                addresses_of(&interfaces),
                "case {case:?}: expected the directory to serve DNS at the addresses EC2 \
                 assigned its interfaces, got {described}"
            );
        }

        // The teardown is the same window read backwards: the delete is answered while the
        // directory reports its teardown, and what it held is released in the owners.
        let answered = call(
            router,
            "DeleteDirectory",
            json!({ "DirectoryId": directory_id }),
        )
        .await;
        assert_eq!(
            answered.0, 200,
            "case {case:?}: expected the delete of {directory_id} to be accepted, got {answered:?}"
        );
        directory_interfaces_settling_at(&ec2, &directory_id, 0, case).await;
        group_released(&ec2, &directory_id, case).await;
    }
}

/// RULE: a directory whose teardown begins while its build is still running leaves NOTHING
/// behind in the services that own its network — what the build had already made is released
/// there rather than recorded on a directory that is on its way out.
#[tokio::test]
async fn a_directory_deleted_during_its_build_leaves_no_network_behind() {
    let network = network().await;
    let router = &network.router;
    let ec2 = ec2_client(&EmbeddedEmulator::from_router(router.clone()));

    // The rows differ in the create that started the build and in the subnets it was placed in.
    let rows: [(&str, Kind, Vec<AccountSubnet>); 3] = [
        (
            "a Managed Microsoft AD deleted in its first stage",
            Kind::MicrosoftAd,
            vec![network.client[0].clone(), network.client[1].clone()],
        ),
        (
            "a Simple AD deleted in its first stage",
            Kind::SimpleAd,
            vec![network.client[2].clone(), network.client[3].clone()],
        ),
        (
            "an AD Connector deleted in its first stage",
            Kind::Connector,
            vec![network.default[0].clone(), network.default[1].clone()],
        ),
    ];

    for (index, (case, kind, subnets)) in rows.iter().enumerate() {
        let name = format!("torndown{index}.example.com");
        let directory_id = create_in(router, *kind, &name, subnets, case).await;

        // Deleted at once, while the build it owes is still running.
        let answered = call(
            router,
            "DeleteDirectory",
            json!({ "DirectoryId": directory_id }),
        )
        .await;
        assert_eq!(
            answered.0, 200,
            "case {case:?}: expected the delete of {directory_id} to be accepted, got {answered:?}"
        );

        // The teardown runs its own chain, and the record leaves the account at the end of it:
        // whatever the build had made by then is gone from the owners, not left behind for a
        // directory nothing holds.
        stage_settling(router, &directory_id, case, "leave the store", |observed| {
            observed.is_none()
        })
        .await;
        let interfaces = directory_interfaces_settling_at(&ec2, &directory_id, 0, case).await;
        assert!(
            interfaces.is_empty(),
            "case {case:?}: expected EC2 to hold no interface of the torn-down {directory_id}, \
             got {interfaces:?}"
        );
        group_released(&ec2, &directory_id, case).await;
    }
}
