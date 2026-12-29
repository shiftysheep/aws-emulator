// SPDX-License-Identifier: CC0-1.0

//! What a stack reports on the `*_FAILED` event of an `AWS::KinesisFirehose::DeliveryStream`
//! whose call AMAZON DATA FIREHOSE refused, end to end over the awsQuery wire.
//!
//! RULE under test: **a resource provider words no diagnosis of its own for a call the service
//! that owns the type refused — what the failed resource's `ResourceStatusReason` quotes is the
//! exception that provider's SDK raised: the owning service's own sentence followed by that
//! SDK's diagnostic of the call, naming the service as its own SDK names it, the HTTP status
//! that service answered, the id (and, where that service answers one, the EXTENDED id) of the
//! call and how many attempts the SDK made at it, ahead of the `RequestToken` and
//! `HandlerErrorCode` suffix CloudFormation adds — and it holds whichever call of the type was
//! refused and whatever the owning service refused about it.**
//!
//! Why it matters: tooling that attributes a failed deployment splits this reason on
//! ` (Service: ` to recover which service refused the call, with what HTTP status and under
//! which request id — a CDK diagnostic, a log-scraping runbook, the support case an operator
//! opens. A quote that closes straight after the service's own sentence carries none of that, so
//! a genuinely failed resource is attributable to no service, no status and no call at all.
//!
//! Amazon Data Firehose is the owning service here, so this suite mounts it beside
//! CloudFormation on a router of its OWN: the shared harness deliberately leaves it out, because
//! `unprovisioned_resources.rs` pins what a stack does when an owning service cannot be reached
//! at all. Amazon S3 and IAM hold the destination bucket and the delivery role every template
//! here declares.
//!
//! The rows differ along what the rule generalises over: WHAT the owning service refused about
//! the declared destination — a data processor missing the parameter its type cannot run
//! without, for TWO different processor types and two different parameters; a buffer below the
//! floor dynamic partitioning raises it to; an object asked to be both converted and compressed
//! — and WHICH call of the type ran into the refusal (the CREATE of the stream, and the in-place
//! UPDATE of one the stack already has). The control is an update the owning service ACCEPTS:
//! nothing refuses it, the stack reports the update complete, the resource records no failure
//! and Firehose itself reports the declared processor.
//!
//! Nothing here reads the wall clock or sleeps a span out: every wait polls for the CONDITION it
//! is waiting on under the harness's own generous deadline.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    create_stack, failed_resource_reason, is_a_request_id, member, quoted_and_class,
    resource_event_reason_in, settled_stack, xml_text, REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The SDK's own name for Amazon Data Firehose, as the exception its SDK raises states it: that
/// model's own `sdkId` (`smithy_query(query="service_info")` on that service's model — `sdkId:
/// "Firehose"`), which is neither its signing name (`firehose`) nor the `KinesisFirehose` its
/// resource types are spelled with.
const SDK_SERVICE: &str = "Service: Firehose";

/// The status Amazon Data Firehose answers a call whose argument it refuses with: the
/// `httpError` of its modelled `InvalidArgumentException`, which `CreateDeliveryStream` and
/// `UpdateDestination` both declare.
const REFUSED_REQUEST_STATUS: u16 = 400;

/// The `HandlerErrorCode` class such a refusal falls in — the owning service refused what the
/// declaration asked for. One of the CloudFormation model's own `HandlerErrorCode` values.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The logical id every template here gives its delivery stream.
const STREAM: &str = "Stream";

/// The trust policy every delivery role carries: Firehose assumes the role a destination names,
/// so the service principal has to be able to.
const FIREHOSE_TRUST: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"#,
    r#"{"Service":"firehose.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
);

/// CloudFormation, the service that OWNS the declared stream, and the two services holding the
/// destination bucket and the delivery role — on ONE engine, as `core/router/src/lib.rs` mounts
/// them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// AWS's sentence for a data processor that omits a parameter its type cannot run without: the
/// fixed text states the requirement, and the parameter and the processor type the declaration
/// named are its variable parts.
fn mandatory_parameter(parameter: &str, processor_type: &str) -> String {
    format!("{parameter} is required when {processor_type} processor is used.")
}

/// AWS's sentence for a destination that partitions its objects dynamically out of a buffer
/// below the floor that feature raises the hint to: the member the request carried the hint at
/// and the quantity it has to reach are its variable parts.
fn dynamic_partitioning_floor(member: &str, floor: &str) -> String {
    format!("{member} must be at least {floor} when Dynamic Partitioning is enabled.")
}

/// AWS's sentence for a destination that converts its records AND asks for the delivered object
/// to be compressed. Wholly fixed text: the fault is the combination, not the format named.
const CONVERSION_COMPRESSION: &str = concat!(
    "The S3 destination's compression format must be set to UNCOMPRESSED when data format ",
    "conversion is enabled. To enable compression within the converted output format, set the ",
    "appropriate serialization option in the output format configuration.",
);

/// The smallest `BufferingHints.SizeInMBs` a dynamically partitioned destination is buffered to,
/// above the 1 MiB the member's own range admits — a floor of the service, stated in the
/// sentence it refuses a smaller buffer with.
const DYNAMIC_PARTITIONING_SIZE_FLOOR: u32 = 64;

/// One stack whose delivery stream Amazon Data Firehose refuses to create.
struct Row {
    case: &'static str,
    /// The stack this row deploys, which the bucket and the stream it declares are named after.
    stack: &'static str,
    /// The destination members this row adds to the base destination — what the owning service
    /// refuses.
    refused: Value,
    /// The sentence Firehose itself words for that refusal, which the quoted exception opens
    /// with.
    says: String,
}

/// A `ProcessingConfiguration` whose single processor omits a parameter its type requires.
fn lambda_without_its_arn() -> Value {
    json!({
        "ProcessingConfiguration": {
            "Enabled": true,
            "Processors": [{
                "Type": "Lambda",
                "Parameters": [
                    { "ParameterName": "BufferIntervalInSeconds", "ParameterValue": "60" },
                    { "ParameterName": "BufferSizeInMBs", "ParameterValue": "1" }
                ]
            }]
        }
    })
}

/// The same shape for the de-aggregation processor, whose own mandatory parameter is another
/// one.
fn de_aggregation_without_its_sub_record_type() -> Value {
    json!({
        "ProcessingConfiguration": {
            "Enabled": true,
            "Processors": [{ "Type": "RecordDeAggregation" }]
        }
    })
}

/// A destination that partitions dynamically out of the smallest buffer its member admits.
fn dynamic_partitioning_below_the_floor() -> Value {
    json!({
        "DynamicPartitioningConfiguration": { "Enabled": true },
        "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 60 }
    })
}

/// A destination that converts its records and asks for the delivered object to be compressed.
fn converted_and_compressed() -> Value {
    json!({
        "DataFormatConversionConfiguration": { "Enabled": true },
        "CompressionFormat": "GZIP"
    })
}

/// Every refusal of the class the rule covers, one row each.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Lambda processor declared with no LambdaArn parameter",
            stack: "fh-diag-lambda-arn",
            refused: lambda_without_its_arn(),
            says: mandatory_parameter("LambdaArn", "Lambda"),
        },
        Row {
            case: "a RecordDeAggregation processor declared with no SubRecordType parameter",
            stack: "fh-diag-sub-record",
            refused: de_aggregation_without_its_sub_record_type(),
            says: mandatory_parameter("SubRecordType", "RecordDeAggregation"),
        },
        Row {
            case: "dynamic partitioning out of a buffer below the floor it raises the hint to",
            stack: "fh-diag-partition-floor",
            refused: dynamic_partitioning_below_the_floor(),
            says: dynamic_partitioning_floor(
                "BufferingHints.SizeInMBs",
                &DYNAMIC_PARTITIONING_SIZE_FLOOR.to_string(),
            ),
        },
        Row {
            case: "a converted object the destination also asks Firehose to compress",
            stack: "fh-diag-converted-compressed",
            refused: converted_and_compressed(),
            says: CONVERSION_COMPRESSION.to_string(),
        },
    ]
}

/// A template declaring the destination bucket, the delivery role and one stream whose extended
/// Amazon S3 destination is a configuration Firehose accepts with `added` merged into it — so
/// what a stack fails on is only what `added` states.
fn template(stack: &str, added: &Value) -> String {
    let mut destination = json!({
        "BucketARN": { "Fn::GetAtt": ["Bucket", "Arn"] },
        "RoleARN": { "Fn::GetAtt": ["DeliveryRole", "Arn"] },
        "Prefix": "data/",
        "CompressionFormat": "UNCOMPRESSED"
    });
    for (name, value) in added.as_object().into_iter().flatten() {
        destination[name.as_str()] = value.clone();
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Bucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": format!("{stack}-data") }
            },
            "DeliveryRole": {
                "Type": "AWS::IAM::Role",
                "Properties": { "AssumeRolePolicyDocument": FIREHOSE_TRUST }
            },
            // The logical id is [`STREAM`], which every assertion below reads events by.
            "Stream": {
                "Type": "AWS::KinesisFirehose::DeliveryStream",
                "Properties": {
                    "DeliveryStreamName": format!("{stack}-stream"),
                    "DeliveryStreamType": "DirectPut",
                    "ExtendedS3DestinationConfiguration": destination
                }
            }
        }
    })
    .to_string()
}

/// The capability a template declaring an IAM role is deployed with.
fn named_iam() -> Vec<(String, String)> {
    vec![member("Capabilities.member.1", "CAPABILITY_IAM")]
}

/// Submit `template` as a change to `stack`, keeping the failed state where `keep_failed` asks
/// for it, and asserting the submission itself was accepted.
async fn update_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
    keep_failed: bool,
) {
    let mut members = vec![
        member("StackName", stack),
        member("TemplateBody", template),
        member("Capabilities.member.1", "CAPABILITY_IAM"),
    ];
    if keep_failed {
        members.push(member("DisableRollback", "true"));
    }
    let (code, body) = crate::harness::call(router, "UpdateStack", &members).await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must answer 200, got {code} {body}"
    );
}

/// The `StackStatus` `stack` settled in.
async fn settled_status(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let described = settled_stack(case, router, REGION, stack).await;
    xml_text(&described, "StackStatus").unwrap_or_else(|| {
        panic!("case {case:?}: expected DescribeStacks to report a status, got {described}")
    })
}

/// Hold one quoted exception to the shape an Amazon Data Firehose SDK raises: that service's own
/// sentence, then the diagnostic of the refused call — the SDK's name for the service, the HTTP
/// status it answered, the id and the extended id of the call, and the attempts that SDK made at
/// it. Answers the sentence and the id of the call.
///
/// Not `harness::assert_sdk_diagnostic_with_attempts`: that reading requires the envelope to
/// carry the service, the status and ONE id, where this service's answers carry an extended
/// request id beside the request id and its SDK states both.
fn asserted_sentence_and_call(case: &str, quoted: &str, status: u16) -> (String, String) {
    let (sentence, diagnostic) = quoted.split_once(" (Service: ").unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the SDK diagnostic inside the quoted exception, after the \
             service's own sentence, got {quoted:?}"
        )
    });
    assert!(
        !sentence.trim().is_empty(),
        "case {case:?}: expected the service's own sentence ahead of the diagnostic, got \
         {quoted:?}"
    );
    let (envelope, attempts) = diagnostic.split_once(") (SDK Attempt Count: ").unwrap_or_else(|| {
        panic!("case {case:?}: expected the attempts the SDK made at the call, got {quoted:?}")
    });
    let attempts = attempts.strip_suffix(')').unwrap_or(attempts);
    assert!(
        attempts.parse::<u32>().is_ok_and(|made| made >= 1),
        "case {case:?}: expected the attempts the SDK made at the call, got {attempts:?}"
    );

    let fields: Vec<&str> = envelope.split(", ").collect();
    assert_eq!(
        fields.len(),
        4,
        "case {case:?}: expected the service, the status and both ids and nothing else, got \
         {envelope:?}"
    );
    assert_eq!(
        format!("Service: {}", fields[0]),
        SDK_SERVICE,
        "case {case:?}: expected the SDK's own name for the service, got {:?}",
        fields[0]
    );
    assert_eq!(
        fields[1],
        format!("Status Code: {status}"),
        "case {case:?}: expected the status the owning service answered, got {:?}",
        fields[1]
    );
    let request_id = fields[2]
        .strip_prefix("Request ID: ")
        .unwrap_or_else(|| panic!("case {case:?}: expected a Request ID, got {:?}", fields[2]));
    assert!(
        is_a_request_id(request_id),
        "case {case:?}: expected the id of the call in the form that service's answers carry, \
         got {request_id:?}"
    );
    let extended = fields[3]
        .strip_prefix("Extended Request ID: ")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the extended id that service answers, got {:?}",
                fields[3]
            )
        });
    assert!(
        !extended.is_empty() && extended.chars().all(|held| held.is_ascii_alphanumeric()),
        "case {case:?}: expected an opaque extended request id, got {extended:?}"
    );
    (sentence.to_string(), request_id.to_string())
}

/// The extended Amazon S3 destination Amazon Data Firehose itself reports for the stream `name`
/// — the configuration in force — read through that service's own `awsJson1_1` wire, over this
/// target's one spelling of such a request ([`crate::harness::firehose`]).
async fn reported_destination(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let (code, document) = crate::harness::firehose(
        router,
        REGION,
        "DescribeDeliveryStream",
        &json!({ "DeliveryStreamName": name }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeDeliveryStream({name}) must answer 200, got {code} {document}"
    );
    document["DeliveryStreamDescription"]["Destinations"][0]["ExtendedS3DestinationDescription"]
        .clone()
}

#[tokio::test]
async fn a_create_firehose_refuses_reports_the_firehose_sdk_exception() {
    let router = emulator();
    let rows = rows();

    // Every stack is submitted before any of them is awaited, so the suite spends ONE
    // provisioning span rather than one per row.
    for row in &rows {
        let (code, created) = create_stack(
            &router,
            row.stack,
            &template(row.stack, &row.refused),
            &named_iam(),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {:?}: CreateStack must answer 200, got {code} {created}",
            row.case
        );
    }

    let mut calls: Vec<(&str, String)> = Vec::new();
    for row in &rows {
        let case = row.case;
        let settled = settled_status(&router, case, row.stack).await;
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the refused create to roll back, got {settled:?}"
        );

        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.stack,
            STREAM,
            resource_status::CREATE_FAILED,
        )
        .await;
        let (quoted, class) = quoted_and_class(case, &reason);
        let (sentence, request_id) =
            asserted_sentence_and_call(case, &quoted, REFUSED_REQUEST_STATUS);
        assert_eq!(
            sentence, row.says,
            "case {case:?}: expected the sentence Firehose words for what it refused, got \
             {sentence:?} in {reason:?}"
        );
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the class a refusal of the request falls in, got {class:?} \
             in {reason:?}"
        );
        calls.push((case, request_id));
    }

    // The id in the diagnostic identifies the refused CALL, so no two rows report the same one:
    // an id frozen into the wording would identify nothing.
    for (position, (case, id)) in calls.iter().enumerate() {
        assert!(
            !calls[..position].iter().any(|(_, seen)| seen == id),
            "case {case:?}: expected each refused call's own Request ID, got {calls:?}"
        );
    }
}

/// The same rule on the in-place UPDATE of a stream the stack already has: the reason does not
/// depend on which call of the provider ran into the refusal, and the stream keeps the
/// destination that was in force.
#[tokio::test]
async fn an_update_firehose_refuses_reports_the_same_exception_and_changes_nothing() {
    let case = "a deployed stream re-declared with a Lambda processor carrying no LambdaArn";
    let stack = "fh-diag-update-refused";
    let stream = format!("{stack}-stream");
    let router = emulator();

    let (code, created) = create_stack(
        &router,
        stack,
        &template(stack, &json!({})),
        &named_iam(),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let settled = settled_status(&router, case, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the stream to be created, got {settled:?}"
    );
    let before = reported_destination(&router, case, &stream).await;

    update_stack(
        &router,
        case,
        stack,
        &template(stack, &lambda_without_its_arn()),
        true,
    )
    .await;
    let settled = settled_status(&router, case, stack).await;
    assert_eq!(
        settled,
        status::UPDATE_FAILED,
        "case {case:?}: expected the refused update to leave the stack UPDATE_FAILED, got \
         {settled:?}"
    );

    let reason = failed_resource_reason(
        case,
        &router,
        REGION,
        stack,
        STREAM,
        resource_status::UPDATE_FAILED,
    )
    .await;
    let (quoted, class) = quoted_and_class(case, &reason);
    let (sentence, _) = asserted_sentence_and_call(case, &quoted, REFUSED_REQUEST_STATUS);
    assert_eq!(
        sentence,
        mandatory_parameter("LambdaArn", "Lambda"),
        "case {case:?}: expected the sentence Firehose words for what it refused, got \
         {sentence:?} in {reason:?}"
    );
    assert_eq!(
        class, INVALID_REQUEST,
        "case {case:?}: expected the class a refusal of the request falls in, got {class:?} in \
         {reason:?}"
    );

    // Nothing of the refused declaration reached the stream: Firehose still reports the
    // destination that was in force.
    let after = reported_destination(&router, case, &stream).await;
    assert_eq!(
        after, before,
        "case {case:?}: expected Firehose to still report the destination in force, got {after}"
    );
}

/// The CONTROL: the same update with the parameter the processor type requires PRESENT. Nothing
/// refuses it, so the stack reports the update complete, the resource records no failure and
/// Firehose itself reports the declared processor — which is what makes each row above a refusal
/// of one named argument rather than a deployment that fails whatever it declares.
#[tokio::test]
async fn an_update_firehose_accepts_is_applied_and_reports_no_refusal() {
    let case = "a deployed stream re-declared with a Lambda processor carrying its LambdaArn";
    let stack = "fh-diag-update-accepted";
    let stream = format!("{stack}-stream");
    let function = "arn:aws:lambda:us-east-1:000000000000:function:fh-diag-processor";
    let router = emulator();

    let (code, created) = create_stack(
        &router,
        stack,
        &template(stack, &json!({})),
        &named_iam(),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let settled = settled_status(&router, case, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the stream to be created, got {settled:?}"
    );

    let complete = json!({
        "ProcessingConfiguration": {
            "Enabled": true,
            "Processors": [{
                "Type": "Lambda",
                "Parameters": [{ "ParameterName": "LambdaArn", "ParameterValue": function }]
            }]
        }
    });
    update_stack(&router, case, stack, &template(stack, &complete), false).await;
    let settled = settled_status(&router, case, stack).await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the accepted update to complete, got {settled:?}"
    );
    let failed = resource_event_reason_in(
        &router,
        REGION,
        stack,
        STREAM,
        resource_status::UPDATE_FAILED,
    )
    .await;
    assert!(
        failed.is_empty(),
        "case {case:?}: expected no refused update, got {failed:?}"
    );

    let destination = reported_destination(&router, case, &stream).await;
    let named: Vec<String> = destination["ProcessingConfiguration"]["Processors"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|processor| processor["Parameters"].as_array().into_iter().flatten())
        .filter(|parameter| parameter["ParameterName"] == json!("LambdaArn"))
        .filter_map(|parameter| parameter["ParameterValue"].as_str().map(str::to_string))
        .collect();
    assert_eq!(
        named,
        vec![function.to_string()],
        "case {case:?}: expected Firehose to report the declared processor for {stream}, got \
         {destination}"
    );
}
