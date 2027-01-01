// SPDX-License-Identifier: CC0-1.0

//! What makes `PublishVersion` MINT a version, and what each version then holds.
//!
//! RULE: "Lambda doesn't publish a version if the function's configuration and code haven't
//! changed since the last version" — and what that rule compares is the FUNCTION's own code and
//! configuration, the state `UpdateFunctionCode` and `UpdateFunctionConfiguration` move.
//! `PublishVersion$Description` is "a description for the version to override the description in
//! the function configuration", so it belongs to a version the call publishes and changes
//! nothing about the function: a publish that states one when nothing has changed is still
//! answered with the version already standing, carrying the description THAT version froze.
//! Every version is an immutable snapshot of the configuration as it stood when it was
//! published, so each per-version read reports that version's own members, a number nothing
//! published is refused `ResourceNotFoundException`, and the listing carries exactly the
//! versions the publishes minted.
//!
//! If a publish minted a version per call, every number after the first duplicate publish would
//! name a different snapshot than it does on AWS: an alias pinned to a number, or a client that
//! recorded one, would address a version that does not exist there or holds other code.
//!
//! The rows differ along what the rule generalises over: WHAT changed between two publishes
//! (nothing, the configuration, the deployment package), whether the publish request overrides
//! the description, and how many versions the function ends up holding. Every assertion goes
//! over the wire, and every snapshot is read back through `GetFunctionConfiguration` and
//! `ListVersionsByFunction`, so a publish that answered one thing and stored another fails here.
//!
//! Nothing sleeps: the `Pending` -> `Active` and `InProgress` -> `Successful` moves the clock
//! owes are brought forward by moving the stored due instants into the past.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, function_arn, json_call, make_update_due, package_bytes, router_on, zip_file,
    Answer, ROLE,
};

/// Where the function operations are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The unpublished version every function holds beside its published ones.
const LATEST: &str = "$LATEST";

/// The `Timeout` a function is created with, which its first version therefore freezes
/// (`FunctionConfiguration$Timeout` defaults to 3 seconds).
const CREATED_TIMEOUT: i64 = 3;

/// The body of an answer, for a failing assertion to report.
fn body_of(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// One step of a publishing sequence: what changes about the function first, what the publish
/// states, and what the call must answer.
struct Step {
    /// What this step is called in a failing assertion.
    case: &'static str,
    /// The `UpdateFunctionConfiguration` body applied before the publish, or `Value::Null` for
    /// a step that changes nothing about the function.
    change: Value,
    /// The length of the deployment package this step deploys first, or `None` for a step that
    /// leaves the code where it is.
    code: Option<usize>,
    /// The `PublishVersion` body.
    publish: Value,
    /// The version label the publish must answer.
    version: &'static str,
    /// The `Description` the answered version must carry.
    description: &'static str,
    /// The `Timeout` the answered version must carry.
    timeout: i64,
}

/// One row: a function, the steps publishing walks it through, and the versions it must hold
/// at the end with the snapshot each of them froze.
struct Row {
    /// The case name, which is also the function name.
    name: &'static str,
    steps: Vec<Step>,
    /// `(version, Description, Timeout)` for every version the function must hold, in order.
    held: Vec<(&'static str, &'static str, i64)>,
}

/// `PublishVersion` on `name` with `body`.
async fn publish_version(router: &MultiServiceRouter, name: &str, body: &Value) -> Answer {
    let uri = format!("{FUNCTIONS_URI}/{name}/versions");
    json_call(router, "POST", &uri, body).await
}

/// `GetFunctionConfiguration` on `name` at `qualifier`.
async fn read_version(router: &MultiServiceRouter, name: &str, qualifier: &str) -> Answer {
    let uri = format!("{FUNCTIONS_URI}/{name}/configuration?Qualifier={qualifier}");
    json_call(router, "GET", &uri, &Value::Null).await
}

/// `ListVersionsByFunction` on `name`.
async fn list_versions(router: &MultiServiceRouter, name: &str) -> Answer {
    let uri = format!("{FUNCTIONS_URI}/{name}/versions");
    json_call(router, "GET", &uri, &Value::Null).await
}

/// Create the row's function: one inline .zip package, no description, default timeout.
async fn given_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {name:?}: CreateFunction must succeed, got {} {}",
        created.status,
        body_of(&created)
    );
    // "During this time, you can't invoke or modify the function": the creation the clock owes
    // is brought forward so the steps below are served rather than refused the conflict.
    make_update_due(engine);
}

/// The sequences under test.
fn rows() -> Vec<Row> {
    vec![
        Row {
            name: "unchanged-publishes",
            steps: vec![
                Step {
                    case: "the first publish of the function as created",
                    change: Value::Null,
                    code: None,
                    publish: Value::Null,
                    version: "1",
                    description: "",
                    timeout: CREATED_TIMEOUT,
                },
                Step {
                    case: "publishing again with nothing changed",
                    change: Value::Null,
                    code: None,
                    publish: Value::Null,
                    version: "1",
                    description: "",
                    timeout: CREATED_TIMEOUT,
                },
                Step {
                    case: "a publish overriding the description, nothing changed",
                    change: Value::Null,
                    code: None,
                    publish: json!({ "Description": "a description the version never froze" }),
                    version: "1",
                    description: "",
                    timeout: CREATED_TIMEOUT,
                },
            ],
            held: vec![("1", "", CREATED_TIMEOUT)],
        },
        Row {
            name: "configuration-changed",
            steps: vec![
                Step {
                    case: "the first publish",
                    change: Value::Null,
                    code: None,
                    publish: json!({ "Description": "the first cut" }),
                    version: "1",
                    description: "the first cut",
                    timeout: CREATED_TIMEOUT,
                },
                Step {
                    case: "a publish after the timeout changed",
                    change: json!({ "Timeout": 5 }),
                    code: None,
                    publish: json!({ "Description": "the second cut" }),
                    version: "2",
                    description: "the second cut",
                    timeout: 5,
                },
                Step {
                    case: "publishing again with nothing changed since that one",
                    change: Value::Null,
                    code: None,
                    publish: json!({ "Description": "a third description, nothing changed" }),
                    version: "2",
                    description: "the second cut",
                    timeout: 5,
                },
                Step {
                    case: "a publish after the function's own description changed",
                    change: json!({ "Description": "the function itself" }),
                    code: None,
                    publish: Value::Null,
                    version: "3",
                    description: "the function itself",
                    timeout: 5,
                },
            ],
            held: vec![
                ("1", "the first cut", CREATED_TIMEOUT),
                ("2", "the second cut", 5),
                ("3", "the function itself", 5),
            ],
        },
        Row {
            name: "code-changed",
            steps: vec![
                Step {
                    case: "the first publish",
                    change: Value::Null,
                    code: None,
                    publish: Value::Null,
                    version: "1",
                    description: "",
                    timeout: CREATED_TIMEOUT,
                },
                Step {
                    case: "a publish after the package changed",
                    change: Value::Null,
                    code: Some(256),
                    publish: json!({ "Description": "the redeployed package" }),
                    version: "2",
                    description: "the redeployed package",
                    timeout: CREATED_TIMEOUT,
                },
                Step {
                    case: "publishing the same package again",
                    change: Value::Null,
                    code: None,
                    publish: Value::Null,
                    version: "2",
                    description: "the redeployed package",
                    timeout: CREATED_TIMEOUT,
                },
            ],
            held: vec![
                ("1", "", CREATED_TIMEOUT),
                ("2", "the redeployed package", CREATED_TIMEOUT),
            ],
        },
    ]
}

/// RULE (above): a publish mints a version only where the function's code or configuration has
/// changed since the last one, each version freezes the configuration as it stood then, and a
/// number nothing published is not found.
#[tokio::test]
async fn a_publish_mints_a_version_only_where_the_function_changed() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for row in rows() {
        given_function(&router, &engine, row.name).await;

        for step in &row.steps {
            let label = step.case;
            if !step.change.is_null() {
                let changed = json_call(
                    &router,
                    "PUT",
                    &format!("{FUNCTIONS_URI}/{}/configuration", row.name),
                    &step.change,
                )
                .await;
                assert_eq!(
                    changed.status,
                    200,
                    "case {label:?}: UpdateFunctionConfiguration must be served, got {} {}",
                    changed.status,
                    body_of(&changed)
                );
                make_update_due(&engine);
            }
            if let Some(length) = step.code {
                let deployed = json_call(
                    &router,
                    "PUT",
                    &format!("{FUNCTIONS_URI}/{}/code", row.name),
                    &json!({ "ZipFile": zip_file(&package_bytes(length)) }),
                )
                .await;
                assert_eq!(
                    deployed.status,
                    200,
                    "case {label:?}: UpdateFunctionCode must be served, got {} {}",
                    deployed.status,
                    body_of(&deployed)
                );
                make_update_due(&engine);
            }

            let answer = publish_version(&router, row.name, &step.publish).await;
            assert_eq!(
                answer.status,
                201,
                "case {label:?}: PublishVersion must answer 201, got {} {}",
                answer.status,
                body_of(&answer)
            );
            let published = answer.json();
            assert_eq!(
                published["Version"],
                json!(step.version),
                "case {label:?}: expected version {:?}, got {:?}",
                step.version,
                published["Version"]
            );
            assert_eq!(
                published["FunctionArn"],
                json!(format!("{}:{}", function_arn(row.name), step.version)),
                "case {label:?}: expected the answered version's own ARN, got {:?}",
                published["FunctionArn"]
            );
            assert_eq!(
                published["Description"],
                json!(step.description),
                "case {label:?}: expected the Description {:?} the answered version froze, got \
                 {:?}",
                step.description,
                published["Description"]
            );
            assert_eq!(
                published["Timeout"],
                json!(step.timeout),
                "case {label:?}: expected the Timeout {} the answered version froze, got {:?}",
                step.timeout,
                published["Timeout"]
            );
        }

        // Every version the row holds reads back as the snapshot it froze ...
        for (version, description, timeout) in &row.held {
            let read = read_version(&router, row.name, version).await;
            let label = format!("{} version {version}", row.name);
            assert_eq!(
                read.status,
                200,
                "case {label:?}: GetFunctionConfiguration must answer 200, got {} {}",
                read.status,
                body_of(&read)
            );
            assert_eq!(
                read.json()["Description"],
                json!(description),
                "case {label:?}: expected the frozen Description {description:?}, got {:?}",
                read.json()["Description"]
            );
            assert_eq!(
                read.json()["Timeout"],
                json!(timeout),
                "case {label:?}: expected the frozen Timeout {timeout}, got {:?}",
                read.json()["Timeout"]
            );
        }

        // ... and the number past the last one nothing published is not found, named by the
        // qualified ARN the request addressed.
        let absent = (row.held.len() + 1).to_string();
        let refused = read_version(&router, row.name, &absent).await;
        assert_eq!(
            refused.status,
            404,
            "case {:?}: a version nothing published must be 404, got {} {}",
            row.name,
            refused.status,
            body_of(&refused)
        );
        assert!(
            refused.error_code().contains("ResourceNotFoundException"),
            "case {:?}: expected ResourceNotFoundException, got {}",
            row.name,
            refused.error_code()
        );
        let expected_message = format!("Function not found: {}:{absent}", function_arn(row.name));
        assert_eq!(
            refused.string("Message").as_deref(),
            Some(expected_message.as_str()),
            "case {:?}: expected the refusal {expected_message:?}, got {}",
            row.name,
            body_of(&refused)
        );
        assert_eq!(
            refused.string("Type").as_deref(),
            Some("User"),
            "case {:?}: a refused read is a User fault, got {}",
            row.name,
            body_of(&refused)
        );

        // The listing carries the unpublished version and exactly the versions the publishes
        // minted, each with the snapshot it froze.
        let listed = list_versions(&router, row.name).await;
        assert_eq!(
            listed.status,
            200,
            "case {:?}: ListVersionsByFunction must answer 200, got {} {}",
            row.name,
            listed.status,
            body_of(&listed)
        );
        let entries = listed.json()["Versions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let labels: Vec<String> = entries
            .iter()
            .map(|entry| entry["Version"].as_str().unwrap_or_default().to_string())
            .collect();
        let expected_labels: Vec<String> = ::std::iter::once(LATEST.to_string())
            .chain(row.held.iter().map(|(version, _, _)| (*version).to_string()))
            .collect();
        assert_eq!(
            labels, expected_labels,
            "case {:?}: expected the listing {expected_labels:?}, got {labels:?}",
            row.name
        );
        for (entry, (version, description, timeout)) in entries.iter().skip(1).zip(&row.held) {
            let label = format!("{} listed version {version}", row.name);
            assert_eq!(
                entry["Description"],
                json!(description),
                "case {label:?}: expected the frozen Description {description:?}, got {:?}",
                entry["Description"]
            );
            assert_eq!(
                entry["Timeout"],
                json!(timeout),
                "case {label:?}: expected the frozen Timeout {timeout}, got {:?}",
                entry["Timeout"]
            );
        }
    }
}
