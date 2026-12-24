// SPDX-License-Identifier: CC0-1.0

//! The ORDERED TEARDOWN of a network whose occupants are gone, driven end to end over the wire
//! the service speaks (`ec2Query`: an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=…`, answered with XML — README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE: `DeleteSubnet` and `DeleteVpc` are refused only while the store STILL HOLDS a
//! resource occupying the named subnet or VPC — "You must terminate all running instances in
//! the subnet before you can delete the subnet" (`DeleteSubnet`), "You must detach or delete
//! all gateways and resources that are associated with the VPC before you can delete it"
//! (`DeleteVpc`). Each gate is therefore computed from the live resource maps and the
//! instances' CURRENT state: an instance that has reached `terminated`, together with the
//! interface its launch created and released with it, occupies nothing, and a subnet the
//! store no longer holds is no association of its VPC. So a client that tears its estate down
//! in order — terminate, delete the subnets, delete the VPC — is answered HTTP 200 at every
//! step, on the FIRST attempt, however many occupants the network had, and the terminated
//! instance records it leaves behind hold nothing.
//!
//! The rows span what that rule generalises over: how many instances occupied the subnet, how
//! many subnets the VPC held, and which OTHER kinds of occupant stood beside the instances —
//! an interface the caller created itself, and a security group of the VPC that is not the
//! default one. Each of those is released by its own call, and the delete that was refused
//! while it stood succeeds once it is gone. The recorded case — one instance in one subnet of
//! one VPC — is one row among them.

use std::time::Instant;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    POLL_INTERVAL, assert_unit_success, call, described_instance_state, element, error_code,
    error_message, indexed, interfaces_in_subnets, poll_deadline, poll_until_instance_state,
};
use super::wire::{Param, param};

/// The Region every call here is signed for. Nothing under test is a fact of the Region; it
/// only picks which account's network the store holds.
const REGION: &str = "us-east-1";

/// The image every launch names: `RunInstances` only has to accept the id, and which image an
/// instance ran from has no bearing on the place it holds in its subnet.
const AMI: &str = "ami-0123456789abcdef0";

/// The CIDR block of the VPC each row creates, outside the `172.31.0.0/16` a default VPC has,
/// so nothing a row reads can come from the account's default network.
const VPC_CIDR: &str = "10.93.0.0/16";

/// The states an instance passes through that the rows wait for (`InstanceState$Name`).
const RUNNING: &str = "running";
const TERMINATED: &str = "terminated";

/// The error code EC2 answers for a delete something still holds.
const DEPENDENCY_VIOLATION: &str = "DependencyViolation";

/// The codes a subnet id and a VPC id the account holds nothing for are answered with.
const INVALID_SUBNET_ID_NOT_FOUND: &str = "InvalidSubnetID.NotFound";
const INVALID_VPC_ID_NOT_FOUND: &str = "InvalidVpcID.NotFound";

/// One call that must succeed, as its body.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One delete that must be REFUSED while something still occupies what it names: HTTP 400,
/// `DependencyViolation`, and the sentence AWS words for that error class — fixed text apart
/// from the id, which is the one the request named.
async fn assert_dependency_violation(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    id_param: &str,
    id: &str,
    noun: &str,
    held_by: &str,
) {
    let (status, body) = call(router, REGION, action, &[param(id_param, id)]).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, DEPENDENCY_VIOLATION),
        "case {case:?}: {action}({id}) must be refused as a dependency violation while \
         {held_by}, got {status} with body {body}"
    );
    assert_eq!(
        error_message(&body),
        format!("The {noun} '{id}' has dependencies and cannot be deleted."),
        "case {case:?}: expected the dependency sentence naming {id}, got {body}"
    );
}

/// One delete that must SUCCEED on the first attempt, now nothing occupies what it names.
async fn assert_deleted(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    id_param: &str,
    id: &str,
) {
    let (status, body) = call(router, REGION, action, &[param(id_param, id)]).await;
    assert_unit_success(case, action, status, &body);
}

/// Assert a read of `id` answers the not-found code of its own resource kind, so the delete
/// above really removed the record rather than reporting a removal it did not make.
async fn assert_not_found(
    case: &str,
    router: &MultiServiceRouter,
    describe: &str,
    describe_param: &str,
    id: &str,
    not_found: &str,
) {
    let (status, body) = call(router, REGION, describe, &indexed(describe_param, &[id])).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, not_found),
        "case {case:?}: {describe} for the deleted {id} must answer {not_found}, got {status} \
         with body {body}"
    );
}

/// Look again until the subnet holds exactly `left` interfaces, or the deadline passes: the
/// interfaces a completed termination released are gone from it and the ones that outlive the
/// instances are not.
async fn poll_until_interfaces(
    case: &str,
    router: &MultiServiceRouter,
    subnet_id: &str,
    left: &[String],
) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let mut held = interfaces_in_subnets(case, router, REGION, &[subnet_id]).await;
        held.sort();
        if held == left {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {left:?} left in {subnet_id}, got {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row of the table: how many occupants of each kind stood in the network it tears down.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// How many instances the row launches into the subnet it deletes.
    instances: usize,
    /// How many subnets the VPC holds; the instances sit in the first of them.
    subnets: usize,
    /// Whether the row also creates an interface of its own in that subnet — one the
    /// termination does not take away, so the teardown deletes it.
    own_interface: bool,
    /// Whether the row's instances are launched into a security group of the VPC that is not
    /// the default one, which the teardown deletes before the VPC.
    own_security_group: bool,
}

/// The rows: the recorded shape (one instance, one subnet), more than one instance in the one
/// subnet, more than one subnet under the one VPC, an interface the caller made beside the
/// instance, and a security group of the caller's own.
const ROWS: &[Row] = &[
    Row {
        case: "one instance in the VPC's only subnet",
        instances: 1,
        subnets: 1,
        own_interface: false,
        own_security_group: false,
    },
    Row {
        case: "three instances in the VPC's only subnet",
        instances: 3,
        subnets: 1,
        own_interface: false,
        own_security_group: false,
    },
    Row {
        case: "one instance in the first of the VPC's two subnets",
        instances: 1,
        subnets: 2,
        own_interface: false,
        own_security_group: false,
    },
    Row {
        case: "an instance beside an interface the caller created",
        instances: 1,
        subnets: 1,
        own_interface: true,
        own_security_group: false,
    },
    Row {
        case: "two instances in a security group of the caller's own",
        instances: 2,
        subnets: 1,
        own_interface: false,
        own_security_group: true,
    },
];

/// THE RULE: the subnet and VPC delete gates count only what the store still holds, so an
/// estate whose instances have terminated is torn down with HTTP 200 at every step.
#[tokio::test]
async fn an_emptied_subnet_and_vpc_are_deleted_once_nothing_occupies_them() {
    for row in ROWS {
        let case = row.case;
        // One store per row, so what a row tears down is the whole of what it built.
        let (router, _engine) = super::ec2_query::emulator();
        let zone = ec2::state::availability_zones_in_region(REGION)
            .first()
            .map(|zone| zone.zone_name.clone())
            .expect("a Region reports Availability Zones");

        let body = ok(case, &router, "CreateVpc", &[param("CidrBlock", VPC_CIDR)]).await;
        let vpc_id = element(&body, "vpcId").unwrap_or_default();
        assert!(
            !vpc_id.is_empty(),
            "case {case:?}: the create must report the VPC it made: {body}"
        );

        let mut subnets: Vec<String> = Vec::new();
        for index in 0..row.subnets {
            let body = ok(
                case,
                &router,
                "CreateSubnet",
                &[
                    param("VpcId", &vpc_id),
                    param("CidrBlock", &format!("10.93.{}.0/24", index + 1)),
                    param("AvailabilityZone", &zone),
                ],
            )
            .await;
            let subnet_id = element(&body, "subnetId").unwrap_or_default();
            assert!(
                !subnet_id.is_empty(),
                "case {case:?}: the create must report the subnet it made: {body}"
            );
            subnets.push(subnet_id);
        }
        let subnet_id = subnets[0].clone();

        let group_id = if row.own_security_group {
            let body = ok(
                case,
                &router,
                "CreateSecurityGroup",
                &[
                    param("VpcId", &vpc_id),
                    param("GroupName", "teardown-group"),
                    param("GroupDescription", "the group these instances hold"),
                ],
            )
            .await;
            let group_id = element(&body, "groupId").unwrap_or_default();
            assert!(
                !group_id.is_empty(),
                "case {case:?}: the create must report the group it made: {body}"
            );
            Some(group_id)
        } else {
            None
        };

        let own_interface = if row.own_interface {
            let body = ok(
                case,
                &router,
                "CreateNetworkInterface",
                &[param("SubnetId", &subnet_id)],
            )
            .await;
            let network_interface_id = element(&body, "networkInterfaceId").unwrap_or_default();
            assert!(
                !network_interface_id.is_empty(),
                "case {case:?}: the create must report the interface it made: {body}"
            );
            Some(network_interface_id)
        } else {
            None
        };

        // The occupants: each launch creates its own eth0 in the subnet, which is the
        // interface the termination releases with the instance ("indicates whether the network
        // interface is deleted when the instance is terminated",
        // `InstanceNetworkInterfaceAttachment$DeleteOnTermination`, which a launch that names
        // a subnet leaves at its default).
        let mut instance_ids: Vec<String> = Vec::new();
        for _ in 0..row.instances {
            let mut launch = vec![
                param("ImageId", AMI),
                param("InstanceType", "t3.micro"),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("SubnetId", &subnet_id),
            ];
            if let Some(group_id) = group_id.as_deref() {
                launch.push(param("SecurityGroupId.1", group_id));
            }
            let body = ok(case, &router, "RunInstances", &launch).await;
            let instance_id = element(&body, "instanceId").unwrap_or_default();
            assert!(
                !instance_id.is_empty(),
                "case {case:?}: the launch reported no instance: {body}"
            );
            instance_ids.push(instance_id);
        }
        for instance_id in &instance_ids {
            poll_until_instance_state(case, &router, REGION, instance_id, RUNNING).await;
        }

        // The baseline the teardown is read against: while the instances run they occupy the
        // subnet, and through it the VPC, so both deletes are refused.
        assert_dependency_violation(
            case,
            &router,
            "DeleteSubnet",
            "SubnetId",
            &subnet_id,
            "subnet",
            "its instances run",
        )
        .await;
        assert_dependency_violation(
            case,
            &router,
            "DeleteVpc",
            "VpcId",
            &vpc_id,
            "vpc",
            "its subnet is still there",
        )
        .await;

        for instance_id in &instance_ids {
            ok(
                case,
                &router,
                "TerminateInstances",
                &indexed("InstanceId", &[instance_id.as_str()]),
            )
            .await;
        }
        for instance_id in &instance_ids {
            poll_until_instance_state(case, &router, REGION, instance_id, TERMINATED).await;
        }
        // The interfaces those launches created went with them; one the CALLER created did
        // not, so it is what the subnet is left holding.
        let left: Vec<String> = own_interface.iter().cloned().collect();
        poll_until_interfaces(case, &router, &subnet_id, &left).await;

        // An interface the caller made is the caller's to take away, and until it does the
        // subnet is still occupied.
        if let Some(network_interface_id) = own_interface.as_deref() {
            assert_dependency_violation(
                case,
                &router,
                "DeleteSubnet",
                "SubnetId",
                &subnet_id,
                "subnet",
                "an interface of the caller's own is still in it",
            )
            .await;
            assert_deleted(
                case,
                &router,
                "DeleteNetworkInterface",
                "NetworkInterfaceId",
                network_interface_id,
            )
            .await;
        }

        // Nothing occupies the subnet any more, so it is deleted — the terminated instance
        // records it leaves behind are not occupancy.
        assert_deleted(case, &router, "DeleteSubnet", "SubnetId", &subnet_id).await;
        assert_not_found(
            case,
            &router,
            "DescribeSubnets",
            "SubnetId",
            &subnet_id,
            INVALID_SUBNET_ID_NOT_FOUND,
        )
        .await;

        // The VPC's gate counts only the subnets the store STILL holds, so a VPC with another
        // subnet under it is refused until that one goes too.
        for other in &subnets[1..] {
            assert_dependency_violation(
                case,
                &router,
                "DeleteVpc",
                "VpcId",
                &vpc_id,
                "vpc",
                "another subnet is still under it",
            )
            .await;
            assert_deleted(case, &router, "DeleteSubnet", "SubnetId", other).await;
        }

        // And a security group of the caller's own is an association the delete does not
        // remove for it: "delete all security groups associated with the VPC (except the
        // default one)" (`DeleteVpc`).
        if let Some(group_id) = group_id.as_deref() {
            assert_dependency_violation(
                case,
                &router,
                "DeleteVpc",
                "VpcId",
                &vpc_id,
                "vpc",
                "a group of the caller's own is still in it",
            )
            .await;
            assert_deleted(case, &router, "DeleteSecurityGroup", "GroupId", group_id).await;
        }

        assert_deleted(case, &router, "DeleteVpc", "VpcId", &vpc_id).await;
        assert_not_found(
            case,
            &router,
            "DescribeVpcs",
            "VpcId",
            &vpc_id,
            INVALID_VPC_ID_NOT_FOUND,
        )
        .await;

        // The instances are still the account's — a terminated instance is reported for a
        // while after it ends — and each of them is still `terminated`: the teardown removed
        // the network, not the record that no longer occupies it.
        for instance_id in &instance_ids {
            let reported = described_instance_state(&router, REGION, instance_id).await;
            assert_eq!(
                reported, TERMINATED,
                "case {case:?}: {instance_id} must still report {TERMINATED:?} once its network \
                 is gone, got {reported:?}"
            );
        }
    }
}
