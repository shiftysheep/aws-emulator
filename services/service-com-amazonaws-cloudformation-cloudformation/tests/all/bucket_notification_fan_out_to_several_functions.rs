// SPDX-License-Identifier: CC0-1.0

//! A bucket whose declared notifications fan ONE event type out to SEVERAL AWS Lambda targets.
//!
//! RULE: CloudFormation provisions every resource a stack declares by calling the owning service
//! at the endpoint of the stack's OWN Region, signed for that same Region, and applies an
//! `AWS::S3::Bucket`'s whole declared `NotificationConfiguration` with one
//! `PutBucketNotificationConfiguration` — so a bucket declaring SEVERAL
//! `LambdaConfigurations` entries for one event type, each naming a different function and told
//! apart by its own key filter, reaches `CREATE_COMPLETE` whichever Region the stack was created
//! in, and `GetBucketNotificationConfiguration` on it then reports one Lambda configuration per
//! declared entry, in the declared order, each carrying the ARN of ITS OWN target.
//!
//! Why it matters: the fan-out estate is the shape a client deploys to process one upload with
//! several handlers. Nothing about the number of destinations or the Region is special to the
//! call — `CreateBucket` carries no Region restriction and a `NotificationConfiguration` admits
//! a list of Lambda configurations — so a provider that addresses one fixed Region's endpoint
//! while signing for the stack's own, or that keeps only one entry of the declared list, fails
//! the bucket row and rolls the whole deployment back, leaving neither the bucket nor any of the
//! wiring behind.
//!
//! The rows differ along what the rule generalises over: HOW MANY Lambda targets one event is
//! fanned out to (two, three, four), WHICH Region the stack is created in (one that is not the
//! default, one on another continent, and the default itself), and WHAT tells the targets apart
//! (key prefixes, key suffixes, and prefixes again at a different count) — two configurations of
//! one bucket may share an event type only where their key filters cannot admit a common key.
//!
//! Every expected value is computed from what the row declares — the ARN form AWS publishes for
//! a function, and Amazon S3's own canonical spelling of a filter rule name — never read back
//! out of the answer under test. The one wait is on the CONDITION the next step needs, looked at
//! again until it holds or a deadline far beyond this emulator's own spans passes, so a loaded
//! host cannot decide any outcome.

use serde_json::{json, Map, Value};

use crate::harness::{
    call_in, member, router, settled_stack, stack_event_reasons, xml_text, AMBIENT_ACCESS_KEY_ID,
};
use crate::notification_estate_in_the_stacks_region::{
    function_arn, installed_lambda_configurations, lambda_in, policy_statements,
    reported_rule_name, Installed, INVOKE_ACTION, S3_PRINCIPAL,
};
use crate::stack_lifecycle::{acknowledging_iam, output_value};
use crate::stack_resource_provisioning::s3_in;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical ids the estate declares for the resources there is exactly one of.
const ROLE_ID: &str = "HandlerRole";
const BUCKET_ID: &str = "FanOutBucket";

/// The ONE event type every target of a row is notified about: the fan-out this suite is about
/// is several destinations for a single event.
const DECLARED_EVENT: &str = "s3:ObjectCreated:*";

/// One declared target: the function the configuration notifies, and the single key-name filter
/// rule that tells it apart from the row's other targets.
struct Target {
    function: &'static str,
    rule_name: &'static str,
    rule_value: &'static str,
}

/// One row: the Region the estate is deployed in, the names it is deployed under, and the
/// targets one event is fanned out to.
struct Row {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
    bucket: &'static str,
    targets: &'static [Target],
}

const ROWS: &[Row] = &[
    Row {
        case: "two targets told apart by key prefix, outside the default Region",
        region: "us-west-2",
        stack: "fan-out-two-usw2",
        bucket: "fan-out-two-usw2-uploads",
        targets: &[
            Target {
                function: "fan-out-two-usw2-raw",
                rule_name: "prefix",
                rule_value: "raw/",
            },
            Target {
                function: "fan-out-two-usw2-reports",
                rule_name: "prefix",
                rule_value: "reports/",
            },
        ],
    },
    Row {
        case: "three targets told apart by key suffix, on another continent",
        region: "eu-central-1",
        stack: "fan-out-three-euc1",
        bucket: "fan-out-three-euc1-uploads",
        targets: &[
            Target {
                function: "fan-out-three-euc1-csv",
                rule_name: "suffix",
                rule_value: ".csv",
            },
            Target {
                function: "fan-out-three-euc1-json",
                rule_name: "suffix",
                rule_value: ".json",
            },
            Target {
                function: "fan-out-three-euc1-parquet",
                rule_name: "suffix",
                rule_value: ".parquet",
            },
        ],
    },
    Row {
        case: "four targets told apart by key prefix, in the default Region",
        region: "us-east-1",
        stack: "fan-out-four-use1",
        bucket: "fan-out-four-use1-uploads",
        targets: &[
            Target {
                function: "fan-out-four-use1-alpha",
                rule_name: "prefix",
                rule_value: "alpha/",
            },
            Target {
                function: "fan-out-four-use1-beta",
                rule_name: "prefix",
                rule_value: "beta/",
            },
            Target {
                function: "fan-out-four-use1-gamma",
                rule_name: "prefix",
                rule_value: "gamma/",
            },
            Target {
                function: "fan-out-four-use1-delta",
                rule_name: "prefix",
                rule_value: "delta/",
            },
        ],
    },
];

/// The logical id of one target's function, and of the grant that lets Amazon S3 invoke it.
fn function_id(index: usize) -> String {
    format!("Handler{index}")
}
fn permission_id(index: usize) -> String {
    format!("Handler{index}Permission")
}

/// The Outputs key one target's ARN is published under.
fn arn_output_key(index: usize) -> String {
    format!("Handler{index}Arn")
}

/// The estate one row deploys: a role, one function and one invoke grant per target, and the
/// bucket whose `NotificationConfiguration` fans the one event out to all of them — declared
/// LAST through `DependsOn`, so every grant Amazon S3 validates the configuration against is in
/// force by the time it is applied.
fn fan_out_template(bucket: &str, targets: &[Target]) -> String {
    let mut resources = Map::new();
    resources.insert(
        ROLE_ID.to_string(),
        json!({
            "Type": "AWS::IAM::Role",
            "Properties": {
                "AssumeRolePolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"Service": "lambda.amazonaws.com"},
                        "Action": "sts:AssumeRole",
                    }],
                },
            },
        }),
    );
    let mut outputs = Map::new();
    outputs.insert(
        "BucketName".to_string(),
        json!({"Value": {"Ref": BUCKET_ID}}),
    );
    let mut grants: Vec<Value> = Vec::new();
    let mut configurations: Vec<Value> = Vec::new();
    for (index, target) in targets.iter().enumerate() {
        let function = function_id(index);
        let permission = permission_id(index);
        resources.insert(
            function.clone(),
            json!({
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": target.function,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": {"Fn::GetAtt": [ROLE_ID, "Arn"]},
                    "Code": {"ZipFile": "def handler(event, context):\n    return {}\n"},
                },
            }),
        );
        resources.insert(
            permission.clone(),
            json!({
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "Action": INVOKE_ACTION,
                    "Principal": S3_PRINCIPAL,
                    "FunctionName": {"Fn::GetAtt": [function, "Arn"]},
                },
            }),
        );
        grants.push(Value::String(permission));
        configurations.push(json!({
            "Event": DECLARED_EVENT,
            "Function": {"Fn::GetAtt": [function, "Arn"]},
            "Filter": {"S3Key": {"Rules": [
                {"Name": target.rule_name, "Value": target.rule_value},
            ]}},
        }));
        outputs.insert(
            arn_output_key(index),
            json!({"Value": {"Fn::GetAtt": [function, "Arn"]}}),
        );
    }
    resources.insert(
        BUCKET_ID.to_string(),
        json!({
            "Type": "AWS::S3::Bucket",
            "DependsOn": grants,
            "Properties": {
                "BucketName": bucket,
                "NotificationConfiguration": {"LambdaConfigurations": configurations},
            },
        }),
    );
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

#[tokio::test]
async fn one_event_fanned_out_to_several_functions_deploys_and_reads_back_whole() {
    for row in ROWS {
        let Row {
            case,
            region,
            stack,
            bucket,
            targets,
        } = row;
        // One router — and so one store — per row: a bucket's NAME is global to the object
        // store, and every row deploys an estate of its own.
        let router = router();

        let (code, body) = call_in(
            &router,
            region,
            "CreateStack",
            &acknowledging_iam(&[
                member("StackName", stack),
                member("TemplateBody", &fan_out_template(bucket, targets)),
            ]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack in {region} must be accepted, got {code} {body}"
        );

        let settled = settled_stack(case, &router, region, stack).await;
        let settled_status = xml_text(&settled, "StackStatus").unwrap_or_default();
        if settled_status != status::CREATE_COMPLETE {
            let reasons = stack_event_reasons(&router, region, stack).await;
            panic!(
                "case {case:?}: the fan-out estate must reach {} in {region}, got \
                 {settled_status:?}; the stack recorded {reasons:?}",
                status::CREATE_COMPLETE
            );
        }

        // What the deploying client reads its estate back by, each value computed from the
        // declaration rather than from the answer.
        let published_bucket = output_value(&settled, "BucketName").unwrap_or_default();
        assert_eq!(
            published_bucket,
            bucket.to_string(),
            "case {case:?}: output BucketName must be {bucket:?}, got {published_bucket:?}"
        );
        for (index, target) in targets.iter().enumerate() {
            let key = arn_output_key(index);
            let wanted = function_arn(region, target.function);
            let published = output_value(&settled, &key).unwrap_or_default();
            assert_eq!(
                published, wanted,
                "case {case:?}: output {key} must be {wanted:?}, got {published:?}"
            );
        }

        // The bucket the provider created carries the WHOLE declared list: one configuration per
        // target, in the declared order, each naming its own function.
        let notification = s3_in(
            &router,
            region,
            AMBIENT_ACCESS_KEY_ID,
            "GET",
            &format!("/{bucket}?notification"),
            b"",
        )
        .await;
        assert_eq!(
            notification.status, 200,
            "case {case:?}: GetBucketNotificationConfiguration must answer 200, got {} {}",
            notification.status, notification.body
        );
        let reported = installed_lambda_configurations(&notification.body);
        let expected: Vec<Installed> = targets
            .iter()
            .map(|target| Installed {
                destination: function_arn(region, target.function),
                events: vec![DECLARED_EVENT.to_string()],
                rules: vec![(
                    reported_rule_name(target.rule_name),
                    target.rule_value.to_string(),
                )],
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: the bucket must carry one configuration per declared target, got \
             {reported:?} in {}",
            notification.body
        );

        // ...and every target the configurations name is really held by AWS Lambda in that same
        // Region, with the grant that lets Amazon S3 invoke it in its own resource policy.
        for target in *targets {
            let arn = function_arn(region, target.function);
            let (read, described) = lambda_in(
                &router,
                region,
                &format!("/2015-03-31/functions/{}", target.function),
            )
            .await;
            assert_eq!(
                read, 200,
                "case {case:?}: AWS Lambda must hold {} in {region}, got {read} {described}",
                target.function
            );
            let reported_arn = described
                .pointer("/Configuration/FunctionArn")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                reported_arn, arn,
                "case {case:?}: the function must be reported as {arn:?}, got {reported_arn:?}"
            );

            let (policy_code, policy) = lambda_in(
                &router,
                region,
                &format!("/2015-03-31/functions/{}/policy", target.function),
            )
            .await;
            assert_eq!(
                policy_code, 200,
                "case {case:?}: AWS Lambda must report {}'s policy, got {policy_code} {policy}",
                target.function
            );
            let statements = policy_statements(&policy);
            assert!(
                statements
                    .iter()
                    .any(|(principal, action)| principal == S3_PRINCIPAL
                        && action == INVOKE_ACTION),
                "case {case:?}: {}'s policy must admit {S3_PRINCIPAL} to {INVOKE_ACTION}, got \
                 {statements:?}",
                target.function
            );
        }
    }
}
