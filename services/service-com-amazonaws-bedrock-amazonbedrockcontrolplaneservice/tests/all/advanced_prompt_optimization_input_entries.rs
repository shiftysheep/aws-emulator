// SPDX-License-Identifier: CC0-1.0

//! The prompt-template ENTRIES an advanced prompt optimization job submits, asserted end to
//! end with this emulator's own Amazon S3 — and, where an entry brings a Lambda metric, its
//! own AWS Lambda — mounted beside the control plane on one engine, the way the assembled
//! emulator runs them.
//!
//! WHERE THE ENTRIES ARE. `CreateAdvancedPromptOptimizationJob` carries no prompt template in
//! its request: `inputConfig.s3Uri` is "the S3 URI of the JSONL input file containing prompt
//! templates and evaluation samples"
//! (`smithy_query(query="shape",shape="AdvancedPromptOptimizationInputConfig")`), and the
//! request declares no other member that could hold one
//! (`smithy_query(query="operation",operation="CreateAdvancedPromptOptimizationJob")`). An
//! ENTRY is therefore one record of that file, numbered from zero in the order the file lists
//! them.
//!
//! THE RULES UNDER TEST, both refused with the operation's modelled `ValidationException`
//! (`@httpError(400)`) and both minting nothing:
//!
//! * an entry that brings an evaluation metric of the caller's own — a model-as-a-judge
//!   configuration, or a Lambda function to score with — must also carry the label its scores
//!   are reported under, so a client can attribute them to the metric that produced them;
//! * the Lambda function such an entry names must be one AWS Lambda holds, because the
//!   optimization invokes it: the refusal states the entry's index and that function — quoted
//!   where it states what could not be accessed, and at the version a reference to it resolves
//!   to where it states what was not found.
//!
//! The rows differ along what the rules generalise over: WHICH member brings the metric,
//! WHICH entry of the file offends (the first, a later one), how the label is withheld
//! (absent, `null`, blank), how the file is written (one record per line, one array), and
//! whether the named function exists, was deleted, or was never created — named bare, at a
//! published version, or at the unpublished one.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{error_code, label, Reply};

/// The Region every call here is signed for. Amazon S3 places a bucket created with no
/// `LocationConstraint` in `us-east-1`, so one Region label serves the object store, the
/// control plane and the function ARNs alike.
const REGION: &str = "us-east-1";

/// The canonical emulator account id every ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The bucket the input files and the output prefix live in.
const BUCKET: &str = "example-apo-entries";

/// A role ARN inside Lambda's `RoleArn` pattern, for the functions created below.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/apo-metric";

/// A deployment package as `Code.ZipFile` carries it: base64 in a `restJson1` JSON body. The
/// content is irrelevant here — only that Lambda accepts it and stores a function — so it is
/// a fixed, valid base64 constant rather than a built archive.
const ZIP_FILE: &str = "UEsDBAoAAAAAAAAAAAA=";

/// One emulator: this control plane and the services that own what its submissions name, on a
/// single shared engine behind the production router.
struct Emulator {
    router: MultiServiceRouter,
}

/// This service and Amazon S3: the object store serves the submitted input file, and nothing
/// answers about a Lambda function, so only the label rule decides a submission.
fn emulator_with_objects() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    Emulator { router }
}

/// This service, Amazon S3 and AWS Lambda, so the function an entry names is resolved against
/// the service that OWNS functions.
fn emulator_with_objects_and_functions() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(engine),
    );
    Emulator { router }
}

impl Emulator {
    /// One call to the service whose signing name is `signing_name`, signed for [`REGION`]
    /// the way an SDK signs it; the scope is what routes the request.
    async fn call(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Reply {
        let request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://{signing_name}.{REGION}.amazonaws.com{path}"
            ))
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes::Bytes::from(body.unwrap_or_default()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let header_error = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(|value| error_code(value).to_string());
        let body: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        let error = header_error.or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(|value| error_code(value).to_string())
        });
        Reply {
            status,
            content_type,
            body,
            error,
        }
    }

    /// One control-plane call carrying a JSON body.
    async fn bedrock(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = body.map(|value| {
            serde_json::to_vec(&value).expect("a serializable control-plane request body")
        });
        self.call("bedrock", method, path, payload).await
    }

    /// One path-style request to the emulator's Amazon S3 front door, carrying `body`.
    async fn s3(&self, method: &str, path: &str, body: Vec<u8>) -> u16 {
        self.call("s3", method, path, Some(body)).await.status
    }

    /// `PUT /<bucket>` — `CreateBucket` — so the submissions below name a bucket the store
    /// holds.
    async fn given_bucket(&self) {
        let status = self.s3("PUT", &format!("/{BUCKET}"), Vec::new()).await;
        assert_eq!(
            status, 200,
            "the bucket {BUCKET} must be created first, got {status}"
        );
    }

    /// `PUT /<bucket>/<key>` — `PutObject` — staging one input file, and answering the
    /// `s3Uri` a submission names it by.
    async fn given_input_file(&self, case: &str, key: &str, text: &str) -> String {
        let status = self
            .s3(
                "PUT",
                &format!("/{BUCKET}/{key}"),
                text.as_bytes().to_vec(),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the input file {key} must be staged first, got {status}"
        );
        format!("s3://{BUCKET}/{key}")
    }

    /// `CreateAdvancedPromptOptimizationJob` over the input file at `input`.
    async fn create_job(&self, name: &str, input: &str) -> Reply {
        self.bedrock(
            "POST",
            "/advanced-prompt-optimization-jobs",
            Some(json!({
                "jobName": name,
                "inputConfig": { "s3Uri": input },
                "outputConfig": { "s3Uri": format!("s3://{BUCKET}/apo-output/") },
                "modelConfigurations": [{ "modelId": "amazon.nova-lite-v1:0" }],
            })),
        )
        .await
    }

    /// `GetAdvancedPromptOptimizationJob` on the job `identifier` names.
    async fn read_job(&self, identifier: &str) -> Reply {
        self.bedrock(
            "GET",
            &format!("/advanced-prompt-optimization-jobs/{}", label(identifier)),
            None,
        )
        .await
    }

    /// The `jobName` of every job `ListAdvancedPromptOptimizationJobs` reports.
    async fn listed_job_names(&self, case: &str) -> Vec<String> {
        let reply = self
            .bedrock("GET", "/advanced-prompt-optimization-jobs", None)
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: the listing must be served, got {} {:?}",
            reply.status, reply.body
        );
        reply
            .get("jobSummaries")
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|summary| {
                summary
                    .get("jobName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }

    /// Lambda `CreateFunction`, answering the ARN Lambda minted for the function.
    async fn given_function(&self, name: &str) -> String {
        let reply = self
            .call(
                "lambda",
                "POST",
                "/2015-03-31/functions",
                Some(
                    serde_json::to_vec(&json!({
                        "FunctionName": name,
                        "Role": ROLE_ARN,
                        "Runtime": "python3.12",
                        "Handler": "index.handler",
                        "Code": { "ZipFile": ZIP_FILE },
                    }))
                    .expect("a serializable Lambda request body"),
                ),
            )
            .await;
        assert_eq!(
            reply.status, 201,
            "the metric function {name} must be created first, got {} {:?}",
            reply.status, reply.body
        );
        reply.text("FunctionArn")
    }

    /// Lambda `DeleteFunction`, so a later read of the function answers that it is gone.
    async fn delete_function(&self, name: &str) {
        let reply = self
            .call("lambda", "DELETE", &format!("/2015-03-31/functions/{name}"), None)
            .await;
        assert_eq!(
            reply.status, 204,
            "the metric function {name} must be deleted, got {} {:?}",
            reply.status, reply.body
        );
    }

    /// That AWS Lambda itself holds no function at `function_arn` — read off Lambda's own
    /// `GetFunction`, so what the control plane refuses on is that service's own answer.
    async fn assert_lambda_holds_no_function(&self, case: &str, function_arn: &str) {
        let reply = self
            .call(
                "lambda",
                "GET",
                &format!("/2015-03-31/functions/{}", label(function_arn)),
                None,
            )
            .await;
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {case:?}: Lambda must answer that it holds no such function, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}

/// The sentence this service words for an entry whose metric function is not one Lambda
/// holds: fixed text around the entry's own index and the function the entry named — quoted
/// where it states what could not be accessed, and at the version a reference to it resolves
/// to (the unpublished version, for a reference naming none) where it states what was not
/// found. `function_arn` is a well-formed function ARN, which is what every row here names.
fn unreachable_function(index: usize, function_arn: &str) -> String {
    // A function ARN names the function under `:function:`, and a colon inside that field is
    // the version or alias a reference to it already reaches.
    let names_a_version = function_arn
        .split_once(":function:")
        .is_some_and(|(_, resource_id)| resource_id.contains(':'));
    let resolved = match names_a_version {
        true => function_arn.to_string(),
        false => format!("{function_arn}:$LATEST"),
    };
    format!(
        "Entry {index} evaluationMetricLambdaArn is not accessible: Cannot access Lambda \
         function '{function_arn}': Function not found: {resolved}"
    )
}

/// The ARN of a function of [`REGION`] under this account, as Lambda mints one.
fn function_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}")
}

/// A `.jsonl` input file whose records are `entries`, one per line.
fn jsonl(entries: &[Value]) -> String {
    entries
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// One prompt template carrying no evaluation metric of the caller's own.
fn plain_entry(text: &str) -> Value {
    json!({ "templateText": text, "inputVariables": ["text"] })
}

/// The sentence this service words for an entry that brings a metric of the caller's own and
/// no label: fixed text around the entry's own index.
fn missing_label(index: usize) -> String {
    format!(
        "Entry {index} customEvaluationMetricLabel cannot be null or empty when \
         customLLMJConfig or evaluationMetricLambdaArn is provided"
    )
}

/// Assert that `reply` is the modelled 400 `ValidationException` carrying `message`, and that
/// it handed back no job to address.
fn assert_refused(case: &str, reply: &Reply, message: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: the submission must be refused, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error.as_deref(),
        Some("ValidationException"),
        "case {case:?}: expected the modelled ValidationException, got {:?}",
        reply.error
    );
    let actual = reply.text("message");
    assert_eq!(
        actual, message,
        "case {case:?}: expected {message:?}, got {actual:?}"
    );
    assert_eq!(
        reply.get("jobArn"),
        Value::Null,
        "case {case:?}: a refused create mints no job, got {:?}",
        reply.body
    );
}

/// RULE: an entry bringing an evaluation metric of the caller's own must carry the label its
/// scores are reported under; otherwise the create is refused with the modelled 400
/// `ValidationException` naming that entry, and mints nothing.
///
/// No AWS Lambda is mounted here, so nothing is established about a function an entry names
/// and the LABEL is the only rule deciding these rows.
#[tokio::test]
async fn an_entry_bringing_its_own_metric_must_carry_a_metric_label() {
    let emu = emulator_with_objects();
    emu.given_bucket().await;
    let scorer = function_arn("apo-scorer");

    // (case, the file's records, the entry index refused — `None` when admitted)
    let rows: Vec<(&str, String, Option<usize>)> = vec![
        (
            "a Lambda metric with no label at all",
            jsonl(&[json!({
                "templateText": "Summarise {{text}}",
                "evaluationMetricLambdaArn": scorer,
            })]),
            Some(0),
        ),
        (
            "a Lambda metric whose label is null",
            jsonl(&[json!({
                "templateText": "Summarise {{text}}",
                "evaluationMetricLambdaArn": scorer,
                "customEvaluationMetricLabel": Value::Null,
            })]),
            Some(0),
        ),
        (
            "a Lambda metric whose label is blank",
            jsonl(&[json!({
                "templateText": "Summarise {{text}}",
                "evaluationMetricLambdaArn": scorer,
                "customEvaluationMetricLabel": "   ",
            })]),
            Some(0),
        ),
        (
            "a model-as-a-judge metric with no label",
            jsonl(&[json!({
                "templateText": "Summarise {{text}}",
                "customLLMJConfig": { "modelId": "amazon.nova-lite-v1:0" },
            })]),
            Some(0),
        ),
        (
            "the SECOND entry of the file is the unlabelled one",
            jsonl(&[
                json!({
                    "templateText": "Summarise {{text}}",
                    "evaluationMetricLambdaArn": scorer,
                    "customEvaluationMetricLabel": "relevance",
                }),
                json!({
                    "templateText": "Rewrite {{text}}",
                    "evaluationMetricLambdaArn": scorer,
                }),
            ]),
            Some(1),
        ),
        (
            "the THIRD entry of a file written as one array",
            json!([
                plain_entry("Summarise {{text}}"),
                plain_entry("Rewrite {{text}}"),
                json!({
                    "templateText": "Score {{text}}",
                    "customLLMJConfig": { "modelId": "amazon.nova-lite-v1:0" },
                }),
            ])
            .to_string(),
            Some(2),
        ),
        (
            "every metric labelled",
            jsonl(&[
                json!({
                    "templateText": "Summarise {{text}}",
                    "evaluationMetricLambdaArn": scorer,
                    "customEvaluationMetricLabel": "relevance",
                }),
                json!({
                    "templateText": "Rewrite {{text}}",
                    "customLLMJConfig": { "modelId": "amazon.nova-lite-v1:0" },
                    "customEvaluationMetricLabel": "fluency",
                }),
            ]),
            None,
        ),
        (
            "no metric of the caller's own at all, so no label is owed",
            jsonl(&[
                plain_entry("Summarise {{text}}"),
                plain_entry("Rewrite {{text}}"),
            ]),
            None,
        ),
        (
            "an empty file, which carries no entry to judge",
            String::new(),
            None,
        ),
    ];

    for (index, (case, text, refused_entry)) in rows.iter().enumerate() {
        let key = format!("apo-input/label-{index}.jsonl");
        let uri = emu.given_input_file(case, &key, text).await;
        let name = format!("apo-label-{index}");
        let reply = emu.create_job(&name, &uri).await;
        match refused_entry {
            Some(entry) => {
                assert_refused(case, &reply, &missing_label(*entry));
                // The refused submission left nothing behind: no job of that name is listed.
                let listed = emu.listed_job_names(case).await;
                assert!(
                    !listed.contains(&name),
                    "case {case:?}: a refused create lists no job, got {listed:?}"
                );
            }
            None => {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: the submission must be accepted, got {} {:?}",
                    reply.status, reply.body
                );
                let read_back = emu.read_job(&reply.text("jobArn")).await;
                assert_eq!(
                    read_back.text("jobName"),
                    name,
                    "case {case:?}: the minted job must read back, got {:?}",
                    read_back.body
                );
                let listed = emu.listed_job_names(case).await;
                assert!(
                    listed.contains(&name),
                    "case {case:?}: an accepted create is listed, got {listed:?}"
                );
            }
        }
    }
}

/// One row of [`an_entry_metric_function_must_be_one_lambda_holds`]: the case, the records of
/// the submitted input file, and the entry index with the function a refusal names — `None`
/// when the submission is admitted.
type FunctionRow = (&'static str, Vec<Value>, Option<(usize, String)>);

/// RULE: the Lambda function an entry names as its evaluation metric must be one AWS Lambda
/// holds — the optimization invokes it — so a submission naming a function that is not there
/// is refused with the modelled 400 `ValidationException` stating the entry's index and the
/// function it named, and mints nothing; a submission whose functions Lambda DOES hold is
/// accepted and round-trips through a read.
///
/// The rows differ along what the rule generalises over: whether the function was deleted or
/// never created, whether the entry names it bare or at a version, which entry of the file
/// names it, and whether another entry names one that is there.
#[tokio::test]
async fn an_entry_metric_function_must_be_one_lambda_holds() {
    let emu = emulator_with_objects_and_functions();
    emu.given_bucket().await;

    let live = emu.given_function("apo-live-scorer").await;
    let deleted = emu.given_function("apo-deleted-scorer").await;
    emu.delete_function("apo-deleted-scorer").await;
    let never = function_arn("apo-absent-scorer");

    /// One entry naming `arn` as its metric, labelled so the label rule is satisfied.
    fn scored_entry(text: &str, arn: &str) -> Value {
        json!({
            "templateText": text,
            "inputVariables": ["text"],
            "evaluationMetricLambdaArn": arn,
            "customEvaluationMetricLabel": "relevance",
        })
    }

    // (case, the file's records, the entry index and the function the refusal names — `None`
    //  when admitted)
    let rows: Vec<FunctionRow> = vec![
        (
            "the metric function was deleted",
            vec![scored_entry("Summarise {{text}}", &deleted)],
            Some((0, deleted.clone())),
        ),
        (
            "the metric function was never created",
            vec![scored_entry("Summarise {{text}}", &never)],
            Some((0, never.clone())),
        ),
        (
            "a later entry names the deleted function",
            vec![
                scored_entry("Summarise {{text}}", &live),
                plain_entry("Rewrite {{text}}"),
                scored_entry("Score {{text}}", &deleted),
            ],
            Some((2, deleted.clone())),
        ),
        (
            "the first unreachable function decides, though two are named",
            vec![
                scored_entry("Summarise {{text}}", &never),
                scored_entry("Score {{text}}", &deleted),
            ],
            Some((0, never.clone())),
        ),
        (
            "the entry names a published version of the deleted function",
            vec![scored_entry("Summarise {{text}}", &format!("{deleted}:1"))],
            Some((0, format!("{deleted}:1"))),
        ),
        (
            "the entry already names the unpublished version of an absent function",
            vec![scored_entry(
                "Summarise {{text}}",
                &format!("{never}:$LATEST"),
            )],
            Some((0, format!("{never}:$LATEST"))),
        ),
        (
            "every metric function is one Lambda holds",
            vec![
                scored_entry("Summarise {{text}}", &live),
                plain_entry("Rewrite {{text}}"),
            ],
            None,
        ),
        (
            "no entry names a function, so Lambda is not consulted",
            vec![plain_entry("Summarise {{text}}")],
            None,
        ),
    ];

    for (index, (case, entries, refusal)) in rows.iter().enumerate() {
        let key = format!("apo-input/function-{index}.jsonl");
        let uri = emu.given_input_file(case, &key, &jsonl(entries)).await;
        let name = format!("apo-function-{index}");
        let reply = emu.create_job(&name, &uri).await;
        let Some((entry, arn)) = refusal else {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: the submission must be accepted, got {} {:?}",
                reply.status, reply.body
            );
            let read_back = emu.read_job(&reply.text("jobArn")).await;
            assert_eq!(
                read_back.text("jobName"),
                name,
                "case {case:?}: the minted job must read back, got {:?}",
                read_back.body
            );
            let listed = emu.listed_job_names(case).await;
            assert!(
                listed.contains(&name),
                "case {case:?}: an accepted create is listed, got {listed:?}"
            );
            continue;
        };

        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: an unreachable metric function must be refused, got {} {:?}",
            reply.status,
            reply.body
        );
        // Lambda itself must answer that it holds no such function, so the refusal rests on
        // that service's own answer rather than on anything decided here.
        emu.assert_lambda_holds_no_function(case, arn).await;
        let message = reply.text("message");
        let expected = unreachable_function(*entry, arn);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            reply.get("jobArn"),
            Value::Null,
            "case {case:?}: a refused create mints no job, got {:?}",
            reply.body
        );
        // And nothing was left behind for a listing to report.
        let listed = emu.listed_job_names(case).await;
        assert!(
            !listed.contains(&name),
            "case {case:?}: a refused create lists no job, got {listed:?}"
        );
    }
}
