// SPDX-License-Identifier: CC0-1.0

//! Which ARN of its own resources this endpoint ADMITS, over every operation that resolves
//! one.
//!
//! THE RULE under test: an ARN addresses a resource of the endpoint the request reached, so
//! an ARN the member's modelled `@pattern` admits but whose Region field is not the Region the
//! request was signed for addresses nothing this endpoint can serve — it is refused with the
//! modelled `ValidationException` (HTTP 400) and the service's fixed sentence for the resource
//! FAMILY it names, DECIDED ON THE INPUT: the refusal is the same whether the store holds a
//! resource under that ARN or not, and it never arrives as the 404 a client reads as "create
//! it, or treat it as deleted".
//!
//! The suites are TABLE-driven along what the rule generalises over: the MEMBER the ARN is
//! carried in (`libraryArn`, `projectArn`, `jobArn`), the OPERATION handed it (the library's
//! own read, update and delete, the three ingestion-job operations bound under it, the
//! project's own read, update and delete, and the operations that take one in their request
//! BODY — the project listing's `libraryFilter`, the blueprint listing's `projectFilter`, and
//! the `dataAutomationLibraryConfiguration` a project create or update would persist a
//! reference through), the ARN's Region (a short one, a long one, another partition's), the
//! Region the request is signed for, and whether the resource the ARN names exists at all.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, error_code, string_at};

/// The Region every case signs for unless it says otherwise.
const REGION: &str = "us-east-1";

/// A SigV4 `Authorization` header for this service's signing name (`bedrock`, per
/// `OPERATIONS.md`); the handlers read the Region out of its credential scope.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{region}/bedrock/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// The emulator under test: one shared engine, one mounted service, request authentication
/// off so the suite signs nothing for real.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Dispatch one request signed for `region`, and return its status and decoded body.
async fn call(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header("authorization", authorization(region))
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

/// A well-formed `DataAutomationLibraryArn` in `region`, naming a library no create minted:
/// the resource id is 12 characters of `[a-zA-Z0-9-]`, so the modelled pattern admits it and
/// the request reaches the handler.
fn library_arn(region: &str) -> String {
    format!("arn:aws:bedrock:{region}:000000000000:data-automation-library/abcdefabcdef")
}

/// A well-formed `DataAutomationLibraryIngestionJobArn` in `region`, for the same reason.
fn job_arn(region: &str) -> String {
    format!(
        "arn:aws:bedrock:{region}:000000000000:data-automation-library-ingestion-job/abcdefabcdef"
    )
}

/// A well-formed `DataAutomationProjectArn` in `REGION`, naming a project no create minted:
/// what `UpdateDataAutomationProject` binds to its URI, so the call reaches the handler.
fn project_arn() -> String {
    project_arn_in(REGION)
}

/// A well-formed `DataAutomationProjectArn` in `region`, for the same reason.
fn project_arn_in(region: &str) -> String {
    format!("arn:aws:bedrock:{region}:000000000000:data-automation-project/abcdefabcdef")
}

/// A `dataAutomationLibraryConfiguration` naming one library — the member a project write
/// persists a `libraryArn` through (`smithy_query(query="shape",
/// shape="DataAutomationLibraryConfiguration,DataAutomationLibraryItem")`).
fn library_configuration(arn: &str) -> Value {
    json!({ "libraries": [{ "libraryArn": arn }] })
}

/// A submission body: the members `InvokeDataAutomationLibraryIngestionJob` requires.
fn submission() -> Value {
    json!({
        "entityType": "VOCABULARY",
        "operationType": "UPSERT",
        "inputConfiguration": {
            "inlinePayload": {
                "upsertEntitiesInfo": [{
                    "vocabulary": {
                        "entityId": "admission-entity",
                        "language": "EN",
                        "phrases": [{ "text": "mockingbird" }],
                    },
                }],
            },
        },
        "outputConfiguration": { "s3Uri": "s3://bda-ingestion/output/admission" },
    })
}

/// One operation that resolves a `libraryArn`, as a call built from that ARN: its name, the
/// method and the URI the model binds it to, and the body it carries.
struct Addressed {
    operation: &'static str,
    method: &'static str,
    uri: String,
    body: Value,
}

/// Every operation that resolves a `libraryArn`, addressed at `arn`.
///
/// Source: `smithy_query(query="digest")` — the operations whose `@http` URI carries
/// `{libraryArn}` (`/data-automation-libraries/{libraryArn}/` and the ingestion-job
/// collection under it), plus the ones that take the same `DataAutomationLibraryArn` in the
/// request BODY: `ListDataAutomationProjects` through `libraryFilter`
/// (`smithy_query(query="shape",shape="DataAutomationLibraryFilter")`) and the two project
/// writes through `dataAutomationLibraryConfiguration.libraries[]`
/// (`smithy_query(query="shape",shape="DataAutomationLibraryItem")`, the very same target).
/// The two entity-reading operations of that URI space are still
/// scaffolded, so they are not listed; they take the same admission check through the same
/// module when they are implemented.
fn addressed_operations(arn: &str) -> Vec<Addressed> {
    let library = format!("/data-automation-libraries/{}/", encode_label(arn));
    let jobs = format!(
        "/data-automation-libraries/{}/library-ingestion-jobs/",
        encode_label(arn)
    );
    vec![
        Addressed {
            operation: "GetDataAutomationLibrary",
            method: "POST",
            uri: library.clone(),
            body: json!({}),
        },
        Addressed {
            operation: "UpdateDataAutomationLibrary",
            method: "PUT",
            uri: library.clone(),
            body: json!({ "libraryDescription": "admission" }),
        },
        Addressed {
            operation: "DeleteDataAutomationLibrary",
            method: "DELETE",
            uri: library,
            body: json!({}),
        },
        Addressed {
            operation: "ListDataAutomationLibraryIngestionJobs",
            method: "POST",
            uri: jobs.clone(),
            body: json!({}),
        },
        Addressed {
            operation: "InvokeDataAutomationLibraryIngestionJob",
            method: "PUT",
            uri: jobs.clone(),
            body: submission(),
        },
        Addressed {
            operation: "GetDataAutomationLibraryIngestionJob",
            method: "POST",
            uri: format!("{jobs}{}", encode_label(&job_arn(REGION))),
            body: json!({}),
        },
        Addressed {
            operation: "ListDataAutomationProjects",
            method: "POST",
            uri: "/data-automation-projects/".to_string(),
            body: json!({ "libraryFilter": { "libraryArn": arn } }),
        },
        Addressed {
            operation: "CreateDataAutomationProject",
            method: "PUT",
            uri: "/data-automation-projects/".to_string(),
            body: json!({
                "projectName": "admission_project",
                "standardOutputConfiguration": {},
                "dataAutomationLibraryConfiguration": library_configuration(arn),
            }),
        },
        Addressed {
            operation: "UpdateDataAutomationProject",
            method: "PUT",
            uri: format!(
                "/data-automation-projects/{}/",
                encode_label(&project_arn())
            ),
            body: json!({
                "standardOutputConfiguration": {},
                "dataAutomationLibraryConfiguration": library_configuration(arn),
            }),
        },
    ]
}

/// RULE: every operation handed a `libraryArn` of another Region refuses it 400
/// `ValidationException` with the service's fixed sentence — whatever that Region is.
#[tokio::test]
async fn a_library_arn_of_another_region_is_refused_on_the_input() {
    let router = emulator();

    // The rows span the Region field the modelled pattern admits (`[a-zA-Z0-9-]*`): a short
    // label, a long one, another partition's, and one of a Region that is not an AWS Region
    // at all. None of them is the Region the request is signed for.
    let regions = ["eu-west-1", "ap-southeast-2", "us-gov-west-1", "us-east-10"];
    for region in regions {
        let arn = library_arn(region);
        for call_spec in addressed_operations(&arn) {
            let case = format!("{} in {region}", call_spec.operation);
            let (status, payload) = call(
                &router,
                REGION,
                call_spec.method,
                &call_spec.uri,
                &call_spec.body,
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {payload:?}"
            );
            assert_eq!(
                error_code(&payload),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {payload:?}"
            );
            assert_eq!(
                payload.get("message").and_then(Value::as_str),
                Some(state::library_arn::WRONG_REGION_MESSAGE),
                "case {case:?}: expected {:?}, got {payload:?}",
                state::library_arn::WRONG_REGION_MESSAGE
            );
        }
    }
}

/// Every operation that resolves a `projectArn`, addressed at `arn`: the project's own read,
/// update and delete (`/data-automation-projects/{projectArn}/`), and the blueprint listing,
/// which resolves the same member out of a FILTER
/// (`smithy_query(query="shape",shape="DataAutomationProjectFilter")`).
fn project_addressed_operations(arn: &str) -> Vec<Addressed> {
    let project = format!("/data-automation-projects/{}/", encode_label(arn));
    vec![
        Addressed {
            operation: "GetDataAutomationProject",
            method: "POST",
            uri: project.clone(),
            body: json!({}),
        },
        Addressed {
            operation: "UpdateDataAutomationProject",
            method: "PUT",
            uri: project.clone(),
            body: json!({ "standardOutputConfiguration": {} }),
        },
        Addressed {
            operation: "DeleteDataAutomationProject",
            method: "DELETE",
            uri: project,
            body: json!({}),
        },
        Addressed {
            operation: "ListBlueprints",
            method: "POST",
            uri: "/blueprints/".to_string(),
            body: json!({ "projectFilter": { "projectArn": arn } }),
        },
    ]
}

/// RULE: every operation handed a `projectArn` of another Region refuses it 400
/// `ValidationException` with the same fixed sentence the library family states — the
/// sentence names neither the member nor the family — whatever that Region is, and whether
/// the ARN is bound to the URI or carried in a filter.
#[tokio::test]
async fn a_project_arn_of_another_region_is_refused_on_the_input() {
    let router = emulator();

    // The same Region spread as the library rows: a short label, a long one, another
    // partition's, and one of no AWS Region at all. None is the Region the request is signed
    // for.
    for region in ["eu-west-1", "ap-southeast-2", "us-gov-west-1", "us-east-10"] {
        let arn = project_arn_in(region);
        for call_spec in project_addressed_operations(&arn) {
            let case = format!("{} in {region}", call_spec.operation);
            let (status, payload) = call(
                &router,
                REGION,
                call_spec.method,
                &call_spec.uri,
                &call_spec.body,
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {payload:?}"
            );
            assert_eq!(
                error_code(&payload),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {payload:?}"
            );
            assert_eq!(
                payload.get("message").and_then(Value::as_str),
                Some(state::library_arn::WRONG_REGION_MESSAGE),
                "case {case:?}: expected {:?}, got {payload:?}",
                state::library_arn::WRONG_REGION_MESSAGE
            );
        }
    }
}

/// RULE: the ingestion job's own read admits its `jobArn` by the same rule, and words it the
/// way this service words an ingestion-job ARN it cannot admit — a sentence of that FAMILY's
/// own, distinct from the one the library and project families state.
///
/// The rows span the same Regions, with the `libraryArn` the job is addressed through always
/// the endpoint's own, so the refusal under test is the one about the `jobArn`.
#[tokio::test]
async fn a_job_arn_of_another_region_is_refused_on_the_input() {
    let router = emulator();
    let library = library_arn(REGION);

    for region in ["eu-west-1", "ap-southeast-2", "us-gov-west-1", "us-east-10"] {
        let case = format!("GetDataAutomationLibraryIngestionJob in {region}");
        let uri = format!(
            "/data-automation-libraries/{}/library-ingestion-jobs/{}",
            encode_label(&library),
            encode_label(&job_arn(region))
        );
        let (status, payload) = call(&router, REGION, "POST", &uri, &json!({})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload:?}"
        );
        assert_eq!(
            error_code(&payload),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {payload:?}"
        );
        assert_eq!(
            payload.get("message").and_then(Value::as_str),
            Some(state::library_arn::INVALID_INGESTION_JOB_ARN_MESSAGE),
            "case {case:?}: expected {:?}, got {payload:?}",
            state::library_arn::INVALID_INGESTION_JOB_ARN_MESSAGE
        );
    }

    // A `jobArn` of the endpoint's OWN Region is admitted and then resolved by the store's
    // own question, which for a job no submission minted is the modelled 404 with this
    // family's own not-found sentence — so the refusal above is about the Region and not
    // about the member.
    let uri = format!(
        "/data-automation-libraries/{}/library-ingestion-jobs/{}",
        encode_label(&library),
        encode_label(&job_arn(REGION))
    );
    let (status, payload) = call(&router, REGION, "POST", &uri, &json!({})).await;
    assert_eq!(
        status, 404,
        "case \"an admitted jobArn\": expected HTTP 404, got {status} with {payload:?}"
    );
    assert_eq!(
        payload.get("message").and_then(Value::as_str),
        Some(state::LIBRARY_ARN_NOT_FOUND_MESSAGE),
        "case \"an admitted jobArn\": the library it is addressed through is the first thing \
         that resolves, got {payload:?}"
    );
}

/// RULE: the refusal is about the INPUT, not about the store — an ARN of another Region is
/// refused the same way whether or not this store holds a library under it, and the library
/// it names is left exactly as it was.
#[tokio::test]
async fn the_refusal_precedes_the_lookup() {
    let router = emulator();

    // A library CREATED at another endpoint: the create is signed for `eu-west-1`, so the
    // ARN it mints carries that Region.
    let (status, created) = call(
        &router,
        "eu-west-1",
        "PUT",
        "/data-automation-libraries/",
        &json!({ "libraryName": "admission_library", "libraryDescription": "held" }),
    )
    .await;
    assert_eq!(
        status, 201,
        "the create must succeed, got {status} with {created:?}"
    );
    let arn = string_at(&created, "libraryArn", "create");

    // Read from the OTHER endpoint: the library exists, and the answer is still the
    // input refusal rather than a 200 or a 404.
    let (status, payload) = call(
        &router,
        REGION,
        "POST",
        &format!("/data-automation-libraries/{}/", encode_label(&arn)),
        &json!({}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a stored library read from another endpoint\": expected HTTP 400, got \
         {status} with {payload:?}"
    );
    assert_eq!(
        payload.get("message").and_then(Value::as_str),
        Some(state::library_arn::WRONG_REGION_MESSAGE),
        "case \"a stored library read from another endpoint\": expected {:?}, got {payload:?}",
        state::library_arn::WRONG_REGION_MESSAGE
    );

    // A delete refused on the input performs nothing: the library still reads back from its
    // own endpoint, unchanged and ACTIVE.
    let (status, payload) = call(
        &router,
        REGION,
        "DELETE",
        &format!("/data-automation-libraries/{}/", encode_label(&arn)),
        &json!({}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a delete from another endpoint\": expected HTTP 400, got {status} with \
         {payload:?}"
    );
    let (status, read) = call(
        &router,
        "eu-west-1",
        "POST",
        &format!("/data-automation-libraries/{}/", encode_label(&arn)),
        &json!({}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the library's own endpoint\": expected HTTP 200, got {status} with {read:?}"
    );
    let library = read
        .get("library")
        .unwrap_or_else(|| panic!("case \"the library's own endpoint\": no library in {read:?}"));
    assert_eq!(
        string_at(library, "status", "the library's own endpoint"),
        state::LIBRARY_ACTIVE,
        "case \"the library's own endpoint\": the refused calls must have moved nothing, got \
         {library:?}"
    );
    assert_eq!(
        library.get("libraryDescription").and_then(Value::as_str),
        Some("held"),
        "case \"the library's own endpoint\": the refused update must have written nothing, \
         got {library:?}"
    );

    // The same stored library named in the project listing's FILTER: from the other
    // endpoint the answer is the input refusal, and from its own endpoint the filter is
    // admitted and resolved, so the listing answers a page.
    let filter = json!({ "libraryFilter": { "libraryArn": arn } });
    let (status, payload) = call(
        &router,
        REGION,
        "POST",
        "/data-automation-projects/",
        &filter,
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a stored library filtered from another endpoint\": expected HTTP 400, got \
         {status} with {payload:?}"
    );
    assert_eq!(
        payload.get("message").and_then(Value::as_str),
        Some(state::library_arn::WRONG_REGION_MESSAGE),
        "case \"a stored library filtered from another endpoint\": expected {:?}, got \
         {payload:?}",
        state::library_arn::WRONG_REGION_MESSAGE
    );
    let (status, payload) = call(
        &router,
        "eu-west-1",
        "POST",
        "/data-automation-projects/",
        &filter,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a stored library filtered from its own endpoint\": expected HTTP 200, got \
         {status} with {payload:?}"
    );
    assert!(
        payload.get("projects").is_some_and(Value::is_array),
        "case \"a stored library filtered from its own endpoint\": expected a page of \
         projects, got {payload:?}"
    );
}

/// Assert one call was refused the way an inadmissible `libraryArn` is: the modelled
/// `ValidationException` at 400, carrying the service's fixed sentence for the rule.
fn assert_wrong_region(case: &str, status: u16, payload: &Value) {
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
        Some(state::library_arn::WRONG_REGION_MESSAGE),
        "case {case:?}: expected {:?}, got {payload:?}",
        state::library_arn::WRONG_REGION_MESSAGE
    );
}

/// The `project` structure one `GetDataAutomationProject` carries.
async fn read_project(router: &MultiServiceRouter, region: &str, arn: &str, case: &str) -> Value {
    let (status, payload) = call(
        router,
        region,
        "POST",
        &format!("/data-automation-projects/{}/", encode_label(arn)),
        &json!({}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetDataAutomationProject 200, got {status} with {payload:?}"
    );
    payload.get("project").cloned().unwrap_or_else(|| {
        panic!("case {case:?}: GetDataAutomationProject returned no project: {payload:?}")
    })
}

/// RULE on the two project WRITE paths: a `libraryArn` a project's configuration would
/// persist a reference through is the same modelled member, so it is admitted by the same
/// rule — decided on the INPUT, so the refusal is the same whether or not this store holds a
/// library under the ARN, nothing is written, and an ARN of the endpoint's own Region is
/// admitted and then resolved by the store's own question.
#[tokio::test]
async fn a_project_write_admits_every_library_reference_it_would_persist() {
    let router = emulator();

    // A library CREATED at another endpoint: the create is signed for `eu-west-1`, so the ARN
    // it mints carries that Region and this store DOES hold a library under it.
    let (status, created) = call(
        &router,
        "eu-west-1",
        "PUT",
        "/data-automation-libraries/",
        &json!({ "libraryName": "write_admission_library" }),
    )
    .await;
    assert_eq!(
        status, 201,
        "the fixture library must be created, got {status} with {created:?}"
    );
    let foreign = string_at(&created, "libraryArn", "the other endpoint's library");

    let write_body = json!({
        "projectName": "write_admission_project",
        "standardOutputConfiguration": {},
        "dataAutomationLibraryConfiguration": library_configuration(&foreign),
    });

    // A create signed for THIS endpoint, referencing it: the answer is the input refusal —
    // the library is not missing, so the missing-library sentence would be a lie.
    let case = "a create referencing a library of another endpoint";
    let (status, payload) = call(
        &router,
        REGION,
        "PUT",
        "/data-automation-projects/",
        &write_body,
    )
    .await;
    assert_wrong_region(case, status, &payload);

    // From the library's OWN endpoint the same reference is admitted and resolves, so the
    // project is created and reads back carrying it — which is also the evidence that the
    // refused create stored nothing: the `projectName` it was refused under is still free.
    let case = "a create referencing a library of this endpoint";
    let (status, payload) = call(
        &router,
        "eu-west-1",
        "PUT",
        "/data-automation-projects/",
        &write_body,
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: an admitted reference that resolves must be created, got {status} \
         with {payload:?}"
    );
    let project = string_at(&payload, "projectArn", case);
    let stored = read_project(&router, "eu-west-1", &project, case).await;
    assert_eq!(
        stored.get("dataAutomationLibraryConfiguration"),
        Some(&library_configuration(&foreign)),
        "case {case:?}: the admitted reference must be the one the project reports, got \
         {stored:?}"
    );

    // The UPDATE path: a project of THIS endpoint, referencing a library of this endpoint.
    let case = "an update referencing a library of another endpoint";
    let (status, own) = call(
        &router,
        REGION,
        "PUT",
        "/data-automation-libraries/",
        &json!({ "libraryName": "write_admission_own_library" }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: the fixture library must be created, got {status} with {own:?}"
    );
    let own = string_at(&own, "libraryArn", case);
    let (status, created) = call(
        &router,
        REGION,
        "PUT",
        "/data-automation-projects/",
        &json!({
            "projectName": "write_admission_updated_project",
            "standardOutputConfiguration": {},
            "dataAutomationLibraryConfiguration": library_configuration(&own),
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: the fixture project must be created, got {status} with {created:?}"
    );
    let updated = string_at(&created, "projectArn", case);
    let before = read_project(&router, REGION, &updated, case).await;

    // Updated with a reference of another Region: the same input refusal, and the project is
    // left exactly as it was.
    let (status, payload) = call(
        &router,
        REGION,
        "PUT",
        &format!("/data-automation-projects/{}/", encode_label(&updated)),
        &json!({
            "standardOutputConfiguration": {},
            "dataAutomationLibraryConfiguration": library_configuration(&foreign),
        }),
    )
    .await;
    assert_wrong_region(case, status, &payload);
    let after = read_project(&router, REGION, &updated, case).await;
    for member in ["dataAutomationLibraryConfiguration", "lastModifiedTime"] {
        assert_eq!(
            after.get(member),
            before.get(member),
            "case {case:?}: a refused update must leave {member} as it was, got {after:?}"
        );
    }

    // The same update carrying a reference this endpoint admits is applied, so the refusal
    // above was about the ARN's Region and not about the member.
    let case = "an update referencing a library of this endpoint";
    let (status, payload) = call(
        &router,
        REGION,
        "PUT",
        &format!("/data-automation-projects/{}/", encode_label(&updated)),
        &json!({
            "standardOutputConfiguration": {},
            "dataAutomationLibraryConfiguration": library_configuration(&own),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: an admitted reference that resolves must be applied, got {status} \
         with {payload:?}"
    );
}

/// RULE: conformance, not a fixed Region — an ARN whose Region IS the one the request is
/// signed for is admitted and resolved, so what it draws is the lookup's own answer (the
/// modelled 404 for a library no create minted) at every Region.
#[tokio::test]
async fn an_arn_of_the_endpoints_own_region_is_admitted() {
    let router = emulator();

    for region in ["us-east-1", "eu-west-1", "ap-southeast-2", "us-gov-west-1"] {
        let arn = library_arn(region);
        let (status, payload) = call(
            &router,
            region,
            "POST",
            &format!("/data-automation-libraries/{}/", encode_label(&arn)),
            &json!({}),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {region:?}: an admitted ARN naming no library is the modelled 404, got \
             {status} with {payload:?}"
        );
        assert_eq!(
            error_code(&payload),
            "ResourceNotFoundException",
            "case {region:?}: expected a ResourceNotFoundException, got {payload:?}"
        );
        assert_eq!(
            payload.get("message").and_then(Value::as_str),
            Some(state::LIBRARY_ARN_NOT_FOUND_MESSAGE),
            "case {region:?}: expected {:?}, got {payload:?}",
            state::LIBRARY_ARN_NOT_FOUND_MESSAGE
        );

        // The project listing's filter is admitted by the same rule and then resolved by
        // its own lookup, which answers the same 404 for a library no create minted.
        let (status, payload) = call(
            &router,
            region,
            "POST",
            "/data-automation-projects/",
            &json!({ "libraryFilter": { "libraryArn": &arn } }),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {region:?} (ListDataAutomationProjects): an admitted ARN naming no library \
             is the modelled 404, got {status} with {payload:?}"
        );
        assert_eq!(
            payload.get("message").and_then(Value::as_str),
            Some(state::LIBRARY_ARN_NOT_FOUND_MESSAGE),
            "case {region:?} (ListDataAutomationProjects): expected {:?}, got {payload:?}",
            state::LIBRARY_ARN_NOT_FOUND_MESSAGE
        );

        // A project write's reference member likewise: admitted, then resolved by the same
        // store question, whose answer here is this operation's own channel for an
        // unresolvable reference — the modelled `ValidationException`, because the create
        // models no `ResourceNotFoundException` at all
        // (`smithy_query(query="operation",operation="CreateDataAutomationProject")`).
        let (status, payload) = call(
            &router,
            region,
            "PUT",
            "/data-automation-projects/",
            &json!({
                "projectName": format!("admission_project_{}", region.replace('-', "_")),
                "standardOutputConfiguration": {},
                "dataAutomationLibraryConfiguration": library_configuration(&arn),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {region:?} (CreateDataAutomationProject): an admitted ARN naming no library \
             is the write's unresolved-reference refusal, got {status} with {payload:?}"
        );
        assert_eq!(
            payload.get("message").and_then(Value::as_str),
            Some(state::LIBRARY_ARN_NOT_FOUND_MESSAGE),
            "case {region:?} (CreateDataAutomationProject): expected {:?}, got {payload:?}",
            state::LIBRARY_ARN_NOT_FOUND_MESSAGE
        );
    }
}
