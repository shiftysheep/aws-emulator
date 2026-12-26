// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::Transcribe::*` resource deploys: the custom
//! vocabulary, the medical custom vocabulary, the vocabulary filter and the Call Analytics
//! category a template declares are created in Amazon Transcribe itself, the stack publishes
//! each resource's ARN through `Ref`, `Fn::GetAtt Arn` and `DescribeStackResources` — with the
//! `VocabularyState` that service reports the build in beside it — deleting the stack takes the
//! resource away again, and a NAME the account already holds fails the resource with that
//! service's own refusal, rolls the stack back and leaves the resource that holds the name
//! untouched.
//!
//! The rule under test: **a resource type Amazon Web Services publishes is one a template may
//! declare, and a declaration of it is deployed by calling the service that OWNS the type — so
//! what the stack publishes is a handle that service resolves, and what that service refuses is
//! a FAILED RESOURCE rather than a template-format error.** Three crates have to agree for that
//! to hold (CloudFormation submits the template and makes the call, Amazon Transcribe serves it,
//! and Amazon S3 holds the file a medical vocabulary is built from), so the suite lives here: a
//! crate-local test can only ever see one side of it.
//!
//! The rows of the deploy table differ along what the rule generalises over: WHICH of the four
//! types the declaration is, the property each one names itself by (`VocabularyName`,
//! `VocabularyFilterName`, `CategoryName`), where the content comes from (terms stated inline,
//! words stated inline, a file in Amazon S3, a list of rules), whether the type publishes a
//! build state at all, the template spelling (JSON with long-form intrinsics, YAML with the
//! short-form tags) and the Region the stack is deployed in.
//!
//! The stack's own transitions are driven through the stores' clocks
//! ([`crate::cloudformation_stack_clock::settle_the_stacks`] and [`make_the_builds_due`]) rather
//! than waited for, so no row here races the host.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_transcribe_transcribe::state::ComAmazonawsTranscribeTranscribeState;
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_stack_clock::settle_the_stacks;
use crate::query_wire::{authorization, elements, form_encode, opt_element, outputs_of,
    physical_ids_of};

/// The account id this emulator mints, which every ARN it builds carries.
const ACCOUNT: &str = "000000000000";

/// The refusal a type CloudFormation does not know is answered with, which no row here may ever
/// see: the whole point of the rule is that a published type is not a template-format error.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The error code and the clause Amazon Transcribe answers about a resource it does not hold —
/// the `BadRequestException` whose own documentation covers an entity that "doesn't exist",
/// carrying the family's own absent-resource sentence — which is what a read of a resource a
/// deleted stack left nothing of must carry.
const ABSENT_CODE: &str = "BadRequestException";
const ABSENT_CLAUSE: &str = "be found. Check the ";

/// The logical id every template below gives its resource, so each physical id is read off the
/// resource it belongs to.
const LOGICAL_ID: &str = "Custom";

/// The output keys every template publishes: the resource's `Ref`, its `Fn::GetAtt Arn` and —
/// for the two vocabulary types — the `VocabularyState` beside them.
const REF_OUTPUT: &str = "ResourceRef";
const ARN_OUTPUT: &str = "ResourceArn";
const STATE_OUTPUT: &str = "ResourceState";

/// The Amazon S3 bucket and key the medical vocabulary's table is uploaded to before the stack
/// is deployed, as a caller uploads one ("you must first upload a text file that contains your
/// vocabulary table into an Amazon S3 bucket").
const TABLE_BUCKET: &str = "transcribe-medical-tables";
const TABLE_KEY: &str = "cardiology.txt";

/// The vocabulary table that file holds: one entry per line, which is the form every member
/// naming such a file documents.
const TABLE_CONTENT: &str = "Phrase\tIPA\tSoundsLike\tDisplayAs\natorvastatin\n";

/// How far into the past a build's due instant is pulled, far enough that the next read of the
/// store finds it due however coarse the host clock is.
const ALREADY_DUE: Duration = Duration::from_secs(1);

/// How many settling rounds a row is given before its stack is called stuck: each round makes
/// everything both stores owe due and lets an ordinary read materialise it, so a stack that is
/// going to settle settles within a few of them. Generous on purpose — it bounds a LOOP over a
/// condition rather than a wait on the wall clock.
const SETTLING_ROUNDS: usize = 12;

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them, with the engine the clocks are driven through.
fn build_router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_transcribe_transcribe::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// Call one CloudFormation action over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one Amazon Transcribe operation over its awsJson1.1 wire, which is the call a client of
/// that service makes for the resource a stack published.
async fn transcribe(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let body = serde_json::to_vec(request).expect("a serialisable request");
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("transcribe.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Transcribe.{operation}"))
        .header("authorization", authorization("transcribe", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// The modelled error code an awsJson answer carries (`__type`), without the namespace it may be
/// qualified with.
fn error_code(payload: &Value) -> String {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .map(|code| code.rsplit(['#', ':']).next().unwrap_or(code).to_string())
        .unwrap_or_default()
}

/// Store the medical vocabulary's table in the emulator's own object storage, creating its
/// bucket first — so the `VocabularyFileUri` the declaration names is a file Amazon S3 really
/// holds, which Amazon Transcribe READS while serving the create.
async fn put_table(router: &MultiServiceRouter, region: &str) {
    let configuration = match region {
        "us-east-1" => Bytes::new(),
        region => Bytes::from(format!(
            "<CreateBucketConfiguration><LocationConstraint>{region}\
             </LocationConstraint></CreateBucketConfiguration>"
        )),
    };
    for (path, body) in [
        (format!("/{TABLE_BUCKET}"), configuration),
        (
            format!("/{TABLE_BUCKET}/{TABLE_KEY}"),
            Bytes::from_static(TABLE_CONTENT.as_bytes()),
        ),
    ] {
        let request = http::Request::builder()
            .method("PUT")
            .uri(&path)
            .header("host", format!("s3.{region}.amazonaws.com"))
            .header("authorization", authorization("s3", region))
            .body(body)
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        assert!(
            response.status().is_success(),
            "seeding s3:/{path}: expected a success, got {} with body {}",
            response.status(),
            String::from_utf8_lossy(response.body())
        );
    }
}

/// Make every vocabulary build Amazon Transcribe owes due NOW, so the next read of that store
/// materialises it.
///
/// A custom vocabulary is created `PENDING` and becomes `READY` a moment later; waiting past
/// that instant would make a case a race against the machine's load, so the due instants are
/// pulled into the past instead and the stack's own readiness read settles the build exactly as
/// the clock would have. The two families that have no build to wait on are untouched: nothing
/// is owed for them.
fn make_the_builds_due(engine: &Arc<engine::InMemoryEngine>, region: &str) {
    let state = engine.state::<ComAmazonawsTranscribeTranscribeState>();
    let mut held = state.lock();
    let due = SystemTime::now() - ALREADY_DUE;
    for record in held.vocabularies.values_in_mut(region) {
        if record.transition_due.is_some() {
            record.transition_due = Some(due);
        }
    }
    for record in held.medical_vocabularies.values_in_mut(region) {
        if record.transition_due.is_some() {
            record.transition_due = Some(due);
        }
    }
}

/// Whether a stack status is one the stack is still moving through.
fn still_moving(status: &str) -> bool {
    status.is_empty() || status.ends_with("_IN_PROGRESS")
}

/// Drive both stores' clocks until `stack_name` has reached a terminal status, and answer the
/// `DescribeStacks` body it reached it with.
///
/// A LOOP over the condition rather than a wait: each round makes every build and every stack
/// transition due and lets an ordinary read materialise it, so what a case then asserts is the
/// emulator's own settling and never the wall clock.
async fn settle_until_terminal(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    region: &str,
    stack_name: &str,
) -> String {
    let mut described = String::new();
    for _ in 0..SETTLING_ROUNDS {
        make_the_builds_due(engine, region);
        settle_the_stacks(router, engine, case).await;
        let (status, body) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body {body}"
        );
        described = body;
        if !still_moving(opt_element(&described, "StackStatus").unwrap_or_default().as_str()) {
            return described;
        }
    }
    panic!("case {case:?}: the stack never reached a terminal status, last read {described}");
}

/// Submit a template and assert it was ADMITTED rather than refused as a template-format error.
async fn create_stack(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        region,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the declared Amazon Transcribe type to be one a template may \
         declare, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    body
}

/// One row of the deploy table: a stack declaring one Amazon Transcribe resource, and what that
/// service must then hold for it.
struct Row {
    case: &'static str,
    /// The Region the row deploys in, which is the Region the resource lives in: every one of
    /// these is a regional resource of that service.
    region: &'static str,
    /// The type the declaration states.
    resource_type: &'static str,
    /// The `<type>` segment of the resource's ARN, as Amazon Transcribe's own resource-type ARN
    /// formats spell this family's `<type>/<name>` path.
    arn_path: &'static str,
    /// The name the declaration states, which the resource is created under and which the ARN
    /// the stack publishes is built around.
    name: &'static str,
    /// The operation a client reads the resource back with, and the member it addresses it by.
    read_operation: &'static str,
    name_member: &'static str,
    /// Whether the type publishes the `VocabularyState` beside its ARN.
    publishes_state: bool,
    /// Whether the row has to upload the file the declaration names before deploying.
    needs_the_table: bool,
    /// The template body, built from the row's own values.
    template: fn(&Row) -> String,
}

/// The declared `Properties` of one row, as the type's own syntax publishes them.
fn properties(row: &Row) -> Value {
    match row.resource_type {
        "AWS::Transcribe::Vocabulary" => json!({
            "VocabularyName": row.name,
            "LanguageCode": "en-US",
            "Phrases": ["Los-Angeles", "F.B.I.", "Etienne"],
        }),
        "AWS::Transcribe::MedicalVocabulary" => json!({
            "VocabularyName": row.name,
            "LanguageCode": "en-US",
            "VocabularyFileUri": format!("s3://{TABLE_BUCKET}/{TABLE_KEY}"),
        }),
        "AWS::Transcribe::VocabularyFilter" => json!({
            "VocabularyFilterName": row.name,
            "LanguageCode": "en-US",
            "Words": ["unpleasant", "undesirable"],
        }),
        _ => json!({
            "CategoryName": row.name,
            "Rules": [{
                "InterruptionFilter": { "Negate": false, "ParticipantRole": "AGENT" },
            }],
        }),
    }
}

/// The JSON spelling of a row's template, with long-form intrinsics in its outputs.
fn json_template(row: &Row) -> String {
    let mut outputs = json!({
        REF_OUTPUT: { "Value": { "Ref": LOGICAL_ID } },
        ARN_OUTPUT: { "Value": { "Fn::GetAtt": [LOGICAL_ID, "Arn"] } },
    });
    if row.publishes_state {
        outputs[STATE_OUTPUT] = json!({ "Value": { "Fn::GetAtt": [LOGICAL_ID, "VocabularyState"] } });
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "one Amazon Transcribe custom input",
        "Resources": { LOGICAL_ID: { "Type": row.resource_type, "Properties": properties(row) } },
        "Outputs": outputs,
    })
    .to_string()
}

/// The YAML spelling of the same template, with the short-form intrinsic tags — the properties
/// themselves written as the JSON flow scalars YAML admits.
fn yaml_template(row: &Row) -> String {
    format!(
        "\
Resources:
  {LOGICAL_ID}:
    Type: {resource_type}
    Properties: {properties}
Outputs:
  {REF_OUTPUT}:
    Value: !Ref {LOGICAL_ID}
  {ARN_OUTPUT}:
    Value: !GetAtt {LOGICAL_ID}.Arn
",
        resource_type = row.resource_type,
        properties = properties(row),
    )
}

fn rows() -> Vec<Row> {
    vec![
        // The issue's own stack: a custom vocabulary whose terms are stated inline, with both
        // published return values and the build state read back, in JSON.
        Row {
            case: "a custom vocabulary with inline phrases, JSON spelling",
            region: "us-east-1",
            resource_type: "AWS::Transcribe::Vocabulary",
            arn_path: "vocabulary",
            name: "estate-vocabulary",
            read_operation: "GetVocabulary",
            name_member: "VocabularyName",
            publishes_state: true,
            needs_the_table: false,
            template: json_template,
        },
        // The vocabulary FILTER, which names itself by another property, states its content as
        // WORDS and publishes no build state at all — in YAML with the short-form tags and in
        // another Region.
        Row {
            case: "a vocabulary filter with inline words, YAML spelling",
            region: "eu-west-1",
            resource_type: "AWS::Transcribe::VocabularyFilter",
            arn_path: "vocabulary-filter",
            name: "estate.filter_1",
            read_operation: "GetVocabularyFilter",
            name_member: "VocabularyFilterName",
            publishes_state: false,
            needs_the_table: false,
            template: yaml_template,
        },
        // The MEDICAL custom vocabulary, built from a FILE in Amazon S3 rather than from terms
        // in the template, in a third Region.
        Row {
            case: "a medical custom vocabulary built from a file in Amazon S3",
            region: "us-west-2",
            resource_type: "AWS::Transcribe::MedicalVocabulary",
            arn_path: "medical-vocabulary",
            name: "Cardiology-2026",
            read_operation: "GetMedicalVocabulary",
            name_member: "VocabularyName",
            publishes_state: true,
            needs_the_table: true,
            template: json_template,
        },
        // The Call Analytics CATEGORY, whose content is a list of RULES and which names itself
        // by a third property again.
        Row {
            case: "a Call Analytics category with one interruption rule",
            region: "ap-south-1",
            resource_type: "AWS::Transcribe::CallAnalyticsCategory",
            arn_path: "analytics-category",
            name: "AgentInterruptions",
            read_operation: "GetCallAnalyticsCategory",
            name_member: "CategoryName",
            publishes_state: false,
            needs_the_table: false,
            template: json_template,
        },
    ]
}

#[tokio::test]
async fn a_deployed_stack_creates_the_resource_amazon_transcribe_serves() {
    for (index, row) in rows().into_iter().enumerate() {
        let (router, engine) = build_router_and_engine();
        let case = row.case;
        if row.needs_the_table {
            put_table(&router, row.region).await;
        }
        let stack_name = format!("transcribe-stack-{index}");
        let template = (row.template)(&row);
        create_stack(&router, case, row.region, &stack_name, &template).await;
        let described =
            settle_until_terminal(&router, &engine, case, row.region, &stack_name).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the create to complete, got {described}"
        );

        // Both published return values are the resource's ARN, which Amazon Transcribe builds
        // around the name the declaration stated.
        let arn = format!(
            "arn:aws:transcribe:{}:{ACCOUNT}:{}/{}",
            row.region, row.arn_path, row.name
        );
        let outputs = outputs_of(&described);
        for key in [REF_OUTPUT, ARN_OUTPUT] {
            assert_eq!(
                outputs.get(key).map(String::as_str),
                Some(arn.as_str()),
                "case {case:?}: expected the {key} output to be {arn:?}, got {outputs:?}"
            );
        }
        if row.publishes_state {
            assert_eq!(
                outputs.get(STATE_OUTPUT).map(String::as_str),
                Some("READY"),
                "case {case:?}: expected the build to be reported READY, got {outputs:?}"
            );
        }
        let (_, resources) = cloudformation(
            &router,
            row.region,
            "DescribeStackResources",
            &[("StackName", &stack_name)],
        )
        .await;
        let physical = physical_ids_of(&resources);
        assert_eq!(
            physical.get(LOGICAL_ID).map(String::as_str),
            Some(arn.as_str()),
            "case {case:?}: expected the resource's physical id to be {arn:?}, got {physical:?}"
        );

        // The resource really is in Amazon Transcribe, under the name the template stated.
        let (status, read) = transcribe(
            &router,
            row.region,
            row.read_operation,
            &json!({ row.name_member: row.name }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Transcribe to serve the published resource, got \
             {status} with body {read}"
        );

        // ...in the Region the stack was deployed in alone: each of these is a regional resource
        // of that service, so no other Region's read resolves the name.
        let elsewhere = if row.region == "us-east-1" {
            "eu-central-1"
        } else {
            "us-east-1"
        };
        let (status, read) = transcribe(
            &router,
            elsewhere,
            row.read_operation,
            &json!({ row.name_member: row.name }),
        )
        .await;
        let reported = read.get("Message").and_then(Value::as_str).unwrap_or_default();
        assert!(
            status == 400
                && error_code(&read) == ABSENT_CODE
                && reported.contains(ABSENT_CLAUSE),
            "case {case:?}: expected no resource in {elsewhere}, got {status} with body {read}"
        );

        // And deleting the stack takes it away from Amazon Transcribe.
        let (status, body) = cloudformation(
            &router,
            row.region,
            "DeleteStack",
            &[("StackName", &stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        for _ in 0..SETTLING_ROUNDS {
            settle_the_stacks(&router, &engine, case).await;
        }
        let (status, read) = transcribe(
            &router,
            row.region,
            row.read_operation,
            &json!({ row.name_member: row.name }),
        )
        .await;
        let reported = read.get("Message").and_then(Value::as_str).unwrap_or_default();
        assert!(
            status == 400
                && error_code(&read) == ABSENT_CODE
                && reported.contains(ABSENT_CLAUSE),
            "case {case:?}: expected the resource to be gone from Amazon Transcribe, got \
             {status} with body {read}"
        );
    }
}

/// One duplicate-name row: the type whose name a second stack reuses, and what the failed
/// resource must report for it.
struct Duplicate {
    case: &'static str,
    resource_type: &'static str,
    name: &'static str,
    read_operation: &'static str,
    name_member: &'static str,
}

/// The `HandlerErrorCode` class this family's provider files a name already in use under.
const ALREADY_EXISTS: &str = "AlreadyExists";

fn duplicates() -> Vec<Duplicate> {
    vec![
        // The issue's own pair: a second stack reusing a vocabulary filter's name.
        Duplicate {
            case: "a second stack reusing a vocabulary filter name",
            resource_type: "AWS::Transcribe::VocabularyFilter",
            name: "shared-filter",
            read_operation: "GetVocabularyFilter",
            name_member: "VocabularyFilterName",
        },
        // ...and a second stack reusing a Call Analytics category name, which is a different
        // family of that service with a name property of its own — so the rule holds across the
        // families rather than for one of them.
        Duplicate {
            case: "a second stack reusing a Call Analytics category name",
            resource_type: "AWS::Transcribe::CallAnalyticsCategory",
            name: "SharedCategory",
            read_operation: "GetCallAnalyticsCategory",
            name_member: "CategoryName",
        },
    ]
}

#[tokio::test]
async fn a_name_the_account_already_holds_fails_the_resource_and_rolls_the_stack_back() {
    let region = "us-east-1";
    for (index, row) in duplicates().into_iter().enumerate() {
        let (router, engine) = build_router_and_engine();
        let case = row.case;
        let first = format!("transcribe-original-{index}");
        let second = format!("transcribe-duplicate-{index}");
        let declaration = Row {
            case,
            region,
            resource_type: row.resource_type,
            arn_path: "",
            name: row.name,
            read_operation: row.read_operation,
            name_member: row.name_member,
            publishes_state: false,
            needs_the_table: false,
            template: json_template,
        };
        let template = json_template(&declaration);

        create_stack(&router, case, region, &first, &template).await;
        let described = settle_until_terminal(&router, &engine, case, region, &first).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the first stack to complete, got {described}"
        );

        // The second stack is ACCEPTED — the template is well formed — and fails on the
        // RESOURCE, which is what rolls it back.
        create_stack(&router, case, region, &second, &template).await;
        let described = settle_until_terminal(&router, &engine, case, region, &second).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("ROLLBACK_COMPLETE"),
            "case {case:?}: expected the second stack to roll back rather than publish a \
             resource Amazon Transcribe never created, got {described}"
        );

        // The failure is the HANDLER's own account of the resource it was asked to create,
        // quoted in the envelope every handler refusal is reported in and filed under the
        // already-exists class — and never a refusal of the template.
        let (_, events) = cloudformation(
            &router,
            region,
            "DescribeStackEvents",
            &[("StackName", &second)],
        )
        .await;
        assert!(
            !events.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected no template-format error for a type AWS publishes, got \
             {events}"
        );
        let reasons = elements(&events, "ResourceStatusReason");
        let quoted = format!("Resource \"{}\" already exists", row.name);
        let class = format!("HandlerErrorCode: {ALREADY_EXISTS}");
        assert!(
            reasons.iter().any(|reason| reason.contains(&quoted)
                && reason.contains("Resource handler returned message:")
                && reason.contains("RequestToken:")
                && reason.contains(&class)),
            "case {case:?}: expected a failure reason carrying {quoted:?} and {class:?} in the \
             handler envelope, got {reasons:?}"
        );

        // And the resource the FIRST stack created is untouched: the collision left it exactly
        // as it was.
        let (status, read) = transcribe(
            &router,
            region,
            row.read_operation,
            &json!({ row.name_member: row.name }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the original resource to survive the collision, got \
             {status} with body {read}"
        );
    }
}
