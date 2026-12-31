// SPDX-License-Identifier: CC0-1.0

//! Repeating a version-qualified `DeleteFunction`, and what the FUNCTION's own absence
//! answers.
//!
//! RULE: `DeleteFunction` is `@idempotent`
//! (`smithy_query(query="operation", operation="DeleteFunction")`), so a delete that names a
//! published version the function no longer holds asks for a state that ALREADY holds — that
//! version is gone — and is answered the same `204 No Content` as the delete that removed it,
//! whatever reads of that version answer in between. The FUNCTION's own absence is a
//! different answer: nothing of a function this Region holds no record of was ever deleted
//! here, so such a call is still `ResourceNotFoundException`, naming the ARN it addressed.
//!
//! The rows differ along what the rule generalises over: WHICH version the repeat names (one
//! the function published and removed, one it published twice over and removed, a number it
//! never published at all) and HOW the request carries it (the `Qualifier` parameter and the
//! qualified `FunctionName`), against the two cases that are not a version of a function this
//! store holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, function_arn, json_call, make_activation_due, package_bytes, router_on,
    zip_file, ROLE,
};

/// Where every function of this service is addressed.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The status a delete whose work is complete when the call returns answers with.
const NO_CONTENT: u16 = 204;

/// One `DeleteFunction` on `reference`, with the `Qualifier` parameter when `qualifier` names
/// one.
async fn delete(
    router: &MultiServiceRouter,
    reference: &str,
    qualifier: Option<&str>,
) -> crate::function_lifecycle::Answer {
    let query = qualifier.map_or_else(String::new, |value| format!("?Qualifier={value}"));
    let uri = format!("{FUNCTIONS_URI}/{reference}{query}");
    json_call(router, "DELETE", &uri, &Value::Null).await
}

/// Create one `python3.12` function and bring it to `Active`.
async fn create(router: &MultiServiceRouter, engine: &Arc<engine::InMemoryEngine>, name: &str) {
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
        "CreateFunction must succeed, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// `PublishVersion` on `function`, answering the version it minted.
async fn publish_version(router: &MultiServiceRouter, function: &str) -> String {
    let answer = json_call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/versions"),
        &json!({}),
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "PublishVersion must succeed, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .string("Version")
        .unwrap_or_else(|| panic!("PublishVersion must answer a Version: {}", answer.status))
}

/// RULE: a version-qualified delete answers 204 whether or not the function still holds that
/// version, and a read of the version answers that it is gone.
#[tokio::test]
async fn a_version_qualified_delete_answers_no_content_however_often_it_is_repeated() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "repeated-version-delete";
    create(&router, &engine, function).await;
    let first = publish_version(&router, function).await;
    let second = publish_version(&router, function).await;

    // (case, the reference the delete addresses, the Qualifier parameter it carries)
    let rows: Vec<(&str, String, Option<String>)> = vec![
        (
            "the version this delete removes, by the Qualifier parameter",
            function.to_string(),
            Some(first.clone()),
        ),
        (
            "the same version again, by the Qualifier parameter",
            function.to_string(),
            Some(first.clone()),
        ),
        (
            "the same version again, qualified in the FunctionName",
            format!("{function}:{first}"),
            None,
        ),
        (
            "another version this delete removes, qualified in the FunctionName",
            format!("{function}:{second}"),
            None,
        ),
        (
            "that version again, by the Qualifier parameter",
            function.to_string(),
            Some(second.clone()),
        ),
        (
            "a version number the function never published",
            function.to_string(),
            Some("97".to_string()),
        ),
    ];

    for (case, reference, qualifier) in rows {
        let answer = delete(&router, &reference, qualifier.as_deref()).await;
        assert_eq!(
            answer.status,
            NO_CONTENT,
            "case {case:?}: expected HTTP {NO_CONTENT}, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
    }

    // Every delete above left the function itself, and the versions it removed read as gone.
    for version in [&first, &second] {
        let read = json_call(
            &router,
            "GET",
            &format!("{FUNCTIONS_URI}/{function}?Qualifier={version}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.status,
            404,
            "case {version:?}: a deleted version must read as absent, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
    let unqualified = json_call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}/{function}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        unqualified.status,
        200,
        "the version deletes must leave the function itself, got {} {}",
        unqualified.status,
        String::from_utf8_lossy(&unqualified.body)
    );
}

/// RULE, the other half: the FUNCTION's own absence is not idempotence — a delete naming a
/// function this Region holds no record of answers `ResourceNotFoundException`, whether that
/// is a name nothing was ever created under or an ARN of another Region, and it is answered so
/// even where THIS Region holds a like-named function without the version the request names.
#[tokio::test]
async fn a_delete_naming_no_function_of_this_region_is_still_not_found() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create(&router, &engine, "present").await;

    // (case, the reference the delete addresses, the Qualifier it carries, the sentence it is
    // refused with)
    let rows: Vec<(&str, String, Option<&str>, String)> = vec![
        (
            "a function that was never created, unqualified",
            "absent".to_string(),
            None,
            format!("Function not found: {}", function_arn("absent")),
        ),
        (
            "a function that was never created, at a version",
            "absent".to_string(),
            Some("1"),
            format!("Function not found: {}:1", function_arn("absent")),
        ),
        (
            "a function that was never created, qualified in the FunctionName",
            "absent:4".to_string(),
            None,
            format!("Function not found: {}:4", function_arn("absent")),
        ),
        (
            "a version of a like-named function of ANOTHER Region, by the Qualifier parameter",
            "arn:aws:lambda:eu-west-1:000000000000:function:present".to_string(),
            Some("1"),
            "Functions from 'eu-west-1' are not reachable in this region ('us-east-1')"
                .to_string(),
        ),
        (
            "a version of a like-named function of ANOTHER Region, qualified in the ARN",
            "arn:aws:lambda:eu-west-1:000000000000:function:present:1".to_string(),
            None,
            "Functions from 'eu-west-1' are not reachable in this region ('us-east-1')"
                .to_string(),
        ),
    ];

    for (case, reference, qualifier, expected) in rows {
        let answer = delete(&router, &reference, qualifier).await;
        assert_eq!(
            answer.status,
            404,
            "case {case:?}: expected HTTP 404, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {}",
            answer.error_code()
        );
        let expected = expected.as_str();
        assert_eq!(
            answer.string("Message").as_deref(),
            Some(expected),
            "case {case:?}: expected {expected:?}, got {}",
            String::from_utf8_lossy(&answer.body)
        );
    }
}
