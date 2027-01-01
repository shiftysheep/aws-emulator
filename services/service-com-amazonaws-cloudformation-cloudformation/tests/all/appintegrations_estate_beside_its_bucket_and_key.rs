// SPDX-License-Identifier: CC0-1.0

//! An `AWS::AppIntegrations::DataIntegration` deployed BESIDE the bucket and the key it names:
//! the whole estate the reported template declares, in the Region its caller addressed.
//!
//! RULE under test: CloudFormation provisions every declared resource by calling the service
//! that OWNS it in the STACK's own Region, signed for that Region — so an `AWS::S3::Bucket`
//! declared beside an `AWS::KMS::Key` reaches `CREATE_COMPLETE` whatever Region the stack
//! deploys in, the resource that `DependsOn` the two is attempted once they are up, and the
//! only resource a deployment fails is one whose OWNING service refused it.
//!
//! The reported case deployed a key, a bucket (explicit `BucketName` and `Tags`) and a data
//! integration that depends on both from a non-default endpoint, and got `ROLLBACK_COMPLETE`
//! with the BUCKET `CREATE_FAILED` — so the integration was never attempted and the one thing
//! Amazon AppIntegrations itself refuses about such a declaration, an S3 `SourceURI` carrying a
//! prefix beneath the bucket, could not be observed at all.
//!
//! Two tables, each a row per thing the rule generalises over:
//!
//! * the estate COMES UP — rows differ along the Region the caller addresses (the default one,
//!   which could never show an endpoint/scope disagreement, the Region of the reported run and
//!   one of another geography) and along the spelling of the source the integration pulls from
//!   (the scheme's case, how the template composes the bucket into it, and the bucket root named
//!   with its bare separator, which is the bucket itself);
//! * a source naming something BENEATH the bucket fails the INTEGRATION and nothing else — rows
//!   differ along the shape of what is named beneath it and along the Region, and each asserts
//!   that the bucket still reached `CREATE_COMPLETE` first.
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs` builds:
//! the CloudFormation calls over its awsQuery wire, the AppIntegrations read over its `restJson1`
//! wire and the bucket read over Amazon S3's REST surface at the Region's own endpoint — so what
//! is asserted is what a client deploying the template and then calling those services observes.
//!
//! Nothing is waited out: each stack is polled to the status it settles on, under the harness's
//! own generous deadline.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::appintegrations_data_integration_provisioning::{
    get_data_integration_in, listed_data_integrations_in,
};
use crate::harness::{
    assert_sdk_diagnostic_with_attempts, call_in, failed_resource_reason, member,
    quoted_and_class, reported_failures, router, settled_stack, stack_event_reasons, xml_blocks,
    xml_text, AMBIENT_ACCESS_KEY_ID, REGION,
};
use crate::stack_lifecycle::output_value;
use crate::stack_resource_provisioning::s3_in;

/// The three types the reported template declares.
const DATA_INTEGRATION: &str = "AWS::AppIntegrations::DataIntegration";
const KMS_KEY: &str = "AWS::KMS::Key";
const S3_BUCKET: &str = "AWS::S3::Bucket";

/// The logical ids the reported template declares them under.
const KEY_ID: &str = "DiKey";
const BUCKET_ID: &str = "DiBucket";
const INTEGRATION_ID: &str = "Di";

/// The outputs every row publishes.
const ID_OUTPUT: &str = "DiId";
const ARN_OUTPUT: &str = "DiArn";
const KEY_OUTPUT: &str = "KeyArn";
const BUCKET_OUTPUT: &str = "BucketName";

/// The name Amazon AppIntegrations' own SDK carries for the service, which the diagnostic
/// appended to a refused call names it by (that model's own `sdkId`).
const APPINTEGRATIONS_SDK_NAME: &str = "AppIntegrations";

/// The class CloudFormation files a declaration the owning service refused under.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The statuses one RESOURCE of a stack is reported under, from the model's own
/// `ResourceStatus` enum: the one its provider answered, the one a refused provider answer is
/// recorded as, and the one the rollback's own delete ends in.
const CREATE_COMPLETE: &str = resource_status::CREATE_COMPLETE;
const CREATE_FAILED: &str = resource_status::CREATE_FAILED;
const DELETE_COMPLETE: &str = resource_status::DELETE_COMPLETE;

/// The sentence Amazon AppIntegrations answers a create whose S3 source names something beneath
/// the bucket, as that service words it: fixed text with the integration's own `Name` and the
/// `SourceURI` the request carried.
fn source_under_the_bucket_message(name: &str, source_uri: &str) -> String {
    format!(
        "Failed to create DataIntegration with name: {name}. Source S3 only supports bucket \
         name. SourceURI: {source_uri} includes a bucket prefix."
    )
}

/// One row: the estate one stack declares, in one Region, pulling from one source.
struct Row {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
    bucket: &'static str,
    name: &'static str,
    /// The `SourceURI` as the TEMPLATE spells it, composing the bucket resource into it.
    source_uri: Value,
    /// The `SourceURI` the integration is asked for once every reference is resolved.
    resolved_source_uri: String,
}

/// The template a row deploys: the reported one's shape — the key, the bucket with an explicit
/// name and a tag, and the integration that `DependsOn` both.
fn template(row: &Row) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            KEY_ID: {
                "Type": KMS_KEY,
                "Properties": {"Description": "the key the integration's data is encrypted with"},
            },
            BUCKET_ID: {
                "Type": S3_BUCKET,
                "Properties": {
                    "BucketName": row.bucket,
                    "Tags": [{"Key": "Purpose", "Value": "data-integration-source"}],
                },
            },
            INTEGRATION_ID: {
                "Type": DATA_INTEGRATION,
                "DependsOn": [BUCKET_ID, KEY_ID],
                "Properties": {
                    "Name": row.name,
                    "KmsKey": {"Fn::GetAtt": [KEY_ID, "Arn"]},
                    "SourceURI": row.source_uri.clone(),
                },
            },
        },
        "Outputs": {
            ID_OUTPUT: {"Value": {"Ref": INTEGRATION_ID}},
            ARN_OUTPUT: {"Value": {"Fn::GetAtt": [INTEGRATION_ID, "DataIntegrationArn"]}},
            KEY_OUTPUT: {"Value": {"Fn::GetAtt": [KEY_ID, "Arn"]}},
            BUCKET_OUTPUT: {"Value": {"Ref": BUCKET_ID}},
        },
    })
    .to_string()
}

/// `CreateStack` at `region`'s own CloudFormation endpoint, asserted accepted.
async fn create_the_stack(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let (code, created) = call_in(
        router,
        row.region,
        "CreateStack",
        &[
            member("StackName", row.stack),
            member("TemplateBody", &template(row)),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
}

/// Every `(LogicalResourceId, ResourceStatus)` pair the stack recorded, newest first —
/// `DescribeStackEvents` "returns all stack related events … in reverse chronological order".
///
/// Read at `region`'s own endpoint, because a stack is read in the Region it was deployed in.
async fn resource_statuses(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack: &str,
) -> Vec<(String, String)> {
    let (code, body) = call_in(
        router,
        region,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter_map(|event| {
            Some((
                xml_text(event, "LogicalResourceId")?,
                xml_text(event, "ResourceStatus")?,
            ))
        })
        .collect()
}

/// Every status `logical_id` was reported under, out of the pairs above.
fn statuses_of<'a>(events: &'a [(String, String)], logical_id: &str) -> Vec<&'a str> {
    events
        .iter()
        .filter(|(reported, _)| reported == logical_id)
        .map(|(_, status)| status.as_str())
        .collect()
}

/// `GetBucketLocation` for `bucket`, at `region`'s own Amazon S3 endpoint and signed for it — the
/// read a client makes to ask whether that Region holds the bucket at all.
///
/// Over this target's ONE spelling of an S3 request ([`s3_in`]), so a suite that deploys outside
/// the default Region reaches the object store exactly as every other one does.
async fn bucket_location(
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
) -> (u16, String) {
    let answer = s3_in(
        router,
        region,
        AMBIENT_ACCESS_KEY_ID,
        "GET",
        &format!("/{bucket}?location"),
        &[],
    )
    .await;
    (answer.status, answer.body)
}

/// The rows of the first table: the same estate in three Regions, pulling from three spellings of
/// a source that names the bucket ITSELF.
fn completing_rows() -> Vec<Row> {
    vec![
        Row {
            case: "the default Region, where the endpoint and the credential scope agree either \
                   way",
            region: REGION,
            stack: "appint-estate-default",
            bucket: "appint-estate-default-bucket",
            name: "cfn-appint-estate-default",
            // The bucket composed in by `Fn::Join`, under the lower-case scheme.
            source_uri: json!({"Fn::Join": ["", ["s3://", {"Ref": BUCKET_ID}]]}),
            resolved_source_uri: "s3://appint-estate-default-bucket".to_string(),
        },
        Row {
            case: "the Region of the reported deployment",
            region: "us-west-2",
            stack: "appint-estate-us-west-2",
            bucket: "appint-estate-us-west-2-bucket",
            name: "cfn-appint-estate-us-west-2",
            // The reported spelling: `Fn::Sub` and the scheme in upper case.
            source_uri: json!({"Fn::Sub": format!("S3://${{{BUCKET_ID}}}")}),
            resolved_source_uri: "S3://appint-estate-us-west-2-bucket".to_string(),
        },
        Row {
            case: "the bucket root named with its bare separator, in another geography",
            region: "eu-central-1",
            stack: "appint-estate-eu-central-1",
            bucket: "appint-estate-eu-central-1-bucket",
            name: "cfn-appint-estate-eu-central-1",
            // A trailing separator names the bucket root, which IS the bucket.
            source_uri: json!({"Fn::Sub": format!("S3://${{{BUCKET_ID}}}/")}),
            resolved_source_uri: "S3://appint-estate-eu-central-1-bucket/".to_string(),
        },
    ]
}

/// The whole reported estate COMES UP: the bucket reaches `CREATE_COMPLETE` in the stack's own
/// Region, the integration that depends on it is then created in Amazon AppIntegrations, and the
/// values the stack publishes are the ones those services really hold.
#[tokio::test]
async fn the_declared_bucket_comes_up_and_the_integration_that_depends_on_it_follows() {
    for row in completing_rows() {
        // BOXED: one row is a whole stack lifecycle over the assembled emulator, so its future is
        // built on the heap rather than inside this test's.
        Box::pin(the_estate_comes_up(&row)).await;
    }
}

async fn the_estate_comes_up(row: &Row) {
    let router = router();
    let case = row.case;
    create_the_stack(&router, row).await;

    let described = settled_stack(case, &router, row.region, row.stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: the estate must complete in {}, got {described} because {:?}",
        row.region,
        stack_event_reasons(&router, row.region, row.stack).await
    );

    // The BUCKET is the resource the reported run failed, so the rule is asserted about it
    // directly: it came up, and no resource of this stack was ever reported failed.
    let events = resource_statuses(&router, case, row.region, row.stack).await;
    assert!(
        statuses_of(&events, BUCKET_ID).contains(&CREATE_COMPLETE),
        "case {case:?}: expected {BUCKET_ID} to reach {CREATE_COMPLETE}, got {:?}",
        statuses_of(&events, BUCKET_ID)
    );
    // ...and nothing of this stack failed at all, read through this target's own reader of a
    // stack's failed-resource events.
    let failed = reported_failures(&router, row.region, row.stack).await;
    assert!(
        failed.is_empty(),
        "case {case:?}: expected no failed resource in a complete estate, got {failed:?}"
    );

    // ...and the bucket really is there, in the Region the caller addressed, as Amazon S3 itself
    // reports at that Region's own endpoint.
    let (code, located) = bucket_location(&router, row.region, row.bucket).await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetBucketLocation({:?}) at {}'s endpoint must answer 200, got {code} \
         {located}",
        row.bucket, row.region
    );
    assert_eq!(
        output_value(&described, BUCKET_OUTPUT).as_deref(),
        Some(row.bucket),
        "case {case:?}: expected the stack to publish the bucket it created, got {described}"
    );

    // The integration the stack published is the one Amazon AppIntegrations holds, pulling from
    // the source the declaration composed and encrypted with the key THIS stack created.
    let id = output_value(&described, ID_OUTPUT)
        .unwrap_or_else(|| panic!("case {case:?}: no {ID_OUTPUT} output in {described}"));
    let arn = output_value(&described, ARN_OUTPUT)
        .unwrap_or_else(|| panic!("case {case:?}: no {ARN_OUTPUT} output in {described}"));
    let key_arn = output_value(&described, KEY_OUTPUT)
        .unwrap_or_else(|| panic!("case {case:?}: no {KEY_OUTPUT} output in {described}"));
    let (code, reported) = get_data_integration_in(&router, row.region, &id).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the published id {id:?} must resolve in AppIntegrations, got {code} with \
         {reported}"
    );
    for (member, expected) in [
        ("Arn", arn.as_str()),
        ("Name", row.name),
        ("SourceURI", row.resolved_source_uri.as_str()),
        ("KmsKey", key_arn.as_str()),
    ] {
        assert_eq!(
            reported.get(member).and_then(Value::as_str),
            Some(expected),
            "case {case:?}: expected {member} to report {expected:?}, got {reported}"
        );
    }
    assert!(
        key_arn.starts_with(&format!("arn:aws:kms:{}:", row.region)),
        "case {case:?}: expected the key the stack created in {}, got {key_arn:?}",
        row.region
    );

    // Deleting the stack takes both away again in the services that own them, which is what makes
    // the estate the stack's own rather than leftovers.
    let (code, deleted) = call_in(
        &router,
        row.region,
        "DeleteStack",
        &[member("StackName", row.stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DeleteStack must answer 200, got {code} {deleted}"
    );
    let redescribed = settled_stack(case, &router, row.region, row.stack).await;
    let settled = xml_text(&redescribed, "StackStatus");
    assert!(
        redescribed.is_empty() || settled.as_deref() == Some(status::DELETE_COMPLETE),
        "case {case:?}: the stack must be deleted, got {settled:?} because {:?}",
        stack_event_reasons(&router, row.region, row.stack).await
    );
    assert_eq!(
        listed_data_integrations_in(&router, row.region).await,
        Vec::new(),
        "case {case:?}: expected AppIntegrations to hold nothing once the stack is gone"
    );
    let (code, gone) = bucket_location(&router, row.region, row.bucket).await;
    assert_eq!(
        code, 404,
        "case {case:?}: the deleted stack's bucket must be gone from Amazon S3, got {code} {gone}"
    );
}

/// The rows of the second table: the same estate, with a source naming something BENEATH the
/// bucket — what Amazon AppIntegrations itself refuses.
fn refused_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a single key prefix under the bucket, in the Region of the reported run",
            region: "us-west-2",
            stack: "appint-prefixed-us-west-2",
            bucket: "appint-prefixed-us-west-2-bucket",
            name: "cfn-appint-prefixed-us-west-2",
            source_uri: json!({"Fn::Sub": format!("S3://${{{BUCKET_ID}}}/prefix")}),
            resolved_source_uri: "S3://appint-prefixed-us-west-2-bucket/prefix".to_string(),
        },
        Row {
            case: "a multi-segment key under the bucket, under the lower-case scheme",
            region: REGION,
            stack: "appint-prefixed-default",
            bucket: "appint-prefixed-default-bucket",
            name: "cfn-appint-prefixed-default",
            source_uri: json!({
                "Fn::Join": ["", ["s3://", {"Ref": BUCKET_ID}, "/accounts/2026/"]],
            }),
            resolved_source_uri: "s3://appint-prefixed-default-bucket/accounts/2026/".to_string(),
        },
        Row {
            case: "a prefix under the bucket, on the other side of the world",
            region: "ap-southeast-2",
            stack: "appint-prefixed-ap-southeast-2",
            bucket: "appint-prefixed-ap-southeast-2-bucket",
            name: "cfn-appint-prefixed-ap-southeast-2",
            source_uri: json!({"Fn::Sub": format!("S3://${{{BUCKET_ID}}}/raw")}),
            resolved_source_uri: "S3://appint-prefixed-ap-southeast-2-bucket/raw".to_string(),
        },
    ]
}

/// A `SourceURI` naming something beneath the bucket fails the INTEGRATION and nothing else: the
/// bucket it depends on came up first, and the one failed resource carries Amazon
/// AppIntegrations' own sentence.
#[tokio::test]
async fn a_source_under_the_bucket_fails_the_integration_and_not_the_bucket() {
    for row in refused_rows() {
        // BOXED, for the reason the completing table's rows are.
        Box::pin(only_the_integration_fails(&row)).await;
    }
}

async fn only_the_integration_fails(row: &Row) {
    let router = router();
    let case = row.case;
    create_the_stack(&router, row).await;

    let described = settled_stack(case, &router, row.region, row.stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::ROLLBACK_COMPLETE),
        "case {case:?}: the stack must roll back on AppIntegrations' refusal, got {described} \
         because {:?}",
        stack_event_reasons(&router, row.region, row.stack).await
    );

    // The failure is recorded against the INTEGRATION, once, and against neither of the two
    // resources it depends on: the bucket came up, and the rollback took it away again.
    let reason = failed_resource_reason(
        case,
        &router,
        row.region,
        row.stack,
        INTEGRATION_ID,
        CREATE_FAILED,
    )
    .await;
    let events = resource_statuses(&router, case, row.region, row.stack).await;
    for (logical_id, wanted) in [
        (INTEGRATION_ID, 1_usize),
        (BUCKET_ID, 0),
        (KEY_ID, 0),
    ] {
        let failures = statuses_of(&events, logical_id)
            .into_iter()
            .filter(|status| *status == CREATE_FAILED)
            .count();
        assert_eq!(
            failures, wanted,
            "case {case:?}: expected {wanted} {CREATE_FAILED} rows for {logical_id}, got \
             {failures} out of {events:?}"
        );
    }
    for logical_id in [BUCKET_ID, KEY_ID] {
        let reported = statuses_of(&events, logical_id);
        assert!(
            reported.contains(&CREATE_COMPLETE) && reported.contains(&DELETE_COMPLETE),
            "case {case:?}: expected {logical_id} to come up and then be rolled back, got \
             {reported:?}"
        );
    }

    // What the failed resource carries is the sentence AppIntegrations worded — the integration's
    // own name and the source the declaration resolved to — in the envelope a provider reports an
    // owning service's exception in, classified as a declaration at fault.
    let (quoted, class) = quoted_and_class(case, &reason);
    let wanted = source_under_the_bucket_message(row.name, &row.resolved_source_uri);
    assert!(
        quoted.starts_with(&wanted),
        "case {case:?}: expected the failed resource to quote {wanted:?}, got {quoted:?}"
    );
    assert_sdk_diagnostic_with_attempts(case, &quoted, APPINTEGRATIONS_SDK_NAME, 400);
    assert_eq!(
        class, INVALID_REQUEST,
        "case {case:?}: expected the class of a declaration at fault, got {class:?}"
    );

    // Nothing was created in the owning service, and the bucket the rollback removed is gone from
    // Amazon S3 as well, so the refused estate leaves nothing behind.
    assert_eq!(
        listed_data_integrations_in(&router, row.region).await,
        Vec::new(),
        "case {case:?}: expected AppIntegrations to hold no integration for a refused create"
    );
    let (code, gone) = bucket_location(&router, row.region, row.bucket).await;
    assert_eq!(
        code, 404,
        "case {case:?}: the rolled-back stack's bucket must be gone from Amazon S3, got {code} \
         {gone}"
    );
}
