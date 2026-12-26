// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the PAYLOAD ARM an `InvokeDataAutomationLibraryIngestionJob`
//! submission pairs with its `operationType`.
//!
//! RULE. The payload a job ingests is the arm of the modelled `InlinePayload` union its
//! `operationType` performs — an upsert performs the entries an upsert puts in
//! (`upsertEntitiesInfo`), a delete the ids it takes out (`deleteEntitiesInfo`) — and no other
//! arm describes any work that operation does. Nothing in the model ties the two members
//! together (`smithy_query(query="shape",shape="InputConfiguration")` makes both of its members
//! optional and `operationType` is a member of the request beside them), so the constraint walk
//! that runs ahead of the handler cannot refuse the pair: where the REQUEST ITSELF carries the
//! payload, the service refuses the submission `400` `ValidationException` with its fixed
//! sentence for an invalid input parameter and mints nothing — never a job reporting a
//! completed status for work it never did, and never a library entity type with nowhere to
//! resolve an entity under it.
//!
//! The out-of-line spelling of the same payload is held to that same pairing, but only once the
//! object has been READ, which is after the job exists: such a job ingests nothing and settles
//! into its failed status instead (`tests/all/library_entity_ingestion_from_s3.rs`).
//!
//! A location the job never reads is no pre-condition of the submission either: a request
//! carrying BOTH members ingests the inline payload, so the object beside it is not resolved
//! against the object store and what the job applies is what the request stated.
//!
//! The two spellings also agree about the VALUES a payload carries: every member is held to
//! every constraint its modelled shape states — its `@pattern` as much as its `@length` —
//! whichever member of the input carried the payload, so a value the request boundary refuses
//! inline describes no payload a job can read out of an object either.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed-looking request — against this service and Amazon S3 mounted on ONE shared engine,
//! the way the assembled emulator runs them, so routing, HTTP binding, the constraint walk, the
//! handler and response serialization are all exercised, exactly as an AWS SDK
//! `bedrock-data-automation` client would.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, error_code, string_at};

/// The Region every case signs for, and the Region the staged bucket is created in.
const REGION: &str = "us-east-1";

/// The bucket every output prefix and staged object of this suite lives in.
const BUCKET: &str = "bda-payload-arm";

/// The entity type every submission names: one a created library does NOT already hold, so
/// whether a submission gave its library a type is observable.
const ENTITY_TYPE: &str = "RECOGNIZED_PERSON";

/// How long a case waits for the condition it polls for: the ingestion a submission owes falls
/// due a span after the call, and this budget is deliberately far wider than that span, so a
/// loaded host only makes the loop go round more often.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long the poll loop parks between looks. The runtime this workspace enables carries no
/// timer, so the test thread parks; a test may wait for a due instant, a handler may not.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// This service AND Amazon S3 over one shared engine, with the bucket every location names
/// created through S3's own front door.
async fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    let status = s3_put(&router, BUCKET.to_string(), Bytes::new()).await;
    assert_eq!(
        status, 200,
        "creating the bucket {BUCKET:?}: expected CreateBucket 200, got {status}"
    );
    router
}

/// One `PUT` against the emulator's S3 front door at the path `path` addresses: the bucket alone
/// is `CreateBucket`, a key under it is `PutObject`.
async fn s3_put(router: &MultiServiceRouter, path: String, body: Bytes) -> u16 {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{path}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(body)
        .expect("a valid S3 request");
    router.dispatch(request).await.status().as_u16()
}

/// Stage `document` as the object `key` of [`BUCKET`] and answer the `s3://` URI naming it.
async fn stage(router: &MultiServiceRouter, key: &str, document: &Value) -> String {
    let bytes = serde_json::to_vec(document).expect("a serializable document");
    let status = s3_put(router, format!("{BUCKET}/{key}"), Bytes::from(bytes)).await;
    assert_eq!(
        status, 200,
        "staging {key:?} in {BUCKET:?}: expected PutObject 200, got {status}"
    );
    format!("s3://{BUCKET}/{key}")
}

/// One request against this service's `restJson1` wire.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{REGION}/bedrock/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serializable body"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let decoded = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, decoded)
}

/// `CreateDataAutomationLibrary`; returns the `libraryArn` it minted.
async fn create_library(router: &MultiServiceRouter, name: &str) -> String {
    let (status, payload) = call(
        router,
        "PUT",
        "/data-automation-libraries/",
        &json!({ "libraryName": name }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: expected CreateDataAutomationLibrary 201, got {status} with {payload:?}"
    );
    string_at(&payload, "libraryArn", name)
}

/// The ingestion-job collection path of one library.
fn jobs_uri(library_arn: &str) -> String {
    format!(
        "/data-automation-libraries/{}/library-ingestion-jobs/",
        encode_label(library_arn)
    )
}

/// `InvokeDataAutomationLibraryIngestionJob` with the `inputConfiguration` and `operationType`
/// the case names.
async fn submit(
    router: &MultiServiceRouter,
    library_arn: &str,
    operation_type: &str,
    input: &Value,
    key: &str,
) -> (u16, Value) {
    let body = json!({
        "entityType": ENTITY_TYPE,
        "operationType": operation_type,
        "inputConfiguration": input,
        "outputConfiguration": { "s3Uri": format!("s3://{BUCKET}/output/{key}/") },
    });
    call(router, "PUT", &jobs_uri(library_arn), &body).await
}

/// The `jobArn`s `ListDataAutomationLibraryIngestionJobs` enumerates for one library.
async fn listed_jobs(router: &MultiServiceRouter, library_arn: &str, case: &str) -> Vec<String> {
    let (status, payload) = call(router, "POST", &jobs_uri(library_arn), &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListDataAutomationLibraryIngestionJobs 200, got {status} with \
         {payload:?}"
    );
    payload
        .get("jobs")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no jobs list in {payload:?}"))
        .iter()
        .map(|item| string_at(item, "jobArn", case))
        .collect()
}

/// The entity types `GetDataAutomationLibrary` reports for one library.
async fn reported_types(router: &MultiServiceRouter, library_arn: &str, case: &str) -> Vec<String> {
    let (status, payload) = call(
        router,
        "POST",
        &format!("/data-automation-libraries/{}/", encode_label(library_arn)),
        &json!({}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetDataAutomationLibrary 200, got {status} with {payload:?}"
    );
    payload
        .get("library")
        .and_then(|library| library.get("entityTypes"))
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no entityTypes in {payload:?}"))
        .iter()
        .map(|info| string_at(info, "entityType", case))
        .collect()
}

/// The `entityId`s `ListDataAutomationLibraryEntities` serves for the suite's entity type.
async fn listed_entities(
    router: &MultiServiceRouter,
    library_arn: &str,
    case: &str,
) -> Vec<String> {
    let (status, payload) = call(
        router,
        "POST",
        &format!(
            "/data-automation-libraries/{}/entityType/{}/entities/",
            encode_label(library_arn),
            encode_label(ENTITY_TYPE)
        ),
        &json!({}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListDataAutomationLibraryEntities 200, got {status} with \
         {payload:?}"
    );
    payload
        .get("entities")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no entities array in {payload:?}"))
        .iter()
        .map(|item| {
            let summary = item
                .get("vocabulary")
                .unwrap_or_else(|| panic!("case {case:?}: no vocabulary summary in {item:?}"));
            string_at(summary, "entityId", case)
        })
        .collect()
}

/// Read one ingestion job until it has left `IN_PROGRESS`, or the generous [`POLL_DEADLINE`]
/// passes; answers the `job` the read reported.
///
/// What a case waits for is the CONDITION the clock owes, not a length of time.
async fn poll_job(router: &MultiServiceRouter, library_arn: &str, job_arn: &str, case: &str) -> Value {
    let uri = format!(
        "/data-automation-libraries/{}/library-ingestion-jobs/{}",
        encode_label(library_arn),
        encode_label(job_arn)
    );
    let started = Instant::now();
    let mut last = (0u16, Value::Null);
    while started.elapsed() < POLL_DEADLINE {
        let (status, payload) = call(router, "POST", &uri, &json!({})).await;
        if let Some(job) = payload.get("job") {
            if status == 200
                && string_at(job, "jobStatus", case)
                    != state::library_ingestion::INGESTION_JOB_IN_PROGRESS
            {
                return job.clone();
            }
        }
        last = (status, payload);
        std::thread::sleep(POLL_INTERVAL);
    }
    panic!("case {case:?}: the job never settled; last answer was {last:?}")
}

/// The union's upsert arm, carrying one entry under `entity_id`.
fn upsert_arm(entity_id: &str) -> Value {
    json!({
        "upsertEntitiesInfo": [{
            "vocabulary": {
                "entityId": entity_id,
                "language": "EN",
                "phrases": [{ "text": "mockingbird" }],
            }
        }]
    })
}

/// The union's delete arm, naming `entity_id`.
fn delete_arm(entity_id: &str) -> Value {
    json!({ "deleteEntitiesInfo": { "entityIds": [entity_id] } })
}

/// Require one submission to be refused as carrying an invalid input parameter.
fn assert_invalid_input(case: &str, status: u16, payload: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {payload:?}"
    );
    assert_eq!(
        error_code(payload),
        "ValidationException",
        "case {case:?}: expected a ValidationException, got {payload:?}"
    );
    assert_eq!(
        payload.get("message").and_then(Value::as_str),
        Some(state::library_ingestion::INVALID_INGESTION_INPUT_MESSAGE),
        "case {case:?}: expected this service's sentence for an invalid input parameter, got \
         {payload:?}"
    );
    assert!(
        payload.get("jobArn").is_none(),
        "case {case:?}: a refusal answers no jobArn, got {payload:?}"
    );
}

/// RULE: an `inlinePayload` has to be the arm the submission's `operationType` performs — a
/// submission pairing an operation with the other arm describes no ingestion, so it is refused
/// as carrying an invalid input parameter and mints nothing, rather than reporting a completed
/// job and giving its library an entity type nothing can be resolved under.
///
/// The rows are the whole cross product of the modelled `LibraryIngestionJobOperationType`
/// value set (`smithy_query(query="shape",shape="LibraryIngestionJobOperationType")` ->
/// `["UPSERT", "DELETE"]`) with the `InlinePayload` union's two arms
/// (`smithy_query(query="shape",shape="InlinePayload")`), each against its own library, so what
/// each submission left behind is observable on its own.
#[tokio::test]
async fn an_inline_payload_must_be_the_arm_its_operation_type_performs() {
    let router = emulator().await;
    // (case, operationType, the inlinePayload arm, accepted?)
    let rows: [(&str, &str, Value, bool); 4] = [
        (
            "an upsert job carrying the upsert arm",
            "UPSERT",
            upsert_arm("person-1"),
            true,
        ),
        (
            "an upsert job carrying the delete arm",
            "UPSERT",
            delete_arm("person-1"),
            false,
        ),
        (
            "a delete job carrying the delete arm",
            "DELETE",
            delete_arm("person-1"),
            true,
        ),
        (
            "a delete job carrying the upsert arm",
            "DELETE",
            upsert_arm("person-1"),
            false,
        ),
    ];

    for (index, (case, operation_type, arm, accepted)) in rows.into_iter().enumerate() {
        let library = create_library(&router, &format!("arm_pairing_library_{index}")).await;
        let key = format!("arm-{index}");
        let (status, payload) = submit(
            &router,
            &library,
            operation_type,
            &json!({ "inlinePayload": arm }),
            &key,
        )
        .await;

        if accepted {
            assert_eq!(
                status, 201,
                "case {case:?}: expected InvokeDataAutomationLibraryIngestionJob 201, got \
                 {status} with {payload:?}"
            );
            let job_arn = string_at(&payload, "jobArn", case);
            assert_eq!(
                listed_jobs(&router, &library, case).await,
                vec![job_arn.clone()],
                "case {case:?}: exactly the accepted submission's job must be enumerated"
            );
            let job = poll_job(&router, &library, &job_arn, case).await;
            assert_eq!(
                string_at(&job, "jobStatus", case),
                state::library_ingestion::INGESTION_JOB_COMPLETED,
                "case {case:?}: a job whose payload is the arm it performs completes, got {job:?}"
            );
            // What such a job applied is the arm it carried: the upsert's entry is resolvable,
            // the delete's id was never there to take out.
            let want: Vec<String> = if operation_type == "UPSERT" {
                vec!["person-1".to_string()]
            } else {
                Vec::new()
            };
            assert_eq!(
                listed_entities(&router, &library, case).await,
                want,
                "case {case:?}: expected the entities that arm describes"
            );
        } else {
            assert_invalid_input(case, status, &payload);
            assert!(
                listed_jobs(&router, &library, case).await.is_empty(),
                "case {case:?}: a refused submission leaves no job behind"
            );
            assert!(
                listed_entities(&router, &library, case).await.is_empty(),
                "case {case:?}: a refused submission ingests nothing"
            );
            assert_eq!(
                reported_types(&router, &library, case).await,
                vec![state::library_entity_types::PROVISIONED_ENTITY_TYPE.to_string()],
                "case {case:?}: a refused submission gives its library no entity type"
            );
        }
    }
}

/// One upsert payload carrying a single vocabulary entry, as EITHER spelling of the input
/// carries it: the request's own `inlinePayload`, or the document an object holds.
fn vocabulary_payload(entity_id: &str, description: Option<&str>, text: &str) -> Value {
    let mut vocabulary = json!({
        "entityId": entity_id,
        "language": "EN",
        "phrases": [{ "text": text }],
    });
    if let Some(description) = description {
        vocabulary["description"] = json!(description);
    }
    json!({ "upsertEntitiesInfo": [{ "vocabulary": vocabulary }] })
}

/// RULE: a value of a payload member is held to EVERY constraint its modelled shape carries —
/// its `@pattern` as much as its `@length` — whichever member of the input carried the
/// payload, so one spelling of the input never admits a payload the other refuses.
///
/// The rows differ along what the two patterns in play generalise over: `EntityDescription`'s
/// is a character class, so a description is built of ASCII text, of the accented, currency
/// and symbol characters the class names, of a script it does not name, and of more characters
/// than its length admits; `PhraseText`'s is `.+`, which admits any script and refuses only a
/// value made of nothing but a line break
/// (`smithy_query(query="shape",shape="EntityDescription,PhraseText")`). Each row submits the
/// SAME payload twice, once inline and once out of an object, and requires the two answers to
/// agree about it.
#[tokio::test]
async fn both_spellings_of_one_payload_agree_about_the_values_the_model_admits() {
    let router = emulator().await;
    // The published ceiling of `EntityDescription` (`@length(min: 0, max: 300)`), one past it.
    let past_the_ceiling = "d".repeat(301);
    // (case, the entry's description, its phrase text, whether the model admits the payload)
    let rows: Vec<(&str, Option<&str>, &str, bool)> = vec![
        (
            "a description of ASCII text",
            Some("a mockingbird"),
            "mockingbird",
            true,
        ),
        (
            "a description of the accented, currency and symbol characters the class names",
            Some("Œuvre café ¡Olé! €5 ✓"),
            "mockingbird",
            true,
        ),
        (
            "a description in a script the class does not name",
            Some("описание"),
            "mockingbird",
            false,
        ),
        (
            "a description one character past the modelled ceiling",
            Some(past_the_ceiling.as_str()),
            "mockingbird",
            false,
        ),
        (
            "a phrase text of nothing but a line break",
            Some("a mockingbird"),
            "\n",
            false,
        ),
    ];

    for (index, (case, description, text, admitted)) in rows.into_iter().enumerate() {
        let library = create_library(&router, &format!("document_values_library_{index}")).await;
        let payload = vocabulary_payload("person-1", description, text);

        // The payload the REQUEST ITSELF states: the request boundary's constraint walk is
        // what admits or refuses it, before any job exists.
        let (status, answer) = submit(
            &router,
            &library,
            "UPSERT",
            &json!({ "inlinePayload": payload.clone() }),
            &format!("inline-{index}"),
        )
        .await;
        if admitted {
            assert_eq!(
                status, 201,
                "case {case:?} inline: expected the payload admitted, got {status} with \
                 {answer:?}"
            );
            let job_arn = string_at(&answer, "jobArn", case);
            let job = poll_job(&router, &library, &job_arn, case).await;
            assert_eq!(
                string_at(&job, "jobStatus", case),
                state::library_ingestion::INGESTION_JOB_COMPLETED,
                "case {case:?} inline: expected the job to complete, got {job:?}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?} inline: expected the payload refused on input, got {status} with \
                 {answer:?}"
            );
            assert_eq!(
                error_code(&answer),
                "ValidationException",
                "case {case:?} inline: expected a ValidationException, got {answer:?}"
            );
            assert!(
                listed_jobs(&router, &library, case).await.is_empty(),
                "case {case:?} inline: a refused submission leaves no job behind"
            );
        }

        // The SAME payload out of an object: the document has passed no constraint walk of its
        // own, so the job that reads it is what answers for it.
        let s3_uri = stage(
            &router,
            &format!("documents/values-{index}.json"),
            &payload,
        )
        .await;
        let (status, answer) = submit(
            &router,
            &library,
            "UPSERT",
            &json!({ "s3Object": { "s3Uri": s3_uri } }),
            &format!("object-{index}"),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?} out of an object: the object is read once the job exists, so the \
             submission is accepted; got {status} with {answer:?}"
        );
        let job_arn = string_at(&answer, "jobArn", case);
        let job = poll_job(&router, &library, &job_arn, case).await;
        let (want_status, want_error) = if admitted {
            (state::library_ingestion::INGESTION_JOB_COMPLETED, None)
        } else {
            (
                state::library_ingestion::INGESTION_JOB_FAILED,
                Some(state::ingested_payload::INVALID_SOURCE_ERROR_TYPE),
            )
        };
        assert_eq!(
            (
                string_at(&job, "jobStatus", case),
                job.get("errorType").and_then(Value::as_str)
            ),
            (want_status.to_string(), want_error),
            "case {case:?} out of an object: the two spellings of one payload must agree about \
             it, got {job:?}"
        );

        // And so does what each left behind: the entity the admitted payload describes is
        // resolvable, the refused one ingested nothing through either member.
        let listed = listed_entities(&router, &library, case).await;
        let want: Vec<String> = if admitted {
            vec!["person-1".to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(
            listed, want,
            "case {case:?}: expected the entities the payload describes under each spelling"
        );
    }
}

/// object beside it is a location the job never reads — it is no pre-condition of the
/// submission, and nothing of it reaches the library.
///
/// The rows differ along what the object beside the payload is: one the store holds nothing at
/// all at, and one carrying a DIFFERENT payload, so which arm the job ingested is observable.
#[tokio::test]
async fn an_object_beside_an_inline_payload_is_never_read() {
    let router = emulator().await;
    let staged = stage(
        &router,
        "documents/beside-the-payload.json",
        &upsert_arm("person-from-the-object"),
    )
    .await;

    // (case, the s3Object's s3Uri, the entityId the inline payload upserts)
    let rows: [(&str, String, &str); 2] = [
        (
            "an object the store holds nothing at",
            format!("s3://{BUCKET}/documents/never-staged.json"),
            "person-from-the-request",
        ),
        (
            "an object carrying a different payload",
            staged,
            "person-beside-the-object",
        ),
    ];

    for (index, (case, s3_uri, entity_id)) in rows.into_iter().enumerate() {
        let library = create_library(&router, &format!("both_arms_library_{index}")).await;
        let key = format!("both-{index}");
        let input = json!({
            "inlinePayload": upsert_arm(entity_id),
            "s3Object": { "s3Uri": s3_uri },
        });
        let (status, payload) = submit(&router, &library, "UPSERT", &input, &key).await;
        assert_eq!(
            status, 201,
            "case {case:?}: an object the job never reads is no pre-condition, so the \
             submission must be accepted; got {status} with {payload:?}"
        );
        let job_arn = string_at(&payload, "jobArn", case);
        let job = poll_job(&router, &library, &job_arn, case).await;
        assert_eq!(
            string_at(&job, "jobStatus", case),
            state::library_ingestion::INGESTION_JOB_COMPLETED,
            "case {case:?}: the job ingests the inline payload, so it completes, got {job:?}"
        );
        assert_eq!(
            listed_entities(&router, &library, case).await,
            vec![entity_id.to_string()],
            "case {case:?}: expected exactly the entity the REQUEST's payload describes"
        );
    }

    // The same absent object WITHOUT an inline payload beside it IS the payload's source, so
    // the submission naming it is refused: the member is resolved exactly when the job reads it.
    let library = create_library(&router, "both_arms_control_library").await;
    let case = "the same absent object as the payload's only source";
    let (status, payload) = submit(
        &router,
        &library,
        "UPSERT",
        &json!({ "s3Object": { "s3Uri": format!("s3://{BUCKET}/documents/never-staged.json") } }),
        "control",
    )
    .await;
    assert_invalid_input(case, status, &payload);
    assert!(
        listed_jobs(&router, &library, case).await.is_empty(),
        "case {case:?}: a refused submission leaves no job behind"
    );
}
