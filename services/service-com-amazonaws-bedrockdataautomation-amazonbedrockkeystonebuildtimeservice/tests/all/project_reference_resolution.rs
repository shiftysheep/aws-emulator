// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of how a project WRITE resolves the references its
//! configuration carries.
//!
//! THE RULE under test: a configuration member that names another resource of this service
//! by ARN is a reference to that resource, and the call that would persist it resolves it
//! against what the store holds as of the call — a reference this store can tell names no
//! resource is refused with the modelled `ValidationException` (HTTP 400) and the service's
//! fixed sentence for that resource kind, and nothing is stored. It holds for
//! `CreateDataAutomationProject` and `UpdateDataAutomationProject` alike, and for every
//! member either of them carries a reference in: `customOutputConfiguration.blueprints`,
//! `customOutputConfiguration.document.fallbackBlueprints` and
//! `dataAutomationLibraryConfiguration.libraries`.
//!
//! The rows span what the rule generalises over: which member carries the reference, which
//! resource kind it names, how that resource stands with the store (held, held at another
//! stage, never minted, released), and — for a reference that resolves to nothing — the
//! account, partition and resource-id length of the ARN, at both published bounds of the
//! modelled `@pattern`.
//!
//! A reference is resolved only once the input carrying it is ADMITTED, so a `libraryArn`
//! whose Region label is not the one the request is signed for is answered by
//! `crate::state::library_arn`'s rule instead of by the store's missing-resource sentence,
//! exactly as it is wherever else that member is bound (`library_arn_region_admission`).
//!
//! Nothing here asserts on elapsed time: the one case that needs a settled removal polls
//! for the CONDITION under a deadline far larger than the service's deletion span.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{assert_json_contains, encode_label, error_code, string_at};

/// The Region every case signs for.
const REGION: &str = "us-east-1";

/// How long a case is willing to wait for the removal an accepted delete owes, and how
/// often it looks again. The deadline is far larger than the service's deletion span, so a
/// loaded host cannot fail a case a fast one passes; what is asserted is the CONDITION,
/// never the time it took.
const SETTLING_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// A SigV4 `Authorization` header for this service's signing name (`bedrock`, per
/// `OPERATIONS.md`).
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{REGION}/bedrock/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// The emulator under test: one shared engine, one mounted service.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Dispatch one request and return its status and decoded JSON body.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header("authorization", authorization())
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

/// One project's path, as `GetDataAutomationProject` (POST) and
/// `UpdateDataAutomationProject` (PUT) both bind it.
fn project_uri(arn: &str) -> String {
    format!("/data-automation-projects/{}/", encode_label(arn))
}

/// One library's path, as every operation of the library's own URI space binds it.
fn library_uri(arn: &str) -> String {
    format!("/data-automation-libraries/{}/", encode_label(arn))
}

/// `CreateBlueprint` -> the `blueprintArn` it minted, at `stage` when one is named.
async fn create_blueprint(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    stage: Option<&str>,
) -> String {
    let mut body = json!({
        "blueprintName": name,
        "type": "DOCUMENT",
        "schema": r#"{"class":"invoice"}"#,
    });
    if let Some(stage) = stage {
        body["blueprintStage"] = json!(stage);
    }
    let (status, payload) = call(router, "PUT", "/blueprints/", &body).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected CreateBlueprint 201, got {status} with {payload:?}"
    );
    let blueprint = payload.get("blueprint").cloned().unwrap_or(Value::Null);
    string_at(&blueprint, "blueprintArn", case)
}

/// `CreateDataAutomationLibrary` -> the `libraryArn` it minted.
async fn create_library(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, payload) = call(
        router,
        "PUT",
        "/data-automation-libraries/",
        &json!({ "libraryName": name }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected CreateDataAutomationLibrary 201, got {status} with {payload:?}"
    );
    string_at(&payload, "libraryArn", case)
}

/// A library whose delete has been accepted AND whose removal has settled, so every read of
/// it answers the modelled 404: the case polls for that condition rather than for a span.
async fn released_library(router: &MultiServiceRouter, name: &str) -> String {
    let case = "a library whose removal has settled";
    let arn = create_library(router, case, name).await;
    let (status, payload) = call(router, "DELETE", &library_uri(&arn), &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DeleteDataAutomationLibrary 200, got {status} with {payload:?}"
    );
    let deadline = Instant::now() + SETTLING_DEADLINE;
    loop {
        let (status, payload) = call(router, "POST", &library_uri(&arn), &json!({})).await;
        if status == 404 {
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the removal never settled; the last read answered {status} with \
             {payload:?}"
        );
        std::thread::sleep(LOOK_AGAIN_AFTER);
    }
}

/// The `projectName`s one unfiltered `ListDataAutomationProjects` page carries.
async fn listed_project_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, payload) = call(router, "POST", "/data-automation-projects/", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListDataAutomationProjects 200, got {status} with {payload:?}"
    );
    payload
        .get("projects")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the listing served no projects: {payload:?}"))
        .iter()
        .map(|summary| string_at(summary, "projectName", case))
        .collect()
}

/// The `project` structure a successful `GetDataAutomationProject` carries.
async fn read_project(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let (status, payload) = call(router, "POST", &project_uri(arn), &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetDataAutomationProject 200, got {status} with {payload:?}"
    );
    payload.get("project").cloned().unwrap_or_else(|| {
        panic!("case {case:?}: GetDataAutomationProject returned no project: {payload:?}")
    })
}

/// Assert one write was refused the way an unresolvable reference is: the modelled
/// `ValidationException` at 400, carrying the service's fixed sentence for the resource kind
/// and nothing of the request.
fn assert_reference_refusal(case: &str, status: u16, payload: &Value, sentence: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: a configuration naming a resource that is not there must be HTTP 400, \
         got {status} with {payload:?}"
    );
    assert_eq!(
        error_code(payload),
        "ValidationException",
        "case {case:?}: expected a ValidationException, got {payload:?}"
    );
    assert_eq!(
        payload.get("message").and_then(Value::as_str),
        Some(sentence),
        "case {case:?}: expected {sentence:?}, got {payload:?}"
    );
    assert!(
        payload.get("projectArn").is_none(),
        "case {case:?}: the refusal must answer about no project: {payload:?}"
    );
}

/// One configuration a write may carry, and what the write answers for it.
struct ReferenceCase {
    /// The case name every assertion reports.
    case: &'static str,
    /// `customOutputConfiguration`, or `None` to leave the member absent.
    custom_output: Option<Value>,
    /// `dataAutomationLibraryConfiguration`, or `None` to leave the member absent.
    library_configuration: Option<Value>,
    /// The sentence the write is refused with, or `None` when every reference resolves.
    refusal: Option<&'static str>,
}

impl ReferenceCase {
    /// This row's configuration members, merged into a request body.
    fn configuration(&self) -> Value {
        let mut body = json!({});
        if let Some(custom) = &self.custom_output {
            body["customOutputConfiguration"] = custom.clone();
        }
        if let Some(libraries) = &self.library_configuration {
            body["dataAutomationLibraryConfiguration"] = libraries.clone();
        }
        body
    }
}

/// Well-formed `DataAutomationLibraryArn`s no create of this store ever minted, spanning the
/// modelled `@pattern`
/// `^arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:data-automation-library/[a-zA-Z0-9-]{12,36}$`
/// (source: `smithy_query(shape="DataAutomationLibraryItem")`): two accounts, two partitions,
/// and the resource id at each published bound of `{12,36}`. Every row names the Region the
/// request is signed for, because that is the only ARN whose answer is about the store at
/// all; the ones of another Region are [`ANOTHER_REGION_LIBRARY_ARNS`].
const UNMINTED_LIBRARY_ARNS: [(&str, &str); 4] = [
    (
        "an unminted library in this Region",
        "arn:aws:bedrock:us-east-1:123456789012:data-automation-library/abcdefabcdef",
    ),
    (
        "an unminted library of another account",
        "arn:aws:bedrock:us-east-1:210987654321:data-automation-library/abcdefabcdef",
    ),
    (
        "an unminted library in another partition",
        "arn:aws-cn:bedrock:us-east-1:123456789012:data-automation-library/abcdefabcdef",
    ),
    (
        "an unminted library whose resource id is at the 36-character bound",
        "arn:aws:bedrock:us-east-1:123456789012:data-automation-library/\
         abcdefghijklmnopqrstuvwxyz0123456789",
    ),
];

/// Well-formed `DataAutomationLibraryArn`s whose Region label is NOT the one the request is
/// signed for: a fact about the INPUT, so a write answers them with the admission rule's
/// sentence before it resolves anything against the store — never with the sentence for a
/// library that happens to be missing.
const ANOTHER_REGION_LIBRARY_ARNS: [(&str, &str); 2] = [
    (
        "a libraries[] reference of another Region",
        "arn:aws:bedrock:eu-west-2:123456789012:data-automation-library/abcdefabcdef",
    ),
    (
        "a libraries[] reference of another Region in another partition",
        "arn:aws-cn:bedrock:cn-north-1:123456789012:data-automation-library/abcdefabcdef",
    ),
];

/// Well-formed `BlueprintArn`s of an ACCOUNT that no create of this store ever minted,
/// spanning the modelled `@pattern` the same way (source:
/// `smithy_query(shape="BlueprintItem")`) — including an id in the public catalog's FORM
/// under an account that owns it, which this store can still tell it holds nothing under.
const UNMINTED_BLUEPRINT_ARNS: [(&str, &str); 4] = [
    (
        "an unminted blueprint in this Region",
        "arn:aws:bedrock:us-east-1:123456789012:blueprint/abcdefabcdef",
    ),
    (
        "an unminted blueprint in another partition",
        "arn:aws-us-gov:bedrock:us-gov-west-1:123456789012:blueprint/abcdefabcdef",
    ),
    (
        "an unminted blueprint whose resource id is at the 36-character bound",
        "arn:aws:bedrock:us-east-1:123456789012:blueprint/abcdefghijklmnopqrstuvwxyz0123456789",
    ),
    (
        "an unminted blueprint whose id is in the public catalog's form",
        "arn:aws:bedrock:us-east-1:123456789012:blueprint/bedrock-data-automation-public-x",
    ),
];

/// A blueprint ARN of AWS's OWN catalog: this store holds no catalog of those, so its
/// silence about one is no evidence that the reference names nothing (the account field
/// `aws` is what the modelled pattern admits beside a 12-digit account).
const SERVICE_OWNED_BLUEPRINT_ARN: &str =
    "arn:aws:bedrock:us-east-1:aws:blueprint/bedrock-data-automation-public-insurance";

/// The rows, built against the resources the store really holds.
fn reference_cases(
    live_blueprint: &str,
    development_blueprint: &str,
    live_library: &str,
    released_library: &str,
) -> Vec<ReferenceCase> {
    let mut rows = vec![
        ReferenceCase {
            case: "a configuration that references nothing",
            custom_output: None,
            library_configuration: None,
            refusal: None,
        },
        ReferenceCase {
            case: "a blueprints[] reference this store holds",
            custom_output: Some(json!({ "blueprints": [{ "blueprintArn": live_blueprint }] })),
            library_configuration: None,
            refusal: None,
        },
        ReferenceCase {
            case: "a blueprints[] reference at the stage the blueprint is at",
            custom_output: Some(json!({
                "blueprints": [{
                    "blueprintArn": development_blueprint,
                    "blueprintStage": "DEVELOPMENT",
                }]
            })),
            library_configuration: None,
            refusal: None,
        },
        ReferenceCase {
            case: "a blueprints[] reference at a stage the blueprint is NOT at",
            custom_output: Some(json!({
                "blueprints": [{
                    "blueprintArn": live_blueprint,
                    "blueprintStage": "DEVELOPMENT",
                }]
            })),
            library_configuration: None,
            refusal: Some(state::BLUEPRINT_ARN_NOT_FOUND_MESSAGE),
        },
        ReferenceCase {
            case: "a blueprints[] reference to AWS's own catalog",
            custom_output: Some(
                json!({ "blueprints": [{ "blueprintArn": SERVICE_OWNED_BLUEPRINT_ARN }] }),
            ),
            library_configuration: None,
            refusal: None,
        },
        ReferenceCase {
            case: "a document.fallbackBlueprints[] reference this store holds",
            custom_output: Some(json!({
                "document": { "fallbackBlueprints": [{ "blueprintArn": live_blueprint }] }
            })),
            library_configuration: None,
            refusal: None,
        },
        ReferenceCase {
            case: "a libraries[] reference this store holds",
            custom_output: None,
            library_configuration: Some(
                json!({ "libraries": [{ "libraryArn": live_library }] }),
            ),
            refusal: None,
        },
        ReferenceCase {
            case: "a resolving blueprint beside a resolving library",
            custom_output: Some(json!({ "blueprints": [{ "blueprintArn": live_blueprint }] })),
            library_configuration: Some(
                json!({ "libraries": [{ "libraryArn": live_library }] }),
            ),
            refusal: None,
        },
        ReferenceCase {
            case: "a libraries[] reference whose removal has settled",
            custom_output: None,
            library_configuration: Some(
                json!({ "libraries": [{ "libraryArn": released_library }] }),
            ),
            refusal: Some(state::LIBRARY_ARN_NOT_FOUND_MESSAGE),
        },
        ReferenceCase {
            case: "a resolving blueprint beside a library that is not there",
            custom_output: Some(json!({ "blueprints": [{ "blueprintArn": live_blueprint }] })),
            library_configuration: Some(
                json!({ "libraries": [{ "libraryArn": released_library }] }),
            ),
            refusal: Some(state::LIBRARY_ARN_NOT_FOUND_MESSAGE),
        },
    ];

    // The same refusal, whatever well-formed ARN the reference carries — in each of the two
    // members a blueprint reference can sit in, and in the library member.
    for (case, arn) in UNMINTED_BLUEPRINT_ARNS {
        rows.push(ReferenceCase {
            case,
            custom_output: Some(json!({ "blueprints": [{ "blueprintArn": arn }] })),
            library_configuration: None,
            refusal: Some(state::BLUEPRINT_ARN_NOT_FOUND_MESSAGE),
        });
        rows.push(ReferenceCase {
            case,
            custom_output: Some(json!({
                "document": { "fallbackBlueprints": [{ "blueprintArn": arn }] }
            })),
            library_configuration: None,
            refusal: Some(state::BLUEPRINT_ARN_NOT_FOUND_MESSAGE),
        });
    }
    for (case, arn) in UNMINTED_LIBRARY_ARNS {
        rows.push(ReferenceCase {
            case,
            custom_output: None,
            library_configuration: Some(json!({ "libraries": [{ "libraryArn": arn }] })),
            refusal: Some(state::LIBRARY_ARN_NOT_FOUND_MESSAGE),
        });
    }
    // The same member, carrying an ARN this endpoint does not admit at all: decided on the
    // input, so the answer is the admission sentence whatever the store holds.
    for (case, arn) in ANOTHER_REGION_LIBRARY_ARNS {
        rows.push(ReferenceCase {
            case,
            custom_output: None,
            library_configuration: Some(json!({ "libraries": [{ "libraryArn": arn }] })),
            refusal: Some(state::library_arn::WRONG_REGION_MESSAGE),
        });
    }
    rows
}

/// The fixtures every row is resolved against: a blueprint at each modelled stage, a
/// library the store holds, and one whose removal has settled.
async fn fixtures(router: &MultiServiceRouter) -> (String, String, String, String) {
    let live_blueprint =
        create_blueprint(router, "the fixtures", "reference-live-blueprint", Some("LIVE")).await;
    let development_blueprint = create_blueprint(
        router,
        "the fixtures",
        "reference-dev-blueprint",
        Some("DEVELOPMENT"),
    )
    .await;
    let live_library = create_library(router, "the fixtures", "reference_live_library").await;
    let released = released_library(router, "reference_released_library").await;
    (
        live_blueprint,
        development_blueprint,
        live_library,
        released,
    )
}

/// RULE: `CreateDataAutomationProject` resolves every reference the configuration it would
/// persist carries — a reference that names nothing is the modelled `ValidationException`
/// and NO project is created, and one that resolves is stored and reads back.
#[tokio::test]
async fn a_create_resolves_every_reference_its_configuration_carries() {
    let router = emulator();
    let (live_blueprint, development_blueprint, live_library, released) = fixtures(&router).await;
    let rows = reference_cases(
        &live_blueprint,
        &development_blueprint,
        &live_library,
        &released,
    );

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("created-reference-{index}");
        let mut body = row.configuration();
        body["projectName"] = json!(name);
        body["standardOutputConfiguration"] = json!({});

        let (status, payload) = call(&router, "PUT", "/data-automation-projects/", &body).await;
        match row.refusal {
            Some(sentence) => {
                assert_reference_refusal(case, status, &payload, sentence);
                // A refused create stores NOTHING: no record under that name, so the name
                // is still free and the listing does not report it.
                let listed = listed_project_names(&router, case).await;
                assert!(
                    !listed.contains(&name),
                    "case {case:?}: a refused create must leave no project behind, the \
                     listing reports {listed:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: a configuration whose references all resolve must be \
                     created, got {status} with {payload:?}"
                );
                // ROUND TRIP: the references the create accepted are the ones a read of the
                // project reports.
                let arn = string_at(&payload, "projectArn", case);
                let project = read_project(&router, &arn, case).await;
                assert_json_contains(&project, &row.configuration(), case, "project");
            }
        }
    }
}

/// RULE, the other write: `UpdateDataAutomationProject` resolves the same references the
/// same way — a reference that names nothing is refused and the project is left exactly as
/// it was, and one that resolves replaces the project's configuration.
#[tokio::test]
async fn an_update_resolves_every_reference_its_configuration_carries() {
    let router = emulator();
    let (live_blueprint, development_blueprint, live_library, released) = fixtures(&router).await;
    let rows = reference_cases(
        &live_blueprint,
        &development_blueprint,
        &live_library,
        &released,
    );

    // The project every row updates is created with a configuration that resolves, so a
    // refused update has something to leave untouched.
    let before = json!({
        "customOutputConfiguration": { "blueprints": [{ "blueprintArn": live_blueprint }] },
        "dataAutomationLibraryConfiguration": { "libraries": [{ "libraryArn": live_library }] },
    });

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let mut create_body = before.clone();
        create_body["projectName"] = json!(format!("updated-reference-{index}"));
        create_body["standardOutputConfiguration"] = json!({});
        let (status, created) =
            call(&router, "PUT", "/data-automation-projects/", &create_body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the fixture project must be created, got {status} with {created:?}"
        );
        let arn = string_at(&created, "projectArn", case);
        let stored_before = read_project(&router, &arn, case).await;

        let mut body = row.configuration();
        body["standardOutputConfiguration"] = json!({});
        let (status, payload) = call(&router, "PUT", &project_uri(&arn), &body).await;
        let after = read_project(&router, &arn, case).await;
        match row.refusal {
            Some(sentence) => {
                assert_reference_refusal(case, status, &payload, sentence);
                // A refused update changes NOTHING: the configuration and the instant of the
                // last change a read reports are the ones that were there before it.
                for member in [
                    "customOutputConfiguration",
                    "dataAutomationLibraryConfiguration",
                    "lastModifiedTime",
                ] {
                    assert_eq!(
                        after.get(member),
                        stored_before.get(member),
                        "case {case:?}: a refused update must leave {member} as it was, got \
                         {after:?}"
                    );
                }
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: an update whose references all resolve must be applied, \
                     got {status} with {payload:?}"
                );
                assert_json_contains(&after, &row.configuration(), case, "project");
            }
        }
    }
}
