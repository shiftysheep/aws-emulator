// SPDX-License-Identifier: CC0-1.0

//! The plain Elastic Beanstalk application lifecycle, across the three services a
//! single-instance environment in a caller-supplied VPC spans.
//!
//! RULE: a delete is refused while the application still has a RUNNING environment.
//! `DeleteApplication` "deletes the specified application along with all associated
//! versions and configurations", and `TerminateEnvByForce` is "when set to true,
//! running environments will be terminated before deleting the application" — so a
//! delete made WITHOUT it against an application that still holds an environment is
//! refused `400` `InvalidParameterValue` with `Unable to delete application
//! <ApplicationName> because it has a version that is deployed to a running
//! environment.`, destroying nothing: the application is still described and its
//! environment still reports the status it had. The same call with
//! `TerminateEnvByForce` set is served, and the application then stops being
//! returned by `DescribeApplications`. The guard needs a running environment to be
//! reachable at all, so the launch that produces one is part of the same rule:
//! `CreateEnvironment` answers `Launching` ("Environment is in the process of
//! initial deployment") and the environment then settles in `Ready` ("available to
//! have an action performed on it, such as update or terminate") — whatever its
//! configuration names of ANOTHER service's resources, which that service owns and
//! resolves.
//!
//! ## What this suite adds to the refusal's own coverage
//!
//! The refusal's status, code, sentence and the application surviving it are pinned
//! over an emulator holding Elastic Beanstalk alone (`state_guard_refusals`,
//! `lifecycle`). What is driven HERE is the whole sequence a client performs around
//! it, over the services that OWN the resources the environment's configuration
//! names: the VPC, its public subnet and the internet gateway are created through
//! Amazon EC2's own `CreateVpc` / `CreateSubnet` / `ModifySubnetAttribute` /
//! `CreateInternetGateway` / `AttachInternetGateway`, and the instance profile — one
//! carrying a role of ANOTHER name, so the profile's own resolution is exercised —
//! and the service role through IAM's own `CreateRole` /
//! `CreateInstanceProfile` / `AddRoleToInstanceProfile`. Every one of them is mounted
//! beside this service on the SAME engine, as the assembled emulator mounts them, so
//! what the launch resolves is each owning service's own record rather than a value
//! this suite wrote into its store.
//!
//! It lives in this crate's own test target rather than in the router crate's for
//! the reason that crate's retired suites state: its one integration-test target
//! links every service crate, and its compiled code has to stay inside the link
//! budget — while every service this sequence needs is already a dependency of this
//! crate, so the one engine can carry them all here.
//!
//! The rows span what the rule generalises over: how a delete states the force flag
//! (absent, `false`, `true`), and whether the application holds an environment at
//! all — an environment-less application is deleted straight away, which is the
//! control the refusal is measured against. The reads are the forms a client sends:
//! `DescribeApplications` filtered by name, and `DescribeEnvironments` filtered by
//! application AND name with deleted records left out. Every wait is a poll for the
//! CONDITION under a generous deadline, never a fixed sleep, and nothing asserts on
//! elapsed time.

use serde_json::json;

use crate::harness::{
    form_encoded, xml_decoded, Answer, Emulator, POLL_INTERVAL, STATUS_DEADLINE, TEST_REGION,
};
// The ONE statement of the sentence this guard refuses with, which the suite that
// pins the refusal on its own already writes out (`state_guard_refusals`): read from
// there so a change to the handler's wording fails both suites rather than moving
// past one of them.
use crate::state_guard_refusals::unable_to_delete_application;

/// The Amazon EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The IAM API version a client sends in an awsQuery body.
const IAM_API_VERSION: &str = "2010-05-08";

/// The service principal an instance's role admits.
const EC2_PRINCIPAL: &str = "ec2.amazonaws.com";

/// The service principal the environment's service role admits.
const BEANSTALK_PRINCIPAL: &str = "elasticbeanstalk.amazonaws.com";

/// The instance profile the environment's instances are given, and the role it
/// carries. The two are named DIFFERENTLY on purpose: the profile is what the
/// configuration option names, and the role is what IAM holds inside it.
///
/// `pub(crate)` with the two fixture builders below, because the suite that drives
/// the SAME launch over every shape of environment
/// (`launched_environment_settles_by_tier`) builds the caller's records the same
/// way: one statement of what a caller sets up, so neither suite can drift from the
/// other about what a launch is handed.
pub(crate) const INSTANCE_PROFILE: &str = "sim2real-eb-ec2-profile";
const INSTANCE_ROLE: &str = "sim2real-eb-ec2-role";

/// The role Elastic Beanstalk itself acts under for the environment.
const SERVICE_ROLE: &str = "sim2real-eb-service-role";

/// The application that holds a running environment, which the guard protects.
const LIVE_APPLICATION: &str = "sim2real-eb-live-app";

/// The application that holds no environment at all — the control.
const LONELY_APPLICATION: &str = "sim2real-eb-lonely-app";

/// The environment the live application holds.
const ENVIRONMENT: &str = "sim2real-eb-live-env";

/// The address range the caller's VPC is created with, and the subnet inside it the
/// environment launches into.
const VPC_CIDR: &str = "10.70.0.0/16";
const SUBNET_CIDR: &str = "10.70.1.0/24";

/// One form-wire call against ANOTHER service mounted beside this one, over the
/// shared harness's dispatcher: the router resolves both the service and the Region
/// from the SigV4 credential scope, exactly as it does for a real signed request.
async fn other_service(
    emulator: &Emulator,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> Answer {
    let mut form = vec![
        format!("Action={}", form_encoded(action)),
        format!("Version={}", form_encoded(version)),
    ];
    for (name, value) in params {
        form.push(format!("{}={}", form_encoded(name), form_encoded(value)));
    }
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTEXAMPLE/20261021/{TEST_REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.amazonaws.com/"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization)
        .body(bytes::Bytes::from(form.join("&")))
        .expect("a well-formed request");
    emulator.dispatch(request).await
}

/// The same call, which must be served, as its answer.
async fn served(
    emulator: &Emulator,
    case: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> Answer {
    let answered = other_service(emulator, signing_name, version, action, params).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: {signing_name} {action} must be served, got {} and body {}",
        answered.status, answered.body
    );
    answered
}

/// One Elastic Beanstalk call that must be served.
///
/// `pub(crate)` with the readers and the fixture builders below, because the suite
/// that drives the SAME sequence over every SHAPE of environment
/// (`launched_environment_settles_by_tier`) drives it through exactly these: one
/// statement of what a caller sets up, launches and reads, so neither suite can
/// drift from the other about it.
pub(crate) async fn beanstalk_ok(
    emulator: &Emulator,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> Answer {
    let answered = emulator.call(action, params).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: Elastic Beanstalk {action} must be served, got {} and body {}",
        answered.status, answered.body
    );
    answered
}

/// A trust policy admitting `principal` and nothing else.
fn trust_policy(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole"
        }]
    })
    .to_string()
}

/// The caller's own network, created through Amazon EC2 the way a client builds one
/// for a public single-instance environment: a VPC, a subnet whose instances take a
/// public address, and an internet gateway attached to the VPC.
pub(crate) async fn caller_network(emulator: &Emulator, case: &str) -> (String, String) {
    let created = served(
        emulator,
        case,
        "ec2",
        EC2_API_VERSION,
        "CreateVpc",
        &[("CidrBlock", VPC_CIDR)],
    )
    .await;
    let vpc = created.expect("vpcId", case).to_string();
    let created = served(
        emulator,
        case,
        "ec2",
        EC2_API_VERSION,
        "CreateSubnet",
        &[("VpcId", &vpc), ("CidrBlock", SUBNET_CIDR)],
    )
    .await;
    let subnet = created.expect("subnetId", case).to_string();
    served(
        emulator,
        case,
        "ec2",
        EC2_API_VERSION,
        "ModifySubnetAttribute",
        &[
            ("SubnetId", &subnet),
            ("MapPublicIpOnLaunch.Value", "true"),
        ],
    )
    .await;
    let created = served(
        emulator,
        case,
        "ec2",
        EC2_API_VERSION,
        "CreateInternetGateway",
        &[],
    )
    .await;
    let gateway = created.expect("internetGatewayId", case).to_string();
    served(
        emulator,
        case,
        "ec2",
        EC2_API_VERSION,
        "AttachInternetGateway",
        &[("InternetGatewayId", &gateway), ("VpcId", &vpc)],
    )
    .await;
    (vpc, subnet)
}

/// The caller's own IAM records, built the way a client builds them, through IAM's
/// own calls. Answers the service role's ARN, as IAM minted it.
pub(crate) async fn caller_roles(emulator: &Emulator, case: &str) -> String {
    let instance_trust = trust_policy(EC2_PRINCIPAL);
    served(
        emulator,
        case,
        "iam",
        IAM_API_VERSION,
        "CreateRole",
        &[
            ("RoleName", INSTANCE_ROLE),
            ("AssumeRolePolicyDocument", &instance_trust),
        ],
    )
    .await;
    served(
        emulator,
        case,
        "iam",
        IAM_API_VERSION,
        "CreateInstanceProfile",
        &[("InstanceProfileName", INSTANCE_PROFILE)],
    )
    .await;
    served(
        emulator,
        case,
        "iam",
        IAM_API_VERSION,
        "AddRoleToInstanceProfile",
        &[
            ("InstanceProfileName", INSTANCE_PROFILE),
            ("RoleName", INSTANCE_ROLE),
        ],
    )
    .await;
    let service_trust = trust_policy(BEANSTALK_PRINCIPAL);
    let created = served(
        emulator,
        case,
        "iam",
        IAM_API_VERSION,
        "CreateRole",
        &[
            ("RoleName", SERVICE_ROLE),
            ("AssumeRolePolicyDocument", &service_trust),
        ],
    )
    .await;
    created.expect("Role/Arn", case).to_string()
}

/// The applications `DescribeApplications` reports for the name `application` — the
/// filtered form a client polling one application's existence sends ("if specified,
/// Elastic Beanstalk restricts the returned descriptions to only include those with
/// the specified names").
pub(crate) async fn described_applications(
    emulator: &Emulator,
    case: &str,
    application: &str,
) -> Vec<String> {
    let described = beanstalk_ok(
        emulator,
        case,
        "DescribeApplications",
        &[("ApplicationNames.member.1", application)],
    )
    .await;
    described
        .values_at("Applications/member/ApplicationName")
        .into_iter()
        // As a client reads them: the envelope escapes every character XML reserves,
        // so a name carrying one comes back under the name it was created with
        // ([`crate::harness::xml_decoded`]).
        .map(xml_decoded)
        .collect()
}

/// The status `DescribeEnvironments` reports for the environment, or `None` when it
/// reports no environment under that name — read the way a client that knows which
/// application holds it reads it: both filters, and with deleted records left out.
pub(crate) async fn environment_status(
    emulator: &Emulator,
    case: &str,
    application: &str,
    environment: &str,
) -> Option<String> {
    let described = beanstalk_ok(
        emulator,
        case,
        "DescribeEnvironments",
        &[
            ("ApplicationName", application),
            ("EnvironmentNames.member.1", environment),
            ("IncludeDeleted", "false"),
        ],
    )
    .await;
    described
        .value("Environments/member/Status")
        .map(xml_decoded)
}

/// Look again until the environment reports `expected`, under [`STATUS_DEADLINE`] —
/// the CONDITION a launch settles into, never a fixed wait for the clock.
pub(crate) async fn wait_for_environment(
    emulator: &Emulator,
    case: &str,
    application: &str,
    environment: &str,
    expected: &str,
) {
    let started = std::time::Instant::now();
    loop {
        let status = environment_status(emulator, case, application, environment).await;
        if status.as_deref() == Some(expected) {
            return;
        }
        assert!(
            started.elapsed() < STATUS_DEADLINE,
            "case {case:?}: expected environment {environment:?} to reach {expected:?}, it \
             reports {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until `application` is no longer described, under [`STATUS_DEADLINE`].
pub(crate) async fn wait_until_deleted(emulator: &Emulator, case: &str, application: &str) {
    let started = std::time::Instant::now();
    loop {
        let held = described_applications(emulator, case, application).await;
        if !held.iter().any(|name| name == application) {
            return;
        }
        assert!(
            started.elapsed() < STATUS_DEADLINE,
            "case {case:?}: the deleted application {application:?} is still described as {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What one launch of this configuration names: the application and environment it
/// creates, the platform version it runs, the capacity it asks for, the tier it
/// names, and the caller's own network and service role.
///
/// A struct rather than a parameter list because the shapes of environment the rule
/// covers differ in three of those members alone
/// (`launched_environment_settles_by_tier`).
pub(crate) struct Launch<'a> {
    pub(crate) application: &'a str,
    pub(crate) environment: &'a str,
    pub(crate) solution_stack: &'a str,
    /// `aws:elasticbeanstalk:environment` / `EnvironmentType` — "SingleInstance" or
    /// "LoadBalanced".
    pub(crate) environment_type: &'a str,
    /// The members that name the TIER, empty for the default web tier ("if the tier
    /// is not specified, the default is WebServer").
    pub(crate) tier: &'a [(&'a str, &'a str)],
    pub(crate) vpc: &'a str,
    pub(crate) subnet: &'a str,
    pub(crate) service_role: &'a str,
}

/// The `CreateEnvironment` members the launch carries, in the form the awsQuery wire
/// states a list of structures in: the capacity it asks for, an instance of a named
/// type, given the caller's instance profile, running under the caller's service
/// role, reporting enhanced health, and launched into the caller's own VPC and
/// subnet with a public address.
pub(crate) fn create_environment_members(launch: &Launch<'_>) -> Vec<(String, String)> {
    let settings: &[(&str, &str, &str)] = &[
        (
            "aws:elasticbeanstalk:environment",
            "EnvironmentType",
            launch.environment_type,
        ),
        (
            "aws:autoscaling:launchconfiguration",
            "InstanceType",
            "t3.micro",
        ),
        (
            "aws:autoscaling:launchconfiguration",
            "IamInstanceProfile",
            INSTANCE_PROFILE,
        ),
        (
            "aws:elasticbeanstalk:environment",
            "ServiceRole",
            launch.service_role,
        ),
        (
            "aws:elasticbeanstalk:healthreporting:system",
            "SystemType",
            "enhanced",
        ),
        ("aws:ec2:vpc", "VPCId", launch.vpc),
        ("aws:ec2:vpc", "Subnets", launch.subnet),
        ("aws:ec2:vpc", "AssociatePublicIpAddress", "true"),
    ];
    let mut members: Vec<(String, String)> = vec![
        (
            "ApplicationName".to_string(),
            launch.application.to_string(),
        ),
        (
            "EnvironmentName".to_string(),
            launch.environment.to_string(),
        ),
        (
            "SolutionStackName".to_string(),
            launch.solution_stack.to_string(),
        ),
    ];
    for (name, value) in launch.tier {
        members.push(((*name).to_string(), (*value).to_string()));
    }
    for (index, (namespace, option_name, value)) in settings.iter().enumerate() {
        let at = index + 1;
        members.push((
            format!("OptionSettings.member.{at}.Namespace"),
            (*namespace).to_string(),
        ));
        members.push((
            format!("OptionSettings.member.{at}.OptionName"),
            (*option_name).to_string(),
        ));
        members.push((
            format!("OptionSettings.member.{at}.Value"),
            (*value).to_string(),
        ));
    }
    members
}

/// RULE: the launch settles in `Ready`, the delete is refused while it is running
/// and destroys nothing, and the forced delete takes both away.
#[tokio::test]
async fn a_running_environment_blocks_its_applications_delete_until_it_is_forced() {
    let case = "the plain application lifecycle";
    // Every service the sequence spans, mounted beside this one on the SAME engine.
    let emulator = Emulator::with_every_service();
    let (vpc, subnet) = caller_network(&emulator, case).await;
    let service_role = caller_roles(&emulator, case).await;

    // The CONTROL: an application holding no environment is deleted straight away
    // and stops being described.
    beanstalk_ok(
        &emulator,
        case,
        "CreateApplication",
        &[("ApplicationName", LONELY_APPLICATION)],
    )
    .await;
    beanstalk_ok(
        &emulator,
        case,
        "DeleteApplication",
        &[("ApplicationName", LONELY_APPLICATION)],
    )
    .await;
    wait_until_deleted(
        &emulator,
        "an application holding no environment",
        LONELY_APPLICATION,
    )
    .await;

    // The application the guard protects, and the environment it holds — launched on
    // a platform the service itself publishes, never a name written out here.
    beanstalk_ok(
        &emulator,
        case,
        "CreateApplication",
        &[("ApplicationName", LIVE_APPLICATION)],
    )
    .await;
    let stacks = beanstalk_ok(&emulator, case, "ListAvailableSolutionStacks", &[]).await;
    let solution_stack = stacks.expect("SolutionStacks/member", case).to_string();
    let members = create_environment_members(&Launch {
        application: LIVE_APPLICATION,
        environment: ENVIRONMENT,
        solution_stack: &solution_stack,
        environment_type: "SingleInstance",
        tier: &[],
        vpc: &vpc,
        subnet: &subnet,
        service_role: &service_role,
    });
    let members: Vec<(&str, &str)> = members
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let launched = beanstalk_ok(&emulator, case, "CreateEnvironment", &members).await;
    assert_eq!(
        launched.value("Status"),
        Some("Launching"),
        "case {case:?}: expected the launch to answer Launching, got {}",
        launched.body
    );
    wait_for_environment(&emulator, case, LIVE_APPLICATION, ENVIRONMENT, "Ready").await;

    // Every statement of the force flag that is not `true` leaves the guard in
    // place, and the refusal destroys nothing.
    for spelling in [None, Some("false")] {
        let row = format!("TerminateEnvByForce={spelling:?}");
        let mut members = vec![("ApplicationName", LIVE_APPLICATION)];
        if let Some(spelling) = spelling {
            members.push(("TerminateEnvByForce", spelling));
        }
        let refused = emulator.call("DeleteApplication", &members).await;
        assert_eq!(
            refused.status, 400,
            "case {row:?}: expected HTTP 400, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidParameterValue",
            "case {row:?}: unexpected error code in {}",
            refused.body
        );
        let expected = unable_to_delete_application(LIVE_APPLICATION);
        assert_eq!(
            refused.error_message(),
            expected,
            "case {row:?}: expected {expected:?}, got {}",
            refused.body
        );
        // Nothing was destroyed: the application is still described and its
        // environment still reports the status it had.
        let held = described_applications(&emulator, &row, LIVE_APPLICATION).await;
        assert_eq!(
            held,
            vec![LIVE_APPLICATION.to_string()],
            "case {row:?}: the refused delete must leave exactly that application described, \
             got {held:?}"
        );
        assert_eq!(
            environment_status(&emulator, &row, LIVE_APPLICATION, ENVIRONMENT)
                .await
                .as_deref(),
            Some("Ready"),
            "case {row:?}: the refused delete must leave the environment as it was"
        );
    }

    // And the identical call with the flag set is served: the environment is taken
    // down with the application, which stops being described.
    beanstalk_ok(
        &emulator,
        "TerminateEnvByForce=true",
        "DeleteApplication",
        &[
            ("ApplicationName", LIVE_APPLICATION),
            ("TerminateEnvByForce", "true"),
        ],
    )
    .await;
    wait_until_deleted(&emulator, "TerminateEnvByForce=true", LIVE_APPLICATION).await;
}
