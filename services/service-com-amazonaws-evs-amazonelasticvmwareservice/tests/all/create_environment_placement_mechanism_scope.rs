// SPDX-License-Identifier: CC0-1.0

//! The SCOPE of the placement-mechanism exclusion at `CreateEnvironment`, over awsJson1_0.
//!
//! THE RULE under test: one `CreateEnvironment` request places its hosts through ONE
//! placement mechanism — "You cannot use the `dedicatedHostId` and `placementGroupId`
//! parameters together in the same `CreateEnvironment` action. This results in a
//! `ValidationException` response." (`CreateEnvironment` doc) — so a request whose
//! `hosts` entries name one mechanism on one entry and the other on another is refused,
//! even though no single entry carries both. The narrower scope the shape states, "You
//! cannot use `dedicatedHostId` and `placementGroupId` together in the same
//! `HostInfoForCreate` object" (`HostInfoForCreate` doc), still refuses the entry that
//! carries both.
//!
//! The entries are judged in request order: the first to name a mechanism establishes the
//! one the action uses, and each later entry naming the other one draws a `fieldList`
//! entry for the member that names it.
//!
//! The rows span what the rule generalises over: which mechanism comes first, how many
//! entries depart from it, at which indexes, and an entry that carries both members beside
//! entries that carry one. Every placement resource a row names is one the account really
//! holds, minted through Amazon EC2 itself, so a refused row is refused for the SCOPE rule
//! alone and an accepted row is accepted with its placement really resolved.
//!
//! The `vcfVersion` decides nothing about either scope. Both are prohibitions on USING the
//! two parameters together, decided by comparing the members the request wrote, so neither
//! derives a fact out of an entry — no reference resolved, no store read, no name claimed —
//! and a request that names both parameters performed the action the doc forbids whatever
//! version it asked for. What the mode does gate is every check that DOES derive such a
//! fact: the placement references, the SSH key pair names, the host DNS hostnames and the
//! instance types of this same member
//! (`tests/all/self_deployed_host_placement_inertness.rs` owns that rule).

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::create_environment_validation::{assert_aggregated_refusal, environment_count};
use crate::environment_lifecycle::{
    call, error_type, vlans_with_prefix, HOST_KEY_PAIR_NAME, POLL_DEADLINE, REGION, ZONE,
};
use crate::vlan_subnet_propagation::{call_ec2, element, elements, emulator as evs_with_ec2};

/// How long a poll waits between two looks for the state change the clock owes a new
/// environment. The deadline itself is [`POLL_DEADLINE`], far longer than the span, so a
/// loaded host cannot fail a test that waits for a CONDITION.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// The VPC every environment below is deployed into, and the service access subnet inside
/// it — clear of the `10.0.<even>.0` blocks [`vlans_with_prefix`] gives the VLAN subnets.
const VPC_CIDR: &str = "10.0.0.0/16";
/// See [`VPC_CIDR`].
const SERVICE_ACCESS_SUBNET_CIDR: &str = "10.0.240.0/24";

/// The VLAN subnet prefix length every create below carries: a /24 leaves room for every
/// host a row adds.
const VLAN_PREFIX_LEN: u8 = 24;

/// The EC2 bare metal instance type every host below runs on, and the type the Dedicated
/// Hosts are allocated for.
const INSTANCE_TYPE: &str = "i4i.metal";

/// A VCF version Amazon EVS INSTALLS, the other one it installs, and the one mode in which
/// it installs none (`smithy_query(query="shape", shape="VcfVersion")`).
const INSTALLED_VERSION: &str = "VCF-5.2.1";
/// See [`INSTALLED_VERSION`].
const OTHER_INSTALLED_VERSION: &str = "VCF-5.2.2";
/// See [`INSTALLED_VERSION`].
const SELF_DEPLOYED: &str = "SELF_DEPLOYED";

/// What one `hosts` entry of a row names beyond the members every entry carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// No placement member at all.
    None,
    /// A `placementGroupId` naming a placement group the account holds.
    Group,
    /// A `dedicatedHostId` naming a Dedicated Host the account holds.
    DedicatedHost,
    /// BOTH members, each naming a resource the account holds — the object-scoped
    /// failure, whatever the rest of the request names.
    Both,
}

/// What a row expects of the create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// Served: HTTP 200, and the environment holds exactly this many hosts, each
    /// reporting the placement its entry asked for.
    Served { hosts: usize },
    /// Refused with a `ValidationException` whose `fieldList` names exactly these members.
    Refused(&'static [&'static str]),
}

/// A VPC and a subnet inside it, minted through Amazon EC2's own `CreateVpc` and
/// `CreateSubnet`.
async fn fresh_network(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let (status, xml) = call_ec2(router, REGION, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVpc expected HTTP 200, got {status} {xml}"
    );
    let vpc_id =
        element(&xml, "vpcId").unwrap_or_else(|| panic!("case {case:?}: no vpcId in {xml}"));
    let (status, xml) = call_ec2(
        router,
        REGION,
        "CreateSubnet",
        &[
            ("VpcId", &vpc_id),
            ("CidrBlock", SERVICE_ACCESS_SUBNET_CIDR),
            ("AvailabilityZone", ZONE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSubnet expected HTTP 200, got {status} {xml}"
    );
    let subnet_id =
        element(&xml, "subnetId").unwrap_or_else(|| panic!("case {case:?}: no subnetId in {xml}"));
    (vpc_id, subnet_id)
}

/// The SSH key pair every entry names, in the account's own Amazon EC2 key pair store.
async fn key_pair(router: &MultiServiceRouter, case: &str) {
    let (status, xml) = call_ec2(
        router,
        REGION,
        "CreateKeyPair",
        &[("KeyName", HOST_KEY_PAIR_NAME)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKeyPair expected HTTP 200, got {status} {xml}"
    );
}

/// A placement group the account really holds, minted by Amazon EC2's own
/// `CreatePlacementGroup`, and its `GroupId`.
async fn placement_group(router: &MultiServiceRouter, case: &str) -> String {
    let (status, xml) = call_ec2(
        router,
        REGION,
        "CreatePlacementGroup",
        &[("GroupName", "evs-cluster"), ("Strategy", "cluster")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreatePlacementGroup expected HTTP 200, got {status} {xml}"
    );
    element(&xml, "groupId").unwrap_or_else(|| panic!("case {case:?}: no groupId in {xml}"))
}

/// A Dedicated Host the account really holds, allocated by Amazon EC2's own
/// `AllocateHosts`, and its `HostId`.
async fn dedicated_host(router: &MultiServiceRouter, case: &str) -> String {
    let (status, xml) = call_ec2(
        router,
        REGION,
        "AllocateHosts",
        &[
            ("InstanceType", INSTANCE_TYPE),
            ("AvailabilityZone", ZONE),
            ("Quantity", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AllocateHosts expected HTTP 200, got {status} {xml}"
    );
    let allocated = elements(&xml, "item");
    assert_eq!(
        allocated.len(),
        1,
        "case {case:?}: expected one allocated Dedicated Host, got {allocated:?}"
    );
    allocated[0].clone()
}

/// The four `HostInfoForCreate` entries a row sends (`hosts` is modelled `len 4..4`),
/// each placed as its own [`Placement`] says, with the account's own group and host ids.
fn four_hosts(placements: &[Placement; 4], group_id: &str, host_id: &str) -> Value {
    let entries: Vec<Value> = placements
        .iter()
        .enumerate()
        .map(|(index, placement)| {
            let mut entry = json!({
                "hostName": format!("esx-{}", index + 1),
                "keyName": HOST_KEY_PAIR_NAME,
                "instanceType": INSTANCE_TYPE,
            });
            match placement {
                Placement::None => {}
                Placement::Group => entry["placementGroupId"] = json!(group_id),
                Placement::DedicatedHost => entry["dedicatedHostId"] = json!(host_id),
                Placement::Both => {
                    entry["placementGroupId"] = json!(group_id);
                    entry["dedicatedHostId"] = json!(host_id);
                }
            }
            entry
        })
        .collect();
    Value::Array(entries)
}

/// Every host of the environment, as `ListEnvironmentHosts` reports them, looked for
/// again and again until the environment is past the deployment the clock owes it: a list
/// addressed to an environment that is still initializing is refused
/// (`tests/all/list_while_initializing.rs` owns that rule).
async fn listed_hosts(router: &MultiServiceRouter, case: &str, environment_id: &str) -> Vec<Value> {
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = call(
            router,
            "ListEnvironmentHosts",
            &json!({ "environmentId": environment_id }),
        )
        .await;
        if status == 200 {
            return body["environmentHosts"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no environmentHosts in {body}"))
                .clone();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: ListEnvironmentHosts never answered for {environment_id}; the last \
             answer was {status} ({}) {body}",
            error_type(&body)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a `CreateEnvironment` request uses ONE placement mechanism across its whole
/// `hosts` list, not one per entry.
#[tokio::test]
async fn a_create_places_every_host_through_one_placement_mechanism() {
    // (case, the VCF version, the placement of each of the four entries, what is expected).
    let rows: Vec<(&str, &str, [Placement; 4], Expected)> = vec![
        (
            "no entry names a placement member",
            INSTALLED_VERSION,
            [Placement::None; 4],
            Expected::Served { hosts: 4 },
        ),
        (
            "every entry names the placement group the account holds",
            INSTALLED_VERSION,
            [Placement::Group; 4],
            Expected::Served { hosts: 4 },
        ),
        (
            "one entry names the Dedicated Host the account holds",
            INSTALLED_VERSION,
            [
                Placement::None,
                Placement::DedicatedHost,
                Placement::None,
                Placement::None,
            ],
            Expected::Served { hosts: 4 },
        ),
        (
            "a placement group on the first entry and a Dedicated Host on the third",
            INSTALLED_VERSION,
            [
                Placement::Group,
                Placement::None,
                Placement::DedicatedHost,
                Placement::None,
            ],
            Expected::Refused(&["hosts[2].dedicatedHostId"]),
        ),
        (
            "a Dedicated Host first and a placement group after it",
            INSTALLED_VERSION,
            [
                Placement::DedicatedHost,
                Placement::Group,
                Placement::None,
                Placement::None,
            ],
            Expected::Refused(&["hosts[1].placementGroupId"]),
        ),
        (
            "two entries depart from the mechanism the first established",
            INSTALLED_VERSION,
            [
                Placement::Group,
                Placement::DedicatedHost,
                Placement::Group,
                Placement::DedicatedHost,
            ],
            Expected::Refused(&["hosts[1].dedicatedHostId", "hosts[3].dedicatedHostId"]),
        ),
        (
            "the last entry alone departs from it",
            INSTALLED_VERSION,
            [
                Placement::Group,
                Placement::Group,
                Placement::Group,
                Placement::DedicatedHost,
            ],
            Expected::Refused(&["hosts[3].dedicatedHostId"]),
        ),
        (
            // The SHAPE's own scope: the entry that carries both members is refused for
            // the object, and it establishes no mechanism for the action.
            "one entry names both members and no other names any",
            INSTALLED_VERSION,
            [
                Placement::Both,
                Placement::None,
                Placement::None,
                Placement::None,
            ],
            Expected::Refused(&["hosts[0]"]),
        ),
        (
            // Both scopes at once: the object rule for the entry that carries both, and
            // the action rule for the entry that departs from the mechanism the entry
            // after it established.
            "an entry naming both members, beside two entries on different mechanisms",
            INSTALLED_VERSION,
            [
                Placement::Both,
                Placement::Group,
                Placement::DedicatedHost,
                Placement::None,
            ],
            Expected::Refused(&["hosts[0]", "hosts[2].dedicatedHostId"]),
        ),
        (
            // The same mixed request in the mode that adds no host: the action still used
            // both parameters together, which is what the doc forbids.
            "self-deployed, a placement group on one entry and a Dedicated Host on another",
            SELF_DEPLOYED,
            [
                Placement::Group,
                Placement::None,
                Placement::DedicatedHost,
                Placement::None,
            ],
            Expected::Refused(&["hosts[2].dedicatedHostId"]),
        ),
        (
            // A self-deployed request on ONE mechanism is served, so the row above is
            // refused for the mixture and not for naming a placement member at all.
            "self-deployed, every entry naming the same placement group",
            SELF_DEPLOYED,
            [Placement::Group; 4],
            Expected::Served { hosts: 0 },
        ),
    ];

    for (case, vcf_version, placements, expected) in rows {
        run_row(case, vcf_version, &placements, expected).await;
    }
}

/// RULE, at the one place the two scopes differ from every other check over `hosts`: the
/// placement-mechanism exclusion is judged WHEREVER the two members are present, so the
/// `vcfVersion` a request names decides nothing about it.
///
/// The rows are the same placement layouts in every mode the model declares — the one that
/// installs no VCF and both versions that install it — because a prohibition on using two
/// parameters together in one action is decided by comparing the members the request wrote,
/// and a request that wrote both performed the forbidden action in any mode. What the mode
/// still decides is how many hosts a SERVED request adds, which each row asserts too.
#[tokio::test]
async fn the_placement_mechanism_exclusion_is_judged_in_every_mode() {
    // Every value `VcfVersion` declares (`smithy_query(query="shape",
    // shape="VcfVersion")`): the mode that installs no VCF, and the two that do.
    let modes: [&str; 3] = [SELF_DEPLOYED, INSTALLED_VERSION, OTHER_INSTALLED_VERSION];
    // (case, the placement of each of the four entries, the members a refusal names, or
    // `None` where the request is served).
    let layouts: Vec<ModeLayout> = vec![
        (
            "a placement group first and a Dedicated Host on the last entry",
            [
                Placement::Group,
                Placement::None,
                Placement::None,
                Placement::DedicatedHost,
            ],
            Some(&["hosts[3].dedicatedHostId"]),
        ),
        (
            "a Dedicated Host first and a placement group after it",
            [
                Placement::None,
                Placement::DedicatedHost,
                Placement::Group,
                Placement::None,
            ],
            Some(&["hosts[2].placementGroupId"]),
        ),
        (
            "two entries depart from the mechanism the first established",
            [
                Placement::DedicatedHost,
                Placement::Group,
                Placement::DedicatedHost,
                Placement::Group,
            ],
            Some(&["hosts[1].placementGroupId", "hosts[3].placementGroupId"]),
        ),
        (
            "an entry naming both members beside entries on the two mechanisms",
            [
                Placement::Both,
                Placement::DedicatedHost,
                Placement::Group,
                Placement::None,
            ],
            Some(&["hosts[0]", "hosts[2].placementGroupId"]),
        ),
        (
            "every entry that names a placement member names the same mechanism",
            [
                Placement::None,
                Placement::DedicatedHost,
                Placement::DedicatedHost,
                Placement::None,
            ],
            None,
        ),
    ];

    for mode in modes {
        for (layout, placements, refused_members) in &layouts {
            let case = format!("{mode}: {layout}");
            // The mode decides how many hosts a served create adds: "no hosts are added"
            // where Amazon EVS installs no VCF, one per entry where it does
            // (`CreateEnvironment` doc).
            let expected = match refused_members {
                Some(members) => Expected::Refused(members),
                None => Expected::Served {
                    hosts: if mode == SELF_DEPLOYED { 0 } else { 4 },
                },
            };
            run_row(&case, mode, placements, expected).await;
        }
    }
}

/// One row of the mode table: the case, the placement of each of the four `hosts` entries,
/// and the members a refusal names — `None` where the request is served.
type ModeLayout = (
    &'static str,
    [Placement; 4],
    Option<&'static [&'static str]>,
);

/// Send one row's create into a store of its own and assert what the row expects of it.
///
/// One store per row: every environment is the only one of its account, so a refused
/// create can be shown to have created nothing at all. Every placement resource is one the
/// account really holds, minted through Amazon EC2 itself, so a refused row is refused for
/// a placement SCOPE and never for an unresolved reference.
async fn run_row(case: &str, vcf_version: &str, placements: &[Placement; 4], expected: Expected) {
    let router = evs_with_ec2();
    let (vpc_id, subnet_id) = fresh_network(&router, case).await;
    key_pair(&router, case).await;
    let group_id = placement_group(&router, case).await;
    let host_id = dedicated_host(&router, case).await;
    let hosts = four_hosts(placements, &group_id, &host_id);
    let request = json!({
        "environmentName": "placement-mechanism-scope",
        "vpcId": vpc_id,
        "serviceAccessSubnetId": subnet_id,
        "vcfVersion": vcf_version,
        "termsAccepted": true,
        "initialVlans": vlans_with_prefix(VLAN_PREFIX_LEN),
        "hosts": hosts.clone(),
    });
    let (status, body) = call(&router, "CreateEnvironment", &request).await;

    match expected {
        Expected::Served {
            hosts: expected_hosts,
        } => {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} ({}) {body}",
                error_type(&body)
            );
            let environment_id = body["environment"]["environmentId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {body}"))
                .to_string();
            let listed = listed_hosts(&router, case, &environment_id).await;
            assert_eq!(
                listed.len(),
                expected_hosts,
                "case {case:?}: expected the environment to hold {expected_hosts} host(s), \
                 got {listed:?}"
            );
            // Each host reports the placement its own entry asked for: the accepted
            // request was really applied, not merely admitted.
            let supplied = hosts.as_array().expect("the hosts are an array");
            for (position, host) in listed.iter().enumerate() {
                for member in ["placementGroupId", "dedicatedHostId"] {
                    let asked = supplied[position]
                        .get(member)
                        .cloned()
                        .unwrap_or(Value::Null);
                    assert_eq!(
                        host[member], asked,
                        "case {case:?}: host {position}: {member}: expected {asked}, got {}",
                        host[member]
                    );
                }
            }
        }
        Expected::Refused(members) => {
            assert_aggregated_refusal(case, status, &body, members);
            assert_eq!(
                environment_count(&router).await,
                0,
                "case {case:?}: a refused create must store no environment"
            );
        }
    }
}
