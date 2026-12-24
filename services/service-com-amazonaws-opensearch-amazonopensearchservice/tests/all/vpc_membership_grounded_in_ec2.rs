// SPDX-License-Identifier: CC0-1.0

//! Whether a placement's subnets and security groups belong to ONE VPC is decided from what
//! the service that owns them ANSWERED.
//!
//! RULE: `VPCOptions$SubnetIds` names subnets of the service that owns subnets and
//! `VPCOptions$SecurityGroupIds` groups of the service that owns groups, and which VPC each of
//! them belongs to is that service's to say. So a placement whose subnets do not all belong to
//! one VPC is refused with the modelled `ValidationException` (HTTP 400) stating `The subnets
//! must be in the same VPC.`, and one whose groups belong to another VPC than its subnets with
//! `Subnets and security groups must be in the same VPC.` — each refusal writing nothing, so a
//! refused create mints no resource and a refused change leaves the resource exactly as it
//! was. A placement whose subnets and groups all belong to one VPC is served, and the two
//! `VPCDerivedInfo` members that service derives — `VPCId` and `AvailabilityZones` — are what
//! it answered for the subnets the request named. Every call that states a placement is judged
//! by it: `CreateDomain` and `UpdateDomainConfig` for a domain, `CreateVpcEndpoint` and
//! `UpdateVpcEndpoint` for a service-managed endpoint.
//!
//! A subnet and a security group are Amazon EC2's resources, so this suite mounts Amazon EC2
//! beside this service on ONE shared engine ([`Emulator::with_network`]) and mints every VPC,
//! subnet and group through that service's own operations — including READING the group EC2
//! made with the VPC rather than naming one by hand. Where no such service is mounted nothing
//! is resolved and nothing is refused, which [`super::domain_vpc_placement`] and
//! [`super::vpc_security_groups_grounded_in_ec2`] drive; an identifier the account holds NO
//! subnet or group for is a different refusal, driven for an endpoint by
//! [`super::vpc_endpoint_identifiers_resolve_in_ec2`].
//!
//! The rows differ along what the rule generalises over: how many subnets the placement names,
//! how many VPCs they come from and where in the list the foreign one sits, whether a subnet
//! is repeated, whether an identifier nothing resolves stands beside them, whether the groups
//! are a client's own or the group EC2 makes with every VPC, and which of the four calls
//! states the placement.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::VPC_ENDPOINT_STATUS_ACTIVE;

use super::domain_configuration_rules::assert_no_domain;
use super::domain_lifecycle::{error_code, poll_until, settled_domain, Answer, Emulator};
use super::domain_vpc_network_interfaces::ec2;
use super::vpc_endpoint_updates::{read_endpoint, update_endpoint};
use super::vpc_endpoints::{create_endpoint, list_endpoints};

/// The engine release every domain below runs.
const ENGINE_VERSION: &str = "OpenSearch_2.11";

/// The instance type every domain below runs its data nodes on.
const INSTANCE_TYPE: &str = "t3.small.search";

/// How AWS words a placement whose subnets do not all belong to one VPC, and one whose groups
/// belong to another VPC than its subnets. Pinned here as literals so a change to either
/// wording moves no expectation with it.
const NOT_IN_ONE_VPC: &str = "The subnets must be in the same VPC.";
const NOT_IN_SAME_VPC: &str = "Subnets and security groups must be in the same VPC.";

/// A well-formed subnet identifier no `CreateSubnet` below handed out, so EC2 resolves nothing
/// for it and it decides no VPC.
const UNRESOLVED_SUBNET: &str = "subnet-0baadf00d00000001";

/// The name EC2 gives the group it creates with every VPC ("your VPC automatically comes with
/// a default security group", Amazon VPC User Guide), which is how that group is READ here
/// rather than assumed.
const DEFAULT_GROUP_NAME: &str = "default";

/// One VPC of the estate: the id EC2 minted, the subnets it holds and the zone each sits in,
/// and a group a client created in it.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    zones: Vec<String>,
    group: String,
    /// The group EC2 made with the VPC, read back rather than named.
    default_group: String,
}

/// Mint one VPC with `zones.len()` subnets, one per zone, a client's own group, and read the
/// group EC2 made with it.
async fn given_network(
    client: &::aws_sdk_ec2::Client,
    prefix: &str,
    zones: &[&str],
    label: &str,
) -> Network {
    let vpc = client
        .create_vpc()
        .cidr_block(format!("{prefix}.0.0/16"))
        .send()
        .await
        .expect("setup: EC2 must create the VPC")
        .vpc
        .and_then(|vpc| vpc.vpc_id)
        .expect("setup: the created VPC must carry an id");
    let mut subnets = Vec::new();
    for (index, zone) in zones.iter().enumerate() {
        subnets.push(
            client
                .create_subnet()
                .vpc_id(&vpc)
                .cidr_block(format!("{prefix}.{}.0/24", index + 1))
                .availability_zone(*zone)
                .send()
                .await
                .expect("setup: EC2 must create the subnet")
                .subnet
                .and_then(|subnet| subnet.subnet_id)
                .expect("setup: the created subnet must carry an id"),
        );
    }
    let group = client
        .create_security_group()
        .group_name(format!("opensearch-membership-{label}"))
        .description("a group a placement of this suite names")
        .vpc_id(&vpc)
        .send()
        .await
        .expect("setup: EC2 must create the security group")
        .group_id
        .expect("setup: the created group must carry an id");
    let default_group = client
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
    Network {
        vpc,
        subnets,
        zones: zones.iter().map(|zone| (*zone).to_string()).collect(),
        group,
        default_group,
    }
}

/// One subnet a row names: `(the network, the subnet of it)`, or an identifier nothing
/// resolves.
#[derive(Clone, Copy)]
enum Pick {
    Held(usize, usize),
    Unresolved,
}

/// One placement a row states: the subnets it names, the network whose group it names (where
/// it names a client's own group), and the sentence the refusal it earns states, or `None`
/// for a placement that is served.
struct Row {
    case: &'static str,
    subnets: &'static [Pick],
    /// The network whose own group the placement names; `None` names the FIRST network's
    /// default group instead, so each row states where its groups come from.
    group_of: Option<usize>,
    refusal: Option<&'static str>,
}

/// The table: one row per way a placement's membership can be decided.
const ROWS: &[Row] = &[
    Row {
        case: "one subnet of the first VPC behind a group of that VPC",
        subnets: &[Pick::Held(0, 0)],
        group_of: Some(0),
        refusal: None,
    },
    Row {
        case: "two subnets of the first VPC, one per zone, behind its default group",
        subnets: &[Pick::Held(0, 0), Pick::Held(0, 1)],
        group_of: None,
        refusal: None,
    },
    Row {
        case: "one subnet of the first VPC named twice",
        subnets: &[Pick::Held(0, 1), Pick::Held(0, 1)],
        group_of: Some(0),
        refusal: None,
    },
    Row {
        case: "an identifier nothing resolves beside a subnet of the first VPC",
        subnets: &[Pick::Unresolved, Pick::Held(0, 0)],
        group_of: Some(0),
        refusal: None,
    },
    Row {
        case: "two subnets of the second VPC behind a group of that VPC",
        subnets: &[Pick::Held(1, 0), Pick::Held(1, 1)],
        group_of: Some(1),
        refusal: None,
    },
    Row {
        case: "one subnet of each of two VPCs",
        subnets: &[Pick::Held(0, 0), Pick::Held(1, 0)],
        group_of: Some(0),
        refusal: Some(NOT_IN_ONE_VPC),
    },
    Row {
        case: "the foreign subnet named first",
        subnets: &[Pick::Held(1, 1), Pick::Held(0, 1)],
        group_of: Some(0),
        refusal: Some(NOT_IN_ONE_VPC),
    },
    Row {
        case: "a foreign subnet between two subnets of one VPC",
        subnets: &[Pick::Held(0, 0), Pick::Held(1, 0), Pick::Held(0, 1)],
        group_of: Some(0),
        refusal: Some(NOT_IN_ONE_VPC),
    },
    Row {
        case: "an identifier nothing resolves beside subnets of two VPCs",
        subnets: &[Pick::Unresolved, Pick::Held(0, 0), Pick::Held(1, 0)],
        group_of: Some(0),
        refusal: Some(NOT_IN_ONE_VPC),
    },
    Row {
        case: "subnets of one VPC behind a group of another",
        subnets: &[Pick::Held(0, 0)],
        group_of: Some(1),
        refusal: Some(NOT_IN_SAME_VPC),
    },
    Row {
        case: "two subnets of one VPC behind a group of another",
        subnets: &[Pick::Held(1, 0), Pick::Held(1, 1)],
        group_of: Some(0),
        refusal: Some(NOT_IN_SAME_VPC),
    },
];

/// The identifiers a row's subnets resolve to, in the order the row names them.
fn subnets_of(row: &Row, networks: &[Network]) -> Vec<String> {
    row.subnets
        .iter()
        .map(|pick| match pick {
            Pick::Held(network, subnet) => networks[*network].subnets[*subnet].clone(),
            Pick::Unresolved => UNRESOLVED_SUBNET.to_string(),
        })
        .collect()
}

/// The groups a row names.
fn groups_of(row: &Row, networks: &[Network]) -> Vec<String> {
    match row.group_of {
        Some(network) => vec![networks[network].group.clone()],
        None => vec![networks[0].default_group.clone()],
    }
}

/// The `VPCOptions` a row states.
fn options(row: &Row, networks: &[Network]) -> Value {
    json!({
        "SubnetIds": subnets_of(row, networks),
        "SecurityGroupIds": groups_of(row, networks),
    })
}

/// The network a served row's placement belongs to, which is what its derived members have to
/// report.
fn owning_network<'n>(row: &Row, networks: &'n [Network]) -> Option<&'n Network> {
    row.subnets.iter().find_map(|pick| match pick {
        Pick::Held(network, _) => Some(&networks[*network]),
        Pick::Unresolved => None,
    })
}

/// The zones of the subnets a served row names, in the order a report carries them: each zone
/// once, as the service that owns the subnets answered it.
fn zones_of(row: &Row, networks: &[Network]) -> Vec<String> {
    let mut zones: Vec<String> = Vec::new();
    for pick in row.subnets {
        if let Pick::Held(network, subnet) = pick {
            let zone = networks[*network].zones[*subnet].clone();
            if !zones.contains(&zone) {
                zones.push(zone);
            }
        }
    }
    zones.sort();
    zones
}

/// RULE: the answer is the modelled refusal, stating `sentence`.
fn assert_refused(answer: &Answer, sentence: &str, case: &str) {
    assert_eq!(
        (answer.status, error_code(answer).as_str()),
        (400, "ValidationException"),
        "case {case}: expected a 400 ValidationException, got {} with {:?}",
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(sentence),
        "case {case}: expected the sentence {sentence:?}, got {:?}",
        answer.body
    );
}

/// Whether a row names an identifier nothing resolves.
///
/// A domain's placement is judged on what WAS resolved, so such an identifier decides no VPC
/// and the call is served; an endpoint's placement refuses it outright, which is the rule
/// [`super::vpc_endpoint_identifiers_resolve_in_ec2`] drives. So the endpoint halves below
/// leave those rows out rather than asserting the other suite's refusal here.
fn names_unresolved(row: &Row) -> bool {
    row.subnets
        .iter()
        .any(|pick| matches!(pick, Pick::Unresolved))
}

/// The VPCs a refused row's placement STRADDLES: the ones EC2 answered for the subnets it
/// named, and the one it answered for the group it named. An endpoint's refusal names them,
/// which is what tells a client which halves of its placement disagree.
fn straddled_vpcs(row: &Row, networks: &[Network]) -> Vec<String> {
    let mut vpcs: Vec<String> = Vec::new();
    for pick in row.subnets {
        if let Pick::Held(network, _) = pick {
            let vpc = networks[*network].vpc.clone();
            if !vpcs.contains(&vpc) {
                vpcs.push(vpc);
            }
        }
    }
    if let Some(network) = row.group_of {
        let vpc = networks[network].vpc.clone();
        if !vpcs.contains(&vpc) {
            vpcs.push(vpc);
        }
    }
    vpcs
}

/// RULE for an endpoint: the answer is the modelled refusal, and it NAMES the VPCs the
/// placement straddles — the endpoint's own wording of the same rule, which states which VPC
/// each half of the placement belongs to rather than one fixed sentence.
fn assert_refused_naming_vpcs(answer: &Answer, vpcs: &[String], case: &str) {
    assert_eq!(
        (answer.status, error_code(answer).as_str()),
        (400, "ValidationException"),
        "case {case}: expected a 400 ValidationException, got {} with {:?}",
        answer.status,
        answer.body
    );
    let message = answer.body["message"].as_str().unwrap_or_default();
    for vpc in vpcs {
        assert!(
            message.contains(vpc.as_str()),
            "case {case}: expected the refusal to name the VPC {vpc:?}, got {message:?}"
        );
    }
}

/// RULE for an endpoint: the same two conditions, each in the wording the endpoint path states
/// it in — a placement whose GROUPS belong to another VPC than its subnets earns the same fixed
/// sentence a domain's does, while one whose SUBNETS straddle two VPCs is told which VPC each
/// of them belongs to.
fn assert_endpoint_refusal(answer: &Answer, row: &Row, networks: &[Network], case: &str) {
    if row.refusal == Some(NOT_IN_SAME_VPC) {
        assert_refused(answer, NOT_IN_SAME_VPC, case);
    } else {
        assert_refused_naming_vpcs(answer, &straddled_vpcs(row, networks), case);
    }
}

/// Whether every held subnet a row names belongs to `vpc`.
fn subnets_all_in(row: &Row, networks: &[Network], vpc: &str) -> bool {
    row.subnets.iter().all(|pick| match pick {
        Pick::Held(network, _) => networks[*network].vpc == vpc,
        Pick::Unresolved => true,
    })
}

/// RULE for a CHANGE to an endpoint: the same two conditions, judged against the VPC the
/// endpoint was CREATED in — a placement whose subnets are all of that VPC but whose groups are
/// not earns the fixed sentence, and one naming a subnet of another VPC is told which VPC the
/// endpoint belongs to, whatever else the placement also gets wrong.
fn assert_endpoint_change_refusal(
    answer: &Answer,
    row: &Row,
    networks: &[Network],
    endpoint_vpc: &str,
    case: &str,
) {
    if subnets_all_in(row, networks, endpoint_vpc) {
        assert_refused(answer, NOT_IN_SAME_VPC, case);
    } else {
        assert_refused_naming_vpcs(answer, std::slice::from_ref(&endpoint_vpc.to_string()), case);
    }
}

/// The list of strings a placement member carries, sorted, so a case states the SET the
/// service answered.
fn listed(options: &Value, member: &str) -> Vec<String> {
    let mut held: Vec<String> = options[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect();
    held.sort();
    held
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

/// The `ClusterConfig` a placement naming `subnets` entries is stated with: a VPC-access
/// domain is reached through ONE subnet per Availability Zone it is placed in, so a placement
/// naming several subnets is a zone-aware cluster of that many zones with a data node in each.
fn cluster(subnets: usize) -> Value {
    let mut cluster = json!({
        "InstanceType": INSTANCE_TYPE,
        "InstanceCount": subnets.max(1),
    });
    if subnets > 1 {
        cluster["ZoneAwarenessEnabled"] = json!(true);
        cluster["ZoneAwarenessConfig"] = json!({ "AvailabilityZoneCount": subnets });
    }
    cluster
}

/// The `CreateDomain` body for a row's placement.
fn create_body(name: &str, row: &Row, networks: &[Network]) -> Value {
    json!({
        "DomainName": name,
        "EngineVersion": ENGINE_VERSION,
        "ClusterConfig": cluster(row.subnets.len()),
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        "VPCOptions": options(row, networks),
    })
}

/// The `UpdateDomainConfig` body for a row's placement: the cluster the placement implies is
/// re-stated with it, so what the row probes is the placement and not the number of subnets a
/// zone-aware cluster takes.
fn change_body(row: &Row, networks: &[Network]) -> Value {
    json!({
        "ClusterConfig": cluster(row.subnets.len()),
        "VPCOptions": options(row, networks),
    })
}

#[tokio::test]
async fn a_domain_placement_is_judged_against_the_vpcs_ec2_answered_for() {
    let emulator = Emulator::with_network();
    let client = ec2(&emulator);
    let networks = vec![
        given_network(
            &client,
            "10.180",
            &["us-east-1a", "us-east-1b", "us-east-1c"],
            "first",
        )
        .await,
        given_network(&client, "10.181", &["us-east-1a", "us-east-1b"], "second").await,
    ];

    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("vpc-membership-{index}");
        let case = format!("CreateDomain / {}", row.case);
        let answer = emulator
            .create(create_body(&name, row, &networks))
            .await;
        let Some(sentence) = row.refusal else {
            assert_eq!(
                answer.status, 200,
                "case {case}: expected the create to be served, got {} with {:?}",
                answer.status, answer.body
            );
            // The two members the owning service DERIVES are what it answered for the subnets
            // the request named.
            let settled = settled_domain(&emulator, &name).await;
            let reported = settled["VPCOptions"].clone();
            let owning = owning_network(row, &networks)
                .unwrap_or_else(|| panic!("case {case}: the row names no held subnet"));
            assert_eq!(
                reported["VPCId"].as_str(),
                Some(owning.vpc.as_str()),
                "case {case}: expected the VPC of the subnets it named, got {reported:?}"
            );
            assert_eq!(
                listed(&reported, "AvailabilityZones"),
                zones_of(row, &networks),
                "case {case}: expected the zones of the subnets it named, got {reported:?}"
            );
            assert_eq!(
                listed(&reported, "SubnetIds"),
                {
                    let mut named = subnets_of(row, &networks);
                    named.sort();
                    named
                },
                "case {case}: expected the subnets the request named, got {reported:?}"
            );
            continue;
        };
        assert_refused(&answer, sentence, &case);
        // A refused create mints nothing: the name resolves to no domain at all.
        assert_no_domain(&emulator, &name).await;
    }
}

#[tokio::test]
async fn a_placement_change_and_an_endpoint_are_judged_by_the_same_rule() {
    let emulator = Emulator::with_network();
    let client = ec2(&emulator);
    let networks = vec![
        given_network(
            &client,
            "10.182",
            &["us-east-1a", "us-east-1b", "us-east-1c"],
            "first",
        )
        .await,
        given_network(&client, "10.183", &["us-east-1a", "us-east-1b"], "second").await,
    ];

    // A domain placed wholly inside the first VPC, which every call below then re-states a
    // placement for.
    let name = "vpc-membership-changed";
    let placed = &ROWS[0];
    let created = emulator.create(create_body(name, placed, &networks)).await;
    assert_eq!(
        created.status, 200,
        "setup: CreateDomain({name:?}) must be served, got {} with {:?}",
        created.status, created.body
    );
    let domain_arn = settled_domain(&emulator, name).await["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the domain reported no ARN"))
        .to_owned();

    // THE CHANGE half for a domain: a change stating a placement the rule refuses leaves the
    // domain's own placement standing.
    for row in ROWS.iter().filter(|row| row.refusal.is_some()) {
        let case = format!("UpdateDomainConfig / {}", row.case);
        let before = settled_domain(&emulator, name).await["VPCOptions"].clone();
        let answer = emulator.update_config(name, change_body(row, &networks)).await;
        assert_refused(&answer, row.refusal.unwrap_or_default(), &case);
        let after = settled_domain(&emulator, name).await["VPCOptions"].clone();
        assert_eq!(
            after, before,
            "case {case}: a refused change must leave the placement standing, got {after:?}"
        );
    }

    // ... and a change naming another subnet of the SAME VPC behind that VPC's default group
    // is served and lands.
    let moved = &ROWS[1];
    let case = "UpdateDomainConfig / two subnets of the same VPC behind its default group";
    let applied = emulator.update_config(name, change_body(moved, &networks)).await;
    assert_eq!(
        applied.status, 200,
        "case {case}: expected the change to be served, got {} with {:?}",
        applied.status, applied.body
    );
    let landed = settled_domain(&emulator, name).await["VPCOptions"].clone();
    assert_eq!(
        listed(&landed, "SubnetIds"),
        {
            let mut named = subnets_of(moved, &networks);
            named.sort();
            named
        },
        "case {case}: expected the subnets the change named, got {landed:?}"
    );

    // THE ENDPOINT half of the same rule, over both calls that state an endpoint's placement.
    let held_before = held_endpoints(&emulator).await;
    for row in ROWS
        .iter()
        .filter(|row| row.refusal.is_some() && !names_unresolved(row))
    {
        let case = format!("CreateVpcEndpoint / {}", row.case);
        let answer = create_endpoint(
            &emulator,
            json!({ "DomainArn": domain_arn, "VpcOptions": options(row, &networks) }),
        )
        .await;
        assert_endpoint_refusal(&answer, row, &networks, &case);
        assert_eq!(
            held_endpoints(&emulator).await,
            held_before,
            "case {case}: a refused create must mint no endpoint"
        );
    }

    let served_row = &ROWS[1];
    let case = "CreateVpcEndpoint / two subnets of one VPC behind its default group";
    let served = create_endpoint(
        &emulator,
        json!({ "DomainArn": domain_arn, "VpcOptions": options(served_row, &networks) }),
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
    poll_until(case, || async {
        read_endpoint(&emulator, &id).await["Status"] == json!(VPC_ENDPOINT_STATUS_ACTIVE)
    })
    .await;

    for row in ROWS
        .iter()
        .filter(|row| row.refusal.is_some() && !names_unresolved(row))
    {
        let case = format!("UpdateVpcEndpoint / {}", row.case);
        let before = read_endpoint(&emulator, &id).await;
        let answer = update_endpoint(&emulator, &id, &options(row, &networks)).await;
        assert_endpoint_change_refusal(&answer, row, &networks, &networks[0].vpc, &case);
        let after = read_endpoint(&emulator, &id).await;
        assert_eq!(
            after, before,
            "case {case}: a refused change must leave the endpoint standing, got {after:?}"
        );
    }
}
