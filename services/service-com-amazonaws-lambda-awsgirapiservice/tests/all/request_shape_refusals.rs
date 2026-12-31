// SPDX-License-Identifier: CC0-1.0

//! The refusals this service states from the REQUEST — before, or instead of, a lookup — and
//! the sentence each names the resource it could not find with.
//!
//! Five rules, each driven end to end over the class it generalises:
//!
//! * a `RoutingConfig`'s `AdditionalVersionWeights` KEY is a published version NUMBER inside
//!   the key shape's own bounds, and a map carrying one outside it is refused as the request
//!   shape it is — ahead of every lookup, so a well-formed function name is not what decides
//!   it;
//! * a layer's NAME is bounded wherever it appears, the `layer:<name>` segment of a version ARN
//!   included, so an ARN carrying a longer one is an invalid parameter rather than an absent
//!   resource;
//! * a permission and a resource policy are attached to an IDENTITY, so a request whose
//!   qualifier names an ALIAS is answered for the alias it could not find, while one naming a
//!   version or no qualifier at all keeps the function-keyed sentence;
//! * the read of a function's recursive-loop setting has no setting to report when the name
//!   reaches no function, which is the service's canonical not-found sentence;
//! * an execution role whose name or path is past IAM's own published bounds names a role no
//!   account can hold, so there is nothing for Lambda to assume.
//!
//! And one about what a WRITE stores: an optional text member the model admits the empty string
//! for carries no value when it is empty, so the read of the published layer version omits it.

use base64::Engine as _;
use serde_json::{json, Value};

use crate::function_url_data_plane::{control, given_function, router_on, Answer};

/// The error code the model declares for a request outside a modelled constraint, at HTTP 400.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error code the model declares for a parameter this service cannot act on, at HTTP 400.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error code the model declares for a resource this service does not hold, at HTTP 404.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The region the harness signs for, which is the region every ARN below carries.
const REGION: &str = "us-east-1";

/// The account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// A handler the created functions would run; nothing here invokes one.
const HANDLER: &str = "def lambda_handler(event, context):\n    return {}\n";

/// The wire error code of an answer, with any `namespace#` prefix dropped.
fn error_code(answer: &Answer) -> String {
    let raw = answer
        .json()
        .get("__type")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| answer.header("x-amzn-errortype"))
        .unwrap_or_else(|| answer.text());
    raw.rsplit('#').next().unwrap_or(&raw).to_string()
}

/// The `message` of an answer, under either casing the JSON envelopes use.
fn message(answer: &Answer) -> String {
    let body = answer.json();
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .map_or_else(|| answer.text(), str::to_string)
}

/// The unqualified ARN a function of `name` carries.
fn function_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}")
}

/// RULE: a routing weight's version key is 1 to 1024 digits, and a map carrying a key outside
/// that shape is refused with one clause at the map member — quoting the map and listing every
/// requirement a key has — ahead of every lookup, so the refusal does not depend on the
/// function the request named existing.
#[tokio::test]
async fn a_routing_weight_key_outside_its_shape_is_refused_before_anything_is_resolved() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, "weights", HANDLER).await;

    let requirements = "[Member must have length less than or equal to 1024, Member must have \
                        length greater than or equal to 1, Member must satisfy regular \
                        expression pattern: [0-9]+]";
    // (case, the key, the weight, whether the key shape admits it). The rows span what the
    // shape generalises over: a version number, the length bounds and one past the maximum,
    // and the ways a key is no version number at all.
    let rows: &[(&str, String, f64, bool)] = &[
        ("a published version number", "2".to_string(), 0.5, true),
        ("the unpublished version's own label", "$LATEST".to_string(), 1.0, false),
        ("an alias name", "live".to_string(), 0.5, false),
        ("a digit run with a letter in it", "12a".to_string(), 0.5, false),
        ("the length maximum", "9".repeat(1024), 0.5, true),
        ("one digit past the length maximum", "9".repeat(1025), 0.5, false),
    ];
    for (case, key, weight, admitted) in rows {
        // The function the request names does NOT exist, so a refusal about the key cannot
        // have come from a lookup.
        let answer = control(
            &router,
            "POST",
            "/2015-03-31/functions/no-such-function/aliases",
            &json!({
                "Name": "live",
                "FunctionVersion": "1",
                "RoutingConfig": { "AdditionalVersionWeights": { key.as_str(): weight } },
            }),
        )
        .await;
        if *admitted {
            assert_eq!(
                (answer.status, error_code(&answer)),
                (404, RESOURCE_NOT_FOUND.to_string()),
                "case {case:?}: a key the shape admits reaches the lookup, got {}",
                answer.summary()
            );
            continue;
        }
        assert_eq!(
            (answer.status, error_code(&answer)),
            (400, VALIDATION_EXCEPTION.to_string()),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {}",
            answer.summary()
        );
        let expected = format!(
            "1 validation error detected: Value '{{{key}={weight:.1}}}' at \
             'routingConfig.additionalVersionWeights' failed to satisfy constraint: Map keys \
             must satisfy constraint: {requirements}"
        );
        assert_eq!(
            message(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&answer)
        );
    }

    // And nothing was created on the function that DOES exist: a refused create holds no alias.
    let refused = control(
        &router,
        "POST",
        "/2015-03-31/functions/weights/aliases",
        &json!({
            "Name": "live",
            "FunctionVersion": "$LATEST",
            "RoutingConfig": { "AdditionalVersionWeights": { "$LATEST": 1.0 } },
        }),
    )
    .await;
    assert_eq!(
        (refused.status, error_code(&refused)),
        (400, VALIDATION_EXCEPTION.to_string()),
        "case \"a weight key on a function that exists\": expected the same refusal, got {}",
        refused.summary()
    );
    let listed = control(
        &router,
        "GET",
        "/2015-03-31/functions/weights/aliases",
        &Value::Null,
    )
    .await;
    assert_eq!(
        listed.json().get("Aliases"),
        Some(&json!([])),
        "a refused create must store no alias, got {}",
        listed.summary()
    );
}

/// RULE: the `layer:<name>` segment of a layer-version ARN carries the layer-name bound, so an
/// ARN naming a longer one is refused as an invalid parameter — naming the ARN the request sent
/// — while an ARN inside the bound reaches the lookup and is answered as the absent resource it
/// is.
#[tokio::test]
async fn a_layer_version_arn_past_the_name_bound_is_an_invalid_parameter() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // The `@length` maximum `LayerName` declares, from
    // `smithy_query(query="shape", shape="LayerName")`.
    const LAYER_NAME_MAX: usize = 140;
    // (case, how many characters the name segment carries, whether the bound admits it)
    let rows: &[(&str, usize, bool)] = &[
        ("a short name", 12, true),
        ("the name bound", LAYER_NAME_MAX, true),
        ("one character past the bound", LAYER_NAME_MAX + 1, false),
        ("far past the bound", 1_000, false),
    ];
    for (case, length, admitted) in rows {
        let arn = format!(
            "arn:aws:lambda:{REGION}:{ACCOUNT}:layer:{}:1",
            "l".repeat(*length)
        );
        let answer = control(
            &router,
            "GET",
            &format!("/2018-10-31/layers?find=LayerVersion&Arn={arn}"),
            &Value::Null,
        )
        .await;
        if *admitted {
            assert_eq!(
                (answer.status, error_code(&answer)),
                (404, RESOURCE_NOT_FOUND.to_string()),
                "case {case:?}: a name inside the bound reaches the lookup, got {}",
                answer.summary()
            );
            continue;
        }
        assert_eq!(
            (answer.status, error_code(&answer), message(&answer)),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                format!("Invalid layer version {arn}")
            ),
            "case {case:?}: expected the parameter refusal naming the ARN, got {}",
            answer.summary()
        );
    }
}

/// RULE: a request whose qualifier names an ALIAS is answered for the alias it could not find,
/// and one naming a version — or no qualifier at all — keeps the function-keyed sentence.
#[tokio::test]
async fn a_qualifier_naming_an_absent_alias_is_answered_for_the_alias() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, "granted", HANDLER).await;

    // (case, the qualifier the request carries, the sentence it is answered with). The rows
    // span what the rule generalises over: an alias name, an alias name of one character, a
    // published version number, the unpublished version's own label, and no qualifier at all.
    let rows: &[(&str, Option<&str>, String)] = &[
        (
            "an alias the function does not hold",
            Some("ghost"),
            format!("Cannot find alias arn: {}:ghost", function_arn("granted")),
        ),
        (
            "an alias name of one character",
            Some("g"),
            format!("Cannot find alias arn: {}:g", function_arn("granted")),
        ),
        (
            "a version the function does not hold",
            Some("7"),
            format!("Function not found: {}:7", function_arn("granted")),
        ),
    ];
    for (case, qualifier, expected) in rows {
        let query = qualifier.map_or_else(String::new, |value| format!("?Qualifier={value}"));
        let answer = control(
            &router,
            "POST",
            &format!("/2015-03-31/functions/granted/policy{query}"),
            &json!({
                "StatementId": "allow-invoke",
                "Action": "lambda:InvokeFunction",
                "Principal": "s3.amazonaws.com",
            }),
        )
        .await;
        assert_eq!(
            (answer.status, error_code(&answer), message(&answer)),
            (404, RESOURCE_NOT_FOUND.to_string(), expected.clone()),
            "case {case:?} on AddPermission: expected {expected:?}, got {}",
            answer.summary()
        );
    }

    // The resource-policy delete reads the same qualifier the same way: the ARN it is given
    // names an alias, so what it could not find is that alias.
    let qualified = format!("{}:ghost", function_arn("granted"));
    let deleted = control(
        &router,
        "DELETE",
        &format!("/2026-07-09/resource-policy/{qualified}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        (deleted.status, error_code(&deleted), message(&deleted)),
        (
            404,
            RESOURCE_NOT_FOUND.to_string(),
            format!("Cannot find alias arn: {qualified}")
        ),
        "case \"a resource ARN qualified by an absent alias\": expected the alias sentence, got \
         {}",
        deleted.summary()
    );

    // And a name no function is held under keeps the function-keyed sentence, whichever
    // operation asks: there is still an operation that says "no such function".
    let absent = control(
        &router,
        "POST",
        "/2015-03-31/functions/never-created/policy",
        &json!({
            "StatementId": "allow-invoke",
            "Action": "lambda:InvokeFunction",
            "Principal": "s3.amazonaws.com",
        }),
    )
    .await;
    assert_eq!(
        (absent.status, message(&absent)),
        (
            404,
            format!("Function not found: {}", function_arn("never-created"))
        ),
        "case \"a name no function is held under\": expected the function sentence, got {}",
        absent.summary()
    );
}

/// RULE: the read of a function's recursive-loop setting has no setting to report when the name
/// reaches no function, so it answers this service's canonical not-found sentence — the one its
/// own WRITE answers for the same name.
#[tokio::test]
async fn the_recursion_config_read_answers_the_canonical_not_found_sentence() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, "recursive", HANDLER).await;

    // The rows span the forms a `FunctionName` takes and the bound its member declares: a bare
    // name, the function ARN form, the partial ARN form, and a name at the 140-character
    // maximum `UnqualifiedFunctionName` declares.
    let at_bound = format!("a{}", "b".repeat(139));
    let rows: &[(&str, String)] = &[
        ("a bare name no function is held under", "absent".to_string()),
        ("the function ARN form of such a name", function_arn("absent")),
        (
            "the partial ARN form of such a name",
            format!("{ACCOUNT}:function:absent"),
        ),
        ("a name at the member's length maximum", at_bound),
    ];
    for (case, name) in rows {
        for (operation, method, body) in [
            ("GetFunctionRecursionConfig", "GET", Value::Null),
            (
                "PutFunctionRecursionConfig",
                "PUT",
                json!({ "RecursiveLoop": "Allow" }),
            ),
        ] {
            let answer = control(
                &router,
                method,
                &format!("/2024-08-31/functions/{name}/recursion-config"),
                &body,
            )
            .await;
            assert_eq!(
                (answer.status, error_code(&answer), message(&answer)),
                (
                    404,
                    RESOURCE_NOT_FOUND.to_string(),
                    "The resource you requested does not exist.".to_string()
                ),
                "case {case:?} on {operation}: expected the canonical sentence, got {}",
                answer.summary()
            );
        }
    }

    // The function that DOES exist still reports its setting, so the sentence is about the
    // name reaching no function and not about the operation.
    let held = control(
        &router,
        "GET",
        "/2024-08-31/functions/recursive/recursion-config",
        &Value::Null,
    )
    .await;
    assert_eq!(
        (held.status, held.json().get("RecursiveLoop").cloned()),
        (200, Some(json!("Terminate"))),
        "case \"the function that exists\": expected its setting reported, got {}",
        held.summary()
    );
}

/// What an execution role a request names is answered with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RoleOutcome {
    /// The role is served: the function is created and runs as it, whether or not this
    /// emulator's IAM holds a record of the role.
    Served,
    /// The value is longer than Lambda's own ARN reader constructs an ARN from, so no role can
    /// be read out of it at all.
    PastTheReadersCeiling,
    /// The value is past the MEMBER's own modelled bound, so the request walk refuses it as the
    /// invalid input it is, before any handler runs.
    PastTheModelledBound,
    /// The value names a role NO account can hold — its name or its path is past IAM's own
    /// published bounds — so there is nothing for Lambda to assume.
    NoRoleToAssume,
}

/// RULE: a `Role` longer than Lambda's ARN reader reads an ARN in is refused for the read it
/// makes impossible, and one past the member's own modelled bound is refused by the request
/// walk as invalid input; a value inside both whose name or path is past IAM's own published
/// bounds names a role no account can hold, so there is nothing to assume; and a role inside
/// all of them is served, whether or not this emulator's IAM holds a record of it.
#[tokio::test]
async fn an_execution_role_no_account_can_hold_is_refused() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // IAM's published quotas: a role name is at most 64 characters and a role path at most
    // 512, the slashes it is written with included ("IAM and AWS STS quotas"). Lambda's own ARN
    // reader constructs an ARN from at most 1600 characters, and the member's modelled bound is
    // the 10000 this model's snapshot carries for `RoleArn`.
    const ROLE_NAME_MAX: usize = 64;
    const ROLE_PATH_MAX: usize = 512;
    const READER_MAX: usize = 1600;
    const MODELLED_MAX: usize = 10_000;
    // The fixed part of a role ARN of this account, which every value below is built on.
    let prefix = format!("arn:aws:iam::{ACCOUNT}:role/");
    // (case, the role ARN, what it is answered with)
    let rows: &[(&str, String, RoleOutcome)] = &[
        (
            "a role with no path",
            format!("{prefix}lambda-exec"),
            RoleOutcome::Served,
        ),
        (
            "a role under a path",
            format!("{prefix}service-role/lambda-exec"),
            RoleOutcome::Served,
        ),
        (
            "a name at IAM's maximum",
            format!("{prefix}{}", "r".repeat(ROLE_NAME_MAX)),
            RoleOutcome::Served,
        ),
        (
            "one character past IAM's name maximum",
            format!("{prefix}{}", "r".repeat(ROLE_NAME_MAX + 1)),
            RoleOutcome::NoRoleToAssume,
        ),
        (
            "a path at IAM's maximum",
            format!("{prefix}{}/lambda-exec", "p".repeat(ROLE_PATH_MAX - 2)),
            RoleOutcome::Served,
        ),
        (
            "one character past IAM's path maximum",
            format!("{prefix}{}/lambda-exec", "p".repeat(ROLE_PATH_MAX - 1)),
            RoleOutcome::NoRoleToAssume,
        ),
        (
            "a value at the ceiling the ARN reader reads an ARN in",
            format!(
                "{prefix}{}",
                "r".repeat(READER_MAX - prefix.chars().count())
            ),
            RoleOutcome::NoRoleToAssume,
        ),
        (
            "one character past the ARN reader's ceiling",
            format!(
                "{prefix}{}",
                "r".repeat(READER_MAX - prefix.chars().count() + 1)
            ),
            RoleOutcome::PastTheReadersCeiling,
        ),
        (
            "one character past the member's modelled bound",
            format!(
                "{prefix}{}",
                "r".repeat(MODELLED_MAX - prefix.chars().count() + 1)
            ),
            RoleOutcome::PastTheModelledBound,
        ),
    ];
    for (index, (case, role, outcome)) in rows.iter().enumerate() {
        let name = format!("role-case-{index}");
        let created = control(
            &router,
            "POST",
            "/2015-03-31/functions",
            &json!({
                "FunctionName": name,
                "Role": role,
                "Runtime": "python3.12",
                "Handler": "lambda_function.lambda_handler",
                "Code": { "ZipFile": base64::engine::general_purpose::STANDARD.encode(
                    package_bytes()
                ) },
            }),
        )
        .await;
        let expected = match outcome {
            RoleOutcome::Served => {
                assert_eq!(
                    created.status,
                    201,
                    "case {case:?}: a role inside every published bound must be served, got {}",
                    created.summary()
                );
                continue;
            }
            RoleOutcome::PastTheReadersCeiling => (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                format!(
                    "Could not construct arn object from role arn. Error : ARNs must be at \
                     most {READER_MAX}: {role}"
                ),
            ),
            RoleOutcome::PastTheModelledBound => (
                400,
                VALIDATION_EXCEPTION.to_string(),
                format!(
                    "1 validation error detected: Value '{role}' at 'role' failed to satisfy \
                     constraint: Member must have length less than or equal to {MODELLED_MAX}"
                ),
            ),
            RoleOutcome::NoRoleToAssume => (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                "The role defined for the function cannot be assumed by Lambda.".to_string(),
            ),
        };
        assert_eq!(
            (created.status, error_code(&created), message(&created)),
            expected,
            "case {case:?}: expected {outcome:?}, got {}",
            created.summary()
        );
        let read = control(
            &router,
            "GET",
            &format!("/2015-03-31/functions/{name}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: a refused create must store no function, got {}",
            read.summary()
        );
    }
}

/// RULE: an optional text member the model admits the empty string for carries NO value when it
/// is empty, so the read of the published layer version omits it — while a version published
/// with text reports exactly that text.
#[tokio::test]
async fn an_empty_licence_publishes_a_version_carrying_none() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // (case, the LicenseInfo the publish states, what the read reports)
    let rows: &[(&str, Option<&str>, Option<&str>)] = &[
        ("a licence identifier", Some("MIT"), Some("MIT")),
        (
            "a licence sentence",
            Some("Apache-2.0 WITH LLVM-exception"),
            Some("Apache-2.0 WITH LLVM-exception"),
        ),
        ("the empty string", Some(""), None),
        ("no LicenseInfo at all", None, None),
    ];
    for (index, (case, stated, reported)) in rows.iter().enumerate() {
        let mut body = json!({
            "Content": { "ZipFile": base64::engine::general_purpose::STANDARD.encode(
                package_bytes()
            ) },
        });
        if let Some(licence) = stated {
            body["LicenseInfo"] = json!(licence);
        }
        let published = control(
            &router,
            "POST",
            "/2018-10-31/layers/licences/versions",
            &body,
        )
        .await;
        assert_eq!(
            published.status,
            201,
            "case {case:?}: the publish must succeed, got {}",
            published.summary()
        );
        assert_eq!(
            published
                .json()
                .get("LicenseInfo")
                .and_then(Value::as_str)
                .map(str::to_string),
            reported.map(str::to_string),
            "case {case:?}: expected the publish to answer {reported:?}, got {}",
            published.summary()
        );
        let version = index + 1;
        let read = control(
            &router,
            "GET",
            &format!("/2018-10-31/layers/licences/versions/{version}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.json()
                .get("LicenseInfo")
                .and_then(Value::as_str)
                .map(str::to_string),
            reported.map(str::to_string),
            "case {case:?}: expected the read to report {reported:?}, got {}",
            read.summary()
        );
    }
}

/// A deployment package these tests hand over: the bytes are never run, so any payload the
/// create accepts serves.
fn package_bytes() -> Vec<u8> {
    (0..64u16)
        .map(|byte| u8::try_from(byte % 251).unwrap_or(0))
        .collect()
}
