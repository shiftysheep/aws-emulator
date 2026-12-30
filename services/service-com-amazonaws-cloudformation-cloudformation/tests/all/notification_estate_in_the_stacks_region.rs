// SPDX-License-Identifier: CC0-1.0

//! The S3 → AWS Lambda notification ESTATE a stack deploys, in the Region the stack is in.
//!
//! RULE: a stack is a Regional record and CloudFormation provisions every resource it declares
//! by calling the owning service at the endpoint of the stack's OWN Region, signed for that same
//! Region — so an estate whose resources span several services (an IAM role, a Lambda function,
//! the function's invoke grant, and an `AWS::S3::Bucket` whose declared
//! `NotificationConfiguration` points back at that function) reaches `CREATE_COMPLETE` and
//! publishes its Outputs whichever Region the stack was created in, with every resource really
//! held by its owning service in THAT Region.
//!
//! Why it matters: the Region in a SigV4 credential scope is part of the signing key, so it
//! states which Region's endpoint a request was built for, and Amazon S3 holds a request's scope
//! against the endpoint it reached. A provider that signs for the stack's Region while
//! addressing one fixed Region's endpoint has made a call that could not have been signed at
//! that endpoint, so the owning service answers about the request's authorization header instead
//! of creating the resource: the bucket fails, the stack rolls back, and a client deploying
//! anywhere but that one Region is told its own correct Region is wrong.
//!
//! The rows differ along what the rule generalises over: WHICH Region the deployment is in —
//! the Region whose buckets carry no location constraint of their own, another Region of the
//! same geography, one on another continent, and one whose area name is longer. Each is a Region
//! code of the form AWS publishes (`<geography>-<area>-<number>`), and nothing about the rule is
//! keyed to any one of them.
//!
//! What each row asserts is the whole chain a deploying client observes, not only the stack's
//! status: the stack settles `CREATE_COMPLETE`, the Outputs it publishes carry the bucket and
//! the function (the function's ARN naming the row's own Region), Amazon S3 holds the bucket at
//! that Region's endpoint and reports that Region as the bucket's own, the notification
//! configuration the provider applied AFTER the create reads back there naming that same
//! function, and AWS Lambda holds both the function and the invoke statement the grant added —
//! each a call a provider addressed at another Region than the stack's could not have made.
//!
//! Every expected value is computed from what the row declares — the ARN form AWS publishes for
//! a function — never read back out of the answer under test. The one wait is on the CONDITION
//! the next step needs, looked at again until it holds or a deadline far beyond this emulator's
//! own spans passes, so a loaded host cannot decide any outcome.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, router, settled_stack, stack_event_reasons, xml_blocks, xml_text, xml_texts,
    AMBIENT_ACCESS_KEY_ID,
};
use crate::stack_lifecycle::{acknowledging_iam, output_value, ACCOUNT_ID};
use crate::stack_resource_provisioning::s3_in;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical ids the estate declares, which are also the names its Outputs are read under.
const ROLE_ID: &str = "ProcessorRole";
const FUNCTION_ID: &str = "ProcessorFunction";
const PERMISSION_ID: &str = "ProcessorInvokePermission";
const BUCKET_ID: &str = "SourceBucket";

/// The notification the bucket declares: one Lambda configuration, on object creation, filtered
/// to one key suffix.
const DECLARED_EVENT: &str = "s3:ObjectCreated:*";
const FILTER_RULE_NAME: &str = "suffix";
const FILTER_RULE_VALUE: &str = ".csv";

/// The name Amazon S3 reports the declared key filter rule under: it keeps each rule under the
/// canonical capitalised name it reports to every reader, where the values a template spells —
/// `FilterRuleName`'s own — are lowercase, so the expectation is DERIVED from that mapping
/// (`service_com_amazonaws_s3_amazons3::state::canonical_filter_rule_name`) rather than spelled
/// as a literal of its own.
pub(crate) fn reported_rule_name(declared: &str) -> String {
    service_com_amazonaws_s3_amazons3::state::canonical_filter_rule_name(declared)
        .map_or_else(|| declared.to_string(), str::to_string)
}

/// The service principal the grant admits, which is the one Amazon S3 invokes a notification
/// destination as.
pub(crate) const S3_PRINCIPAL: &str = "s3.amazonaws.com";

/// The invoke action the grant names.
pub(crate) const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// The header Amazon S3 reports a bucket's own Region in (the modelled binding of
/// `HeadBucketOutput$BucketRegion`).
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// One row: the Region the estate is deployed in, and the names it is deployed under.
struct Row {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
    bucket: &'static str,
    function: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the Region whose buckets carry no location constraint of their own",
        region: "us-east-1",
        stack: "notification-estate-use1",
        bucket: "notification-estate-use1-source",
        function: "notification-estate-use1-processor",
    },
    Row {
        case: "another Region of the same geography",
        region: "us-west-2",
        stack: "notification-estate-usw2",
        bucket: "notification-estate-usw2-source",
        function: "notification-estate-usw2-processor",
    },
    Row {
        case: "a Region on another continent",
        region: "eu-central-1",
        stack: "notification-estate-euc1",
        bucket: "notification-estate-euc1-source",
        function: "notification-estate-euc1-processor",
    },
    Row {
        case: "a Region whose area name is longer",
        region: "ap-southeast-2",
        stack: "notification-estate-apse2",
        bucket: "notification-estate-apse2-source",
        function: "notification-estate-apse2-processor",
    },
];

/// The ARN AWS publishes for a function: `arn:aws:lambda:<region>:<account>:function:<name>`,
/// which is what `AWS::Lambda::Function`'s `Arn` attribute returns.
pub(crate) fn function_arn(region: &str, function: &str) -> String {
    format!("arn:aws:lambda:{region}:{ACCOUNT_ID}:function:{function}")
}

/// The estate one row deploys: the four resources an S3 → Lambda notification needs, each
/// reached in a service of its own, with the bucket declared LAST through `DependsOn` so the
/// grant Amazon S3 validates the configuration against is in force by the time it is applied.
fn estate_template(bucket: &str, function: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_ID: {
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
            },
            FUNCTION_ID: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": function,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": {"Fn::GetAtt": [ROLE_ID, "Arn"]},
                    "Code": {"ZipFile": "def handler(event, context):\n    return {}\n"},
                },
            },
            PERMISSION_ID: {
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "Action": INVOKE_ACTION,
                    "Principal": S3_PRINCIPAL,
                    "FunctionName": {"Fn::GetAtt": [FUNCTION_ID, "Arn"]},
                },
            },
            BUCKET_ID: {
                "Type": "AWS::S3::Bucket",
                "DependsOn": [PERMISSION_ID],
                "Properties": {
                    "BucketName": bucket,
                    "NotificationConfiguration": {
                        "LambdaConfigurations": [{
                            "Event": DECLARED_EVENT,
                            "Function": {"Fn::GetAtt": [FUNCTION_ID, "Arn"]},
                            "Filter": {"S3Key": {"Rules": [
                                {"Name": FILTER_RULE_NAME, "Value": FILTER_RULE_VALUE},
                            ]}},
                        }],
                    },
                },
            },
        },
        "Outputs": {
            "BucketName": {"Value": {"Ref": BUCKET_ID}},
            "FunctionName": {"Value": {"Ref": FUNCTION_ID}},
            "FunctionArn": {"Value": {"Fn::GetAtt": [FUNCTION_ID, "Arn"]}},
        },
    })
    .to_string()
}

/// One AWS Lambda read over its restJson1 wire, addressed to `region`'s own endpoint and signed
/// for that same Region — the way a client that deployed there reads its function back.
pub(crate) async fn lambda_in(
    router: &MultiServiceRouter,
    region: &str,
    uri: &str,
) -> (u16, Value) {
    let host = format!("lambda.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}{uri}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/lambda/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed Lambda request");
    let response = router.dispatch(request).await;
    let code = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (code, answered)
}

/// One Lambda configuration as Amazon S3 reported it: the destination it notifies, the events it
/// is notified about, and the key filter rules it carries.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Installed {
    pub(crate) destination: String,
    pub(crate) events: Vec<String>,
    pub(crate) rules: Vec<(String, String)>,
}

/// Every Lambda configuration the notification answer carries, in document order. The element
/// names are the `xmlName`s the model gives those members — `CloudFunctionConfiguration` holding
/// a `CloudFunction`.
pub(crate) fn installed_lambda_configurations(xml: &str) -> Vec<Installed> {
    xml_blocks(xml, "CloudFunctionConfiguration")
        .iter()
        .map(|entry| Installed {
            destination: xml_text(entry, "CloudFunction").unwrap_or_default(),
            events: xml_texts(entry, "Event"),
            rules: xml_blocks(entry, "FilterRule")
                .iter()
                .map(|rule| {
                    (
                        xml_text(rule, "Name").unwrap_or_default(),
                        xml_text(rule, "Value").unwrap_or_default(),
                    )
                })
                .collect(),
        })
        .collect()
}

/// The `(Sid-less) principal, action` pairs AWS Lambda holds in the function's resource policy.
pub(crate) fn policy_statements(answered: &Value) -> Vec<(String, String)> {
    let document: Value = answered
        .get("Policy")
        .and_then(Value::as_str)
        .and_then(|policy| serde_json::from_str(policy).ok())
        .unwrap_or(Value::Null);
    document
        .get("Statement")
        .and_then(Value::as_array)
        .map(|statements| {
            statements
                .iter()
                .map(|statement| {
                    (
                        statement
                            .pointer("/Principal/Service")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        statement
                            .get("Action")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn an_s3_to_lambda_notification_estate_deploys_in_the_region_its_stack_was_created_in() {
    for row in ROWS {
        let Row {
            case,
            region,
            stack,
            bucket,
            function,
        } = row;
        // One router — and so one store — per row: a bucket's NAME is global to the object
        // store, and every row deploys an estate of its own.
        let router = router();
        let arn = function_arn(region, function);

        let (code, body) = call_in(
            &router,
            region,
            "CreateStack",
            &acknowledging_iam(&[
                member("StackName", stack),
                member("TemplateBody", &estate_template(bucket, function)),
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
                "case {case:?}: the estate must reach {} in {region}, got {settled_status:?}; the \
                 stack recorded {reasons:?}",
                status::CREATE_COMPLETE
            );
        }

        // The values a deploying client reads what it created from, each computed from the
        // declaration rather than from the answer.
        for (key, wanted) in [
            ("BucketName", bucket.to_string()),
            ("FunctionName", function.to_string()),
            ("FunctionArn", arn.clone()),
        ] {
            let published = output_value(&settled, key).unwrap_or_default();
            assert_eq!(
                published, wanted,
                "case {case:?}: output {key} must be {wanted:?}, got {published:?}"
            );
        }

        // Amazon S3 really holds the bucket at THAT Region's endpoint, and reports that Region
        // as the bucket's own.
        let held = s3_in(
            &router,
            region,
            AMBIENT_ACCESS_KEY_ID,
            "HEAD",
            &format!("/{bucket}"),
            b"",
        )
        .await;
        assert_eq!(
            held.status, 200,
            "case {case:?}: Amazon S3 must hold {bucket} at the {region} endpoint, got {} {}",
            held.status, held.body
        );
        assert_eq!(
            held.header(BUCKET_REGION_HEADER).as_deref(),
            Some(*region),
            "case {case:?}: the bucket must be reported in {region}, got {:?}",
            held.header(BUCKET_REGION_HEADER)
        );

        // ...and the configuration the provider applied to the created bucket was served there
        // too: the declared notification reads back, naming the function this estate deployed.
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
        let expected = vec![Installed {
            destination: arn.clone(),
            events: vec![DECLARED_EVENT.to_string()],
            rules: vec![(
                reported_rule_name(FILTER_RULE_NAME),
                FILTER_RULE_VALUE.to_string(),
            )],
        }];
        assert_eq!(
            reported, expected,
            "case {case:?}: the bucket must carry the declared notification, got {reported:?} in \
             {}",
            notification.body
        );

        // ...and AWS Lambda holds the function the configuration names, in that same Region.
        let (read, described) =
            lambda_in(&router, region, &format!("/2015-03-31/functions/{function}")).await;
        assert_eq!(
            read, 200,
            "case {case:?}: AWS Lambda must hold {function} in {region}, got {read} {described}"
        );
        let reported_arn = described
            .pointer("/Configuration/FunctionArn")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            reported_arn, arn,
            "case {case:?}: the function must be reported as {arn:?}, got {reported_arn:?}"
        );

        // ...and the grant the estate declared is really a statement of that function's policy,
        // which is what lets Amazon S3 invoke it.
        let (policy_code, policy) = lambda_in(
            &router,
            region,
            &format!("/2015-03-31/functions/{function}/policy"),
        )
        .await;
        assert_eq!(
            policy_code, 200,
            "case {case:?}: AWS Lambda must report {function}'s policy, got {policy_code} {policy}"
        );
        let statements = policy_statements(&policy);
        assert!(
            statements
                .iter()
                .any(|(principal, action)| principal == S3_PRINCIPAL && action == INVOKE_ACTION),
            "case {case:?}: the policy must admit {S3_PRINCIPAL} to {INVOKE_ACTION}, got \
             {statements:?}"
        );
    }
}
