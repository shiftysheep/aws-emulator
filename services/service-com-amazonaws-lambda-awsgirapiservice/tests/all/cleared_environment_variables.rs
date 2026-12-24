// SPDX-License-Identifier: CC0-1.0

//! The environment a function HOLDS against the one it holds none of, end to end over HTTP:
//! what each write answers, and what every later read of the function reports.
//!
//! RULE: `FunctionConfiguration$Environment` reports "the function's environment variables",
//! and the member is part of an answer for exactly a function that HOLDS an environment,
//! carrying `Variables` as the map that environment holds — empty for one naming no variable.
//! A create states the whole configuration of the function it makes, so an `Environment` it
//! states is one the function holds whatever its map names; an update REPLACES the variables
//! a function holds, so one naming no variable clears the environment and leaves the function
//! holding none, which is what a create naming no `Environment` leaves too. Every projection
//! of such a function — the write's own answer and every later read — reports no `Environment`
//! member at all.
//!
//! The rows differ along what the rule generalises over: how MANY variables the write names
//! (none, one, two, three), how a set of none is stated (an `Environment` whose `Variables`
//! map is empty, an `Environment` naming no `Variables` member at all), which direction the
//! set is crossed in (populated -> cleared and cleared -> populated), which WRITE states it
//! (`CreateFunction`, `UpdateFunctionConfiguration`) and which READ answers it (the write's
//! own answer, `GetFunctionConfiguration`, `GetFunction`, `ListFunctions`, and a published
//! version's own projections).
//!
//! Every row drives the real operations over HTTP and reads the function back through the
//! real reads, so neither a hardcoded answer nor a value echoed from the request passes. The
//! clock-driven `Pending` -> `Active` and `InProgress` -> `Successful` moves are brought
//! forward by moving the stored due instants into the past, so nothing here sleeps.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_update_due, package_bytes, router_on, zip_file, Answer, ROLE,
};

/// Where `CreateFunction` is bound, and the per-function operations under it.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The member under test, and the map its structure carries.
const ENVIRONMENT: &str = "Environment";
const VARIABLES: &str = "Variables";

/// The body of an answer as text, for an assertion that has to show what came back.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// `CreateFunction` for `name`, stating `environment` where the row states one at all.
async fn create_with(router: &MultiServiceRouter, name: &str, environment: Option<Value>) -> Answer {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let Some(environment) = environment {
        body[ENVIRONMENT] = environment;
    }
    create_function(router, &body).await
}

/// `UpdateFunctionConfiguration` on `name` with `patch` as its whole body.
async fn update(router: &MultiServiceRouter, name: &str, patch: &Value) -> Answer {
    json_call(
        router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        patch,
    )
    .await
}

/// What each read of `name`'s unpublished configuration reports as its `Environment`, as
/// `(read, value)` pairs with an absent member read as `None`.
async fn reported(router: &MultiServiceRouter, name: &str) -> Vec<(&'static str, Option<Value>)> {
    let configuration = json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        configuration.status,
        200,
        "function {name:?}: expected 200 from GetFunctionConfiguration, got {} {}",
        configuration.status,
        text(&configuration)
    );
    let read = json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "function {name:?}: expected 200 from GetFunction, got {} {}",
        read.status,
        text(&read)
    );
    let listed = json_call(router, "GET", FUNCTIONS_URI, &Value::Null).await;
    assert_eq!(
        listed.status,
        200,
        "function {name:?}: expected 200 from ListFunctions, got {} {}",
        listed.status,
        text(&listed)
    );
    let body = listed.json();
    let entry = body["Functions"]
        .as_array()
        .and_then(|functions| {
            functions
                .iter()
                .find(|entry| entry.get("FunctionName").and_then(Value::as_str) == Some(name))
                .cloned()
        })
        .unwrap_or_else(|| panic!("function {name:?}: ListFunctions must report it, got {body}"));
    vec![
        (
            "GetFunctionConfiguration",
            configuration.json().get(ENVIRONMENT).cloned(),
        ),
        (
            "GetFunction",
            read.json()["Configuration"].get(ENVIRONMENT).cloned(),
        ),
        ("ListFunctions", entry.get(ENVIRONMENT).cloned()),
    ]
}

/// Assert that every read of `name`, and the `write` answer that got it there, report
/// `expected` as the `Environment` member.
async fn assert_reported(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    write: &Answer,
    expected: Option<&Value>,
) {
    let answered = write.json().get(ENVIRONMENT).cloned();
    assert_eq!(
        answered.as_ref(),
        expected,
        "case {case:?}: expected the write to answer {ENVIRONMENT} as {expected:?}, got \
         {answered:?}"
    );
    for (reader, reported) in reported(router, name).await {
        assert_eq!(
            reported.as_ref(),
            expected,
            "case {case:?}: expected {reader} to report {ENVIRONMENT} as {expected:?}, got \
             {reported:?}"
        );
    }
}

#[tokio::test]
async fn an_update_reports_the_environment_only_while_the_function_holds_a_variable() {
    // Each row: the `Environment` one update states, and the member the update's own answer
    // and every later read must then report — `None` meaning no member at all. The rows cross
    // the empty set in both directions and vary how many variables the set holds, so the rule
    // is asserted on the count rather than on one recorded set.
    let rows: [(&str, Value, Option<Value>); 7] = [
        (
            "three variables installed",
            json!({ VARIABLES: { "ALPHA": "1", "BETA": "2", "GAMMA": "3" } }),
            Some(json!({ VARIABLES: { "ALPHA": "1", "BETA": "2", "GAMMA": "3" } })),
        ),
        (
            "the variables cleared with an empty map",
            json!({ VARIABLES: {} }),
            None,
        ),
        (
            "one variable installed after the clear",
            json!({ VARIABLES: { "ALPHA": "1" } }),
            Some(json!({ VARIABLES: { "ALPHA": "1" } })),
        ),
        (
            "the variables cleared by naming no Variables member",
            json!({}),
            None,
        ),
        (
            "the clear stated again on a function already holding none",
            json!({ VARIABLES: {} }),
            None,
        ),
        (
            "two variables installed after the second clear",
            json!({ VARIABLES: { "ALPHA": "1", "BETA": "2" } }),
            Some(json!({ VARIABLES: { "ALPHA": "1", "BETA": "2" } })),
        ),
        (
            "one variable, replacing the two it held",
            json!({ VARIABLES: { "GAMMA": "3" } }),
            Some(json!({ VARIABLES: { "GAMMA": "3" } })),
        ),
    ];

    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "cleared-env-updated";
    let created = create_with(&router, name, None).await;
    assert_eq!(
        created.status,
        201,
        "expected 201 from CreateFunction, got {} {}",
        created.status,
        text(&created)
    );

    for (case, stated, expected) in rows {
        make_update_due(&engine);
        let written = update(&router, name, &json!({ ENVIRONMENT: stated })).await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: expected 200 from UpdateFunctionConfiguration, got {} {}",
            written.status,
            text(&written)
        );
        make_update_due(&engine);
        assert_reported(&router, case, name, &written, expected.as_ref()).await;
    }
}

#[tokio::test]
async fn a_create_holds_the_environment_it_states_and_it_outlives_later_writes() {
    // A create that states the member with no variable in it leaves the function holding a
    // configured environment over an empty map, where a create that states no member at all
    // leaves it holding none: the two are different holdings and are reported differently.
    // The holding is what is stored, so it survives a write that names the member not at all
    // and is what a version published from it freezes.
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, (case, stated, expected)) in [
        (
            "a create stating an empty Variables map",
            Some(json!({ VARIABLES: {} })),
            Some(json!({ VARIABLES: {} })),
        ),
        (
            "a create stating no Variables member",
            Some(json!({})),
            Some(json!({ VARIABLES: {} })),
        ),
        (
            "a create stating one variable",
            Some(json!({ VARIABLES: { "ALPHA": "1" } })),
            Some(json!({ VARIABLES: { "ALPHA": "1" } })),
        ),
        ("a create stating no Environment at all", None, None),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("cleared-env-created-{index}");
        let created = create_with(&router, &name, stated).await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: expected 201 from CreateFunction, got {} {}",
            created.status,
            text(&created)
        );
        make_update_due(&engine);
        assert_reported(&router, case, &name, &created, expected.as_ref()).await;

        // A write that names the member not at all changes nothing about the environment, so
        // the function still holds what its create stated.
        let unrelated = update(&router, &name, &json!({ "Description": "unrelated" })).await;
        assert_eq!(
            unrelated.status,
            200,
            "case {case:?}: expected 200 from UpdateFunctionConfiguration, got {} {}",
            unrelated.status,
            text(&unrelated)
        );
        make_update_due(&engine);
        assert_reported(&router, case, &name, &unrelated, expected.as_ref()).await;

        // And a version published from that configuration freezes the same holding.
        let published = json_call(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{name}/versions"),
            &json!({}),
        )
        .await;
        assert_eq!(
            published.status,
            201,
            "case {case:?}: expected 201 from PublishVersion, got {} {}",
            published.status,
            text(&published)
        );
        let body = published.json();
        assert_eq!(
            body.get(ENVIRONMENT),
            expected.as_ref(),
            "case {case:?}: expected PublishVersion to report {ENVIRONMENT} as {expected:?}, \
             got {body}"
        );
        let version = body
            .get("Version")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: PublishVersion must report a Version"))
            .to_string();
        make_update_due(&engine);
        let at_version = json_call(
            &router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration?Qualifier={version}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            at_version.status,
            200,
            "case {case:?}: expected 200 from GetFunctionConfiguration at version {version}, \
             got {} {}",
            at_version.status,
            text(&at_version)
        );
        let frozen = at_version.json();
        assert_eq!(
            frozen.get(ENVIRONMENT),
            expected.as_ref(),
            "case {case:?}: expected version {version} to report {ENVIRONMENT} as \
             {expected:?}, got {frozen}"
        );
    }
}
