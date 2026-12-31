// SPDX-License-Identifier: CC0-1.0

//! The `runtimeVersion` a definition may name, end to end over HTTP.
//!
//! The rule these cases assert, one level above the recorded request (one `CreateResolver`
//! naming `2.0.0`):
//!
//! > `AppSyncRuntime$runtimeVersion` is "The version of the runtime to use. Currently, the
//! > only allowed version is 1.0.0" (`smithy_query(query="shape", shape="AppSyncRuntime")`), so
//! > a request naming any other version names a runtime nothing can run its code under: every
//! > operation that takes an `AppSyncRuntime` refuses it with 400 `BadRequestException` and
//! > AppSync's fixed sentence "Runtime version invalid.", which echoes neither the rejected
//! > version nor the allowed one, and the refusal is taken BEFORE anything is written — the
//! > resolver or function the call would have created is absent afterwards, and one the call
//! > would have updated still carries what it carried. The same request naming `1.0.0` is
//! > served.
//!
//! The rows span what the rule generalises over: the OPERATIONS that carry the shape
//! (`CreateResolver`, `UpdateResolver`, `CreateFunction`, `UpdateFunction` and the
//! `EvaluateCode` sandbox) and the versions a caller can name — a later major, a later minor, a
//! later patch, an earlier one, the version written short, an empty version and text that is no
//! version at all — against the one version AppSync runs.
//!
//! The harness (`call`, `create_api`, `router`, `Answer`) is the error-contract suite's, and
//! the data source every definition resolves against is created through the function suite's
//! own helper.

use serde_json::{json, Value};

use super::error_contract::{call, create_api, router, Answer};
use super::functions::{create_data_source, FUNCTION_VERSION};

/// The one version AppSync runs a definition's code under; the service's own copy is
/// `state::SUPPORTED_RUNTIME_VERSION`.
const SUPPORTED_VERSION: &str = "1.0.0";

/// The versions a caller can name that AppSync does not run: a later major, a later minor, a
/// later patch, an earlier major, the supported version written short, no version at all, and
/// text that is no version.
const UNSUPPORTED_VERSIONS: &[&str] = &["2.0.0", "1.1.0", "1.0.1", "0.9.0", "1.0", "", "latest"];

/// AppSync's fixed sentence for a version it does not run; the service's own copy is
/// `state::INVALID_RUNTIME_VERSION_MESSAGE`.
const INVALID_VERSION: &str = "Runtime version invalid.";

/// The runtime name AppSync runs: "Currently, the only allowed value is APPSYNC_JS".
const RUNTIME_NAME: &str = "APPSYNC_JS";

/// The data source every definition of this suite resolves against.
const DATA_SOURCE: &str = "ds_runtime_version";

/// The type the resolvers of this suite are attached to.
const TYPE: &str = "Query";

/// A module the APPSYNC_JS rule set admits, so a refusal can only be about the version named.
const CODE: &str = "export function request(ctx) { return {payload: null}; }\n\
                    export function response(ctx) { return ctx.result; }\n";

/// The `runtime` member naming `version`.
fn runtime(version: &str) -> Value {
    json!({"name": RUNTIME_NAME, "runtimeVersion": version})
}

/// Hold one answer to the refusal the rule states.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected status 400, got {answer:?}"
    );
    assert_eq!(
        answer.error_type, "BadRequestException",
        "case {case:?}: expected error type BadRequestException, got {answer:?}"
    );
    assert_eq!(
        answer.message, INVALID_VERSION,
        "case {case:?}: expected AppSync's fixed sentence, got {answer:?}"
    );
}

/// RULE (see the module docs): every operation that writes a definition refuses a version
/// AppSync does not run, writes nothing, and serves the same request naming the one it does.
#[tokio::test]
async fn a_runtime_version_appsync_does_not_run_is_refused_and_writes_nothing() {
    let router = router();
    let api_id = create_api(&router, "runtime-version").await;
    create_data_source(&router, &api_id, DATA_SOURCE).await;

    for version in UNSUPPORTED_VERSIONS {
        // CreateResolver: the refusal creates nothing, so the field still carries no resolver.
        let field = format!("pending{}", version.len());
        let answer = call(
            &router,
            "POST",
            &format!("/v1/apis/{api_id}/types/{TYPE}/resolvers"),
            Some(json!({
                "fieldName": field,
                "kind": "UNIT",
                "dataSourceName": DATA_SOURCE,
                "runtime": runtime(version),
                "code": CODE,
            })),
        )
        .await;
        assert_refused(&format!("CreateResolver naming {version:?}"), &answer);
        let read = call(
            &router,
            "GET",
            &format!("/v1/apis/{api_id}/types/{TYPE}/resolvers/{field}"),
            None,
        )
        .await;
        assert_eq!(
            (read.status, read.error_type.as_str()),
            (404, "NotFoundException"),
            "case CreateResolver naming {version:?}: the refused create must have stored no \
             resolver, got {read:?}"
        );

        // CreateFunction: the same refusal, and the API holds no function afterwards.
        let answer = call(
            &router,
            "POST",
            &format!("/v1/apis/{api_id}/functions"),
            Some(json!({
                "name": "fn_pending",
                "dataSourceName": DATA_SOURCE,
                "runtime": runtime(version),
                "code": CODE,
            })),
        )
        .await;
        assert_refused(&format!("CreateFunction naming {version:?}"), &answer);
        let listed = call(&router, "GET", &format!("/v1/apis/{api_id}/functions"), None).await;
        assert_eq!(
            listed.body["functions"].as_array().map(Vec::len),
            Some(0),
            "case CreateFunction naming {version:?}: the refused create must have stored no \
             function, got {listed:?}"
        );

        // EvaluateCode takes the same shape and refuses the same way, with nothing to store.
        let answer = call(
            &router,
            "POST",
            "/v1/dataplane-evaluatecode",
            Some(json!({
                "runtime": runtime(version),
                "code": CODE,
                "context": "{}",
                "function": "request",
            })),
        )
        .await;
        assert_refused(&format!("EvaluateCode naming {version:?}"), &answer);
    }

    // The control: the same requests naming the one version AppSync runs are served, and what
    // they wrote reads back.
    let served = call(
        &router,
        "POST",
        &format!("/v1/apis/{api_id}/types/{TYPE}/resolvers"),
        Some(json!({
            "fieldName": "served",
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "runtime": runtime(SUPPORTED_VERSION),
            "code": CODE,
        })),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case CreateResolver naming the supported version: expected 200, got {served:?}"
    );
    assert_eq!(
        served.body["resolver"]["runtime"],
        runtime(SUPPORTED_VERSION),
        "case CreateResolver naming the supported version: expected the runtime back, got \
         {served:?}"
    );
    let read = call(
        &router,
        "GET",
        &format!("/v1/apis/{api_id}/types/{TYPE}/resolvers/served"),
        None,
    )
    .await;
    assert_eq!(
        (read.status, &read.body["resolver"]),
        (200, &served.body["resolver"]),
        "case GetResolver after the served create: expected the stored resolver, got {read:?}"
    );

    let function = call(
        &router,
        "POST",
        &format!("/v1/apis/{api_id}/functions"),
        Some(json!({
            "name": "fn_served",
            "dataSourceName": DATA_SOURCE,
            "runtime": runtime(SUPPORTED_VERSION),
            "code": CODE,
        })),
    )
    .await;
    assert_eq!(
        function.status, 200,
        "case CreateFunction naming the supported version: expected 200, got {function:?}"
    );
    assert_eq!(
        function.body["functionConfiguration"]["runtime"],
        runtime(SUPPORTED_VERSION),
        "case CreateFunction naming the supported version: expected the runtime back, got \
         {function:?}"
    );
}

/// RULE (see the module docs), on the UPDATE half: a version AppSync does not run is refused
/// there too, and the definition the call would have changed still carries what it carried.
#[tokio::test]
async fn an_update_naming_a_runtime_version_appsync_does_not_run_changes_nothing() {
    let router = router();
    let api_id = create_api(&router, "runtime-version-update").await;
    create_data_source(&router, &api_id, DATA_SOURCE).await;

    // One resolver and one function to update, each written against the supported version.
    let created = call(
        &router,
        "POST",
        &format!("/v1/apis/{api_id}/types/{TYPE}/resolvers"),
        Some(json!({
            "fieldName": "stored",
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "runtime": runtime(SUPPORTED_VERSION),
            "code": CODE,
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case create the resolver to update: expected 200, got {created:?}"
    );
    let function = call(
        &router,
        "POST",
        &format!("/v1/apis/{api_id}/functions"),
        Some(json!({
            "name": "fn_stored",
            "dataSourceName": DATA_SOURCE,
            "runtime": runtime(SUPPORTED_VERSION),
            "code": CODE,
        })),
    )
    .await;
    assert_eq!(
        function.status, 200,
        "case create the function to update: expected 200, got {function:?}"
    );
    let function_id = function.body["functionConfiguration"]["functionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    for version in UNSUPPORTED_VERSIONS {
        let answer = call(
            &router,
            "POST",
            &format!("/v1/apis/{api_id}/types/{TYPE}/resolvers/stored"),
            Some(json!({
                "kind": "UNIT",
                "dataSourceName": DATA_SOURCE,
                "runtime": runtime(version),
                "code": CODE,
            })),
        )
        .await;
        assert_refused(&format!("UpdateResolver naming {version:?}"), &answer);
        let read = call(
            &router,
            "GET",
            &format!("/v1/apis/{api_id}/types/{TYPE}/resolvers/stored"),
            None,
        )
        .await;
        assert_eq!(
            (read.status, &read.body["resolver"]),
            (200, &created.body["resolver"]),
            "case UpdateResolver naming {version:?}: the refused update must have changed \
             nothing, got {read:?}"
        );

        let answer = call(
            &router,
            "POST",
            &format!("/v1/apis/{api_id}/functions/{function_id}"),
            Some(json!({
                "name": "fn_stored",
                "dataSourceName": DATA_SOURCE,
                "runtime": runtime(version),
                "code": CODE,
                "functionVersion": FUNCTION_VERSION,
            })),
        )
        .await;
        assert_refused(&format!("UpdateFunction naming {version:?}"), &answer);
        let read = call(
            &router,
            "GET",
            &format!("/v1/apis/{api_id}/functions/{function_id}"),
            None,
        )
        .await;
        assert_eq!(
            (read.status, &read.body["functionConfiguration"]),
            (200, &function.body["functionConfiguration"]),
            "case UpdateFunction naming {version:?}: the refused update must have changed \
             nothing, got {read:?}"
        );
    }
}
