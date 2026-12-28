// SPDX-License-Identifier: CC0-1.0

//! The ROLE SET a deployment toolkit's bootstrap stack installs: SEVERAL `AWS::IAM::Role`
//! resources in ONE stack, each naming managed policies AWS publishes in its own namespace,
//! deployed through CloudFormation and read back through IAM's own wire — the only side that
//! can say what each role really carries.
//!
//! RULE: a role a template declares with `ManagedPolicyArns` in AWS's own published
//! managed-policy namespace (`arn:<partition>:iam::aws:policy<path><name>`) is provisioned
//! carrying exactly those attachments, so the stack reaches `CREATE_COMPLETE` — however many
//! roles one stack declares, however many policies one role names, whichever published path
//! they sit at, and however the declaration SPELLS the ARN (a literal, an `Fn::Sub` over the
//! partition pseudo-parameter, or an `Fn::Join` of its `Ref`), because the membership of that
//! namespace is AWS's to publish and not the deploying account's to hold.
//!
//! A single gap in that resolution fails ONE resource of such a stack and so fails the whole
//! bootstrap: nothing that needs a bootstrapped environment can then run, and the diagnosis a
//! client is handed says a correct, published ARN names nothing.
//!
//! The rows differ along what the rule generalises over: the role (four in one stack, so the
//! resolution is asserted per resource rather than per stack), how many policies the
//! declaration names (one, and two), the published path each is filed under (the account root,
//! `/service-role/`, `/job-function/`), and the three forms a template spells an ARN in.
//!
//! `tests/all/role_with_published_managed_policies.rs` asserts the same resolution for ONE role
//! per stack with literal ARNs, and the refusal a declaration naming no policy draws; what is
//! added here is the MULTI-ROLE stack a bootstrap actually deploys and the intrinsic-built ARN
//! forms its template uses.
//!
//! The awsQuery harness, the IAM caller and the stack waiter are this target's shared ones
//! (`tests/all/harness.rs`, re-exported through `tests/all/stack_lifecycle.rs`).

use std::collections::BTreeSet;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::stack_lifecycle::{
    acknowledging_iam, create_stack, iam, member, router, settled_stack, xml_blocks, xml_text,
    REGION,
};

/// The stack the whole suite deploys once: the toolkit's role set.
const STACK_NAME: &str = "toolkit-bootstrap-roles";

/// The qualifier the deployment supplies, which every role name carries — the value a toolkit
/// bootstrap distinguishes one installation of its stack from another by.
const QUALIFIER: &str = "hnb659fds";

/// Managed policies AWS publishes, as the ARNs a declaration names them by.
///
/// SOURCE: the AWS Managed Policy Reference, which files each of these at the path its ARN
/// spells — the CloudFormation read-only and full-access pair and the account-wide read-only
/// and administrator policies a deploying toolkit gives its roles, plus one `/service-role/`
/// and one `/job-function/` entry so the rows span the path depth as well as the name.
const CLOUDFORMATION_READ_ONLY: &str = "arn:aws:iam::aws:policy/AWSCloudFormationReadOnlyAccess";
const READ_ONLY: &str = "arn:aws:iam::aws:policy/ReadOnlyAccess";
const ADMINISTRATOR: &str = "arn:aws:iam::aws:policy/AdministratorAccess";
const LAMBDA_BASIC_EXECUTION: &str =
    "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole";
const VIEW_ONLY: &str = "arn:aws:iam::aws:policy/job-function/ViewOnlyAccess";

/// One role of the set: the logical id it is declared under, the suffix its name carries, and
/// the ARNs its declaration names — whatever form the template spells them in.
struct Row {
    case: &'static str,
    suffix: &'static str,
    managed_policies: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        // The resource a bootstrap fails on when the published namespace cannot be resolved.
        case: "the deployment action role, one root-path policy named by an Fn::Sub over the \
               partition",
        suffix: "deploy-role",
        managed_policies: &[CLOUDFORMATION_READ_ONLY],
    },
    Row {
        case: "the lookup role, one root-path policy named by an Fn::Join of the partition's Ref",
        suffix: "lookup-role",
        managed_policies: &[READ_ONLY],
    },
    Row {
        case: "the execution role, one root-path policy named by a literal ARN",
        suffix: "cfn-exec-role",
        managed_policies: &[ADMINISTRATOR],
    },
    Row {
        case: "the publishing role, two policies at two deeper published paths",
        suffix: "publish-role",
        managed_policies: &[LAMBDA_BASIC_EXECUTION, VIEW_ONLY],
    },
];

/// The template the stack installs: the four roles of [`ROWS`], each naming its policies in the
/// form its row is about, with the role names built from the deployment's qualifier and the
/// Region the stack is deployed in.
const TEMPLATE: &str = r#"{
  "AWSTemplateFormatVersion": "2010-09-09",
  "Parameters": {"Qualifier": {"Type": "String", "Default": "default-qualifier"}},
  "Resources": {
    "DeploymentActionRole": {
      "Type": "AWS::IAM::Role",
      "Properties": {
        "RoleName": {"Fn::Sub": "cdk-${Qualifier}-deploy-role-${AWS::Region}"},
        "AssumeRolePolicyDocument": {"Version": "2012-10-17", "Statement": [{
          "Effect": "Allow",
          "Principal": {"Service": "cloudformation.amazonaws.com"},
          "Action": "sts:AssumeRole"}]},
        "ManagedPolicyArns": [
          {"Fn::Sub": "arn:${AWS::Partition}:iam::aws:policy/AWSCloudFormationReadOnlyAccess"}]
      }
    },
    "LookupRole": {
      "Type": "AWS::IAM::Role",
      "Properties": {
        "RoleName": {"Fn::Sub": "cdk-${Qualifier}-lookup-role-${AWS::Region}"},
        "AssumeRolePolicyDocument": {"Version": "2012-10-17", "Statement": [{
          "Effect": "Allow",
          "Principal": {"Service": "cloudformation.amazonaws.com"},
          "Action": "sts:AssumeRole"}]},
        "ManagedPolicyArns": [
          {"Fn::Join": ["", ["arn:", {"Ref": "AWS::Partition"},
                             ":iam::aws:policy/ReadOnlyAccess"]]}]
      }
    },
    "CloudFormationExecutionRole": {
      "Type": "AWS::IAM::Role",
      "Properties": {
        "RoleName": {"Fn::Sub": "cdk-${Qualifier}-cfn-exec-role-${AWS::Region}"},
        "AssumeRolePolicyDocument": {"Version": "2012-10-17", "Statement": [{
          "Effect": "Allow",
          "Principal": {"Service": "cloudformation.amazonaws.com"},
          "Action": "sts:AssumeRole"}]},
        "ManagedPolicyArns": ["arn:aws:iam::aws:policy/AdministratorAccess"]
      }
    },
    "FilePublishingRole": {
      "Type": "AWS::IAM::Role",
      "Properties": {
        "RoleName": {"Fn::Sub": "cdk-${Qualifier}-publish-role-${AWS::Region}"},
        "AssumeRolePolicyDocument": {"Version": "2012-10-17", "Statement": [{
          "Effect": "Allow",
          "Principal": {"Service": "cloudformation.amazonaws.com"},
          "Action": "sts:AssumeRole"}]},
        "ManagedPolicyArns": [
          {"Fn::Sub": "arn:${AWS::Partition}:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole"},
          "arn:aws:iam::aws:policy/job-function/ViewOnlyAccess"]
      }
    }
  }
}"#;

/// The name one row's role carries: what its `Fn::Sub` resolves to, with the qualifier the
/// deployment supplied and the Region the stack was deployed in.
fn role_name(row: &Row) -> String {
    format!("cdk-{QUALIFIER}-{}-{REGION}", row.suffix)
}

/// The ARNs IAM reports as attached to `name`, read back through IAM's own listing.
async fn attached_policy_arns(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    name: &str,
) -> BTreeSet<String> {
    let (http_status, body) = iam(router, "ListAttachedRolePolicies", &[("RoleName", name)]).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: ListAttachedRolePolicies must answer 200, got {http_status} {body}"
    );
    xml_blocks(&body, "member")
        .into_iter()
        .filter_map(|entry| xml_text(&entry, "PolicyArn"))
        .collect()
}

/// RULE: every role of a bootstrap-shaped stack is provisioned carrying exactly the published
/// policies its declaration named, whichever form the ARN was spelled in, and the stack
/// completes.
#[tokio::test]
async fn every_bootstrap_role_carries_the_published_policies_its_declaration_named() {
    let router = router();
    let extra = acknowledging_iam(&[
        member("Parameters.member.1.ParameterKey", "Qualifier"),
        member("Parameters.member.1.ParameterValue", QUALIFIER),
    ]);
    let (http_status, created) = create_stack(&router, STACK_NAME, TEMPLATE, &extra).await;
    assert_eq!(
        http_status, 200,
        "CreateStack must answer 200, got {http_status} {created}"
    );

    let described = settled_stack(&router, STACK_NAME, STACK_NAME).await;
    let (_, events) = crate::stack_lifecycle::call(
        &router,
        "DescribeStackEvents",
        &[member("StackName", STACK_NAME)],
    )
    .await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "the bootstrap role set must reach CREATE_COMPLETE, got {described}; events {events}"
    );

    for row in ROWS {
        let case = row.case;
        let name = role_name(row);

        let (http_status, fetched) = iam(&router, "GetRole", &[("RoleName", name.as_str())]).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: GetRole({name}) must answer 200, got {http_status} {fetched}"
        );

        let expected: BTreeSet<String> = row
            .managed_policies
            .iter()
            .map(|arn| (*arn).to_string())
            .collect();
        let reported = attached_policy_arns(&router, case, &name).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: IAM must report the declared attachments on {name}, got {reported:?}"
        );
    }
}
