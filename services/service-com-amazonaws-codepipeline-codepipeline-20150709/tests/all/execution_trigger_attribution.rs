// SPDX-License-Identifier: CC0-1.0

//! WHO an execution's trigger attributes it to, over the wire the service speaks
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: `ExecutionTrigger$triggerDetail` is "detail related to the event
//! that started a pipeline execution, such as the webhook ARN of the webhook that
//! triggered the pipeline execution or the user ARN for a user-initiated
//! start-pipeline-execution CLI command"
//! (`smithy_query query="shape" shape="ExecutionTrigger"`), so the detail IDENTIFIES that
//! event in the terms of the `TriggerType` it is recorded under, and never a value fixed
//! in this emulator: an execution a caller's own command started — a
//! `StartPipelineExecution` or the `RollbackStage` of a stage — was started by THAT
//! request, so the detail is the identity of that request, the principal
//! `sts:GetCallerIdentity` answers the same request with. WHICH execution a rollback
//! restored is reported through the modelled member that states it
//! (`PipelineExecution$rollbackMetadata`), asserted here beside the trigger.
//!
//! The rows differ along what the rule generalises over: which call started the execution
//! (`StartPipelineExecution`, `RollbackStage`), which principal signed it (the
//! account's own published credential, and a credential IAM minted for a user of the
//! account) and, for the rollbacks, which earlier execution the stage was restored to —
//! so no single constant satisfies the table.
//!
//! The identity is created through IAM's OWN wire path (`CreateUser`, `CreateAccessKey`),
//! with IAM, STS and Amazon S3 mounted on the same engine as this service — exactly how
//! `core/router` assembles them — so the principal this service resolves is the one a
//! client would have made, and the pipeline's actions do their real work against S3.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET_PREFIX: &str = "CodePipeline_20150709";

/// The Region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// The access key id a request presents when it is NOT one IAM minted: the account's own
/// published credential, whose identity is the one this emulator publishes.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The IAM user whose own credential signs half the rows.
const USER_NAME: &str = "release-manager";

/// The role the declaration names, created in IAM below.
const ROLE_NAME: &str = "cp-trigger-role";

/// A trust policy with a single statement — the form `CreateRole`'s own modelled example
/// carries.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"codepipeline.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The pipeline every row drives.
const PIPELINE: &str = "trigger-attribution";

/// The pipeline's artifact store.
const ARTIFACT_BUCKET: &str = "trigger-attribution-artifacts";

/// The bucket the source action reads.
const SOURCE_BUCKET: &str = "trigger-attribution-source";

/// The object the source action reads.
const SOURCE_KEY: &str = "source.zip";

/// The bucket the deploy stage delivers to.
const DELIVERY_BUCKET: &str = "trigger-attribution-delivery";

/// The stage the rollback rows roll back.
const DEPLOY_STAGE: &str = "Deploy";

/// How long a row waits for the clock-owed steps of one execution before giving up.
///
/// Generous rather than tight: the suite waits for the CONDITION (an execution that has
/// reached a terminal status), and this is only the point at which a run that never
/// reaches one is reported, so a loaded host gets room rather than a false failure.
const WAIT: Duration = Duration::from_secs(60);

/// One emulator: this service, Amazon S3, IAM and STS over ONE shared engine, the way the
/// router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 credential scope naming `access_key_id` and `signing_name`, in [`REGION`].
///
/// Request authentication is switched off in the harness, so the signature is never
/// verified; the credential scope is the only place the signing key id appears on the
/// wire, and it is what the service reads the caller's identity from.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host;x-amz-date, Signature=00"
    )
}

/// Call one operation of this service, presented as signed by `access_key_id`, and require
/// a success.
async fn cp_ok(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "codepipeline.us-east-1.amazonaws.com")
        .header("authorization", authorization(access_key_id, "codepipeline"))
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("content-type", "application/x-amz-json-1.1")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the harness builds a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let answer: Value = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or_else(|error| {
            panic!("{operation}: response body is not JSON ({error}): {payload:?}")
        })
    };
    assert_eq!(
        status, 200,
        "{operation}: expected HTTP 200, got {status} with {answer}"
    );
    answer
}

/// One path-style S3 request of the account's own credential, answering its status.
async fn s3(router: &MultiServiceRouter, method: &str, uri: &str, body: &[u8]) -> u16 {
    let request = ::http::Request::builder()
        .method(method)
        .uri(format!("https://s3.us-east-1.amazonaws.com{uri}"))
        .header("host", "s3.us-east-1.amazonaws.com")
        .header("authorization", authorization(ACCOUNT_KEY, "s3"))
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("the harness builds a well-formed request");
    router.dispatch(request).await.status().as_u16()
}

/// One awsQuery call against the IAM service mounted beside this one.
async fn iam_call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(&crate::pipeline_lifecycle::form_encode(name));
        body.push('=');
        body.push_str(&crate::pipeline_lifecycle::form_encode(value));
    }
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "iam.amazonaws.com")
        .header("authorization", authorization(ACCOUNT_KEY, "iam"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("the harness builds a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = String::from_utf8(response.into_body().to_vec()).expect("a UTF-8 body");
    (status, payload)
}

/// The text of the single `<tag>` element an awsQuery response carries.
fn xml_element(body: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body
        .find(&open)
        .unwrap_or_else(|| panic!("<{tag}> is absent from {body}"));
    let rest = &body[start + open.len()..];
    let end = rest
        .find(&close)
        .unwrap_or_else(|| panic!("<{tag}> is never closed in {body}"));
    rest[..end].to_string()
}

/// The ARN of an IAM identity of this account.
fn identity_arn(kind: &str, name: &str) -> String {
    format!(
        "arn:aws:iam::{}:{kind}/{name}",
        ::engine::emulator_account_id()
    )
}

/// The declaration this suite drives: a source stage reading one object and a deploy stage
/// delivering it, so a run of the pipeline completes a stage a rollback can target.
fn declaration() -> Value {
    json!({
        "pipeline": {
            "name": PIPELINE,
            "roleArn": identity_arn("role", ROLE_NAME),
            "artifactStore": {"type": "S3", "location": ARTIFACT_BUCKET},
            "stages": [
                {
                    "name": "Source",
                    "actions": [{
                        "name": "Src",
                        "actionTypeId": {
                            "category": "Source",
                            "owner": "AWS",
                            "provider": "S3",
                            "version": "1",
                        },
                        "configuration": {
                            "S3Bucket": SOURCE_BUCKET,
                            "S3ObjectKey": SOURCE_KEY,
                        },
                        "outputArtifacts": [{"name": "SourceArtifact"}],
                    }],
                },
                {
                    "name": DEPLOY_STAGE,
                    "actions": [{
                        "name": "Dep",
                        "actionTypeId": {
                            "category": "Deploy",
                            "owner": "AWS",
                            "provider": "S3",
                            "version": "1",
                        },
                        "configuration": {
                            "BucketName": DELIVERY_BUCKET,
                            "ObjectKey": "delivered.zip",
                            "Extract": "false",
                        },
                        "inputArtifacts": [{"name": "SourceArtifact"}],
                    }],
                },
            ],
        }
    })
}

/// What `GetPipelineExecution` reports for one execution.
async fn execution_of(router: &MultiServiceRouter, execution: &str) -> Value {
    cp_ok(
        router,
        ACCOUNT_KEY,
        "GetPipelineExecution",
        &json!({"pipelineName": PIPELINE, "pipelineExecutionId": execution}),
    )
    .await["pipelineExecution"]
        .clone()
}

/// Poll one execution until it reaches a terminal `PipelineExecutionStatus`, answering the
/// status it settled at.
async fn settled(router: &MultiServiceRouter, case: &str, execution: &str) -> String {
    let deadline = Instant::now() + WAIT;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        last = execution_of(router, execution).await;
        let status = last["status"].as_str().unwrap_or_default().to_string();
        if matches!(
            status.as_str(),
            "Succeeded" | "Failed" | "Stopped" | "Superseded" | "Cancelled"
        ) {
            return status;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("case {case:?}: execution {execution} never settled; last was {last}")
}

/// RULE: every execution a caller's own call starts reports that call's own `TriggerType`
/// and the ARN of the principal the call was signed for, with what a rollback restored
/// reported beside it.
#[tokio::test]
async fn an_execution_is_attributed_to_the_principal_whose_call_started_it() {
    let router = emulator();

    let (status, body) = iam_call(
        &router,
        "CreateRole",
        &[
            ("RoleName", ROLE_NAME),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(status, 200, "the pipeline's role must be created: {body}");
    let (status, body) = iam_call(&router, "CreateUser", &[("UserName", USER_NAME)]).await;
    assert_eq!(status, 200, "the user must be created: {body}");
    let (status, body) = iam_call(&router, "CreateAccessKey", &[("UserName", USER_NAME)]).await;
    assert_eq!(status, 200, "the user's key must be minted: {body}");
    let user_key = xml_element(&body, "AccessKeyId");

    for bucket in [ARTIFACT_BUCKET, SOURCE_BUCKET, DELIVERY_BUCKET] {
        assert_eq!(
            s3(&router, "PUT", &format!("/{bucket}"), b"").await,
            200,
            "the bucket {bucket} must be created"
        );
    }
    assert_eq!(
        s3(
            &router,
            "PUT",
            &format!("/{SOURCE_BUCKET}/{SOURCE_KEY}"),
            b"the source bytes",
        )
        .await,
        200,
        "the source object must be written"
    );
    cp_ok(&router, ACCOUNT_KEY, "CreatePipeline", &declaration()).await;

    // The account's own published credential and the one IAM minted for the user, with the
    // identity each of them speaks for.
    let account_arn = identity_arn("user", "emulator");
    let user_arn = identity_arn("user", USER_NAME);
    let callers = [
        (
            "the account's own published credential",
            ACCOUNT_KEY,
            account_arn.as_str(),
        ),
        (
            "a credential IAM minted for a user",
            user_key.as_str(),
            user_arn.as_str(),
        ),
    ];

    // Creating the pipeline already started a run; let it settle, so each row's own
    // execution is the only one in flight when the row starts it — and so its completed
    // deploy stage is a state the first rollback row can target.
    let created = cp_ok(
        &router,
        ACCOUNT_KEY,
        "ListPipelineExecutions",
        &json!({"pipelineName": PIPELINE}),
    )
    .await["pipelineExecutionSummaries"][0]["pipelineExecutionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        settled(&router, "the creation run", &created).await,
        "Succeeded",
        "the creation run must deliver, so its stage can be rolled back to"
    );

    let mut rollback_target = created;
    for (case, key, expected) in callers {
        // A start of this caller's own.
        let started = cp_ok(
            &router,
            key,
            "StartPipelineExecution",
            &json!({"name": PIPELINE}),
        )
        .await["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the start reports an id"))
            .to_string();
        let reported = execution_of(&router, &started).await;
        assert_eq!(
            (
                reported["trigger"]["triggerType"].clone(),
                reported["trigger"]["triggerDetail"].clone()
            ),
            (json!("StartPipelineExecution"), json!(expected)),
            "case {case:?}: a started execution names the call and the principal that made \
             it, got {reported}"
        );
        assert_eq!(
            settled(&router, case, &started).await,
            "Succeeded",
            "case {case:?}: the started run must settle before the rollback below"
        );

        // ... and a rollback of this caller's own, which starts an execution of its own.
        // Each row restores a DIFFERENT earlier execution, so what each rollback reports
        // about its target cannot be satisfied by one constant either.
        let target = rollback_target.clone();
        let rolled = cp_ok(
            &router,
            key,
            "RollbackStage",
            &json!({
                "pipelineName": PIPELINE,
                "stageName": DEPLOY_STAGE,
                "targetPipelineExecutionId": target,
            }),
        )
        .await["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the rollback reports an id"))
            .to_string();
        let reported = execution_of(&router, &rolled).await;
        assert_eq!(
            (
                reported["trigger"]["triggerType"].clone(),
                reported["trigger"]["triggerDetail"].clone()
            ),
            (json!("ManualRollback"), json!(expected)),
            "case {case:?}: a rollback-started execution names the rollback and the \
             principal that asked for it, got {reported}"
        );
        // ... and never the execution it restored: that fact is reported where the model
        // states it, below, rather than in the member that identifies the caller.
        assert_ne!(
            reported["trigger"]["triggerDetail"],
            json!(target),
            "case {case:?}: the rollback's detail is the principal rather than the run it \
             went back to, got {reported}"
        );
        // WHICH execution the stage was restored to is also reported where the model puts
        // it, so a client can correlate the rollback with the execution it restored
        // whether it reads the trigger or the metadata.
        assert_eq!(
            reported["rollbackMetadata"],
            json!({"rollbackTargetPipelineExecutionId": target}),
            "case {case:?}: the rollback names the execution it restored, got {reported}"
        );
        assert_eq!(
            settled(&router, case, &rolled).await,
            "Succeeded",
            "case {case:?}: the rollback must settle before the next row"
        );
        rollback_target = started;
    }
}
