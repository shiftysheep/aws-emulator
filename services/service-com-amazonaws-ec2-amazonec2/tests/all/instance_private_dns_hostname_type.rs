// SPDX-License-Identifier: CC0-1.0

//! The AMAZON-PROVIDED PRIVATE DNS NAME of an instance, and the hostname type it is derived from,
//! driven end to end over the wire the service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md "Wire
//! protocol") and asked of the register every component that carries an in-VPC DNS query reads a
//! resource name out of (`service_common::vpc_resource_names`).
//!
//! RULE: an instance's private DNS name is derived from the hostname type IN FORCE for it — the
//! type its own launch chose (`RunInstancesRequest$PrivateDnsNameOptions$HostnameType`), else the
//! on-launch type of the subnet it runs in (`Subnet$PrivateDnsNameOptionsOnLaunch$HostnameType`),
//! else `ip-name` — as `ip-<dash-separated private IPv4>` under the Region's private DNS domain
//! for `ip-name` and as the INSTANCE ID under that domain for `resource-name`; and "the
//! Amazon-provided DNS server resolves Amazon-provided private DNS hostnames"
//! (`Instance$PrivateDnsName`), so the VPC's own DNS answers whichever name the instance has with
//! that instance's private IPv4 address. A type settled on a STOPPED instance
//! (`ModifyPrivateDnsNameOptions`) re-derives the name with it, and a terminated instance, holding
//! no address any more, has no name at all.
//!
//! The rows differ along what the rule generalises over: which of the two catalogue members the
//! launch asked for, which one the subnet asks for on launch, and which of the two states the
//! precedence (the launch's own choice over the subnet's) — not along the recorded instance of it.

use std::time::Duration;

use service_common::vpc_resource_names::{InVpcNameAnswer, VpcResourceNameRegister};
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, indexed};
use super::wire::{child, child_text, document, param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The image id every launch names: `RunInstances` only has to accept it, and which image an
/// instance ran from has no bearing on the name of its private address.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// The two members of the modelled `HostnameType` enum
/// (smithy_query(query="shape",shape="HostnameType") — `ip-name | resource-name`).
const IP_NAME: &str = "ip-name";
const RESOURCE_NAME: &str = "resource-name";

/// How long a poll for a clock-owed state keeps looking.
///
/// Generous on purpose: nothing here is a timing assertion, so the deadline exists only so a state
/// that never arrives FAILS instead of hanging the suite.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long each turn of that poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = super::ec2_query::call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The private DNS domain of the Region this suite signs for.
///
/// AWS uses `<region>.compute.internal` outside `us-east-1` (Amazon VPC User Guide, "DHCP option
/// sets"). Written out here rather than read off the crate, so the suite pins the names and not
/// the code that builds them.
fn private_dns_domain() -> String {
    format!("{REGION}.compute.internal")
}

/// The `ip-name` hostname of the address `private_ip`: `ip-<dash-separated address>` under the
/// Region's private DNS domain (Amazon EC2 User Guide, "Amazon EC2 instance hostname types").
fn ip_name_hostname(private_ip: &str) -> String {
    format!(
        "ip-{host}.{domain}",
        host = private_ip.replace('.', "-"),
        domain = private_dns_domain()
    )
}

/// The `resource-name` hostname of the instance `instance_id`: the instance's own ID under that
/// same domain (the same reference).
fn resource_name_hostname(instance_id: &str) -> String {
    format!("{instance_id}.{domain}", domain = private_dns_domain())
}

/// What one described instance reports about its own name: read off the instance's OWN element
/// rather than off the body, because its network interfaces report a `privateDnsName` of their
/// own.
struct Reported {
    state: String,
    private_ip: String,
    private_dns_name: String,
    hostname_type: String,
}

/// Describe `instance_id` and read those four facts off its own report.
async fn described(case: &str, router: &MultiServiceRouter, instance_id: &str) -> Reported {
    let body = ok(
        case,
        router,
        "DescribeInstances",
        &indexed("InstanceId", &[instance_id]),
    )
    .await;
    let parsed = document(case, &body);
    let instance = parsed
        .descendants()
        .find(|node| {
            node.is_element()
                && node.tag_name().name() == "item"
                && child_text(*node, "instanceId").as_deref() == Some(instance_id)
        })
        .unwrap_or_else(|| panic!("case {case:?}: no instance {instance_id} in {body}"));
    let options = child(instance, "privateDnsNameOptions")
        .unwrap_or_else(|| panic!("case {case:?}: the instance reports no hostname options: {body}"));
    Reported {
        state: child(instance, "instanceState")
            .and_then(|state| child_text(state, "name"))
            .unwrap_or_default(),
        private_ip: child_text(instance, "privateIpAddress").unwrap_or_default(),
        private_dns_name: child_text(instance, "privateDnsName").unwrap_or_default(),
        hostname_type: child_text(options, "hostnameType").unwrap_or_default(),
    }
}

/// Poll `instance_id` until it reports `wanted`, and answer that report.
async fn settled(
    case: &str,
    router: &MultiServiceRouter,
    instance_id: &str,
    wanted: &str,
) -> Reported {
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = described(case, router, instance_id).await;
        if reported.state == wanted {
            return reported;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: {instance_id} never reached {wanted:?}, last read {:?}",
            reported.state
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A VPC that resolves Amazon-provided private hostnames, and one subnet in it.
struct Network {
    vpc_id: String,
    subnet_id: String,
}

/// Build that network through the API, with the subnet's on-launch hostname type set to
/// `on_launch` when the row asks for one.
///
/// "The Amazon-provided DNS server resolves Amazon-provided private DNS hostnames if you've
/// enabled DNS resolution and DNS hostnames in your VPC" (`Instance$PrivateDnsName`), and a VPC
/// you create has hostnames off — so the network turns them on and leaves the rows free to be
/// about the hostname type. `octet` keeps each row's addresses to itself.
async fn network(
    case: &str,
    router: &MultiServiceRouter,
    octet: u8,
    on_launch: Option<&str>,
) -> Network {
    let body = ok(
        case,
        router,
        "CreateVpc",
        &[param("CidrBlock", &format!("10.{octet}.0.0/16"))],
    )
    .await;
    let vpc_id = member(case, &body, "vpcId");
    ok(
        case,
        router,
        "ModifyVpcAttribute",
        &[
            param("VpcId", &vpc_id),
            param("EnableDnsHostnames.Value", "true"),
        ],
    )
    .await;
    let body = ok(
        case,
        router,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", &format!("10.{octet}.1.0/24")),
            param("AvailabilityZone", &format!("{REGION}a")),
        ],
    )
    .await;
    let subnet_id = member(case, &body, "subnetId");
    if let Some(on_launch) = on_launch {
        ok(
            case,
            router,
            "ModifySubnetAttribute",
            &[
                param("SubnetId", &subnet_id),
                param("PrivateDnsHostnameTypeOnLaunch", on_launch),
            ],
        )
        .await;
    }
    Network { vpc_id, subnet_id }
}

/// Launch one instance in `built`, asking for the hostname type `hostname_type` when the row names
/// one, and answer its id.
async fn launch(
    case: &str,
    router: &MultiServiceRouter,
    built: &Network,
    hostname_type: Option<&str>,
) -> String {
    let mut params = vec![
        param("ImageId", IMAGE_ID),
        param("MinCount", "1"),
        param("MaxCount", "1"),
        param("SubnetId", &built.subnet_id),
    ];
    if let Some(hostname_type) = hostname_type {
        params.push(param("PrivateDnsNameOptions.HostnameType", hostname_type));
    }
    let body = ok(case, router, "RunInstances", &params).await;
    member(case, &body, "instanceId")
}

/// The addresses the register answers for `name` asked inside `vpc_id`, as strings, and an EMPTY
/// vector for a name it answers nothing for — the reading every component that carries an in-VPC
/// DNS query takes.
fn resolved(register: &VpcResourceNameRegister, vpc_id: &str, name: &str) -> Vec<String> {
    match register.answer(vpc_id, name) {
        Some(InVpcNameAnswer::Addresses(addresses)) => {
            addresses.iter().map(ToString::to_string).collect()
        }
        _ => Vec::new(),
    }
}

/// Which form the name takes for one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// `ip-<dash-separated address>` under the Region's domain.
    IpName,
    /// The instance's own id under that domain.
    ResourceName,
}

/// One row: what the launch asked for, what the subnet asks for on launch, and the form the name
/// then takes with the type the instance reports.
struct Row {
    case: &'static str,
    launched_with: Option<&'static str>,
    subnet_on_launch: Option<&'static str>,
    form: Form,
    reported_type: &'static str,
}

/// The rows: each member of the catalogue asked for by the launch, each asked for by the subnet
/// with the launch naming none, the documented default where neither names one, and the
/// precedence where the two disagree — both ways round.
const ROWS: &[Row] = &[
    Row {
        case: "a launch that asked for the address-based type",
        launched_with: Some(IP_NAME),
        subnet_on_launch: None,
        form: Form::IpName,
        reported_type: IP_NAME,
    },
    Row {
        case: "a launch that asked for the resource-based type",
        launched_with: Some(RESOURCE_NAME),
        subnet_on_launch: None,
        form: Form::ResourceName,
        reported_type: RESOURCE_NAME,
    },
    Row {
        case: "a launch that named none, in a subnet that assigns resource names",
        launched_with: None,
        subnet_on_launch: Some(RESOURCE_NAME),
        form: Form::ResourceName,
        reported_type: RESOURCE_NAME,
    },
    Row {
        case: "a launch that named none, in a subnet that assigns address names",
        launched_with: None,
        subnet_on_launch: Some(IP_NAME),
        form: Form::IpName,
        reported_type: IP_NAME,
    },
    Row {
        case: "a launch that named none, in a subnet that asks for neither",
        launched_with: None,
        subnet_on_launch: None,
        form: Form::IpName,
        reported_type: IP_NAME,
    },
    Row {
        case: "a launch whose own type overrides the subnet's",
        launched_with: Some(RESOURCE_NAME),
        subnet_on_launch: Some(IP_NAME),
        form: Form::ResourceName,
        reported_type: RESOURCE_NAME,
    },
    Row {
        case: "a launch whose own address-based type overrides the subnet's",
        launched_with: Some(IP_NAME),
        subnet_on_launch: Some(RESOURCE_NAME),
        form: Form::IpName,
        reported_type: IP_NAME,
    },
];

/// The name `form` gives the instance `instance_id` holding `private_ip`.
fn expected_name(form: Form, instance_id: &str, private_ip: &str) -> String {
    match form {
        Form::IpName => ip_name_hostname(private_ip),
        Form::ResourceName => resource_name_hostname(instance_id),
    }
}

/// RULE: the private DNS name an instance is given is derived from the hostname type in force for
/// it, and the VPC's own DNS answers that name with the instance's private address.
#[tokio::test]
async fn an_instances_private_dns_name_follows_the_hostname_type_in_force() {
    let (router, engine) = super::ec2_query::emulator();
    let register = VpcResourceNameRegister::of(&*engine)
        .expect("the mounted service records what answers the names of its resources");

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let built = network(
            case,
            &router,
            160 + u8::try_from(index).unwrap_or_default(),
            row.subnet_on_launch,
        )
        .await;
        let instance_id = launch(case, &router, &built, row.launched_with).await;
        let reported = described(case, &router, &instance_id).await;
        let expected = expected_name(row.form, &instance_id, &reported.private_ip);
        assert_eq!(
            reported.private_dns_name, expected,
            "case {case:?}: expected the {:?} private DNS name {expected:?} for {instance_id} at \
             {}, got {:?}",
            row.form, reported.private_ip, reported.private_dns_name
        );
        // The type the instance reports is the type that name was derived from, so a client
        // reading the options and a client reading the name see one hostname type.
        assert_eq!(
            reported.hostname_type, row.reported_type,
            "case {case:?}: expected the hostname type {:?} in the reported options, got {:?}",
            row.reported_type, reported.hostname_type
        );
        // …and the VPC's own DNS answers that very name with the instance's address, in each
        // spelling a resolver may hand it on in.
        for spelling in [
            reported.private_dns_name.clone(),
            format!("{}.", reported.private_dns_name),
            reported.private_dns_name.to_ascii_uppercase(),
        ] {
            assert_eq!(
                resolved(&register, &built.vpc_id, &spelling),
                vec![reported.private_ip.clone()],
                "case {case:?}: expected {spelling:?} to resolve to {} inside {}",
                reported.private_ip,
                built.vpc_id
            );
        }
        // A name of the OTHER instance of no VPC resolves to nothing: the name belongs to the
        // instance that holds it, not to the Region's domain.
        let another = resource_name_hostname("i-0000000000000dead");
        assert!(
            resolved(&register, &built.vpc_id, &another).is_empty(),
            "case {case:?}: expected {another:?}, which names no instance, to resolve to nothing"
        );
    }
}

/// RULE: a hostname type settled on a STOPPED instance re-derives the name that instance answers
/// to — the private DNS name being derived from the type in force for it.
#[tokio::test]
async fn settling_a_new_hostname_type_on_a_stopped_instance_renames_it() {
    let case = "the hostname type settled while the instance is stopped";
    let (router, engine) = super::ec2_query::emulator();
    let register = VpcResourceNameRegister::of(&*engine)
        .expect("the mounted service records what answers the names of its resources");
    let built = network(case, &router, 170, None).await;
    let instance_id = launch(case, &router, &built, Some(IP_NAME)).await;
    let launched = described(case, &router, &instance_id).await;
    let address_name = ip_name_hostname(&launched.private_ip);
    assert_eq!(
        launched.private_dns_name, address_name,
        "case {case:?}: expected the launch's own address-based name {address_name:?}, got {:?}",
        launched.private_dns_name
    );

    // "Cannot modify hostname-type for running instances": the type is settled while the instance
    // is not running, so the instance is stopped first.
    ok(
        case,
        &router,
        "StopInstances",
        &indexed("InstanceId", &[instance_id.as_str()]),
    )
    .await;
    let stopped = settled(case, &router, &instance_id, "stopped").await;
    ok(
        case,
        &router,
        "ModifyPrivateDnsNameOptions",
        &[
            param("InstanceId", &instance_id),
            param("PrivateDnsHostnameType", RESOURCE_NAME),
        ],
    )
    .await;

    let renamed = described(case, &router, &instance_id).await;
    let resource_name = resource_name_hostname(&instance_id);
    assert_eq!(
        renamed.private_dns_name, resource_name,
        "case {case:?}: expected the settled type's name {resource_name:?}, got {:?}",
        renamed.private_dns_name
    );
    assert_eq!(
        renamed.hostname_type, RESOURCE_NAME,
        "case {case:?}: expected the reported options to carry the settled type, got {:?}",
        renamed.hostname_type
    );
    assert_eq!(
        renamed.private_ip, stopped.private_ip,
        "case {case:?}: the instance keeps the address it held, got {:?}",
        renamed.private_ip
    );
    // The VPC's DNS answers the name the instance has NOW, and no longer the one it had.
    assert_eq!(
        resolved(&register, &built.vpc_id, &resource_name),
        vec![renamed.private_ip.clone()],
        "case {case:?}: expected the settled name to resolve to {}",
        renamed.private_ip
    );
    assert!(
        resolved(&register, &built.vpc_id, &address_name).is_empty(),
        "case {case:?}: expected the name the instance no longer has to resolve to nothing"
    );
}

/// RULE: a terminated instance holds no address any more, so it has no private DNS name and the
/// VPC's DNS answers nothing for the one it had.
#[tokio::test]
async fn a_terminated_instance_answers_no_private_name() {
    let case = "a terminated instance";
    let (router, engine) = super::ec2_query::emulator();
    let register = VpcResourceNameRegister::of(&*engine)
        .expect("the mounted service records what answers the names of its resources");
    let built = network(case, &router, 171, Some(RESOURCE_NAME)).await;
    let instance_id = launch(case, &router, &built, None).await;
    let launched = described(case, &router, &instance_id).await;
    let name = resource_name_hostname(&instance_id);
    assert_eq!(
        launched.private_dns_name, name,
        "case {case:?}: expected the subnet's resource-based name {name:?}, got {:?}",
        launched.private_dns_name
    );
    assert_eq!(
        resolved(&register, &built.vpc_id, &name),
        vec![launched.private_ip.clone()],
        "case {case:?}: expected the name to resolve while the instance holds its address"
    );

    ok(
        case,
        &router,
        "TerminateInstances",
        &indexed("InstanceId", &[instance_id.as_str()]),
    )
    .await;
    let terminated = settled(case, &router, &instance_id, "terminated").await;
    assert_eq!(
        terminated.private_dns_name, "",
        "case {case:?}: expected a terminated instance to report the empty name, got {:?}",
        terminated.private_dns_name
    );
    assert!(
        resolved(&register, &built.vpc_id, &name).is_empty(),
        "case {case:?}: expected {name:?} to resolve to nothing once the instance is terminated"
    );
}
