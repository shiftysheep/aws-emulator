// SPDX-License-Identifier: CC0-1.0

//! Amazon Comprehend's custom DOCUMENT CLASSIFIER as a stack declares it, end to end: the model
//! is trained in THAT service from the labelled documents the declaration points it at, the stack
//! holds its own creation open until that service reports the model trained, `Ref` and
//! `Fn::GetAtt Arn` publish the ARN that service answered — and deleting the stack takes the
//! classifier away.
//!
//! RULE: a resource type AWS publishes is one a template may declare, and a declaration of it is
//! DEPLOYED by calling the service that OWNS the type — so `Ref` resolves to the handle that
//! service reports for the resource, `Fn::GetAtt` carries what that service reported, and a stack
//! reports the resource created only once that service reports it usable; never the
//! `Template format error: Unrecognized resource types` refusal a type CloudFormation does not
//! know is answered with.
//!
//! The deploy rows differ along what the rule generalises over: the MODE the classifier is
//! trained in (`MULTI_CLASS`, `MULTI_LABEL`), whether the declaration names a `VersionName` —
//! which changes the shape of the ARN the type publishes — how many labelled documents the
//! corpus holds, the language the documents are in, and how many tags the declaration gives the
//! resource.
//!
//! Everything goes over the wire each service speaks through the router this suite builds — the
//! CloudFormation calls over its awsQuery wire, the Amazon Comprehend calls over that service's
//! own `awsJson1_1` wire, the uploads over Amazon S3's — so what is asserted is what a client
//! that deploys the template and then calls Amazon Comprehend observes.
//!
//! Every wait here polls the condition the harness's own waiter polls; nothing sleeps for a span
//! or asserts how long a step took.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, settled_stack, settled_stack_status, stack_event_reasons, xml_text,
    REGION,
};
use crate::stack_lifecycle::output_value;

/// The resource type under test.
const DOCUMENT_CLASSIFIER: &str = "AWS::Comprehend::DocumentClassifier";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes — so no assertion
/// below may ever see it.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// Amazon Comprehend's signing name, which is also its ARN namespace and its endpoint prefix
/// (that model's `sigv4Name` / `awsService.arnNamespace`).
const COMPREHEND: &str = "comprehend";

/// The `X-Amz-Target` prefix that service's operations are named under (its service shape,
/// `Comprehend_20171127`).
const TARGET_PREFIX: &str = "Comprehend_20171127";

/// The bucket the training corpora are uploaded to.
const BUCKET: &str = "comprehend-stack-training";

/// The two statuses `DocumentClassifierProperties$Status` documents a trained model in: "if the
/// status is `TRAINED` the classifier is ready to use", and a `TRAINED_WITH_WARNINGS` classifier
/// "training succeeded, but you should review the warnings". Either is a model a classification
/// request may name, so the stack's creation is finished in either.
const TRAINED: &str = "TRAINED";
const TRAINED_WITH_WARNING: &str = "TRAINED_WITH_WARNING";

/// The status Amazon Comprehend answers a read of a classifier it does not hold with: the 400 of
/// a client error, as its own API reference publishes it for that class, rather than the 404 the
/// modelled shape's `@httpError` declares. The CODE is what identifies the class.
const NOT_FOUND_STATUS: u16 = 400;

/// The key a stack of this suite carries its own tag under: CloudFormation propagates the
/// stack-level tags to the resources it creates, and this type's provider applies them.
const STACK_TAG_KEY: &str = "sim2real";

/// The IAM role the declaration names as the one that grants Amazon Comprehend read access to
/// the training data, in the form `IamRoleArn`'s own pattern requires
/// (`^arn:aws(-[^:]+)?:iam::[0-9]{12}:role/.+$`), built from the account the engine mints rather
/// than from a literal.
fn data_access_role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/comprehend-training",
        engine::emulator_account_id()
    )
}

/// CloudFormation, the service that OWNS the declared type, and the object store the training
/// corpus lives in — on ONE engine, as `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_comprehend_comprehend_20171127::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One Amazon Comprehend call over the `awsJson1_1` wire its model declares.
async fn comprehend(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let host = format!("{COMPREHEND}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{COMPREHEND}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Amazon Comprehend request");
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

/// Put the training corpus where a declaration's `S3Uri` names it.
async fn upload(router: &MultiServiceRouter, key: &str, corpus: &str) {
    let created = s3(router, "PUT", &format!("/{BUCKET}"), &[]).await;
    assert!(
        created == 200 || created == 409,
        "CreateBucket {BUCKET}: expected 200 or 409, got {created}"
    );
    let stored = s3(router, "PUT", &format!("/{BUCKET}/{key}"), corpus.as_bytes()).await;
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

/// One row of the deploy table: what the stack declares and what Amazon Comprehend must then
/// report for it.
struct Deploy {
    case: &'static str,
    /// The mode the classifier is trained in, or `None` for a declaration that states none.
    mode: Option<&'static str>,
    /// The version name the declaration gives the model, or `None` for an unversioned one.
    version: Option<&'static str>,
    language: &'static str,
    /// The labelled documents the corpus holds, one `label,document` row each — the
    /// `COMPREHEND_CSV` layout that format documents.
    rows: &'static [&'static str],
    /// The tags the declaration gives the resource.
    tags: &'static [(&'static str, &'static str)],
}

/// The rows of the deploy table, differing along the mode, the version name, the language, the
/// size of the corpus and the tag set.
fn deploy_rows() -> Vec<Deploy> {
    vec![
        Deploy {
            case: "a multi-class classifier with no version name and two tags",
            mode: Some("MULTI_CLASS"),
            version: None,
            language: "en",
            rows: &[
                "BILLING,I was charged twice for the same subscription",
                "BILLING,please refund the duplicate charge on my card",
                "BILLING,the invoice total does not match my plan",
                "SHIPPING,the parcel never arrived at my address",
                "SHIPPING,my delivery is late and tracking is stuck",
                "SHIPPING,the courier left the box with a neighbour",
            ],
            tags: &[("owner", "estate"), ("tier", "prod")],
        },
        Deploy {
            case: "a multi-label classifier carrying a version name, trained on a larger corpus",
            mode: Some("MULTI_LABEL"),
            version: Some("v2"),
            language: "en",
            rows: &[
                "BILLING|URGENT,charged twice and I need the refund today",
                "BILLING,the invoice total does not match my plan",
                "BILLING,please refund the duplicate charge on my card",
                "SHIPPING|URGENT,the parcel is lost and the event is tomorrow",
                "SHIPPING,the parcel never arrived at my address",
                "SHIPPING,my delivery is late and tracking is stuck",
                "ACCOUNT,I cannot sign in to my account any more",
                "ACCOUNT,please change the email address on my account",
                "ACCOUNT|URGENT,my account was locked out before a deadline",
                "BILLING|ACCOUNT,the plan on my account is billed at the wrong rate",
                "SHIPPING,the courier left the box with a neighbour",
                "ACCOUNT,my password reset link never arrived",
            ],
            tags: &[],
        },
        Deploy {
            case: "a classifier stating no mode, over documents in another language, with one tag",
            mode: None,
            version: None,
            language: "es",
            rows: &[
                "FACTURACION,me han cobrado dos veces la misma suscripcion",
                "FACTURACION,el total de la factura no coincide con mi plan",
                "ENVIO,el paquete nunca llego a mi direccion",
                "ENVIO,mi entrega va con retraso y el seguimiento no avanza",
            ],
            tags: &[("owner", "estate")],
        },
    ]
}

/// The `Properties` document one row declares.
fn declaration(row: &Deploy, name: &str, key: &str) -> Value {
    let mut properties = json!({
        "DocumentClassifierName": name,
        "DataAccessRoleArn": data_access_role_arn(),
        "LanguageCode": row.language,
        "InputDataConfig": {
            "S3Uri": format!("s3://{BUCKET}/{key}"),
            "DataFormat": "COMPREHEND_CSV",
        },
    });
    if let Some(mode) = row.mode {
        properties["Mode"] = json!(mode);
    }
    if let Some(version) = row.version {
        properties["VersionName"] = json!(version);
    }
    if !row.tags.is_empty() {
        properties["Tags"] = Value::Array(
            row.tags
                .iter()
                .map(|(key, value)| json!({ "Key": key, "Value": value }))
                .collect(),
        );
    }
    json!({ "Type": DOCUMENT_CLASSIFIER, "Properties": properties })
}

/// The ARN Amazon Comprehend names the classifier by, as that service's own
/// `DocumentClassifierArn` pattern spells it — built here from the account the engine mints, so
/// the expectation is not a literal of one run.
fn expected_arn(name: &str, version: Option<&str>) -> String {
    let path = match version {
        Some(version) => format!("document-classifier/{name}/version/{version}"),
        None => format!("document-classifier/{name}"),
    };
    format!(
        "arn:aws:comprehend:{REGION}:{}:{path}",
        engine::emulator_account_id()
    )
}

/// Amazon Comprehend's own read of ONE classifier, by the ARN the stack published.
async fn read_back(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    comprehend(
        router,
        "DescribeDocumentClassifier",
        &json!({ "DocumentClassifierArn": arn }),
    )
    .await
}

/// The tags Amazon Comprehend holds on the resource `arn` names.
async fn held_tags(router: &MultiServiceRouter, arn: &str) -> Vec<(String, String)> {
    let (status, answered) = comprehend(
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

/// RULE: a template declaring `AWS::Comprehend::DocumentClassifier` is admitted, the classifier is
/// trained in Amazon Comprehend itself from the corpus the declaration points it at, the stack
/// publishes the ARN that service reports for it as `Ref` and as `Fn::GetAtt Arn`, the resource
/// carries the declaration's tags beside the stack's own, and `DeleteStack` takes it away — after
/// which that service's own read of it answers its modelled 404.
#[tokio::test(flavor = "current_thread")]
async fn a_declared_document_classifier_is_trained_read_back_and_deleted_in_that_service() {
    for (row_index, row) in deploy_rows().iter().enumerate() {
        let router = emulator();
        let case = row.case;
        let key = format!("training/corpus-{row_index}.csv");
        let corpus = format!("{}\n", row.rows.join("\n"));
        upload(&router, &key, &corpus).await;

        let stack = format!("comprehend-deploy-{row_index}");
        let name = format!("comprehend-classifier-{row_index}");
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": { "Classifier": declaration(row, &name, &key) },
            "Outputs": {
                "Ref": { "Value": { "Ref": "Classifier" } },
                "Arn": { "Value": { "Fn::GetAtt": ["Classifier", "Arn"] } },
            },
        })
        .to_string();

        let (status, body) = create_stack(
            &router,
            &stack,
            &template,
            &[
                member("Tags.member.1.Key", STACK_TAG_KEY),
                member("Tags.member.1.Value", &stack),
            ],
        )
        .await;
        assert!(
            !body.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
             {body}"
        );
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let described = settled_stack(case, &router, REGION, &stack).await;

        // `Ref` and `Fn::GetAtt Arn` both publish the ARN that service names the classifier by,
        // which carries the version name when the declaration states one.
        let wanted_arn = expected_arn(&name, row.version);
        let published_ref = output_value(&described, "Ref").unwrap_or_default();
        assert_eq!(
            published_ref, wanted_arn,
            "case {case:?}: expected Ref to publish {wanted_arn:?}, got {published_ref:?}"
        );
        let published_arn = output_value(&described, "Arn").unwrap_or_default();
        assert_eq!(
            published_arn, wanted_arn,
            "case {case:?}: expected Fn::GetAtt Arn to publish {wanted_arn:?}, got \
             {published_arn:?}"
        );

        // The classifier really is in Amazon Comprehend, reported by that service's own read —
        // and the stack held its creation open until that service reported the model trained.
        let (read_status, read) = read_back(&router, &published_ref).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: expected Amazon Comprehend to hold {published_ref}, got {read_status} \
             with {read}"
        );
        let reported = read
            .get("DocumentClassifierProperties")
            .cloned()
            .unwrap_or(Value::Null);
        let reported_status = reported
            .get("Status")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            reported_status == TRAINED || reported_status == TRAINED_WITH_WARNING,
            "case {case:?}: expected the training to have finished before the stack completed, \
             got {reported_status:?} in {read}"
        );
        assert_eq!(
            reported.get("LanguageCode").and_then(Value::as_str),
            Some(row.language),
            "case {case:?}: expected the declared language {:?}, got {read}",
            row.language
        );
        assert_eq!(
            reported.get("Mode").and_then(Value::as_str),
            Some(row.mode.unwrap_or("MULTI_CLASS")),
            "case {case:?}: expected the declared mode, got {read}"
        );
        assert_eq!(
            reported
                .get("InputDataConfig")
                .and_then(|config| config.get("S3Uri"))
                .and_then(Value::as_str),
            Some(format!("s3://{BUCKET}/{key}").as_str()),
            "case {case:?}: expected the declared training location, got {read}"
        );
        assert_eq!(
            reported.get("VersionName").and_then(Value::as_str),
            row.version,
            "case {case:?}: expected the declared version name {:?}, got {read}",
            row.version
        );
        // The model was really FITTED on the corpus: the documents that service reports it
        // trained on, together with the share it held back to test the model
        // ("Amazon Comprehend uses 10 percent of your training documents to test the custom
        // classifier"), account for every labelled row the corpus holds.
        let metadata = reported
            .get("ClassifierMetadata")
            .cloned()
            .unwrap_or(Value::Null);
        let trained = metadata
            .get("NumberOfTrainedDocuments")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let tested = metadata
            .get("NumberOfTestDocuments")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        assert_eq!(
            trained + tested,
            row.rows.len() as u64,
            "case {case:?}: expected {} labelled documents to have been read, got {trained} \
             trained and {tested} tested in {read}",
            row.rows.len()
        );
        assert!(
            trained > 0,
            "case {case:?}: expected a model fitted on real documents, got {read}"
        );

        // The tags are the declaration's own BESIDE the stack-level tag CloudFormation
        // propagates.
        let held = held_tags(&router, &published_ref).await;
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

        // Deleting the stack takes the classifier away: that service's own read then answers its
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
            "case {case:?}: expected the delete to complete, got {settled:?} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let (gone_status, gone) = read_back(&router, &published_ref).await;
        assert_eq!(
            gone_status, NOT_FOUND_STATUS,
            "case {case:?}: expected Amazon Comprehend to hold {published_ref} no longer, got \
             {gone_status} with {gone}"
        );
        assert_eq!(
            error_code(&gone),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {gone}"
        );
    }
}

/// RULE: a declaration whose training data the owning service cannot read is reported by THAT
/// service — the classifier ends in the status it reports for a training that produced no model,
/// so the stack's resource FAILS and the stack rolls back rather than reporting a trained model.
///
/// The rows differ along WHY nothing could be trained from the declared location: the bucket holds
/// no such key, and the bucket does not exist at all.
#[tokio::test(flavor = "current_thread")]
async fn a_classifier_whose_training_data_is_absent_fails_and_rolls_back() {
    for (row_index, (case, s3_uri)) in [
        (
            "a key the bucket does not hold",
            format!("s3://{BUCKET}/training/absent.csv"),
        ),
        (
            "a bucket that does not exist",
            "s3://comprehend-stack-nowhere/training/corpus.csv".to_string(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        upload(
            &router,
            "training/other.csv",
            "BILLING,charged twice\nSHIPPING,never arrived\n",
        )
        .await;
        let stack = format!("comprehend-absent-{row_index}");
        let name = format!("comprehend-absent-{row_index}");
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": { "Classifier": {
                "Type": DOCUMENT_CLASSIFIER,
                "Properties": {
                    "DocumentClassifierName": name,
                    "DataAccessRoleArn": data_access_role_arn(),
                    "LanguageCode": "en",
                    "InputDataConfig": { "S3Uri": s3_uri, "DataFormat": "COMPREHEND_CSV" },
                },
            }},
            "Outputs": { "Ref": { "Value": { "Ref": "Classifier" } } },
        })
        .to_string();

        let (status, body) = create_stack(&router, &stack, &template, &[]).await;
        assert!(
            !body.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
             {body}"
        );
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "ROLLBACK_COMPLETE",
            "case {case:?}: expected the stack to roll back, got {reached} with reasons {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let reasons = stack_event_reasons(&router, REGION, &stack).await;
        assert!(
            reasons
                .iter()
                .any(|reason| reason.contains("Could not read the training documents from")),
            "case {case:?}: expected the owning service's own account of the training, got \
             {reasons:?}"
        );
        assert!(
            !reasons
                .iter()
                .any(|reason| reason.contains(UNRECOGNIZED_TYPES)),
            "case {case:?}: expected a resource failure rather than a template-format refusal, \
             got {reasons:?}"
        );

        // Nothing is left behind for the failed resource: the rollback deleted the classifier the
        // create had already recorded, so that service answers its own absent-resource refusal.
        let (gone_status, gone) = read_back(&router, &expected_arn(&name, None)).await;
        assert_eq!(
            error_code(&gone),
            "ResourceNotFoundException",
            "case {case:?}: expected Amazon Comprehend to hold no classifier for {name}, got \
             {gone_status} with {gone}"
        );
        assert_eq!(
            gone_status, NOT_FOUND_STATUS,
            "case {case:?}: expected Amazon Comprehend to hold no classifier for {name}, got \
             {gone_status} with {gone}"
        );
    }
}
