// SPDX-License-Identifier: CC0-1.0

//! What the AWS SAM transform attaches to the execution role it generates for a function that
//! asks for X-RAY TRACING, read back out of IAM over that service's own wire.
//!
//! RULE under test: **the role the transform generates carries the managed policies the
//! function it executes needs — so a function declaring a tracing mode gets the X-Ray
//! write-only access policy beside the basic execution one, and a function declaring no
//! tracing gets only the basic one.** A traced function emits its segments to AWS X-Ray itself,
//! and a role that cannot write them leaves the function unable to trace with no error at
//! deploy time.
//!
//! The rows differ along what the rule generalises over: the tracing mode the declaration
//! states (`Active`, `PassThrough`, and none at all — the modes being AWS Lambda's own,
//! `smithy_query(query="shape", shape="TracingMode")`: `Active | PassThrough`), whether the
//! declaration carries `Policies` of its own beside it, and where the mode is stated (on the
//! function and in the template's `Globals` section, "properties that you specify in the
//! Globals section … apply to all your serverless functions").
//!
//! Every ARN expected here is computed from the policy's published name and the path AWS files
//! it under, named in a comment beside the row, and each is read back out of IAM's own
//! catalogue — never out of the answer being checked.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::settle_the_store;
use crate::elbv2_resource_provisioning::poll_to_terminal;
use crate::sam_transform::sam_template;
use crate::stack_lifecycle::{create_stack, iam, kv, router_with_engine, xml_text, xml_texts};
use crate::stack_resource_provisioning::{physical_id, stage_code_objects};

/// The AWS managed policy every Lambda execution role the transform generates carries: AWS
/// files `AWSLambdaBasicExecutionRole` under the `/service-role/` path.
const BASIC_EXECUTION_ARN: &str =
    "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole";

/// The policy a TRACED function's role carries beside it. Source: the AWS Managed Policy
/// Reference entry for `AWSXrayWriteOnlyAccess`, which AWS publishes at the ROOT of its policy
/// namespace rather than under a path.
const XRAY_WRITE_ARN: &str = "arn:aws:iam::aws:policy/AWSXrayWriteOnlyAccess";

/// The policy one row declares for itself, to show the tracing policy is attached BESIDE what
/// the declaration asks for rather than instead of it. Source: the AWS Managed Policy Reference
/// entry for `AmazonS3ReadOnlyAccess` (root).
const S3_READ_ONLY_ARN: &str = "arn:aws:iam::aws:policy/AmazonS3ReadOnlyAccess";

/// One row: the function declaration, and the managed policies its generated role must carry.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: String,
    /// The function whose generated role the row reads: the role's logical id is that id plus
    /// `Role`.
    owner: &'static str,
    /// The managed policies the role must have attached, and nothing else.
    attached: Vec<&'static str>,
}

/// A serverless function stating `Tracing` as `tracing` spells it (the empty string for a
/// declaration that states none) and the `Policies` the row asks for.
fn traced_function(logical_id: &str, tracing: &str, policies: &str) -> String {
    let tracing = match tracing.is_empty() {
        true => String::new(),
        false => format!(r#""Tracing":"{tracing}","#),
    };
    let policies = match policies.is_empty() {
        true => String::new(),
        false => format!(r#","Policies":{policies}"#),
    };
    format!(
        r#"{{"{logical_id}":{{"Type":"AWS::Serverless::Function","Properties":{{
             "Handler":"index.handler","Runtime":"python3.12",{tracing}
             "CodeUri":"s3://code-bucket/{logical_id}.zip"{policies}}}}}}}"#
    )
}

fn rows() -> Vec<Row> {
    vec![
        // The recorded case: `Tracing: Active`, and nothing else declared.
        Row {
            case: "a function declaring Tracing: Active",
            stack: "samtrace-active",
            template: sam_template(&traced_function("Traced", "Active", "")),
            owner: "Traced",
            attached: vec![BASIC_EXECUTION_ARN, XRAY_WRITE_ARN],
        },
        // The other mode AWS Lambda models: the function's segments reach X-Ray under it too,
        // so its role needs the same policy.
        Row {
            case: "a function declaring Tracing: PassThrough",
            stack: "samtrace-passthrough",
            template: sam_template(&traced_function("Relayed", "PassThrough", "")),
            owner: "Relayed",
            attached: vec![BASIC_EXECUTION_ARN, XRAY_WRITE_ARN],
        },
        // Traced AND carrying a policy of its own: the tracing policy is attached beside what
        // the declaration asked for.
        Row {
            case: "a traced function that declares a managed policy of its own",
            stack: "samtrace-with-policies",
            template: sam_template(&traced_function(
                "Reader",
                "Active",
                r#"["AmazonS3ReadOnlyAccess"]"#,
            )),
            owner: "Reader",
            attached: vec![BASIC_EXECUTION_ARN, XRAY_WRITE_ARN, S3_READ_ONLY_ARN],
        },
        // The complement: a function that asks for no tracing writes no segments, so its role
        // carries the basic execution policy alone.
        Row {
            case: "a function declaring no tracing at all",
            stack: "samtrace-untraced",
            template: sam_template(&traced_function("Plain", "", "")),
            owner: "Plain",
            attached: vec![BASIC_EXECUTION_ARN],
        },
    ]
}

/// Deploy one template as `stack`, settle the store and assert the stack completed.
async fn deploy(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    stack: &str,
    template: &str,
) {
    stage_code_objects(router, case, template).await;
    let (code, body) = create_stack(
        router,
        stack,
        template,
        &kv(&[
            ("Capabilities.member.1", "CAPABILITY_IAM"),
            ("Capabilities.member.2", "CAPABILITY_AUTO_EXPAND"),
        ]),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} {body}"
    );
    settle_the_store(router, engine).await;
    let body = poll_to_terminal(router, case, stack).await;
    assert_eq!(
        xml_text(&body, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the expansion's own role and function to deploy, got {body}"
    );
}

/// The managed policies IAM reports as attached to `role`, sorted.
async fn attached_policies(router: &MultiServiceRouter, case: &str, role: &str) -> Vec<String> {
    let (code, body) = iam(router, "ListAttachedRolePolicies", &[("RoleName", role)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected ListAttachedRolePolicies({role:?}) to answer, got {code} {body}"
    );
    let mut arns = xml_texts(&body, "PolicyArn");
    arns.sort();
    arns
}

#[tokio::test]
async fn a_traced_function_gets_the_xray_write_policy_on_its_generated_role() {
    let (router, engine) = router_with_engine();
    for row in rows() {
        let case = row.case;
        deploy(&router, &engine, case, row.stack, &row.template).await;
        let role = physical_id(&router, row.stack, &format!("{}Role", row.owner)).await;

        let mut expected: Vec<String> =
            row.attached.iter().map(|arn| (*arn).to_string()).collect();
        expected.sort();
        let attached = attached_policies(&router, case, &role).await;
        assert_eq!(
            attached, expected,
            "case {case:?}: expected exactly {expected:?} on the generated role, got {attached:?}"
        );
    }

    // ...and the ARN a traced role carries names the policy AWS publishes under that name: the
    // role is granted the published policy rather than any ARN that merely parses.
    let (code, body) = iam(
        &router,
        "GetPolicy",
        &[("PolicyArn", XRAY_WRITE_ARN)],
    )
    .await;
    assert_eq!(
        code, 200,
        "expected IAM to hold {XRAY_WRITE_ARN:?}, got {code} {body}"
    );
    assert_eq!(
        xml_text(&body, "PolicyName").as_deref(),
        Some("AWSXrayWriteOnlyAccess"),
        "expected {XRAY_WRITE_ARN:?} to name the policy AWS publishes under that name, got {body}"
    );
}

/// The same rule where the mode is stated ONCE for every function of the template: "properties
/// that you specify in the Globals section … apply to all your serverless functions", so a
/// function that states no `Tracing` of its own is traced by the section — and its generated
/// role carries the policy a traced function needs.
#[tokio::test]
async fn tracing_stated_in_globals_reaches_every_functions_generated_role() {
    let case = "two functions traced by the template's Globals section";
    let (router, engine) = router_with_engine();
    let template = r#"{"Transform":"AWS::Serverless-2016-10-31",
         "Globals":{"Function":{"Tracing":"Active"}},
         "Resources":{
           "First":{"Type":"AWS::Serverless::Function","Properties":{
             "Handler":"index.handler","Runtime":"python3.12",
             "CodeUri":"s3://code-bucket/First.zip"}},
           "Second":{"Type":"AWS::Serverless::Function","Properties":{
             "Handler":"index.handler","Runtime":"python3.12",
             "CodeUri":"s3://code-bucket/Second.zip"}}}}"#;
    deploy(&router, &engine, case, "samtrace-globals", template).await;

    let mut expected = vec![
        BASIC_EXECUTION_ARN.to_string(),
        XRAY_WRITE_ARN.to_string(),
    ];
    expected.sort();
    for owner in ["First", "Second"] {
        let role = physical_id(&router, "samtrace-globals", &format!("{owner}Role")).await;
        let attached = attached_policies(&router, case, &role).await;
        assert_eq!(
            attached, expected,
            "case {case:?}: expected {owner}'s generated role to carry {expected:?}, got \
             {attached:?}"
        );
    }
}
