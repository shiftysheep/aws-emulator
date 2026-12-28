// SPDX-License-Identifier: CC0-1.0

//! Amazon Translate's two resource types a stack declares, end to end: the parallel data
//! resource and the custom terminology exist in THAT service under the name the declaration
//! asked for, the values each type publishes are the ones that service reported, deleting the
//! stack takes them away — and a declared `S3Uri` the object store serves nothing at fails the
//! RESOURCE and rolls the stack back rather than being refused at submit.
//!
//! RULE: a resource type AWS publishes is one a template may declare, and a declaration of it is
//! DEPLOYED by calling the service that owns the type — so `Ref` resolves to the handle that
//! service reports for the resource, `Fn::GetAtt` carries what that service reported, the tags
//! CloudFormation gives the resource are really on it, and a refusal of the owning create is
//! the resource provider's own failure on the resource, never the `Template format error:
//! Unrecognized resource types` refusal a type CloudFormation does not know is answered with.
//!
//! The deploy rows differ along what the rule generalises over: which of the two types the
//! stack declares, what the resource is built from (an object in Amazon S3, a base64 file the
//! declaration carries), the format of that content, how many languages it declares, how many
//! tags the declaration gives the resource, and which published return value the output reads.
//!
//! Everything goes over the wire each service speaks through the router this suite builds — the
//! CloudFormation calls over its awsQuery wire, the Amazon Translate calls over that service's
//! own `awsJson1_1` wire, the uploads over Amazon S3's — so what is asserted is what a client
//! that deploys the template and then calls Amazon Translate observes.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, failed_resource_reason, member, quoted_and_class, settled_stack,
    settled_stack_status, stack_event_reasons, xml_text, REGION,
};
use crate::stack_lifecycle::output_value;

/// The two resource types under test.
const PARALLEL_DATA: &str = "AWS::Translate::ParallelData";
const TERMINOLOGY: &str = "AWS::Translate::Terminology";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes — so no row of
/// either table may ever see it.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// Amazon Translate's signing name, which is also its ARN namespace and its endpoint prefix
/// (that model's `sigv4Name` / `awsService.arnNamespace`).
const TRANSLATE: &str = "translate";

/// The `X-Amz-Target` prefix that service's operations are named under (its own
/// OPERATIONS.md, "Wire protocol").
const TARGET_PREFIX: &str = "AWSShineFrontendService_20170701";

/// The bucket the parallel data input files are uploaded to. Its name satisfies `S3Uri`'s
/// modelled pattern.
const BUCKET: &str = "translate-stack-input";

/// The `HandlerErrorCode` class a provider files a refused REQUEST under, which is what the
/// owning create's `InvalidRequestException` is reported as.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The sentence Amazon Translate refuses a create whose input object it cannot read with, which
/// a failed resource's reason carries verbatim.
const INPUT_BUCKET_NOT_FOUND: &str =
    "INPUT_BUCKET_NOT_FOUND: The provided input S3 bucket does not exist.";

/// The sentence that service answers a read of a parallel data resource it does not hold with.
const PARALLEL_DATA_ABSENT: &str = "INVALID_REQUEST: Parallel Data does not exist.";

/// The status Amazon Translate answers a resource-not-found refusal with: the 400 of a client
/// error, as its own API reference publishes it for that class, rather than the 404 the
/// modelled shape's `@httpError` declares.
const NOT_FOUND_STATUS: u16 = 400;

/// The key a stack of this suite carries its own tag under: CloudFormation propagates the
/// stack-level tags to the resources it creates, and both of these types' providers apply them.
const STACK_TAG_KEY: &str = "sim2real";

/// CloudFormation, the service that OWNS the declared types, and the object store a parallel
/// data resource's input file lives in — on ONE engine, as `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_translate_awsshinefrontendservice_20170701::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One Amazon Translate call over the `awsJson1_1` wire its model declares.
async fn translate(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let host = format!("{TRANSLATE}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{TRANSLATE}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Amazon Translate request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One path-style request to the emulator's Amazon S3 front door.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> u16 {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed Amazon S3 request");
    router.dispatch(request).await.status().as_u16()
}

/// Put the parallel data input file where a declaration's `S3Uri` names it.
async fn upload(router: &MultiServiceRouter, key: &str, file: &str) {
    let created = s3(router, "PUT", &format!("/{BUCKET}"), &[]).await;
    assert!(
        created == 200 || created == 409,
        "CreateBucket {BUCKET}: expected 200 or 409, got {created}"
    );
    let stored = s3(router, "PUT", &format!("/{BUCKET}/{key}"), file.as_bytes()).await;
    assert_eq!(stored, 200, "PutObject {key}: expected 200, got {stored}");
}

/// The error code `awsJson1_1` puts in `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The sentence a refusal carries, under either member spelling.
fn message(body: &Value) -> String {
    for member in ["message", "Message"] {
        if let Some(text) = body.get(member).and_then(Value::as_str) {
            return text.to_string();
        }
    }
    String::new()
}

/// The tags Amazon Translate holds on the resource `arn` names.
async fn held_tags(router: &MultiServiceRouter, arn: &str) -> Vec<(String, String)> {
    let (status, answered) = translate(
        router,
        "ListTagsForResource",
        &json!({ "ResourceArn": arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListTagsForResource for {arn}, got {status} with {answered}"
    );
    answered
        .get("Tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .map(|tag| {
                    (
                        tag.get("Key")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        tag.get("Value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Submit `template` as `stack_name`, carrying the stack's own tag, and answer the
/// `CreateStack` body: a type AWS publishes is ADMITTED, so this never sees the
/// template-format refusal — which is exactly the defect this suite pins.
async fn submitted(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack(
        router,
        stack_name,
        template,
        &[
            member("Tags.member.1.Key", STACK_TAG_KEY),
            member("Tags.member.1.Value", stack_name),
        ],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    body
}

/// A base64 CSV terminology file: `TerminologyData.File` is a blob, which `awsJson1_1` carries
/// base64-coded, and a template states it as that text.
fn base64_file(file: &str) -> String {
    aws_smithy_types::base64::encode(file.as_bytes())
}

/// One row of the deploy table: what the stack declares and what the owning service must then
/// report for it.
struct Deploy {
    case: &'static str,
    resource_type: &'static str,
    /// The object key the input file is uploaded to, for a parallel data resource.
    key: Option<&'static str>,
    /// The content the resource is built from, in `format`.
    file: &'static str,
    format: &'static str,
    source_language: &'static str,
    target_languages: &'static [&'static str],
    /// The tags the declaration gives the resource.
    tags: &'static [(&'static str, &'static str)],
}

fn deploy_rows() -> Vec<Deploy> {
    vec![
        Deploy {
            case: "a parallel data resource built from a CSV object, with two tags",
            resource_type: PARALLEL_DATA,
            key: Some("parallel-data/input.csv"),
            file: "en,es\nconference room,sala de reuniones\n",
            format: "CSV",
            source_language: "en",
            target_languages: &["es"],
            tags: &[("owner", "estate"), ("tier", "prod")],
        },
        Deploy {
            case: "a parallel data resource built from a TSV object declaring three languages",
            resource_type: PARALLEL_DATA,
            key: Some("parallel-data/input.tsv"),
            file: "en\tes\tfr\nhello\thola\tbonjour\n",
            format: "TSV",
            source_language: "en",
            target_languages: &["es", "fr"],
            tags: &[],
        },
        Deploy {
            case: "a custom terminology carrying its own CSV file, with one tag",
            resource_type: TERMINOLOGY,
            key: None,
            file: "en,es\nconference room,sala de reuniones\n",
            format: "CSV",
            source_language: "en",
            target_languages: &["es"],
            tags: &[("owner", "estate")],
        },
        Deploy {
            case: "a custom terminology carrying a TSV file declaring three languages",
            resource_type: TERMINOLOGY,
            key: None,
            file: "en\tes\tde\nwelcome\tbienvenido\twillkommen\n",
            format: "TSV",
            source_language: "en",
            target_languages: &["es", "de"],
            tags: &[],
        },
    ]
}

/// One declared resource as the `Resources` entry a template carries it as.
fn declaration(row: &Deploy, name: &str) -> Value {
    let mut properties = json!({ "Name": name, "Description": "declared by a template" });
    if row.resource_type == PARALLEL_DATA {
        properties["ParallelDataConfig"] = json!({
            "S3Uri": format!("s3://{BUCKET}/{}", row.key.unwrap_or_default()),
            "Format": row.format,
        });
    } else {
        properties["TerminologyData"] =
            json!({ "File": base64_file(row.file), "Format": row.format });
    }
    if !row.tags.is_empty() {
        properties["Tags"] = Value::Array(
            row.tags
                .iter()
                .map(|(key, value)| json!({ "Key": key, "Value": value }))
                .collect(),
        );
    }
    json!({ "Type": row.resource_type, "Properties": properties })
}

/// That service's own read of ONE resource of either type, by name.
async fn read_back(router: &MultiServiceRouter, resource_type: &str, name: &str) -> (u16, Value) {
    let operation = if resource_type == PARALLEL_DATA {
        "GetParallelData"
    } else {
        "GetTerminology"
    };
    translate(router, operation, &json!({ "Name": name })).await
}

/// The member that read answers the resource's properties under.
fn properties_member(resource_type: &str) -> &'static str {
    if resource_type == PARALLEL_DATA {
        "ParallelDataProperties"
    } else {
        "TerminologyProperties"
    }
}

/// RULE: a template declaring either `AWS::Translate::*` type is admitted, the resource is
/// created in Amazon Translate itself under the declared name, the stack publishes the ARN that
/// service reports for it as `Ref` and the values it reported as `Fn::GetAtt`, the resource
/// carries the declaration's tags beside the stack's own, and `DeleteStack` takes it away —
/// after which that service's own read of it answers its modelled 404.
#[tokio::test(flavor = "current_thread")]
async fn a_declared_translate_resource_is_created_read_back_and_deleted_in_that_service() {
    for (row_index, row) in deploy_rows().iter().enumerate() {
        let router = emulator();
        let case = row.case;
        if let Some(key) = row.key {
            upload(&router, key, row.file).await;
        }
        let stack = format!("translate-deploy-{row_index}");
        let name = format!("translate-{row_index}");
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": { "R": declaration(row, &name) },
            "Outputs": {
                "Ref": { "Value": { "Ref": "R" } },
                "Source": { "Value": { "Fn::GetAtt": ["R", "SourceLanguageCode"] } },
                "Targets": { "Value": { "Fn::GetAtt": ["R", "TargetLanguageCodes"] } },
            },
        })
        .to_string();

        submitted(&router, case, &stack, &template).await;
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let described = settled_stack(case, &router, REGION, &stack).await;

        // The resource really is in Amazon Translate, reported by that service's own read.
        let (status, read) = read_back(&router, row.resource_type, &name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Translate to hold {name}, got {status} with {read}"
        );
        let reported = read
            .get(properties_member(row.resource_type))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            reported.get("Name").and_then(Value::as_str),
            Some(name.as_str()),
            "case {case:?}: expected the read to name {name}, got {read}"
        );

        // `Ref` publishes the ARN that service reports for the resource.
        let published_ref = output_value(&described, "Ref");
        assert_eq!(
            published_ref.as_deref(),
            reported.get("Arn").and_then(Value::as_str),
            "case {case:?}: expected Ref to publish the ARN that service reports, got \
             {published_ref:?} against {read}"
        );

        // ...and `Fn::GetAtt` carries the languages that service read off the content.
        let published_source = output_value(&described, "Source");
        assert_eq!(
            published_source.as_deref(),
            Some(row.source_language),
            "case {case:?}: expected Fn::GetAtt SourceLanguageCode to publish {:?}, got \
             {published_source:?}",
            row.source_language
        );
        let published_targets = output_value(&described, "Targets").unwrap_or_default();
        assert_eq!(
            published_targets,
            row.target_languages.join(","),
            "case {case:?}: expected Fn::GetAtt TargetLanguageCodes to publish the target \
             languages, got {published_targets:?}"
        );

        // A parallel data resource's import is asynchronous, so the stack held its creation
        // open until that service reported it ACTIVE — which is what its `Status` publishes.
        if row.resource_type == PARALLEL_DATA {
            assert_eq!(
                reported.get("Status").and_then(Value::as_str),
                Some("ACTIVE"),
                "case {case:?}: expected the import to have finished before the stack completed, \
                 got {read}"
            );
            let listed = translate(&router, "ListParallelData", &json!({})).await.1;
            let names: Vec<String> = listed
                .get("ParallelDataPropertiesList")
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .filter_map(|entry| {
                            entry.get("Name").and_then(Value::as_str).map(ToString::to_string)
                        })
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                names.contains(&name),
                "case {case:?}: expected {name} in ListParallelData, got {names:?}"
            );
        }

        // The tags are the declaration's own BESIDE the stack-level tag CloudFormation
        // propagates and the three it records itself.
        let arn = published_ref.clone().unwrap_or_default();
        let held = held_tags(&router, &arn).await;
        for (key, value) in row.tags {
            assert!(
                held.iter()
                    .any(|(held_key, held_value)| held_key == key && held_value == value),
                "case {case:?}: expected the declared tag {key}={value} on {name}, got {held:?}"
            );
        }
        assert!(
            held.iter()
                .any(|(key, value)| key == STACK_TAG_KEY && *value == stack),
            "case {case:?}: expected the stack-level tag on {name}, got {held:?}"
        );

        // Deleting the stack takes the resource away: that service's own read then answers its
        // modelled 404.
        let (delete_status, delete_body) =
            call(&router, "DeleteStack", &[member("StackName", &stack)]).await;
        assert_eq!(
            delete_status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {delete_status} with \
             {delete_body}"
        );
        let deleted = settled_stack(case, &router, REGION, &stack).await;
        let settled = xml_text(&deleted, "StackStatus").unwrap_or_default();
        assert!(
            settled.is_empty() || settled == "DELETE_COMPLETE",
            "case {case:?}: expected the delete to complete, got {settled:?}"
        );
        let (gone_status, gone) = read_back(&router, row.resource_type, &name).await;
        assert_eq!(
            gone_status, NOT_FOUND_STATUS,
            "case {case:?}: expected Amazon Translate to hold {name} no longer, got {gone_status} \
             with {gone}"
        );
    }
}

/// RULE: a refusal of the owning create fails the RESOURCE and rolls the stack back, carrying
/// Amazon Translate's own sentence under the `InvalidRequest` class — never the template-format
/// refusal, and never a stack reported as created. After the rollback the name is absent from
/// that service entirely.
///
/// The rows differ along WHY the declared input object is not there: the bucket holds no such
/// key, and the bucket does not exist at all.
#[tokio::test(flavor = "current_thread")]
async fn a_parallel_data_resource_whose_input_object_is_absent_fails_and_rolls_back() {
    for (row_index, (case, s3_uri)) in [
        (
            "a key the bucket does not hold",
            format!("s3://{BUCKET}/parallel-data/absent.csv"),
        ),
        (
            "a bucket that does not exist",
            "s3://translate-stack-nowhere/input.csv".to_string(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        upload(&router, "parallel-data/other.csv", "en,es\nhello,hola\n").await;
        let stack = format!("translate-missing-{row_index}");
        let name = format!("translate-missing-{row_index}");
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": { "Pd": {
                "Type": PARALLEL_DATA,
                "Properties": {
                    "Name": name,
                    "ParallelDataConfig": { "S3Uri": s3_uri, "Format": "CSV" },
                },
            }},
            "Outputs": { "Ref": { "Value": { "Ref": "Pd" } } },
        })
        .to_string();

        submitted(&router, case, &stack, &template).await;
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "ROLLBACK_COMPLETE",
            "case {case:?}: expected the stack to roll back, got {reached} with reasons {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );

        let reason =
            failed_resource_reason(case, &router, REGION, &stack, "Pd", "CREATE_FAILED").await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert!(
            quoted.starts_with(INPUT_BUCKET_NOT_FOUND),
            "case {case:?}: expected the provider to quote Amazon Translate's own sentence, got \
             {quoted:?}"
        );
        assert!(
            quoted.contains(
                "(Service: Translate; Operation: CreateParallelData; Status Code: 400; \
                 Error Code: InvalidRequestException; Request ID: "
            ),
            "case {case:?}: expected that service's SDK diagnostic of the refused call, got \
             {quoted:?}"
        );
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the refused-request class, got {class:?}"
        );
        assert!(
            !reason.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected a resource failure rather than a template-format refusal, \
             got {reason:?}"
        );

        // Nothing was left behind for the failed resource: the name is absent from both the
        // listing and the read.
        let listed = translate(&router, "ListParallelData", &json!({})).await.1;
        let names: Vec<String> = listed
            .get("ParallelDataPropertiesList")
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| {
                        entry.get("Name").and_then(Value::as_str).map(ToString::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            !names.contains(&name),
            "case {case:?}: expected {name} to be absent from ListParallelData, got {names:?}"
        );
        let (status, absent) = translate(&router, "GetParallelData", &json!({ "Name": name })).await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: expected the read to answer {NOT_FOUND_STATUS}, got {status} with \
             {absent}"
        );
        assert_eq!(
            error_code(&absent),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {absent}"
        );
        assert_eq!(
            message(&absent),
            PARALLEL_DATA_ABSENT,
            "case {case:?}: expected that service's absent-resource sentence, got {absent}"
        );
    }
}
