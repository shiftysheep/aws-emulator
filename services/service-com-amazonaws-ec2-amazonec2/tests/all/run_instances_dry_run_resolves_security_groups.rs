// SPDX-License-Identifier: CC0-1.0

//! WHEN a launch's security groups are resolved against the `DryRun` verdict, driven end to end
//! over the wire the service speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! THE RULE under test: `DryRun` "checks whether you have the required permissions for the
//! action, WITHOUT ACTUALLY MAKING THE REQUEST, and provides an error response. If you have the
//! required permissions, the error response is DryRunOperation"
//! (`RunInstancesRequest$DryRun`), and the sentence that verdict carries says the request WOULD
//! HAVE SUCCEEDED. So a launch is answered the verdict only where it would really have gone on:
//! every selector it names for a security group — "the IDs of the security groups"
//! (`$SecurityGroupIds`), "[Default VPC] The names of the security groups" (`$SecurityGroups`)
//! and the ids an entry of `$NetworkInterfaces` carries — is RESOLVED in the VPC the launch is
//! placed in before the flag is read, and a selector that resolves to NO group is answered the
//! group's own `InvalidGroup.NotFound` whether or not the flag is set. Only the question that
//! reads two RESOLVED resources against each other — whether a group that EXISTS may be applied
//! in the subnet the launch lands in — belongs to the real call, so the verdict wins over that
//! one.
//!
//! Each row is one input along what the rule generalises over: which selector names the group
//! (a long-form id, a short-form id, a name), where it is named (the launch's own member, an
//! entry of its network interfaces), and what it resolves to in the launch's VPC (no group at
//! all, a group of ANOTHER network, a group that network holds). Every row is sent twice, with
//! the flag and without it, because the rule is about which of the two answers each gets.
//! Nothing here waits on a clock.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, emulator, error_code, error_message, indexed};
use super::wire::{param, Param};

/// The Region every call here is signed for: the account's default VPC and its default subnets
/// are seeded for it, so a launch that names no network of its own is still placed.
const REGION: &str = "us-east-1";

/// The AMI every launch here runs from. Which image an instance comes from has nothing to do
/// with how its security groups are resolved.
const AMI: &str = "ami-0123456789abcdef0";

/// The status EC2 answers a refused launch with.
const REFUSED: u16 = 400;

/// The status EC2 carries the dry-run verdict on: "Request would have succeeded, but DryRun flag
/// is set." is a `PRECONDITION FAILED` on the wire.
const VERDICT_STATUS: u16 = 412;

/// What EC2 answers a dry run that would have gone on.
const VERDICT_CODE: &str = "DryRunOperation";

/// The whole sentence that verdict carries — fixed text, naming nothing of the request.
const VERDICT_MESSAGE: &str = "Request would have succeeded, but DryRun flag is set.";

/// EC2's code for a selector the launch's VPC resolves no security group for.
const NOT_FOUND_CODE: &str = "InvalidGroup.NotFound";

/// EC2's code for a group that EXISTS and could never be applied in the launch's subnet.
const DIFFERENT_NETWORKS_CODE: &str = "InvalidParameter";

/// What one row expects of the two calls it makes.
enum Expected {
    /// The selector resolves to no group of the launch's VPC, so BOTH calls are refused
    /// `InvalidGroup.NotFound` and the sentence names this selector and that VPC.
    Unresolvable { selector: String },
    /// The group EXISTS elsewhere: the probe is answered the verdict and the real call is
    /// refused for the two networks that do not meet.
    VerdictThenDifferentNetworks,
    /// Nothing is at fault: the probe is answered the verdict and the real call launches.
    VerdictThenServed,
}

/// One row: the case, the launch's members beside the defaults, and what the two calls answer.
struct Row {
    case: &'static str,
    params: Vec<Param>,
    expected: Expected,
}

/// The members every launch below carries beside the ones its row is about.
fn launch(extra: Vec<Param>) -> Vec<Param> {
    let mut params = vec![
        param("ImageId", AMI),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    params.extend(extra);
    params
}

/// One EC2 `action` call that must be served, as its body.
async fn served(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must be served, got {status} with body {body}"
    );
    body
}

/// A subnet of this Region's default network and the VPC it belongs to.
async fn default_network(router: &MultiServiceRouter) -> (String, String) {
    let body = served("the default network", router, "DescribeSubnets", &[]).await;
    let subnet_id = element(&body, "subnetId")
        .unwrap_or_else(|| panic!("the default network must have a subnet: {body}"));
    let vpc_id = element(&body, "vpcId")
        .unwrap_or_else(|| panic!("a subnet must report the VPC it belongs to: {body}"));
    (subnet_id, vpc_id)
}

/// A security group of ANOTHER network of the account, as its id: a group that EXISTS and could
/// never be applied in the default network's subnet.
async fn group_of_another_network(router: &MultiServiceRouter) -> String {
    let body = served(
        "another network",
        router,
        "CreateVpc",
        &[param("CidrBlock", "10.90.0.0/16")],
    )
    .await;
    let other_vpc = element(&body, "vpcId")
        .unwrap_or_else(|| panic!("the create must report the VPC it minted: {body}"));
    let body = served(
        "a group of another network",
        router,
        "CreateSecurityGroup",
        &[
            param("VpcId", &other_vpc),
            param("GroupName", "elsewhere"),
            param("GroupDescription", "a group of another network"),
        ],
    )
    .await;
    element(&body, "groupId")
        .unwrap_or_else(|| panic!("the create must report the group it minted: {body}"))
}

/// How many instances the account holds, so the probes can be shown to have launched nothing.
async fn instance_count(router: &MultiServiceRouter) -> usize {
    let body = served("the launched instances", router, "DescribeInstances", &[]).await;
    body.matches("<instanceId>").count()
}

/// THE RULE: every security-group selector a launch names is resolved before the `DryRun`
/// verdict, and only the compatibility question that reads a RESOLVED group against the
/// launch's subnet is left to the real call.
#[tokio::test]
async fn a_launchs_security_groups_are_resolved_before_the_dry_run_verdict() {
    let (router, _engine) = emulator();
    let (subnet_id, vpc_id) = default_network(&router).await;
    let foreign_group = group_of_another_network(&router).await;
    // A group the DEFAULT network itself holds, so the served row is about a launch nothing is
    // wrong with rather than about an empty account.
    let body = served("a group of the default network", &router, "DescribeSecurityGroups", &[
        param("Filter.1.Name", "vpc-id"),
        param("Filter.1.Value.1", &vpc_id),
    ])
    .await;
    let held_group = element(&body, "groupId")
        .unwrap_or_else(|| panic!("the default network must have a security group: {body}"));

    let rows: Vec<Row> = vec![
        // A selector the launch's VPC resolves NO group for, named on the launch's own members:
        // the rows differ along the selector's own form.
        Row {
            case: "a long-form group id the launch's VPC resolves no group for",
            params: launch(
                vec![param("SubnetId", &subnet_id)]
                    .into_iter()
                    .chain(indexed("SecurityGroupId", &["sg-0000000000000ffff"]))
                    .collect(),
            ),
            expected: Expected::Unresolvable {
                selector: "sg-0000000000000ffff".to_string(),
            },
        },
        Row {
            case: "a short-form group id the launch's VPC resolves no group for",
            params: launch(
                vec![param("SubnetId", &subnet_id)]
                    .into_iter()
                    .chain(indexed("SecurityGroupId", &["sg-0000ffff"]))
                    .collect(),
            ),
            expected: Expected::Unresolvable {
                selector: "sg-0000ffff".to_string(),
            },
        },
        // The same reading of a group NAME, which is how the default VPC's own groups are
        // spelled — so this row names no subnet of its own.
        Row {
            case: "a group name the default network holds no group under",
            params: launch(vec![param("SecurityGroup.1", "never-created")]),
            expected: Expected::Unresolvable {
                selector: "never-created".to_string(),
            },
        },
        // And the same reading of an id named on a NETWORK INTERFACE of the launch rather than
        // on the launch itself: one resolution for every group the request names.
        Row {
            case: "a group id the launch's primary network interface names and nothing resolves",
            params: launch(vec![
                param("NetworkInterface.1.DeviceIndex", "0"),
                param("NetworkInterface.1.SubnetId", &subnet_id),
                param("NetworkInterface.1.SecurityGroupId.1", "sg-0000000000000ffff"),
            ]),
            expected: Expected::Unresolvable {
                selector: "sg-0000000000000ffff".to_string(),
            },
        },
        // The OTHER side of the line: a group that EXISTS in another network of the account is
        // resolved, and whether it may be APPLIED in this subnet is a reading of two resolved
        // resources against each other — which the real call does and the verdict comes before.
        Row {
            case: "a group of another network than the subnet the launch lands in",
            params: launch(
                vec![param("SubnetId", &subnet_id)]
                    .into_iter()
                    .chain(indexed("SecurityGroupId", &[foreign_group.as_str()]))
                    .collect(),
            ),
            expected: Expected::VerdictThenDifferentNetworks,
        },
        // Nothing is at fault at all: the verdict is the whole answer, and the real call
        // launches.
        Row {
            case: "a group the launch's own VPC holds",
            params: launch(
                vec![param("SubnetId", &subnet_id)]
                    .into_iter()
                    .chain(indexed("SecurityGroupId", &[held_group.as_str()]))
                    .collect(),
            ),
            expected: Expected::VerdictThenServed,
        },
    ];

    let before = instance_count(&router).await;
    let mut launched = 0usize;

    for Row {
        case,
        params,
        expected,
    } in rows
    {
        let mut probe = params.clone();
        probe.push(param("DryRun", "true"));
        let (status, body) = call(&router, REGION, "RunInstances", &probe).await;
        match &expected {
            Expected::Unresolvable { selector } => {
                assert_eq!(
                    status, REFUSED,
                    "case {case:?}: expected HTTP {REFUSED} from the probe, got {status} with \
                     body {body}"
                );
                let code = error_code(&body);
                assert_eq!(
                    code, NOT_FOUND_CODE,
                    "case {case:?}: expected {NOT_FOUND_CODE} from the probe, got {code:?} in \
                     {body}"
                );
                let message = error_message(&body);
                let want =
                    format!("The security group '{selector}' does not exist in VPC '{vpc_id}'");
                assert_eq!(
                    message, want,
                    "case {case:?}: expected the probe's sentence {want:?}, got {message:?}"
                );
            }
            Expected::VerdictThenDifferentNetworks | Expected::VerdictThenServed => {
                assert_eq!(
                    status, VERDICT_STATUS,
                    "case {case:?}: expected HTTP {VERDICT_STATUS} from the probe, got {status} \
                     with body {body}"
                );
                let code = error_code(&body);
                assert_eq!(
                    code, VERDICT_CODE,
                    "case {case:?}: expected {VERDICT_CODE} from the probe, got {code:?} in \
                     {body}"
                );
                let message = error_message(&body);
                assert_eq!(
                    message, VERDICT_MESSAGE,
                    "case {case:?}: expected EC2's own verdict sentence, got {message:?}"
                );
            }
        }

        // The SAME request without the flag: an unresolvable selector earns exactly the same
        // refusal, and the two rows the verdict stood in place of earn what the real call does.
        let (status, body) = call(&router, REGION, "RunInstances", &params).await;
        match &expected {
            Expected::Unresolvable { selector } => {
                let code = error_code(&body);
                assert_eq!(
                    (status, code.as_str()),
                    (REFUSED, NOT_FOUND_CODE),
                    "case {case:?}: without the flag the launch must be refused \
                     {NOT_FOUND_CODE}, got {status} with body {body}"
                );
                let message = error_message(&body);
                let want =
                    format!("The security group '{selector}' does not exist in VPC '{vpc_id}'");
                assert_eq!(
                    message, want,
                    "case {case:?}: without the flag the sentence must be {want:?}, got \
                     {message:?}"
                );
            }
            Expected::VerdictThenDifferentNetworks => {
                let code = error_code(&body);
                assert_eq!(
                    (status, code.as_str()),
                    (REFUSED, DIFFERENT_NETWORKS_CODE),
                    "case {case:?}: without the flag the launch must be refused \
                     {DIFFERENT_NETWORKS_CODE}, got {status} with body {body}"
                );
            }
            Expected::VerdictThenServed => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: without the flag the launch must be served, got {status} \
                     with body {body}"
                );
                launched += 1;
            }
        }
    }

    // Every probe launched nothing: the account holds exactly the instances the served rows
    // minted.
    let after = instance_count(&router).await;
    assert_eq!(
        after,
        before + launched,
        "the probes must launch nothing: the account held {before} instances, {launched} real \
         launches were served, and it now holds {after}"
    );
}
