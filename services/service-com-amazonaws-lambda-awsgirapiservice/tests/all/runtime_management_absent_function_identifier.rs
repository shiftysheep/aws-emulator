// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH answer the runtime-management operations give a `FunctionName`
//! that names no function of this Region, and for the ORDER the two refusals they can give a
//! well-formed identifier are stated in.
//!
//! The rule asserted here, over a table spanning the class: **a `FunctionName` the model's own
//! `NamespacedFunctionName` pattern admits — which admits a trailing `:<qualifier>` naming an
//! alias on every documented form of the member
//! (`smithy_query(query="shape",shape="NamespacedFunctionName")`) — is RESOLVED rather than
//! refused on the kind of qualifier it carries, so a name that resolves to no function is
//! answered the modelled `ResourceNotFoundException` (HTTP 404, `Type` = `User`) whose whole
//! message is `Function not found: ` plus the ARN the request addressed — the function ARN this
//! endpoint resolves the name to, carrying exactly the qualifier the pair named. The restriction
//! on the KIND of qualifier these operations take ("Specify a version of the function. This can
//! be $LATEST or a published version number", so an alias is refused
//! `InvalidParameterValueException`, HTTP 400) is a refusal about a request addressing a function
//! that IS held: it is stated only once the name resolves to one.**
//!
//! The rows differ along what the rule generalises over: the documented `FunctionName` form (a
//! bare name, the `function:` prefix, a partial ARN, a full function ARN), where the qualifier is
//! carried (the name's own trailing qualifier or the `Qualifier` parameter), what the qualifier
//! names (an alias, a published version number, the unpublished version, nothing at all), the
//! WIDTH of the alias name (one character, a middling name, and the widest the `Qualifier` member
//! admits — its `@length` maximum of 128, which is the recorded case), the characters the member
//! admits in it, and the operation driven (the read and the write alike). The recorded case is
//! ONE row.
//!
//! Every row drives a real HTTP request through the router, so what is asserted is the wire
//! behaviour — status, error code, the `Type` member and the message — and the function that IS
//! held is read back afterwards to show no refusal stored or moved anything.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, function_arn, json_call, make_activation_due, package_bytes, router_on,
    zip_file, Answer, ACCOUNT, REGION, ROLE,
};

/// Where both runtime-management operations are bound
/// (`/2021-07-20/functions/{FunctionName}/runtime-management-config`).
const RUNTIME_MANAGEMENT_PATH: &str = "runtime-management-config";

/// The two modelled errors these operations answer an identifier with
/// (`smithy_query(query="operation",operation="GetRuntimeManagementConfig,\
/// PutRuntimeManagementConfig")`): HTTP 404 and HTTP 400 respectively.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The class of fault every refusal of a request this service answers names in its `Type`
/// member.
const USER_FAULT: &str = "User";

/// The FIXED text a function this endpoint cannot resolve is reported with; the ARN the request
/// addressed follows it.
const FUNCTION_NOT_FOUND_PREFIX: &str = "Function not found: ";

/// The `@length` maximum the model gives the `Qualifier` member these operations declare
/// (`smithy_query(query="shape",shape="NumericLatestPublishedOrAliasQualifier")` — 1..128), which
/// is the widest an alias can be named in one.
const QUALIFIER_MAX: usize = 128;

/// The mode every write below asks for: a mode the model admits that is NOT the documented
/// default (`smithy_query(query="shape",shape="UpdateRuntimeOn")` — `Auto | FunctionUpdate |
/// Manual`), and one that pins no runtime version, so a refusal that stored something anyway is
/// visible in a readback asserting the default.
const NON_DEFAULT_MODE: &str = "FunctionUpdate";

/// The mode a version carries before anyone sets one: "Auto (default) - Automatically update to
/// the most recent and secure runtime version" (`UpdateRuntimeOn`).
const DEFAULT_MODE: &str = "Auto";

/// The body text, for a failing assertion to report.
fn body_of(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// Where the runtime-management operations are bound for `reference`, with the `Qualifier`
/// parameter where the request carries one.
fn runtime_management_uri(reference: &str, qualifier: Option<&str>) -> String {
    let base = format!("/2021-07-20/functions/{reference}/{RUNTIME_MANAGEMENT_PATH}");
    match qualifier {
        Some(qualifier) => format!("{base}?Qualifier={qualifier}"),
        None => base,
    }
}

/// `GetRuntimeManagementConfig` on the version `reference` and `qualifier` name.
async fn get_config(
    router: &MultiServiceRouter,
    reference: &str,
    qualifier: Option<&str>,
) -> Answer {
    json_call(
        router,
        "GET",
        &runtime_management_uri(reference, qualifier),
        &Value::Null,
    )
    .await
}

/// `PutRuntimeManagementConfig` on the version `reference` and `qualifier` name, asking for a
/// mode that needs no runtime version pinned and is not the documented default.
async fn put_config(
    router: &MultiServiceRouter,
    reference: &str,
    qualifier: Option<&str>,
) -> Answer {
    json_call(
        router,
        "PUT",
        &runtime_management_uri(reference, qualifier),
        &json!({ "UpdateRuntimeOn": NON_DEFAULT_MODE }),
    )
    .await
}

/// Create one function and bring it to `Active`, so the alias refusal below is the one a request
/// addressing a HELD function draws.
async fn create_active(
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
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        body_of(&created)
    );
    make_activation_due(engine);
}

/// One way of naming a function and a qualifier: the case, the `FunctionName` built from the
/// function's name, the `Qualifier` parameter, and the qualifier the pair NAMES (which is what
/// the ARN a refusal reports carries).
struct Addressed {
    case: String,
    reference: String,
    qualifier: Option<String>,
    named: Option<String>,
}

/// Every row of the table, built over the function named `function`.
fn rows(function: &str) -> Vec<Addressed> {
    // Alias names at the widths and in the characters the `Qualifier` member admits: the
    // narrowest, a middling one, the widest (the member's own `@length` maximum, the recorded
    // case), and one made of the other characters its pattern admits.
    let widest = "q".repeat(QUALIFIER_MAX);
    let aliases: Vec<(&str, String)> = vec![
        ("an alias of one character", "a".to_string()),
        ("an alias of a few characters", "live".to_string()),
        ("an alias at the member's own maximum width", widest),
        (
            "an alias of the other characters the member admits",
            "Edge-2_release".to_string(),
        ),
    ];

    let mut rows: Vec<Addressed> = Vec::new();
    for (described, alias) in aliases {
        // Each documented `FunctionName` form carrying that alias as the name's own qualifier,
        // and the bare name carrying it in the `Qualifier` parameter instead: the pair names the
        // same alias either way.
        for (form, reference) in [
            ("a bare name with its own qualifier", format!("{function}:{alias}")),
            (
                "the function: prefix form",
                format!("function:{function}:{alias}"),
            ),
            (
                "a partial ARN",
                format!("{ACCOUNT}:function:{function}:{alias}"),
            ),
            (
                "a function ARN",
                format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{function}:{alias}"),
            ),
        ] {
            rows.push(Addressed {
                case: format!("{described} on {form}"),
                reference,
                qualifier: None,
                named: Some(alias.clone()),
            });
        }
        rows.push(Addressed {
            case: format!("{described} in the Qualifier parameter"),
            reference: function.to_string(),
            qualifier: Some(alias.clone()),
            named: Some(alias.clone()),
        });
    }

    // …and the qualifiers that name a VERSION rather than an alias, plus the pair that names
    // none at all: the answer a name resolving to nothing gets does not turn on which of them it
    // carried.
    rows.push(Addressed {
        case: "no qualifier at all".to_string(),
        reference: function.to_string(),
        qualifier: None,
        named: None,
    });
    for (described, qualifier) in [
        ("the unpublished version spelled out", "$LATEST"),
        ("the published pointer of the unpublished version", "$LATEST.PUBLISHED"),
        ("a published version number", "3"),
    ] {
        rows.push(Addressed {
            case: format!("{described} in the name"),
            reference: format!("{function}:{qualifier}"),
            qualifier: None,
            named: Some(qualifier.to_string()),
        });
        rows.push(Addressed {
            case: format!("{described} in the Qualifier parameter"),
            reference: function.to_string(),
            qualifier: Some(qualifier.to_string()),
            named: Some(qualifier.to_string()),
        });
    }
    rows
}

/// RULE: a `FunctionName` the member's own pattern admits that names no function of this Region
/// is answered the not-found of that function — `404 ResourceNotFoundException`, `Type` = `User`,
/// and `Function not found: ` followed by the ARN the request addressed — by the read and the
/// write alike, whatever kind of qualifier the pair carried and whichever documented form carried
/// it.
#[tokio::test]
async fn an_absent_function_is_reported_missing_whatever_qualifier_addressed_it() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    let absent = "rmc-absent";
    for row in rows(absent) {
        let expected = match &row.named {
            Some(named) => format!(
                "{FUNCTION_NOT_FOUND_PREFIX}{}:{named}",
                function_arn(absent)
            ),
            None => format!("{FUNCTION_NOT_FOUND_PREFIX}{}", function_arn(absent)),
        };
        for (operation, answer) in [
            (
                "GetRuntimeManagementConfig",
                get_config(&router, &row.reference, row.qualifier.as_deref()).await,
            ),
            (
                "PutRuntimeManagementConfig",
                put_config(&router, &row.reference, row.qualifier.as_deref()).await,
            ),
        ] {
            let case = format!("{operation} on {}", row.case);
            assert_eq!(
                answer.status,
                404,
                "case {case:?}: expected 404, got {} {}",
                answer.status,
                body_of(&answer)
            );
            assert!(
                answer.error_code().contains(RESOURCE_NOT_FOUND),
                "case {case:?}: expected {RESOURCE_NOT_FOUND}, got {:?}",
                answer.error_code()
            );
            let error_type = answer.header("x-amzn-errortype");
            assert!(
                error_type
                    .as_deref()
                    .is_some_and(|named| named.contains(RESOURCE_NOT_FOUND)),
                "case {case:?}: expected the error type header to name {RESOURCE_NOT_FOUND}, got \
                 {error_type:?}"
            );
            assert_eq!(
                answer.string("Type").as_deref(),
                Some(USER_FAULT),
                "case {case:?}: expected Type {USER_FAULT:?}, got {}",
                body_of(&answer)
            );
            assert_eq!(
                answer.string("Message").as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the message {expected:?}, got {}",
                body_of(&answer)
            );
        }
    }
}

/// RULE (the order the two refusals are stated in): the alias restriction belongs to a request
/// that addressed a function this Region HOLDS — the same alias-qualified identifier draws the
/// `400 InvalidParameterValueException` over a held function and the `404
/// ResourceNotFoundException` over a name that resolves to none — and neither refusal stores or
/// moves anything.
#[tokio::test]
async fn the_alias_restriction_is_stated_only_for_a_function_this_region_holds() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    let held = "rmc-held";
    create_active(&router, &engine, held).await;
    let absent = "rmc-not-created";

    // One alias name per width the member admits, each addressed through the form the recording
    // carried (a fully qualified function ARN) over a function that is held and over one that is
    // not.
    for alias in ["a", "live", &"q".repeat(QUALIFIER_MAX)] {
        for (presence, function, status, code, expected) in [
            (
                "held",
                held,
                400,
                INVALID_PARAMETER,
                format!(
                    "The provided function name {}:{alias} is invalid. Aliases are not allowed.",
                    function_arn(held)
                ),
            ),
            (
                "absent",
                absent,
                404,
                RESOURCE_NOT_FOUND,
                format!(
                    "{FUNCTION_NOT_FOUND_PREFIX}{}:{alias}",
                    function_arn(absent)
                ),
            ),
        ] {
            let reference =
                format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{function}:{alias}");
            for (operation, answer) in [
                ("GetRuntimeManagementConfig", get_config(&router, &reference, None).await),
                ("PutRuntimeManagementConfig", put_config(&router, &reference, None).await),
            ] {
                let case = format!(
                    "{operation} on a {presence} function at an alias of {} characters",
                    alias.chars().count()
                );
                assert_eq!(
                    answer.status,
                    status,
                    "case {case:?}: expected {status}, got {} {}",
                    answer.status,
                    body_of(&answer)
                );
                assert!(
                    answer.error_code().contains(code),
                    "case {case:?}: expected {code}, got {:?}",
                    answer.error_code()
                );
                let reported = answer
                    .string("Message")
                    .or_else(|| answer.string("message"))
                    .unwrap_or_else(|| body_of(&answer));
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected the message {expected:?}, got {reported:?}"
                );
            }
        }
    }

    // Nothing above stored anything: the held function's version still reports the documented
    // default rather than the mode every refused write asked for, and it is still reachable at
    // the qualifier form these operations do serve.
    for (case, qualifier) in [
        ("the version a bare name addresses", None),
        ("the unpublished version spelled out", Some("$LATEST")),
    ] {
        let fetched = get_config(&router, held, qualifier).await;
        assert_eq!(
            (fetched.status, fetched.string("UpdateRuntimeOn")),
            (200, Some(DEFAULT_MODE.to_string())),
            "case {case:?}: the held configuration must still read as the default, got {} {}",
            fetched.status,
            body_of(&fetched)
        );
    }
}
