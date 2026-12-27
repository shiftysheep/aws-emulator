// SPDX-License-Identifier: CC0-1.0

//! What a load balancer's published name resolves to while a ZONAL SHIFT is in effect on it.
//!
//! RULE under test: **while traffic is shifted away from an Availability Zone for a load
//! balancer, the value that load balancer PUBLISHES for clients to resolve stands for the nodes
//! of its remaining zones alone — the shifted zone's node addresses leave the answer — and a
//! shift that is cancelled or has expired puts them back.** "When you start a zonal shift,
//! traffic for the resource is no longer routed to the Availability Zone" (Amazon Application
//! Recovery Controller's `StartZonalShift`), and the answer a client resolves is where that
//! happens: a client resolves the published name and sends to the addresses it is given. The
//! same fact ARC reports as a zero `appliedWeights` entry for the zone is what the answer is
//! narrowed by, so the control plane's report and the data plane's answer cannot disagree.
//!
//! The shifts themselves are ARC's records in ARC's store, which this service cannot read, so
//! this suite records the reading ARC records when it is mounted — the shared register
//! (`service_common::arc_zonal_shifts`) — and moves it the way a start and a cancel move it.
//! Everything else is this service's own: each load balancer is created through
//! `CreateLoadBalancer`, its nodes are read back out of the account's EC2 inventory (the records
//! `DescribeNetworkInterfaces` answers from) and every expectation is computed from those
//! records, so an answer carrying an address no node holds, or the address of a zone that is out
//! of rotation, fails.
//!
//! The rows span what the rule generalises over: which of a load balancer's zones is shifted
//! away (each in turn), the identifier the zone is named by (the account-independent zone ID
//! Amazon EC2 reports for the subnet, and the zone NAME for a subnet EC2 reports no ID for), the
//! SCHEME that decides which address a node answers at (an internal load balancer's private
//! addresses and an internet-facing one's public ones), the FAMILY (`network` and
//! `application`), a shift naming a zone the load balancer has no node in, a shift on another
//! resource entirely, and a load balancer with no shift beside one that has one.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use service_com_amazonaws_ec2_amazonec2::state as ec2;
use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use service_common::arc_zonal_shifts::{ZonalTrafficShiftRegister, ZonalTrafficShifts};
use service_common::published_resource_names::PublishedResourceNameRegister;
use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_loop::{action, call, p};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2_engine, reported};

/// The VPC the load balancers below are placed in, and its range.
const VPC_CIDR: &str = "10.94.0.0/16";

/// One subnet of that VPC: its range and the Availability Zone it is created in. The fourth is a
/// subnet of the ACCOUNT no load balancer below is attached to, so the zone it names is a real
/// zone of the Region the load balancers have no node in.
const SUBNETS: [(&str, &str); 4] = [
    ("10.94.1.0/24", "us-west-2a"),
    ("10.94.2.0/24", "us-west-2b"),
    ("10.94.3.0/24", "us-west-2c"),
    ("10.94.4.0/24", "us-west-2d"),
];

/// The index into [`SUBNETS`] of the subnet this suite takes the Availability Zone ID off after
/// the load balancers are created: a subnet Amazon EC2 reports no zone ID for is one whose zone
/// this service can only name by its NAME, which is the other identifier a zone carries and the
/// one it registers such a zone under (`src/state/zonal_shift_registration.rs`).
const SUBNET_WITHOUT_A_ZONE_ID: usize = 2;

/// One load balancer to create: how it is described, and which of [`SUBNETS`] it is placed in.
struct Row {
    case: &'static str,
    name: &'static str,
    /// `CreateLoadBalancer$Type`, from the model's `LoadBalancerTypeEnum`.
    lb_type: &'static str,
    /// `CreateLoadBalancer$Scheme`, from the model's `LoadBalancerSchemeEnum`.
    scheme: &'static str,
    /// The indices into [`SUBNETS`] it is placed in — one zone each.
    subnets: &'static [usize],
}

const ROWS: &[Row] = &[
    Row {
        case: "an internal network load balancer across two zones",
        name: "shift-nlb-internal",
        lb_type: "network",
        scheme: "internal",
        subnets: &[0, 1],
    },
    Row {
        case: "an internet-facing application load balancer across the same two zones",
        name: "shift-alb-public",
        lb_type: "application",
        scheme: "internet-facing",
        subnets: &[0, 1],
    },
    Row {
        case: "an internal network load balancer whose second zone EC2 reports no zone ID for",
        name: "shift-nlb-by-zone-name",
        lb_type: "network",
        scheme: "internal",
        subnets: &[0, 2],
    },
    // A load balancer in ONE zone: a shift away from that zone has no other zone to move the
    // traffic to, so the answer keeps the zone it has.
    Row {
        case: "an internal network load balancer in a single zone",
        name: "shift-nlb-one-zone",
        lb_type: "network",
        scheme: "internal",
        subnets: &[1],
    },
];

/// The shifts ARC holds, as this suite moves them: the zone traffic is shifted away from for a
/// resource, keyed by that resource's ARN.
///
/// The stand-in for ARC itself, which records exactly this reading over its own store when it is
/// mounted (`service-com-amazonaws-arczonalshift-percdataplane/src/state/shifted_zones.rs`): a
/// start puts a zone in, a cancel takes it out, and this service reads it at the instant a name
/// is resolved.
#[derive(Debug, Default)]
struct ShiftsInEffect(Mutex<BTreeMap<String, String>>);

impl ZonalTrafficShifts for ShiftsInEffect {
    fn zones_shifted_away(&self, resource_arn: &str) -> Vec<String> {
        self.0
            .lock()
            .expect("the shift record is not poisoned")
            .get(resource_arn)
            .cloned()
            .into_iter()
            .collect()
    }
}

impl ShiftsInEffect {
    /// Traffic is now shifted away from `away_from` for `resource_arn`, which is what a start
    /// makes true.
    fn started(&self, resource_arn: &str, away_from: &str) {
        self.0
            .lock()
            .expect("the shift record is not poisoned")
            .insert(resource_arn.to_string(), away_from.to_string());
    }

    /// No shift is in effect for `resource_arn` any longer, which is what a cancel — and an
    /// expiry — makes true.
    fn cancelled(&self, resource_arn: &str) {
        self.0
            .lock()
            .expect("the shift record is not poisoned")
            .remove(resource_arn);
    }
}

/// One created load balancer: its ARN, the name a resolver is asked, and what each of its zones
/// contributes to the answer.
struct Published {
    arn: String,
    /// The host NAME Elastic Load Balancing's form gives it, which is what a RESOLVER is asked.
    published_host: String,
    /// Per zone, in the order the row's subnets are listed: the zone NAME, the identifier ARC
    /// names that zone by, and the addresses of the nodes in it.
    zones: Vec<Zone>,
}

/// One zone of a created load balancer ([`Published::zones`]).
struct Zone {
    /// The Availability Zone's own name, which this store holds for the subnet.
    name: String,
    /// The identifier ARC names the zone by: the account-independent zone ID Amazon EC2 reports
    /// for the subnet, and the zone NAME for a subnet EC2 reports no ID for.
    shift_identifier: String,
    /// The addresses the load balancer's nodes in that zone answer at.
    addresses: Vec<IpAddr>,
}

impl Published {
    /// Every address a node of this load balancer answers at, as its own name resolves to them
    /// with nothing shifted away: IPv4 first, each address once.
    fn all_addresses(&self) -> Vec<IpAddr> {
        self.addresses_without(&[])
    }

    /// The addresses its name resolves to while traffic is shifted away from the zones `shifted`
    /// names, which is every node address it holds outside those zones.
    fn addresses_without(&self, shifted: &[&str]) -> Vec<IpAddr> {
        let mut addresses: Vec<IpAddr> = Vec::new();
        for zone in &self.zones {
            if shifted.iter().any(|away| *away == zone.shift_identifier) {
                continue;
            }
            for address in &zone.addresses {
                if !addresses.contains(address) {
                    addresses.push(*address);
                }
            }
        }
        sorted(addresses)
    }
}

/// `addresses` in the order a resolver answers them, which is the order the register answers
/// with: IPv4 before IPv6, then by the address itself.
fn sorted(mut addresses: Vec<IpAddr>) -> Vec<IpAddr> {
    addresses.sort_by_key(|address| (address.is_ipv6(), address.to_string()));
    addresses
}

/// Create the account's network through Amazon EC2's own API — the VPC and one subnet per entry
/// of [`SUBNETS`] — and answer what EC2 then holds for each subnet: its id, the Availability Zone
/// NAME it sits in and the account-independent zone ID EC2 reports for it.
///
/// Created rather than written into the inventory, so the zone each subnet sits in and the ID
/// EC2 pairs with it are that service's own records: the pairing is EC2's and nothing here
/// derives it.
async fn seed_network(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
) -> Vec<Subnet> {
    let created = ec2_ok(router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc = reported("setup", &created, "vpcId");
    let mut subnets: Vec<Subnet> = Vec::new();
    for (cidr, zone) in SUBNETS {
        let created = ec2_ok(
            router,
            "setup",
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", cidr),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        let subnet_id = reported("setup", &created, "subnetId");
        let state = ec2::service_state(&**engine).expect("the engine holds an EC2 inventory");
        let store = state.lock();
        let held = store
            .subnets
            .get(&subnet_id)
            .unwrap_or_else(|| panic!("EC2 holds the subnet {subnet_id} it created"));
        subnets.push(Subnet {
            id: subnet_id.clone(),
            zone_name: held.availability_zone.clone().unwrap_or_default(),
            zone_id: held.availability_zone_id.clone().unwrap_or_default(),
        });
    }
    for subnet in &subnets {
        assert!(
            !subnet.zone_name.is_empty() && !subnet.zone_id.is_empty(),
            "setup: expected EC2 to report a zone and a zone ID for {}, got {subnet:?}",
            subnet.id
        );
    }
    // An internet-facing load balancer's nodes have public addresses, which takes a VPC with a
    // way out: "the nodes of an Internet-facing load balancer have public IP addresses"
    // (`CreateLoadBalancerInput$Scheme`).
    let created = ec2_ok(router, "setup", "CreateInternetGateway", &[]).await;
    let gateway = reported("setup", &created, "internetGatewayId");
    ec2_ok(
        router,
        "setup",
        "AttachInternetGateway",
        &[p("InternetGatewayId", &gateway), p("VpcId", &vpc)],
    )
    .await;
    subnets
}

/// One subnet of the account, as Amazon EC2 holds it.
#[derive(Debug, Clone)]
struct Subnet {
    id: String,
    /// The Availability Zone's own name (`us-west-2a`).
    zone_name: String,
    /// The account-independent Availability Zone ID EC2 pairs with that name (`usw2-az1`), which
    /// is the identifier ARC names a zone by.
    zone_id: String,
}

/// Take the Availability Zone ID off the subnet [`SUBNET_WITHOUT_A_ZONE_ID`] names, so the zone it
/// puts a load balancer in is one this service can name only by its NAME.
fn forget_the_zone_id(engine: &Arc<engine::InMemoryEngine>, subnet_id: &str) {
    let state = ec2::service_state(&**engine).expect("the engine holds an EC2 inventory");
    let mut store = state.lock();
    let subnet = store
        .subnets
        .get_mut(subnet_id)
        .unwrap_or_else(|| panic!("EC2 holds the subnet {subnet_id}"));
    subnet.availability_zone_id = None;
}

/// The addresses the load balancer described by `description` answers at in `subnet_id`, read off
/// the account's own EC2 inventory — the records `DescribeNetworkInterfaces` answers with.
fn node_addresses(
    engine: &Arc<engine::InMemoryEngine>,
    description: &str,
    subnet_id: &str,
    public_nodes: bool,
) -> Vec<IpAddr> {
    let state = ec2::service_state(&**engine).expect("the shared engine holds an EC2 inventory");
    let store = state.lock();
    let mut addresses: Vec<IpAddr> = Vec::new();
    for interface in store.network_interfaces.values() {
        if interface.subnet_id.as_deref() != Some(subnet_id)
            || interface.description.as_deref() != Some(description)
            || interface.requester_id.as_deref() != Some(elb::service_interfaces::SERVICE_REQUESTER)
        {
            continue;
        }
        let held = match public_nodes {
            true => interface
                .association
                .as_ref()
                .and_then(|association| association.public_ip.clone()),
            false => interface.private_ip_address.clone(),
        };
        for address in held
            .into_iter()
            .filter_map(|held| held.parse::<IpAddr>().ok())
        {
            if !addresses.contains(&address) {
                addresses.push(address);
            }
        }
    }
    sorted(addresses)
}

/// Create the load balancer `row` names and answer what it published, with the addresses of its
/// nodes per zone read back out of the EC2 inventory.
async fn create(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    subnets: &[Subnet],
    row: &Row,
) -> Published {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    form.push(p("Scheme", row.scheme));
    for (index, subnet) in row.subnets.iter().enumerate() {
        form.push(p(
            &format!("Subnets.member.{}", index + 1),
            &subnets[*subnet].id,
        ));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected CreateLoadBalancer to be served, got {} body {}",
        row.case, reply.status, reply.body
    );
    let arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {:?}: no LoadBalancerArn in {}", row.case, reply.body));
    let dns_name = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {:?}: no DNSName in {}", row.case, reply.body));
    // How the inventory describes an interface of THIS load balancer, so a row reads back its own
    // nodes and never another row's.
    let description = format!(
        "ELB {}/{}/{}",
        match row.lb_type {
            "network" => "net",
            "gateway" => "gwy",
            _other => "app",
        },
        row.name,
        arn.rsplit('/')
            .next()
            .expect("the ARN carries the load balancer's id"),
    );
    let public_nodes = row.scheme == "internet-facing";
    let zones: Vec<Zone> = row
        .subnets
        .iter()
        .map(|index| {
            let subnet = &subnets[*index];
            Zone {
                name: subnet.zone_name.clone(),
                // The identifier ARC names the zone by, which is the one this service registers
                // the resource's zones under: EC2's zone ID, or the zone name for the subnet EC2
                // reports no ID for.
                shift_identifier: match *index == SUBNET_WITHOUT_A_ZONE_ID {
                    true => subnet.zone_name.clone(),
                    false => subnet.zone_id.clone(),
                },
                addresses: node_addresses(engine, &description, &subnet.id, public_nodes),
            }
        })
        .collect();
    for zone in &zones {
        assert!(
            !zone.addresses.is_empty(),
            "case {:?}: expected the inventory to hold a node of {dns_name} in {}",
            row.case,
            zone.name
        );
    }
    Published {
        arn,
        published_host: crate::load_balancer_dns_name_form::published_host(engine, &dns_name),
        zones,
    }
}

/// RULE: while traffic is shifted away from one of a load balancer's zones, the value it
/// publishes resolves to the node addresses of its remaining zones alone; a cancel restores them;
/// a shift naming a zone it has no node in, or naming another resource, takes nothing out; a load
/// balancer with no other zone to move the traffic to keeps answering with the zone it has; and a
/// zonal name, which names ONE zone deliberately, keeps answering with that zone's own node.
#[tokio::test]
async fn an_active_shift_takes_the_shifted_zone_s_addresses_out_of_the_published_answer() {
    let (router, engine) = emulator_with_ec2_engine();
    let subnets = seed_network(&router, &engine).await;
    let register =
        PublishedResourceNameRegister::of(&*engine).expect("the engine vends the register");
    let shifts: Arc<ShiftsInEffect> = Arc::new(ShiftsInEffect::default());
    ZonalTrafficShiftRegister::of(&*engine)
        .expect("the engine vends the register")
        .recording("arc-zonal-shift", Arc::clone(&shifts) as Arc<_>);

    // Every row is created first, so each assertion below holds with several load balancers in
    // the store: a shift on one of them may not move another's answer.
    let mut published: Vec<Published> = Vec::new();
    for row in ROWS {
        published.push(create(&router, &engine, &subnets, row).await);
    }
    // One subnet is left without the Availability Zone ID EC2 reports for it, so the zone it puts
    // a load balancer in is one only its NAME identifies.
    forget_the_zone_id(&engine, &subnets[SUBNET_WITHOUT_A_ZONE_ID].id);

    for (index, row) in ROWS.iter().enumerate() {
        let subject = &published[index];
        let name = subject.published_host.as_str();
        let everything = subject.all_addresses();
        // Nothing is shifted away yet, which is where every load balancer starts.
        let answered = register.addresses_of(name);
        assert_eq!(
            answered, everything,
            "case {:?} (no shift in effect): expected {name} to resolve to {everything:?}, got \
             {answered:?}",
            row.case
        );

        for shifted in &subject.zones {
            shifts.started(&subject.arn, &shifted.shift_identifier);
            let remaining = subject.addresses_without(&[shifted.shift_identifier.as_str()]);
            // A shift moves traffic to the zones that are LEFT — "traffic for the resource is
            // instead moved to other Availability Zones in the Amazon Web Services Region"
            // (`StartZonalShiftRequest$awayFrom`) — so a load balancer with no other zone to move
            // it to keeps answering with the zone it has.
            let expected = match remaining.is_empty() {
                true => everything.clone(),
                false => remaining.clone(),
            };
            let answered = register.addresses_of(name);
            assert_eq!(
                answered, expected,
                "case {:?} (traffic shifted away from {}): expected {name} to resolve to \
                 {expected:?}, got {answered:?}",
                row.case, shifted.shift_identifier
            );
            // What left the answer is exactly that zone's own nodes, which the inventory holds
            // for this load balancer: nothing was invented for the narrowed answer.
            for address in &shifted.addresses {
                assert!(
                    everything.contains(address) && !expected.contains(address)
                        || remaining.is_empty(),
                    "case {:?}: expected {address} to be a node address of {name} that the shift \
                     away from {} takes out, got {expected:?}",
                    row.case,
                    shifted.shift_identifier
                );
            }
            // The zonal name names the nodes of ONE zone, which is how a client addresses that
            // zone deliberately: a shift leaves it exactly as the placement makes it.
            let zonal = format!("{}.{name}", shifted.name);
            let answered = register.addresses_of(&zonal);
            assert_eq!(
                answered,
                sorted(shifted.addresses.clone()),
                "case {:?}: expected the zonal name {zonal} to resolve to that zone's own node, \
                 got {answered:?}",
                row.case
            );
            // Every OTHER load balancer still answers with everything it has: a shift is in
            // effect on the resource it names and on no other.
            for (other_index, other) in published.iter().enumerate() {
                if other_index == index {
                    continue;
                }
                let answered = register.addresses_of(&other.published_host);
                let held = other.all_addresses();
                assert_eq!(
                    answered, held,
                    "case {:?} (a shift on another load balancer): expected {} to resolve to \
                     {held:?}, got {answered:?}",
                    ROWS[other_index].case, other.published_host
                );
            }
            shifts.cancelled(&subject.arn);
            let answered = register.addresses_of(name);
            assert_eq!(
                answered, everything,
                "case {:?} (the shift away from {} cancelled): expected {name} to resolve to \
                 {everything:?}, got {answered:?}",
                row.case, shifted.shift_identifier
            );
        }

        // A shift naming a zone of the Region this load balancer has no node in takes nothing
        // out, and neither does one naming another resource entirely.
        let unattached = subnets[3].zone_id.as_str();
        let elsewhere = "arn:aws:elasticloadbalancing:us-west-2:000000000000:loadbalancer/net/\
                         elsewhere/0123456789abcdef"
            .to_string();
        for (case, resource_arn, away_from) in [
            (
                "a zone the load balancer has no node in",
                &subject.arn,
                unattached,
            ),
            (
                "a shift on another resource",
                &elsewhere,
                subject.zones[0].shift_identifier.as_str(),
            ),
        ] {
            shifts.started(resource_arn, away_from);
            let answered = register.addresses_of(name);
            assert_eq!(
                answered, everything,
                "case {:?} ({case}): expected {name} to resolve to {everything:?}, got \
                 {answered:?}",
                row.case
            );
            shifts.cancelled(resource_arn);
        }
    }
}
