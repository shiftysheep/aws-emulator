// SPDX-License-Identifier: CC0-1.0

//! WHICH services a managed node's guest reaches, with Systems Manager, Amazon EC2, IAM, AWS STS
//! and Amazon S3 on one engine ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: a call a program of the guest makes travels over the MACHINE's own network, so
//! it reaches a service's endpoint only where that network carries it — a VPC endpoint for that
//! service ("gateway endpoints … you can use them to connect to Amazon S3 and DynamoDB", Amazon VPC
//! User Guide), or a route of the subnet's own route table to a next hop that carries traffic out
//! of the VPC (an internet gateway, or a NAT device for a private subnet). A machine whose network
//! has neither reaches that endpoint NOT AT ALL: nothing carries the connection's packets, so the
//! attempt ends at its own deadline and the CLI reports the endpoint it timed out connecting to,
//! with the status it gives a command it could not carry out — and no call is made, so nothing the
//! command would have written lands.
//!
//! Why a client cares: the only way to see that a private network really is private is to make the
//! call from INSIDE it. A guest whose calls are served whatever the network carries reports the
//! same success for a machine wired to reach a service and for one wired not to, so neither an
//! endpoint nor a missing route is observable at all — and a client cannot tell "blocked by
//! routing" from "the service refused me", which are different failures with different fixes.
//!
//! The rows differ along what the rule generalises over: the PATH the machine's network holds (a
//! gateway endpoint for the service, no path at all, the endpoint restored, a route to an internet
//! gateway) and the SERVICE the command addresses (the object store and Systems Manager's own
//! parameter store, which a node reaches over the same network).

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    elements, launched_long_enough_ago, Emulator, AL2023_NAME_PATTERN, REGION,
    SSM_CORE_POLICY_ARN,
};
use super::guest_instance_profile_identity::{online, settled_invocation};

/// What the CLI writes in FRONT of a diagnostic of its own, written out here rather than read off
/// the implementation so a wrong prefix there cannot make this suite pass.
const DIAGNOSTIC_PREFIX: &str = "aws: [ERROR]: ";

/// What the CLI reports for an endpoint nothing carried its connection to ("Connect timeout on
/// endpoint URL", the AWS CLI's own account of a connection that was never made), written out for
/// the same reason.
const CONNECT_TIMEOUT: &str = "Connect timeout on endpoint URL:";

/// The status the CLI exits with when it could not carry the command out at all ("255 -- General
/// error", AWS CLI return codes).
const COMMAND_ERROR: i64 = 255;

/// The status it exits with when the command was carried out ("0 -- Command was successful").
const COMMAND_SUCCEEDED: i64 = 0;

/// How long a case looks for a VPC endpoint to be serving, far longer than the span the clock owes
/// that move after.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look-again cycle pauses.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// The endpoint service name a gateway endpoint for the object store is created for, as such a
/// name is spelled (`com.amazonaws.<region>.<service>`).
fn s3_endpoint_service() -> String {
    format!("com.amazonaws.{REGION}.s3")
}

/// One private network: the VPC, the subnet an instance is launched into, and the route table that
/// subnet routes through.
struct Network {
    vpc: String,
    subnet: String,
    route_table: String,
}

/// Create a VPC with one subnet and a route table of its own, associated with that subnet — a
/// PRIVATE network: the table holds nothing but the local route every table comes with.
async fn private_network(emulator: &Emulator, case: &str, cidr: &str, subnet_cidr: &str) -> Network {
    let body = emulator
        .ec2(case, "CreateVpc", &[("CidrBlock", cidr)])
        .await;
    let vpc = Emulator::answered(&body, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must mint a VPC: {body}"));
    let body = emulator
        .ec2(
            case,
            "CreateSubnet",
            &[("VpcId", vpc.as_str()), ("CidrBlock", subnet_cidr)],
        )
        .await;
    let subnet = Emulator::answered(&body, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet must mint a subnet: {body}"));
    let body = emulator
        .ec2(case, "CreateRouteTable", &[("VpcId", vpc.as_str())])
        .await;
    let route_table = Emulator::answered(&body, "routeTableId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRouteTable must mint a table: {body}"));
    emulator
        .ec2(
            case,
            "AssociateRouteTable",
            &[
                ("RouteTableId", route_table.as_str()),
                ("SubnetId", subnet.as_str()),
            ],
        )
        .await;
    Network {
        vpc,
        subnet,
        route_table,
    }
}

/// Create the S3 GATEWAY endpoint of `network` and look again until it is serving, answering its
/// id: an endpoint that is still being provisioned serves nothing.
async fn gateway_endpoint(emulator: &Emulator, case: &str, network: &Network) -> String {
    let body = emulator
        .ec2(
            case,
            "CreateVpcEndpoint",
            &[
                ("VpcId", network.vpc.as_str()),
                ("ServiceName", s3_endpoint_service().as_str()),
                ("VpcEndpointType", "Gateway"),
                ("RouteTableId.1", network.route_table.as_str()),
            ],
        )
        .await;
    let endpoint = Emulator::answered(&body, "vpcEndpointId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpcEndpoint must mint an endpoint: {body}"));
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = emulator
            .ec2(
                case,
                "DescribeVpcEndpoints",
                &[("VpcEndpointId.1", endpoint.as_str())],
            )
            .await;
        if elements(&body, "state").iter().any(|state| state == "available") {
            return endpoint;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the endpoint to be serving, got {body}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Create the bucket the cases write to.
async fn bucket(emulator: &Emulator, case: &str, name: &str) {
    let location = format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = emulator
        .s3("PUT", &format!("/{name}"), &location, "application/xml")
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: CreateBucket must be served, got {status}: {body}"
    );
}

/// Create a role carrying the node policy and a statement that allows every call these cases make,
/// an instance profile holding it, and answer the profile's name: what the ROLE allows is never
/// what these cases are about, so it allows everything and the network decides alone.
pub(crate) async fn profile_allowing_everything(
    emulator: &Emulator,
    case: &str,
    name: &str,
) -> String {
    let trust = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;
    let allow = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#;
    emulator
        .iam(
            case,
            "CreateRole",
            &[("RoleName", name), ("AssumeRolePolicyDocument", trust)],
        )
        .await;
    emulator
        .iam(
            case,
            "AttachRolePolicy",
            &[("RoleName", name), ("PolicyArn", SSM_CORE_POLICY_ARN)],
        )
        .await;
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "allow-everything"),
                ("PolicyDocument", allow),
            ],
        )
        .await;
    emulator
        .iam(case, "CreateInstanceProfile", &[("InstanceProfileName", name)])
        .await;
    emulator
        .iam(
            case,
            "AddRoleToInstanceProfile",
            &[("InstanceProfileName", name), ("RoleName", name)],
        )
        .await;
    name.to_string()
}

/// Launch one instance INTO `subnet`, running as `profile`, and bring it up as a managed node.
async fn node_in(emulator: &Emulator, case: &str, subnet: &str, profile: &str) -> String {
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let body = emulator
        .ec2(
            case,
            "RunInstances",
            &[
                ("ImageId", image.as_str()),
                ("InstanceType", "t3.micro"),
                ("MinCount", "1"),
                ("MaxCount", "1"),
                ("SubnetId", subnet),
                ("IamInstanceProfile.Name", profile),
            ],
        )
        .await;
    let instance = elements(&body, "instanceId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must mint an instance: {body}"));
    emulator.launched_ago(&instance, launched_long_enough_ago());
    online(emulator, case, &instance).await;
    instance
}

/// What one `aws` command of the guest answered: the status it exited with and the whole of what it
/// wrote on standard error.
async fn ran(emulator: &Emulator, case: &str, instance: &str, command: &str) -> (i64, String) {
    let invocation: Value =
        settled_invocation(emulator, case, instance, &[command.to_string()]).await;
    let status = invocation["ResponseCode"].as_i64().unwrap_or_default();
    let said = invocation["StandardErrorContent"]
        .as_str()
        .unwrap_or_default()
        .trim_end()
        .to_string();
    (status, said)
}

/// Assert that the command `command` of `instance`'s guest was CARRIED OUT.
async fn carried_out(emulator: &Emulator, case: &str, instance: &str, command: &str) {
    let (status, said) = ran(emulator, case, instance, command).await;
    assert_eq!(
        (status, said.as_str()),
        (COMMAND_SUCCEEDED, ""),
        "case {case:?}: expected the network to carry {command:?}, got status {status} and \
         {said:?}"
    );
}

/// Assert that the command `command` of `instance`'s guest reached NOTHING: the CLI timed out
/// connecting to the endpoint and exited with its general-error status.
async fn timed_out(emulator: &Emulator, case: &str, instance: &str, command: &str) {
    let (status, said) = ran(emulator, case, instance, command).await;
    assert_eq!(
        status, COMMAND_ERROR,
        "case {case:?}: expected the status the CLI gives a command it could not carry out, got \
         {status} and {said:?}"
    );
    let expected = format!("{DIAGNOSTIC_PREFIX}{CONNECT_TIMEOUT}");
    assert!(
        said.starts_with(&expected),
        "case {case:?}: expected a line starting {expected:?}, got {said:?}"
    );
}

/// RULE: a private machine reaches the object store only through its VPC's gateway endpoint — the
/// write is carried while that endpoint serves its subnet, reaches nothing once it is gone, and is
/// carried again once another one serves it.
#[tokio::test]
async fn a_private_machine_reaches_the_object_store_only_through_its_gateway_endpoint() {
    let case = "a machine in a subnet whose table holds no route out of the VPC";
    let name = "guest-network-carries-objects";
    let emulator = Emulator::new();
    bucket(&emulator, case, name).await;
    let network = private_network(&emulator, case, "10.10.0.0/16", "10.10.1.0/24").await;
    let endpoint = gateway_endpoint(&emulator, case, &network).await;
    let profile = profile_allowing_everything(&emulator, case, "guest-network-objects").await;
    let instance = node_in(&emulator, case, &network.subnet, &profile).await;

    // (what the path is, the key the write names, whether the network carries the call)
    let served = format!("aws s3api put-object --bucket {name} --key served");
    carried_out(&emulator, "a gateway endpoint for the service", &instance, &served).await;

    // The ONE change: the endpoint that carried it is gone, so the subnet's table holds nothing
    // but its local route again.
    emulator
        .ec2(
            case,
            "DeleteVpcEndpoints",
            &[("VpcEndpointId.1", endpoint.as_str())],
        )
        .await;
    let withheld = format!("aws s3api put-object --bucket {name} --key withheld");
    timed_out(&emulator, "no path to the service at all", &instance, &withheld).await;
    // Nothing the call would have written landed: the store holds no object at that key.
    let (status, length, _) = emulator.s3_head(&format!("/{name}/withheld")).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected no object at the key the withheld write named, got {status} \
         (content length {length:?})"
    );

    // ... and once another endpoint serves that subnet, the same command is carried again.
    gateway_endpoint(&emulator, case, &network).await;
    let restored = format!("aws s3api put-object --bucket {name} --key restored");
    carried_out(&emulator, "the endpoint restored", &instance, &restored).await;
    for (why, key) in [("the first write", "served"), ("the restored write", "restored")] {
        let (status, _, _) = emulator.s3_head(&format!("/{name}/{key}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the object {why} made, got {status}"
        );
    }
}

/// RULE, over the other PATH and another SERVICE: a machine whose subnet routes to an internet
/// gateway reaches every service's endpoint with no VPC endpoint at all, and one whose subnet
/// routes nowhere reaches none of them — the parameter store included, which a node reaches over
/// the same network.
#[tokio::test]
async fn a_machines_route_out_of_its_vpc_decides_every_service_it_reaches() {
    let case = "a machine in a subnet whose table routes to an internet gateway";
    let name = "guest-network-carries-parameters";
    let emulator = Emulator::new();
    bucket(&emulator, case, name).await;
    let (status, answered) = emulator
        .ssm(
            REGION,
            "PutParameter",
            &json!({"Name": "/fleet/mode", "Type": "String", "Value": "on"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutParameter must be served, got {status}: {answered}"
    );
    let profile = profile_allowing_everything(&emulator, case, "guest-network-parameters").await;

    // The machine with NO path out of its VPC: neither service's endpoint is reached.
    let private = private_network(&emulator, case, "10.20.0.0/16", "10.20.1.0/24").await;
    let shut_in = node_in(&emulator, "no route out of the VPC", &private.subnet, &profile).await;
    let reads = "aws ssm get-parameter --name /fleet/mode --query Parameter.Value --output text";
    timed_out(&emulator, "a parameter read with no route out", &shut_in, reads).await;
    let writes = format!("aws s3api put-object --bucket {name} --key shut-in");
    timed_out(&emulator, "an object write with no route out", &shut_in, &writes).await;

    // The machine whose table carries its traffic out through an internet gateway: both are
    // carried, with no VPC endpoint for either service.
    let routed = private_network(&emulator, case, "10.30.0.0/16", "10.30.1.0/24").await;
    let body = emulator.ec2(case, "CreateInternetGateway", &[]).await;
    let gateway = Emulator::answered(&body, "internetGatewayId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateInternetGateway must mint one: {body}"));
    emulator
        .ec2(
            case,
            "AttachInternetGateway",
            &[
                ("InternetGatewayId", gateway.as_str()),
                ("VpcId", routed.vpc.as_str()),
            ],
        )
        .await;
    emulator
        .ec2(
            case,
            "CreateRoute",
            &[
                ("RouteTableId", routed.route_table.as_str()),
                ("DestinationCidrBlock", "0.0.0.0/0"),
                ("GatewayId", gateway.as_str()),
            ],
        )
        .await;
    let reachable = node_in(&emulator, case, &routed.subnet, &profile).await;
    carried_out(&emulator, "a parameter read over the gateway", &reachable, reads).await;
    let writes = format!("aws s3api put-object --bucket {name} --key routed");
    carried_out(&emulator, "an object write over the gateway", &reachable, &writes).await;
}
