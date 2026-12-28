// SPDX-License-Identifier: CC0-1.0

//! The customer managed KMS key a workflow document is encrypted under: the cryptographic
//! calls this service makes on it while serving a caller, and what the authority in force
//! over that key therefore decides.
//!
//! RULE: naming a key is not metadata. `kmsKeyId` is "the Amazon Resource Name (ARN) that
//! uniquely identifies the KMS key used to encrypt this workflow resource"
//! (`smithy_query(query="doc",shape="CreateWorkflowRequest",member="kmsKeyId",\
//! model_path="services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json")`),
//! so the create that stores the document draws a data key from that key and the read that
//! SERVES the document (`GetWorkflow`, which reports `workflow.data`) opens that data key
//! again — each a cryptographic operation the KEY's own authority decides, made under an
//! encryption context naming the build version being encrypted, so a key policy that admits
//! one of the two actions decides the write and the read apart, and one scoped to ONE build
//! version admits that one and refuses the next.
//!
//! Image Builder and the key service are mounted on ONE shared engine — the same assembly
//! `core/router` performs — so the key policy that decides these calls is a document the key
//! service itself holds, written through its own wire and handed to Image Builder by nothing
//! in this suite.
//!
//! The tables span what the rule generalises over: which cryptographic action the key policy
//! grants (both, each one alone, and neither), which form of key identifier the create names
//! the key by, which image-creation stage the workflow applies to, which build version a
//! scoped policy admits, and whether a deny is in force or has been lifted.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for: the keys are created in it and the ARNs
/// carry it.
const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// The `kms:` actions encrypting a document and serving it each need, as a key policy spells
/// them.
const GENERATE_DATA_KEY: &str = "kms:GenerateDataKey";
const DECRYPT: &str = "kms:Decrypt";

/// The condition key a policy scopes one of those actions to a single Image Builder resource
/// by: the encryption-context entry every call Image Builder makes on a resource's key
/// carries, which is that resource's own ARN.
const ENCRYPTION_CONTEXT_KEY: &str = "kms:EncryptionContext:aws:imagebuilder:arn";

/// The class Image Builder refuses a `kmsKeyId` it could not use with, and the opening of
/// every such sentence.
const REFUSAL_CODE: &str = "InvalidParameterValueException";
const REFUSAL_OPENING: &str = "The value supplied for parameter 'kmsKeyId' is not valid. ";

/// A workflow document declaring one step, which is what a served read reports as `data`.
const DOCUMENT: &str = "name: sealed\nschemaVersion: 1.0\nsteps:\n  - name: Run\n    action: \
                        ExecuteBash\n    inputs:\n      commands:\n        - echo hello\n";

/// A second document, so a repeat of one name and version is a configuration CHANGE and
/// mints the next build version rather than colliding with the first.
const OTHER_DOCUMENT: &str = "name: sealed\nschemaVersion: 1.0\nsteps:\n  - name: Run\n    \
                              action: ExecuteBash\n    inputs:\n      commands:\n        - echo \
                              again\n";

/// Image Builder and the key service on one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        engine,
    ));
    router
}

/// One call to this service's own wire, signed for `imagebuilder` in [`REGION`].
async fn call_in(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{REGION}/imagebuilder/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    let request = builder.body(payload).expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// One awsJson1_1 call to the key service's own wire.
async fn kms(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("kms.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TrentService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{REGION}/kms/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the key service request body serializes"),
        ))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A key policy of `statements`, as the key service takes one.
///
/// Every document also keeps the account's own `kms:PutKeyPolicy`: replacing a key policy is
/// a permission the key policy itself grants ("Required permissions: kms:PutKeyPolicy (key
/// policy)"), and the rows below revoke an action and restore it on the same key, so a
/// document that granted the key-policy write to nobody would be the last one the key could
/// take. It grants no data action, so what a row states is unchanged by it.
fn key_policy(statements: Vec<Value>) -> String {
    let mut all = statements;
    all.push(json!({
        "Sid": "AccountAdministersTheKeyPolicy",
        "Effect": "Allow",
        "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
        "Action": "kms:PutKeyPolicy",
        "Resource": "*",
    }));
    json!({ "Version": "2012-10-17", "Statement": all }).to_string()
}

/// A statement over `actions`, scoped by `condition` when the row scopes it.
///
/// Every statement names the account's own principal because that is who these calls are
/// made for: Image Builder performs them FOR the caller, so the caller's own authority on
/// the key is what they are decided by.
fn statement(effect: &str, actions: &[&str], condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Sid": format!("ImageBuilderWorkflowDocument{effect}"),
        "Effect": effect,
        "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
        "Action": actions,
        "Resource": "*",
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// The condition that scopes a statement to the ONE resource `resource_arn` names.
fn only_for(resource_arn: &str) -> Value {
    json!({ "StringEquals": { ENCRYPTION_CONTEXT_KEY: resource_arn } })
}

/// Create a key holding `policy` and answer its ARN.
///
/// `BypassPolicyLockoutSafetyCheck` is set because each policy here is written to state only
/// what its case is about: the manageability statement the safety check demands would grant
/// `kms:*` and decide every case the same way.
async fn created_key(router: &MultiServiceRouter, case: &str, policy: &str) -> String {
    let (status, parsed) = kms(
        router,
        "CreateKey",
        &json!({ "Policy": policy, "BypassPolicyLockoutSafetyCheck": true }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKey must succeed, got {status} {parsed}"
    );
    parsed["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a created key carries an Arn, got {parsed}"))
        .to_string()
}

/// Put `policy` on the key `key_arn`, the way an owner revokes or restores access to it.
async fn put_key_policy(router: &MultiServiceRouter, case: &str, key_arn: &str, policy: &str) {
    let (status, parsed) = kms(
        router,
        "PutKeyPolicy",
        &json!({
            "KeyId": key_arn,
            "Policy": policy,
            "BypassPolicyLockoutSafetyCheck": true,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutKeyPolicy must succeed, got {status} {parsed}"
    );
}

/// `CreateWorkflow` for one name, stage and version, under the key `key` when a case names
/// one. `token` is the request's own idempotency token, so two creates of one name and
/// version are two requests rather than a repeat of one.
async fn create_workflow(
    router: &MultiServiceRouter,
    name: &str,
    stage: &str,
    version: &str,
    document: &str,
    token: &str,
    key: Option<&str>,
) -> (u16, Value) {
    let mut body = json!({
        "name": name,
        "semanticVersion": version,
        "type": stage,
        "clientToken": token,
        "data": document,
    });
    if let Some(key) = key {
        body["kmsKeyId"] = Value::String(key.to_string());
    }
    call_in(router, "PUT", "/CreateWorkflow", Some(&body)).await
}

/// `GetWorkflow` for the reference `arn`.
async fn get_workflow(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call_in(
        router,
        "GET",
        &format!("/GetWorkflow?workflowBuildVersionArn={arn}"),
        None,
    )
    .await
}

/// The ARN one build version of a workflow carries.
fn workflow_arn(stage: &str, name: &str, version: &str, build: u32) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:workflow/{stage}/{name}/{version}/{build}")
}

/// The error code an answer carries, from `__type`.
fn error_code(case: &str, body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an error shape, got {body}"))
        .rsplit(['#', '/'])
        .next()
        .expect("a non-empty error type")
        .to_string()
}

/// The `message` an answer carries.
fn error_message(case: &str, body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a message, got {body}"))
        .to_string()
}

/// Assert the answer refuses the call as a `kmsKeyId` this service could not use, stating
/// `requirement` after the fixed opening of that sentence.
fn assert_key_refusal(case: &str, status: u16, body: &Value, requirement: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    let code = error_code(case, body);
    assert_eq!(
        code, REFUSAL_CODE,
        "case {case:?}: expected {REFUSAL_CODE:?}, got {code:?} with {body}"
    );
    let message = error_message(case, body);
    let expected = format!("{REFUSAL_OPENING}{requirement}");
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?}"
    );
}

/// Assert the read served the workflow `arn` names, carrying the document `document`.
fn assert_serves_the_document(case: &str, status: u16, body: &Value, arn: &str, document: &str) {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {body}"
    );
    let served = body.pointer("/workflow/data").and_then(Value::as_str);
    assert_eq!(
        served,
        Some(document),
        "case {case:?}: expected {arn} to serve its document, got {served:?}"
    );
}

/// Assert the read reports the workflow `arn` names as the missing required resource it is:
/// a create that was refused left nothing behind.
fn assert_missing(case: &str, status: u16, body: &Value, arn: &str) {
    assert_eq!(
        status, 404,
        "case {case:?}: expected HTTP 404, got {status} with {body}"
    );
    let code = error_code(case, body);
    assert_eq!(
        code, "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {code:?} with {body}"
    );
    let message = error_message(case, body);
    let expected = format!("The following required resource 'Workflow' cannot be found: '{arn}'.");
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?}"
    );
}

/// The requirement a key that would not produce a data key failed to satisfy, with the key
/// the request named — the create side's clause.
fn unable_to_generate(identifier: &str) -> String {
    format!("Master Key {identifier} unable to generate data key")
}

/// The requirement a key that would not open a stored data key failed to satisfy — wholly
/// fixed text.
const UNABLE_TO_DECRYPT: &str = "Unable to decrypt any data key";

/// One row of the table below: which cryptographic actions the key policy grants, and which
/// form of identifier the create names the key by.
struct Row {
    /// What makes this row different from the others.
    case: &'static str,
    /// The actions the key policy grants the account.
    granted: &'static [&'static str],
    /// The stage the workflow applies to, as the modelled `type` enum spells it, beside the
    /// stage segment its ARN carries.
    stage: &'static str,
    arn_stage: &'static str,
    /// Whether the create names the key by its ARN (as the key service answered it) or by the
    /// bare key id — both forms `kmsKeyId` resolves.
    by_key_id: bool,
}

/// RULE: a create under a customer managed key draws a data key from it and a read of the
/// document opens that data key again, so the key policy decides the two calls apart — and a
/// create the key refuses leaves no workflow behind.
///
/// The rows differ along which of the two actions the policy grants (both, each one alone,
/// and neither), the stage the workflow applies to, and which form of key identifier the
/// create names the key by.
#[tokio::test]
async fn the_key_policy_decides_the_write_and_the_read() {
    let rows = [
        Row {
            case: "both actions, by key ARN",
            granted: &[GENERATE_DATA_KEY, DECRYPT],
            stage: "BUILD",
            arn_stage: "build",
            by_key_id: false,
        },
        Row {
            case: "both actions, by bare key id",
            granted: &[GENERATE_DATA_KEY, DECRYPT],
            stage: "TEST",
            arn_stage: "test",
            by_key_id: true,
        },
        Row {
            case: "the data key alone, so the document cannot be served",
            granted: &[GENERATE_DATA_KEY],
            stage: "TEST",
            arn_stage: "test",
            by_key_id: false,
        },
        Row {
            case: "the decrypt alone, so the document cannot be written",
            granted: &[DECRYPT],
            stage: "DISTRIBUTION",
            arn_stage: "distribution",
            by_key_id: false,
        },
        Row {
            case: "neither action",
            granted: &[],
            stage: "BUILD",
            arn_stage: "build",
            by_key_id: true,
        },
    ];
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let policy = if row.granted.is_empty() {
            // A policy stating no cryptographic grant at all: the account may manage the key
            // and perform nothing with it.
            key_policy(vec![statement("Allow", &["kms:DescribeKey"], None)])
        } else {
            key_policy(vec![statement("Allow", row.granted, None)])
        };
        let key_arn = created_key(&router, case, &policy).await;
        let identifier = if row.by_key_id {
            key_arn
                .rsplit_once("key/")
                .map(|(_, id)| id.to_string())
                .unwrap_or_else(|| panic!("case {case:?}: a key ARN names its key id, got {key_arn}"))
        } else {
            key_arn.clone()
        };
        let name = format!("sealed-{index}");
        let arn = workflow_arn(row.arn_stage, &name, "1.0.0", 1);

        let (status, created) = create_workflow(
            &router,
            &name,
            row.stage,
            "1.0.0",
            DOCUMENT,
            &format!("token-{name}"),
            Some(&identifier),
        )
        .await;

        if !row.granted.contains(&GENERATE_DATA_KEY) {
            // The document could not be encrypted, so there is nothing to store: the create
            // is refused as the value of the member naming the key, and the name it asked
            // for is not readable afterwards.
            assert_key_refusal(case, status, &created, &unable_to_generate(&identifier));
            let (status, read) = get_workflow(&router, &arn).await;
            assert_missing(case, status, &read, &arn);
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: the create must be served, got {status} with {created}"
        );
        let minted = created
            .get("workflowBuildVersionArn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: a create answers its ARN, got {created}"));
        assert_eq!(
            minted, arn,
            "case {case:?}: expected the build version {arn:?}, got {minted:?}"
        );

        let (status, read) = get_workflow(&router, &arn).await;
        if row.granted.contains(&DECRYPT) {
            assert_serves_the_document(case, status, &read, &arn, DOCUMENT);
        } else {
            // The data key the document is held under cannot be opened, so the document
            // cannot be served at all.
            assert_key_refusal(case, status, &read, UNABLE_TO_DECRYPT);
        }
    }
}

/// RULE: every call on a workflow's key is made under an encryption context naming the BUILD
/// VERSION it encrypts, so a key policy scoped to one build version admits that one and
/// refuses the next build version of the same workflow.
#[tokio::test]
async fn a_key_scoped_to_one_build_version_refuses_the_next() {
    let case = "build-version-scope";
    let router = emulator();
    let first = workflow_arn("build", "scoped", "1.0.0", 1);
    let second = workflow_arn("build", "scoped", "1.0.0", 2);
    let key_arn = created_key(
        &router,
        case,
        &key_policy(vec![statement(
            "Allow",
            &[GENERATE_DATA_KEY, DECRYPT],
            Some(only_for(&first)),
        )]),
    )
    .await;

    let (status, created) = create_workflow(
        &router,
        "scoped",
        "BUILD",
        "1.0.0",
        DOCUMENT,
        "token-scoped-first",
        Some(&key_arn),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the build version the policy names must be stored, got {status} with \
         {created}"
    );

    // A second create of the same name and version, whose document differs, is the NEXT build
    // version — a resource the policy does not name, so its data key cannot be drawn.
    let (status, refused) = create_workflow(
        &router,
        "scoped",
        "BUILD",
        "1.0.0",
        OTHER_DOCUMENT,
        "token-scoped-second",
        Some(&key_arn),
    )
    .await;
    assert_key_refusal(case, status, &refused, &unable_to_generate(&key_arn));

    let (status, read) = get_workflow(&router, &second).await;
    assert_missing(case, status, &read, &second);

    // The build version the policy does name keeps serving its document.
    let (status, read) = get_workflow(&router, &first).await;
    assert_serves_the_document(case, status, &read, &first, DOCUMENT);
}

/// RULE: the decision is taken per call against the policy IN FORCE, so revoking an action on
/// the key stops the calls that need it — only for the resource the deny names — and
/// restoring the policy serves them again.
#[tokio::test]
async fn a_deny_in_force_decides_each_call_and_lifting_it_restores_them() {
    let case = "deny-in-force";
    let router = emulator();
    let sealed_arn = workflow_arn("test", "sealed-flow", "1.0.0", 1);
    let sibling_arn = workflow_arn("test", "sibling-flow", "1.0.0", 1);
    let allowed = key_policy(vec![statement(
        "Allow",
        &[GENERATE_DATA_KEY, DECRYPT],
        None,
    )]);
    let key_arn = created_key(&router, case, &allowed).await;

    for name in ["sealed-flow", "sibling-flow"] {
        let (status, created) =
            create_workflow(
                &router,
                name,
                "TEST",
                "1.0.0",
                DOCUMENT,
                &format!("token-{name}"),
                Some(&key_arn),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: creating {name:?} under the key must succeed, got {status} with \
             {created}"
        );
    }

    // The owner revokes the decrypt for ONE of the two workflows.
    put_key_policy(
        &router,
        case,
        &key_arn,
        &key_policy(vec![
            statement("Allow", &[GENERATE_DATA_KEY, DECRYPT], None),
            statement("Deny", &[DECRYPT], Some(only_for(&sealed_arn))),
        ]),
    )
    .await;

    let (status, read) = get_workflow(&router, &sealed_arn).await;
    assert_key_refusal(case, status, &read, UNABLE_TO_DECRYPT);

    let (status, read) = get_workflow(&router, &sibling_arn).await;
    assert_serves_the_document(case, status, &read, &sibling_arn, DOCUMENT);

    // Lifting the deny restores the read.
    put_key_policy(&router, case, &key_arn, &allowed).await;
    let (status, read) = get_workflow(&router, &sealed_arn).await;
    assert_serves_the_document(case, status, &read, &sealed_arn, DOCUMENT);

    // The same reading on the create side: a deny of the data key for ONE build version
    // refuses that create while a sibling outside the deny is created normally.
    let denied_arn = workflow_arn("test", "denied-flow", "1.0.0", 1);
    put_key_policy(
        &router,
        case,
        &key_arn,
        &key_policy(vec![
            statement("Allow", &[GENERATE_DATA_KEY, DECRYPT], None),
            statement("Deny", &[GENERATE_DATA_KEY], Some(only_for(&denied_arn))),
        ]),
    )
    .await;

    let (status, refused) = create_workflow(
        &router,
        "denied-flow",
        "TEST",
        "1.0.0",
        DOCUMENT,
        "token-denied-flow",
        Some(&key_arn),
    )
    .await;
    assert_key_refusal(case, status, &refused, &unable_to_generate(&key_arn));
    let (status, read) = get_workflow(&router, &denied_arn).await;
    assert_missing(case, status, &read, &denied_arn);

    let (status, created) = create_workflow(
        &router,
        "outside-flow",
        "TEST",
        "1.0.0",
        DOCUMENT,
        "token-outside-flow",
        Some(&key_arn),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a workflow outside the deny must be created, got {status} with {created}"
    );
    let outside_arn = workflow_arn("test", "outside-flow", "1.0.0", 1);
    let (status, read) = get_workflow(&router, &outside_arn).await;
    assert_serves_the_document(case, status, &read, &outside_arn, DOCUMENT);
}

/// RULE: a workflow that named NO customer managed key has no cryptographic call to make —
/// its document is encrypted with a key Image Builder owns — so it is created and served with
/// no key service decision in the way.
#[tokio::test]
async fn a_workflow_naming_no_key_is_served_without_a_call() {
    let case = "no key named";
    let router = emulator();
    let (status, created) = create_workflow(
        &router,
        "unkeyed-flow",
        "BUILD",
        "1.0.0",
        DOCUMENT,
        "token-unkeyed-flow",
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the create must be served, got {status} with {created}"
    );
    let arn = workflow_arn("build", "unkeyed-flow", "1.0.0", 1);
    let (status, read) = get_workflow(&router, &arn).await;
    assert_serves_the_document(case, status, &read, &arn, DOCUMENT);
    let reported = read.pointer("/workflow/kmsKeyId");
    assert!(
        reported.is_none(),
        "case {case:?}: expected no kmsKeyId on a workflow that named none, got {reported:?}"
    );
}
