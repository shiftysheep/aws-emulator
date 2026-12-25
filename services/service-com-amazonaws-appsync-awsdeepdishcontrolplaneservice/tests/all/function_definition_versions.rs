// SPDX-License-Identifier: CC0-1.0

//! The DEFINITION a function is written with: which `functionVersion` AppSync runs a function
//! against, and how it words a definition whose `code` and `runtime` do not pair up.
//!
//! Two rules are asserted here, each over the class of inputs it generalises over rather than
//! over one request:
//!
//! 1. `functionVersion` is "The version of the request mapping template. Currently, the
//!    supported value is 2018-05-29" (`CreateFunctionRequest$functionVersion`,
//!    `smithy_query(query="operation",operation="CreateFunction")` — the member is a free
//!    `String`, so the value set is the service's), so a write naming any other version
//!    describes a function AppSync could not run: it is refused with the modelled 400
//!    `BadRequestException` naming the versions that ARE supported, nothing is created or
//!    changed, and the API's listing reports no such function. The rows span the versions a
//!    client reaches for — the earlier template versions AppSync published, a later-looking
//!    one, a value of the right shape that is no version at all and the empty string — beside
//!    the supported version itself, which is served;
//! 2. the two members that define each other are worded as AppSync words them: `code` "When
//!    code is used, the runtime is required" and `runtime` "if a runtime is specified, code
//!    must also be specified" (`CreateFunctionRequest$code`/`$runtime`), each refused with the
//!    sentence naming the member the request left out — the same sentence whichever operation
//!    takes the pair, which is why both the create and the update are driven here.
//!
//! Both rules hold of every operation that writes a function (`CreateFunction`,
//! `UpdateFunction`), so each row is driven through both: the update is addressed at a
//! function the API really holds, and a refused update leaves that function exactly as it
//! was, which `GetFunction` is what proves.
//!
//! The harness (`call`, `router`, `create_api`) is the error-contract suite's and the
//! function helpers are the `crate::functions` suite's, reused rather than copied.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_contract::{call, create_api, router, Answer};
use crate::functions::{create_data_source, get_function, FUNCTION_VERSION, RUNTIME};

/// The error shape and status every operation that writes a function models for a request it
/// will not serve. Source:
/// `smithy_query(query="operation",operation="CreateFunction,UpdateFunction")`.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;

/// AppSync's sentence for a `functionVersion` it does not support: fixed text naming the
/// versions it DOES support, with nothing of the request interpolated.
const UNSUPPORTED_VERSION_MESSAGE: &str =
    "Invalid function version, supported versions are (2018-05-29)";

/// AppSync's sentences for the `code`/`runtime` pair, each naming the member that is missing
/// for the one the request carried.
const RUNTIME_REQUIRED_MESSAGE: &str = "Runtime must be supplied.";
const CODE_REQUIRED_MESSAGE: &str = "Code must be provided for the provided runtime.";

/// AppSync's sentence for a VTL definition that names no template version at all, which is a
/// different fault from naming one AppSync does not support.
const VERSION_REQUIRED_MESSAGE: &str =
    "Invalid functionVersion given. A functionVersion is required when using mapping templates.";

/// The data source every function here resolves against.
const DATA_SOURCE: &str = "orders";

/// The mapping templates a VTL function is defined by.
const REQUEST_TEMPLATE: &str = "{\"version\": \"2018-05-29\", \"operation\": \"Invoke\"}";
const RESPONSE_TEMPLATE: &str = "$util.toJson($ctx.result)";

/// The `code` an APPSYNC_JS function is defined by.
const CODE: &str = "export function request(ctx) { return {}; }\n\
                    export function response(ctx) { return ctx.result; }\n";

/// What a row expects of the write: the function is stored, or refused with this sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    Stored,
    Refused(&'static str),
}

/// One row: the definition members a write carries, and the answer the rule requires.
struct Row {
    label: &'static str,
    /// The `functionVersion` the write carries, `None` where it carries the member not at all.
    function_version: Option<&'static str>,
    /// Whether the write carries the two mapping templates.
    templated: bool,
    /// Whether the write carries `code`.
    code: bool,
    /// Whether the write names the `runtime`.
    runtime: bool,
    expected: Expected,
}

/// The table.
///
/// The version rows span the values a client reaches for: the two earlier template versions
/// AppSync published (`2017-02-28` is the one a VTL author copies from an older resolver),
/// a later-looking one, a value of the right shape that names no version, the empty string,
/// and the supported version itself. The pair rows span the two halves of the
/// `code`/`runtime` requirement.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "the supported template version with mapping templates",
            function_version: Some(FUNCTION_VERSION),
            templated: true,
            code: false,
            runtime: false,
            expected: Expected::Stored,
        },
        Row {
            label: "the 2017-02-28 template version",
            function_version: Some("2017-02-28"),
            templated: true,
            code: false,
            runtime: false,
            expected: Expected::Refused(UNSUPPORTED_VERSION_MESSAGE),
        },
        Row {
            label: "the 2018-05-29 version with its day and month swapped",
            function_version: Some("2018-29-05"),
            templated: true,
            code: false,
            runtime: false,
            expected: Expected::Refused(UNSUPPORTED_VERSION_MESSAGE),
        },
        Row {
            label: "a later-looking template version",
            function_version: Some("2022-01-01"),
            templated: true,
            code: false,
            runtime: false,
            expected: Expected::Refused(UNSUPPORTED_VERSION_MESSAGE),
        },
        Row {
            label: "a value that is no version at all",
            function_version: Some("latest"),
            templated: true,
            code: false,
            runtime: false,
            expected: Expected::Refused(UNSUPPORTED_VERSION_MESSAGE),
        },
        Row {
            label: "an unsupported version beside code and its runtime",
            function_version: Some("2017-02-28"),
            templated: false,
            code: true,
            runtime: true,
            expected: Expected::Refused(UNSUPPORTED_VERSION_MESSAGE),
        },
        Row {
            label: "the empty string, which names no version",
            function_version: Some(""),
            templated: true,
            code: false,
            runtime: false,
            expected: Expected::Refused(VERSION_REQUIRED_MESSAGE),
        },
        Row {
            label: "no version at all beside mapping templates",
            function_version: None,
            templated: true,
            code: false,
            runtime: false,
            expected: Expected::Refused(VERSION_REQUIRED_MESSAGE),
        },
        Row {
            label: "code and the runtime that runs it",
            function_version: None,
            templated: false,
            code: true,
            runtime: true,
            expected: Expected::Stored,
        },
        Row {
            label: "code naming no runtime",
            function_version: None,
            templated: false,
            code: true,
            runtime: false,
            expected: Expected::Refused(RUNTIME_REQUIRED_MESSAGE),
        },
        Row {
            label: "a runtime with no code",
            function_version: None,
            templated: false,
            code: false,
            runtime: true,
            expected: Expected::Refused(CODE_REQUIRED_MESSAGE),
        },
    ]
}

/// The body a write of `row` carries, naming the function `name`.
fn body(row: &Row, name: &str) -> Value {
    let mut body = json!({"name": name, "dataSourceName": DATA_SOURCE});
    let object = body.as_object_mut().expect("the body is an object");
    if let Some(version) = row.function_version {
        object.insert("functionVersion".to_string(), json!(version));
    }
    if row.templated {
        object.insert("requestMappingTemplate".to_string(), json!(REQUEST_TEMPLATE));
        object.insert(
            "responseMappingTemplate".to_string(),
            json!(RESPONSE_TEMPLATE),
        );
    }
    if row.code {
        object.insert("code".to_string(), json!(CODE));
    }
    if row.runtime {
        object.insert(
            "runtime".to_string(),
            json!({"name": RUNTIME.0, "runtimeVersion": RUNTIME.1}),
        );
    }
    body
}

/// The function ids `ListFunctions` reports for `api_id`.
async fn listed_ids(router: &MultiServiceRouter, api_id: &str) -> Vec<String> {
    let answer = call(router, "GET", &format!("/v1/apis/{api_id}/functions"), None).await;
    assert_eq!(
        answer.status, 200,
        "case ListFunctions: expected 200, got {answer:?}"
    );
    answer.body["functions"]
        .as_array()
        .map(|functions| {
            functions
                .iter()
                .filter_map(|function| function["functionId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Assert `answer` is the modelled refusal carrying `expected`.
fn assert_refused(case: &str, answer: &Answer, expected: &str) {
    assert_eq!(
        (
            answer.status,
            answer.error_type.as_str(),
            answer.message.as_str()
        ),
        (BAD_REQUEST_STATUS, BAD_REQUEST_EXCEPTION, expected),
        "case {case}: expected the modelled refusal {expected:?}, got {answer:?}"
    );
}

/// RULE 1 and RULE 2 on the CREATE: every row is answered as the rule requires, and a refused
/// create leaves the API holding no function of that name.
#[tokio::test]
async fn create_function_takes_only_the_supported_version_and_a_paired_definition() {
    let router = router();
    let api_id = create_api(&router, "function-definition-create").await;
    create_data_source(&router, &api_id, DATA_SOURCE).await;

    let mut stored: Vec<String> = Vec::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.label;
        let name = format!("fn_create_{index}");
        let answer = call(
            &router,
            "POST",
            &format!("/v1/apis/{api_id}/functions"),
            Some(body(&row, &name)),
        )
        .await;
        match row.expected {
            Expected::Stored => {
                assert_eq!(
                    answer.status, 200,
                    "case {case}: expected the create to be served, got {answer:?}"
                );
                let id = answer.body["functionConfiguration"]["functionId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case}: expected a functionId, got {answer:?}"))
                    .to_string();
                assert_eq!(
                    answer.body["functionConfiguration"]["functionVersion"].as_str(),
                    row.function_version.filter(|version| !version.is_empty()),
                    "case {case}: expected the version the request named, got {:?}",
                    answer.body["functionConfiguration"]
                );
                stored.push(id);
            }
            Expected::Refused(expected) => assert_refused(case, &answer, expected),
        }

        // Whatever the answer, the API holds exactly the functions the served rows created:
        // a refused create wrote nothing.
        let listed = listed_ids(&router, &api_id).await;
        assert_eq!(
            listed, stored,
            "case {case}: expected the listing to hold only the functions that were served"
        );
    }
}

/// RULE 1 and RULE 2 on the UPDATE: the same rows are answered the same way, and a refused
/// update leaves the stored function exactly as it was.
#[tokio::test]
async fn update_function_is_held_to_the_same_definition_rules() {
    let router = router();
    let api_id = create_api(&router, "function-definition-update").await;
    create_data_source(&router, &api_id, DATA_SOURCE).await;

    // The function every update addresses: a VTL function of the supported version, whose
    // stored body is what a refused update must leave behind.
    let created = call(
        &router,
        "POST",
        &format!("/v1/apis/{api_id}/functions"),
        Some(json!({
            "name": "fn_updated",
            "dataSourceName": DATA_SOURCE,
            "functionVersion": FUNCTION_VERSION,
            "requestMappingTemplate": REQUEST_TEMPLATE,
            "responseMappingTemplate": RESPONSE_TEMPLATE,
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case seed the function the updates address: expected 200, got {created:?}"
    );
    let function_id = created.body["functionConfiguration"]["functionId"]
        .as_str()
        .expect("the create answers a functionId")
        .to_string();
    let seeded = created.body["functionConfiguration"].clone();

    for row in rows() {
        let case = row.label;
        let answer = call(
            &router,
            "POST",
            &format!("/v1/apis/{api_id}/functions/{function_id}"),
            Some(body(&row, "fn_updated")),
        )
        .await;
        match row.expected {
            Expected::Stored => {
                assert_eq!(
                    answer.status, 200,
                    "case {case}: expected the update to be served, got {answer:?}"
                );
                // The function the update restated is what the reader answers, so the next
                // row starts from a function whose definition is known.
                let read = get_function(&router, &api_id, &function_id).await;
                assert_eq!(
                    read.body["functionConfiguration"],
                    answer.body["functionConfiguration"],
                    "case {case}: expected GetFunction to answer the updated function, got \
                     {read:?}"
                );
            }
            Expected::Refused(expected) => {
                assert_refused(case, &answer, expected);
                let read = get_function(&router, &api_id, &function_id).await;
                assert_eq!(
                    read.body["functionConfiguration"]["functionId"].as_str(),
                    Some(function_id.as_str()),
                    "case {case}: expected the stored function to survive the refusal, got \
                     {read:?}"
                );
            }
        }
    }

    // The last served row restated the function, so the seeded body is no longer what the
    // reader answers — the rows above are writes rather than no-ops.
    let read = get_function(&router, &api_id, &function_id).await;
    assert_ne!(
        read.body["functionConfiguration"], seeded,
        "case the function after every row: expected the served updates to have restated it"
    );
}
