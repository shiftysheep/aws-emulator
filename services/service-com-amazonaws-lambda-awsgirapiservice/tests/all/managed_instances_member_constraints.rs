// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the members a function placed on LAMBDA MANAGED INSTANCES may carry.
//!
//! The rule under test: a configuration that names a `CapacityProviderConfig` runs its execution
//! environments on that capacity provider's compute, and two members of such a configuration are
//! narrowed by that placement — `MemorySize` reaches a floor of 2,048 MB, and `Runtime` has to be
//! one whose environments that compute runs. Both are properties of the configuration the request
//! DESCRIBES rather than of the resource it points at, so both are judged on the request BEFORE
//! the capacity provider it references is resolved: a request that is wrong in a member and also
//! names a provider the account does not hold is refused for the member.
//!
//! Why it matters to a client: told the provider is missing, a caller goes looking for a capacity
//! provider instead of raising its memory or changing its runtime — and a 404 routes through a
//! different branch of SDK error handling than the 400 a bad member earns.
//!
//! The rows differ along what the rule generalises over: the MEMBER that is wrong (`MemorySize`,
//! `Runtime`), its VALUE against the bound (the model's own minimum, one below the floor, the
//! floor itself, above it, and no value at all; runtimes from three language families beside the
//! one the feature covers), the PLACEMENT (one stated, none stated) and the OPERATION that judges
//! it (`CreateFunction`, and `UpdateFunctionConfiguration` on a function already stored — which
//! reads the runtime the function already runs where the request restates none).
//!
//! Every row drives real HTTP requests through the router and reads the store back through the
//! real `GetFunction`, so a refusal that stored something fails here too.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ACCOUNT, REGION, ROLE,
};

/// Where `CreateFunction` and the function reads are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The error class a bound on the VALUE of a member is refused through, which is the one the
/// framework's own constraint walk answers with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The modelled 400 a request naming a member this service cannot serve is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The modelled 404 a reference to a resource the account does not hold is refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The floor a managed-instances function's `MemorySize` reaches, in MB.
const MANAGED_FLOOR_MB: i64 = 2048;

/// A runtime the managed-instances feature covers, which every row that is meant to reach the
/// provider resolution carries.
const SUPPORTED_RUNTIME: &str = "python3.13";

/// A second one, of another language family, so the rows do not turn on one runtime alone.
const ANOTHER_SUPPORTED_RUNTIME: &str = "nodejs22.x";

/// A runtime it does not cover, which is what the runtime rows carry.
const UNSUPPORTED_RUNTIME: &str = "python3.12";

/// The provider every row names: one this account holds nothing under, so a request that gets
/// past both member constraints is answered the provider's own not-found refusal.
const ABSENT_PROVIDER: &str = "absent-fleet";

/// The ARN of a capacity provider of `name`, as the model's `CapacityProviderArn` pattern spells
/// one (`smithy_query(query="shape", shape="CapacityProviderArn")`).
fn provider_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:capacity-provider:{name}")
}

/// The `CapacityProviderConfig` that makes a function a managed-instances one: the structure's
/// one required `LambdaManagedInstancesCapacityProviderConfig`, whose `CapacityProviderArn` is
/// required as well (`smithy_query(query="shape", shape="CapacityProviderConfig")`).
fn placement(name: &str) -> Value {
    json!({
        "LambdaManagedInstancesCapacityProviderConfig": { "CapacityProviderArn": provider_arn(name) },
    })
}

/// The sentence a `MemorySize` below the floor is refused with: the member and the floor, the way
/// this service words every other bound on the value of a member.
fn memory_floor_sentence() -> String {
    format!(
        "'MemorySize' value failed to satisfy constraint: Lambda Managed Instance functions \
         must have memory size greater than or equal to {MANAGED_FLOOR_MB}"
    )
}

/// The sentence a runtime the feature does not cover is refused with: the runtime the request
/// named, and the feature it asked for on it.
fn unsupported_runtime_sentence(runtime: &str) -> String {
    format!("Runtime Enum {runtime} does not support specified feature: Lambda Managed Instances")
}

/// The sentence a placement naming a provider this account holds nothing under is refused with.
fn absent_provider_sentence(name: &str) -> String {
    format!(
        "Capacity provider not found: {}. Check that the ARN is correct and the capacity \
         provider exists in this Region.",
        provider_arn(name)
    )
}

/// The `message` of an answer, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    let body = answer.json();
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .map_or_else(|| String::from_utf8_lossy(&answer.body).to_string(), str::to_string)
}

/// What one request must be answered with: the status, the error class, and the sentence.
struct Refusal {
    status: u16,
    code: &'static str,
    message: String,
}

/// Assert that `answer` is `expected`, whole.
fn assert_refused(case: &str, answer: &Answer, expected: &Refusal) {
    assert_eq!(
        (answer.status, answer.error_code()),
        (expected.status, expected.code.to_string()),
        "case {case:?}: expected {} {}, got {} {} {}",
        expected.status,
        expected.code,
        answer.status,
        answer.error_code(),
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        message(answer),
        expected.message,
        "case {case:?}: expected the sentence {:?}, got {:?}",
        expected.message,
        message(answer)
    );
}

/// Whether the store holds a function under `name`, read through the real `GetFunction`.
async fn holds_function(router: &smithy_server_runtime::MultiServiceRouter, name: &str) -> bool {
    let read = json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}"),
        &Value::Null,
    )
    .await;
    read.status == 200
}

/// One `CreateFunction` row: the members it states beside the ones every row shares.
struct CreateRow {
    case: &'static str,
    /// The `Runtime` the request states.
    runtime: &'static str,
    /// The `MemorySize` the request states, and `None` for a request that states none.
    memory_size: Option<i64>,
    /// Whether the request names the absent provider.
    placed: bool,
}

/// The create rows: each member at the values the rule generalises over, with and without the
/// placement that narrows them.
fn create_rows() -> Vec<CreateRow> {
    vec![
        CreateRow {
            case: "placed, at the member's own modelled minimum",
            runtime: SUPPORTED_RUNTIME,
            memory_size: Some(128),
            placed: true,
        },
        CreateRow {
            case: "placed, one MB below the floor",
            runtime: SUPPORTED_RUNTIME,
            memory_size: Some(MANAGED_FLOOR_MB - 1),
            placed: true,
        },
        CreateRow {
            case: "placed, at the floor",
            runtime: SUPPORTED_RUNTIME,
            memory_size: Some(MANAGED_FLOOR_MB),
            placed: true,
        },
        CreateRow {
            case: "placed, well above the floor",
            runtime: SUPPORTED_RUNTIME,
            memory_size: Some(4096),
            placed: true,
        },
        CreateRow {
            case: "placed, stating no MemorySize at all",
            runtime: SUPPORTED_RUNTIME,
            memory_size: None,
            placed: true,
        },
        CreateRow {
            case: "placed, on an earlier python runtime",
            runtime: UNSUPPORTED_RUNTIME,
            memory_size: Some(MANAGED_FLOOR_MB),
            placed: true,
        },
        CreateRow {
            case: "placed, on an earlier node runtime",
            runtime: "nodejs20.x",
            memory_size: Some(MANAGED_FLOOR_MB),
            placed: true,
        },
        CreateRow {
            case: "placed, on a node runtime the feature covers",
            runtime: ANOTHER_SUPPORTED_RUNTIME,
            memory_size: Some(MANAGED_FLOOR_MB),
            placed: true,
        },
        CreateRow {
            case: "placed, on an OS-only runtime",
            runtime: "provided.al2023",
            memory_size: Some(MANAGED_FLOOR_MB),
            placed: true,
        },
        CreateRow {
            case: "placed, wrong in both members at once",
            runtime: UNSUPPORTED_RUNTIME,
            memory_size: Some(128),
            placed: true,
        },
        CreateRow {
            case: "unplaced, at the member's own modelled minimum",
            runtime: UNSUPPORTED_RUNTIME,
            memory_size: Some(128),
            placed: false,
        },
        CreateRow {
            case: "unplaced, stating no MemorySize at all",
            runtime: UNSUPPORTED_RUNTIME,
            memory_size: None,
            placed: false,
        },
    ]
}

/// What a create row must be answered with: the member constraints first, then the reference the
/// placement names, and a create of a function Lambda places itself is served.
fn expected_create(row: &CreateRow) -> Option<Refusal> {
    if !row.placed {
        return None;
    }
    if row.memory_size.is_some_and(|size| size < MANAGED_FLOOR_MB) {
        return Some(Refusal {
            status: 400,
            code: VALIDATION_EXCEPTION,
            message: memory_floor_sentence(),
        });
    }
    if row.runtime != SUPPORTED_RUNTIME && row.runtime != ANOTHER_SUPPORTED_RUNTIME {
        return Some(Refusal {
            status: 400,
            code: INVALID_PARAMETER,
            message: unsupported_runtime_sentence(row.runtime),
        });
    }
    Some(Refusal {
        status: 404,
        code: NOT_FOUND,
        message: absent_provider_sentence(ABSENT_PROVIDER),
    })
}

/// RULE: `CreateFunction` judges the `MemorySize` floor and the runtime support of a placement
/// before it resolves the provider that placement names, and a function Lambda places itself is
/// held to neither.
#[tokio::test]
async fn a_create_judges_the_placements_members_before_its_reference() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in create_rows().iter().enumerate() {
        let case = row.case;
        let name = format!("managed-create-{index}");
        let mut body = json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": row.runtime,
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        });
        if let Some(memory_size) = row.memory_size {
            body["MemorySize"] = json!(memory_size);
        }
        if row.placed {
            body["CapacityProviderConfig"] = placement(ABSENT_PROVIDER);
        }
        let answer = create_function(&router, &body).await;

        match expected_create(row) {
            Some(expected) => {
                assert_refused(case, &answer, &expected);
                assert!(
                    !holds_function(&router, &name).await,
                    "case {case:?}: a refused create must leave no function behind"
                );
            }
            None => {
                assert_eq!(
                    answer.status,
                    201,
                    "case {case:?}: expected the create to be served, got {} {}",
                    answer.status,
                    String::from_utf8_lossy(&answer.body)
                );
                assert!(
                    holds_function(&router, &name).await,
                    "case {case:?}: a served create must leave the function behind"
                );
            }
        }
    }
}

/// RULE: the runtime a placement is judged against is the one the configuration WOULD LEAVE — the
/// one the request states, or the one the function already runs — and the refusal carries no
/// `Type` member, as AWS records this one.
#[tokio::test]
async fn an_update_judges_the_placement_against_the_configuration_it_would_leave() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "managed-update-target";
    let created = create_function(
        &router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": UNSUPPORTED_RUNTIME,
            "Handler": "index.handler",
            "MemorySize": 128,
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: the unplaced function must be created, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(&engine);

    // (case, the patch, what it must be answered with)
    let rows: Vec<(&str, Value, Refusal)> = vec![
        (
            "a placement added beside a memory below the floor",
            json!({ "CapacityProviderConfig": placement(ABSENT_PROVIDER), "MemorySize": 128 }),
            Refusal {
                status: 400,
                code: VALIDATION_EXCEPTION,
                message: memory_floor_sentence(),
            },
        ),
        (
            "a placement added over the runtime the function already runs",
            json!({
                "CapacityProviderConfig": placement(ABSENT_PROVIDER),
                "MemorySize": MANAGED_FLOOR_MB,
            }),
            Refusal {
                status: 400,
                code: INVALID_PARAMETER,
                message: unsupported_runtime_sentence(UNSUPPORTED_RUNTIME),
            },
        ),
        (
            "a placement added with a runtime the feature covers",
            json!({
                "CapacityProviderConfig": placement(ABSENT_PROVIDER),
                "MemorySize": MANAGED_FLOOR_MB,
                "Runtime": SUPPORTED_RUNTIME,
            }),
            Refusal {
                status: 404,
                code: NOT_FOUND,
                message: absent_provider_sentence(ABSENT_PROVIDER),
            },
        ),
    ];

    for (case, patch, expected) in &rows {
        let answer = json_call(
            &router,
            "PUT",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            patch,
        )
        .await;
        assert_refused(case, &answer, expected);
        // Nothing of the refused update was applied: the function still runs the runtime and the
        // memory it was created with, and holds no placement at all.
        let read = json_call(
            &router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &Value::Null,
        )
        .await;
        let held = read.json();
        assert_eq!(
            (
                held.get("Runtime").and_then(Value::as_str),
                held.get("MemorySize").and_then(Value::as_i64),
                held.get("CapacityProviderConfig").cloned()
            ),
            (Some(UNSUPPORTED_RUNTIME), Some(128), None),
            "case {case:?}: a refused update must leave the configuration as it was, got {held}"
        );
    }

    // The feature-support refusal carries its message ALONE: AWS records no `Type` member on it,
    // while the memory clause beside it is recorded with one.
    let runtime_refusal = json_call(
        &router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &json!({
            "CapacityProviderConfig": placement(ABSENT_PROVIDER),
            "MemorySize": MANAGED_FLOOR_MB,
            "Runtime": UNSUPPORTED_RUNTIME,
        }),
    )
    .await;
    assert_eq!(
        message(&runtime_refusal),
        unsupported_runtime_sentence(UNSUPPORTED_RUNTIME),
        "the feature-support refusal must carry its own sentence, got {}",
        String::from_utf8_lossy(&runtime_refusal.body)
    );
}

/// RULE: the feature-support refusal `CreateFunction` answers carries no `Type` member at all,
/// which is how AWS records it — unlike the memory clause beside it.
#[tokio::test]
async fn the_feature_support_refusal_of_a_create_names_no_fault_class() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let body = |case: &str, runtime: &str, memory_size: i64| {
        json!({
            "FunctionName": format!("fault-class-{case}"),
            "Role": ROLE,
            "Runtime": runtime,
            "Handler": "index.handler",
            "MemorySize": memory_size,
            "CapacityProviderConfig": placement(ABSENT_PROVIDER),
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        })
    };

    let runtime_refused =
        create_function(&router, &body("runtime", UNSUPPORTED_RUNTIME, MANAGED_FLOOR_MB)).await;
    assert_eq!(
        message(&runtime_refused),
        unsupported_runtime_sentence(UNSUPPORTED_RUNTIME),
        "case \"the runtime refusal\": expected the feature sentence, got {}",
        String::from_utf8_lossy(&runtime_refused.body)
    );
    assert_eq!(
        runtime_refused.json().get("Type"),
        None,
        "case \"the runtime refusal\": expected no fault class at all, got {}",
        String::from_utf8_lossy(&runtime_refused.body)
    );

    let memory_refused = create_function(&router, &body("memory", SUPPORTED_RUNTIME, 128)).await;
    assert_eq!(
        message(&memory_refused),
        memory_floor_sentence(),
        "case \"the memory refusal\": expected the floor sentence, got {}",
        String::from_utf8_lossy(&memory_refused.body)
    );
    assert_eq!(
        memory_refused.json().get("Type").and_then(Value::as_str),
        Some("User"),
        "case \"the memory refusal\": expected the class of the fault to be named, got {}",
        String::from_utf8_lossy(&memory_refused.body)
    );
}
