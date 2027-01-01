// SPDX-License-Identifier: CC0-1.0

//! The ORDER the criteria of an alias's routing configuration are read in, and the envelope
//! each refusal goes out in.
//!
//! RULE: two of the criteria a `RoutingConfig` is judged by are about the configuration the
//! alias ENDS UP with and nothing else — an alias that invokes the unpublished version splits
//! its invocations with no second version at all, and the weights name at most one second
//! version — so neither needs a version resolved against the function. Both are therefore read
//! BEFORE the second versions the weights name are looked up, and the unpublished-version
//! restriction is read before the count: a request that breaks both is refused for the version
//! the alias invokes, not for the length of its weight list, and a request that breaks one of
//! them is told so rather than told that a second version it named cannot be found. Once both
//! pass, the versions the weights name are resolved and a version the function never published
//! is the modelled 404.
//!
//! RULE: of the refusals these two writes answer, the unpublished-version one carries its
//! message ALONE, while the count refusal and the not-found of a second version name the class
//! of their fault in `Type` like every other failure of this service.
//!
//! Both rules belong to the CONFIGURATION rather than to one operation, so every row is driven
//! through both writes that take one — `CreateAlias`, and `UpdateAlias` both stating the
//! version the alias invokes and leaving the stored one in place — and each refusal is followed
//! by a read, so a refusal that nevertheless wrote something fails here.
//!
//! The rows differ along what the rules generalise over: WHICH criteria the configuration
//! breaks (each alone, and both at once), how many second versions the weights name (one, two
//! and three), whether those versions are ones the function published, which version the alias
//! invokes (the unpublished one and a published one) and where that version comes from (the
//! request, and the stored alias for a request that states none).

use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::alias_update::{
    create_alias, create_function, get_alias, router_on, update_alias, Answer, ACCOUNT, LATEST,
    REGION,
};

/// The modelled 400 a parameter value this service cannot satisfy is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The modelled 404 a version the function never published is refused with.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The member an error body of this service names the class of its fault in.
const FAULT_CLASS: &str = "Type";

/// The class a refusal of the caller's request names, where it names one.
const USER_FAULT: &str = "User";

/// The sentence a routing configuration on an alias that invokes the UNPUBLISHED version is
/// refused with: fixed text, spelled out here rather than read off the crate under test, so a
/// change to its constant fails this suite.
const ON_LATEST: &str = "$LATEST is not supported for an alias pointing to more than 1 version";

/// The sentence a routing configuration naming more than one second version is refused with:
/// fixed text as well, naming the member and the ceiling.
const TOO_MANY: &str = "Number of items in AdditionalVersionWeights cannot be greater than 1";

/// How many versions the function under test publishes, so the rows can name published
/// versions and versions past the newest one.
const PUBLISHED_VERSIONS: usize = 3;

/// Version numbers this function never published: past the newest one, far past it, and one no
/// publish mints. Each is inside `AdditionalVersionWeights`' own key shape
/// (`^[0-9]+$`, from `smithy_query(query="shape", shape="AdditionalVersionWeights")`), so it
/// reaches the handler rather than the boundary walk.
const UNPUBLISHED: [&str; 3] = ["9", "47", "0"];

/// What the refusal of one row must be: the status, the error code, the sentence, and whether
/// the body names the class of its fault.
struct Refusal {
    status: u16,
    code: &'static str,
    message: String,
    names_the_class: bool,
}

/// One row: the configuration the alias is asked to route by, and the answer it earns.
struct Row {
    /// What the row is, named in every assertion it makes.
    case: &'static str,
    /// `FunctionVersion`, the version the alias is asked to invoke.
    function_version: &'static str,
    /// `RoutingConfig.AdditionalVersionWeights`, as the request states it.
    weights: Value,
    /// The refusal it earns, or `None` for a configuration an alias can route by.
    refusal: Option<Refusal>,
}

/// The refusal of a routing configuration an alias that invokes the unpublished version
/// cannot route by: its message ALONE.
fn on_latest() -> Option<Refusal> {
    Some(Refusal {
        status: 400,
        code: INVALID_PARAMETER_VALUE,
        message: ON_LATEST.to_string(),
        names_the_class: false,
    })
}

/// The refusal of a routing configuration naming more than one second version, which names the
/// class of its fault.
fn too_many() -> Option<Refusal> {
    Some(Refusal {
        status: 400,
        code: INVALID_PARAMETER_VALUE,
        message: TOO_MANY.to_string(),
        names_the_class: true,
    })
}

/// The refusal a second version the function never published earns once both criteria above
/// pass: the fixed `Function not found: ` followed by the function's own ARN qualified by
/// exactly the version the request named.
fn not_found(function: &str, version: &str) -> Option<Refusal> {
    Some(Refusal {
        status: 404,
        code: RESOURCE_NOT_FOUND,
        message: format!(
            "Function not found: arn:aws:lambda:{REGION}:{ACCOUNT}:function:{function}:{version}"
        ),
        names_the_class: true,
    })
}

/// Every row of the table, for the function `function`.
fn rows(function: &str) -> Vec<Row> {
    vec![
        Row {
            case: "the unpublished version with one published second version",
            function_version: LATEST,
            weights: json!({ "1": 0.5 }),
            refusal: on_latest(),
        },
        Row {
            // Resolving the second version first would answer a not-found for a version
            // instead of the restriction the request actually broke.
            case: "the unpublished version with a second version that was never published",
            function_version: LATEST,
            weights: json!({ UNPUBLISHED[0]: 0.5 }),
            refusal: on_latest(),
        },
        Row {
            // Both criteria broken: the restriction is the one reported.
            case: "the unpublished version with two second versions",
            function_version: LATEST,
            weights: json!({ "1": 0.3, "2": 0.2 }),
            refusal: on_latest(),
        },
        Row {
            case: "the unpublished version with two second versions it never published",
            function_version: LATEST,
            weights: json!({ UNPUBLISHED[0]: 0.3, UNPUBLISHED[1]: 0.2 }),
            refusal: on_latest(),
        },
        Row {
            case: "the unpublished version with three second versions",
            function_version: LATEST,
            weights: json!({ "1": 0.2, "2": 0.2, UNPUBLISHED[2]: 0.1 }),
            refusal: on_latest(),
        },
        Row {
            case: "a published version with two published second versions",
            function_version: "1",
            weights: json!({ "2": 0.3, "3": 0.2 }),
            refusal: too_many(),
        },
        Row {
            // The count is read before the versions it counts are looked up.
            case: "a published version with two second versions it never published",
            function_version: "1",
            weights: json!({ UNPUBLISHED[0]: 0.3, UNPUBLISHED[1]: 0.2 }),
            refusal: too_many(),
        },
        Row {
            case: "a published version with three second versions, one of them unpublished",
            function_version: "2",
            weights: json!({ "1": 0.2, "3": 0.2, UNPUBLISHED[0]: 0.1 }),
            refusal: too_many(),
        },
        Row {
            // Both criteria pass, so the second version IS resolved and is the modelled 404.
            case: "a published version with one second version it never published",
            function_version: "1",
            weights: json!({ UNPUBLISHED[0]: 0.5 }),
            refusal: not_found(function, UNPUBLISHED[0]),
        },
        Row {
            case: "a published version with one second version it published",
            function_version: "1",
            weights: json!({ "2": 0.5 }),
            refusal: None,
        },
    ]
}

/// Assert `answer` is exactly the refusal `expected`, class member and all.
fn assert_refused(case: &str, answer: &Answer, expected: &Refusal) {
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (expected.status, expected.code),
        "case {case:?}: expected {} {}, got {} {}",
        expected.status,
        expected.code,
        answer.status,
        answer.text()
    );
    assert_eq!(
        answer.message(),
        expected.message,
        "case {case:?}: expected the message {:?}, got {}",
        expected.message,
        answer.text()
    );
    let named = answer.json().get(FAULT_CLASS).cloned();
    if expected.names_the_class {
        assert_eq!(
            named.as_ref().and_then(Value::as_str),
            Some(USER_FAULT),
            "case {case:?}: expected the class {USER_FAULT} in {FAULT_CLASS}, got {}",
            answer.text()
        );
    } else {
        assert!(
            named.is_none(),
            "case {case:?}: expected no {FAULT_CLASS} member at all, got {}",
            answer.text()
        );
    }
}

/// The request body of one alias write: the members `extra` adds, plus the routing
/// configuration the row states.
fn with_routing(extra: Value, weights: &Value) -> Value {
    let mut members: Map<String, Value> = extra.as_object().cloned().unwrap_or_default();
    members.insert(
        "RoutingConfig".to_string(),
        json!({ "AdditionalVersionWeights": weights }),
    );
    Value::Object(members)
}

/// The `(FunctionVersion, RoutingConfig)` an alias of `function` reports.
async fn held(
    function: &str,
    name: &str,
    router: &smithy_server_runtime::MultiServiceRouter,
) -> (Option<String>, Option<Value>) {
    let read = get_alias(router, function, name).await;
    assert_eq!(
        read.status,
        200,
        "reading {name:?} back must succeed, got {} {}",
        read.status,
        read.text()
    );
    (
        read.string("FunctionVersion"),
        read.json().get("RoutingConfig").cloned(),
    )
}

#[tokio::test]
async fn the_configurations_own_criteria_are_read_before_the_versions_it_names() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "routing-rule-order";
    create_function(&router, &engine, function, PUBLISHED_VERSIONS).await;

    // The alias every UPDATE row rewrites: it invokes a published version and routes nothing,
    // so a refused update is visible as that configuration still standing.
    let standing = create_alias(
        &router,
        function,
        &json!({ "Name": "standing", "FunctionVersion": "1" }),
    )
    .await;
    assert_eq!(
        standing.status,
        201,
        "setup: CreateAlias must succeed, got {} {}",
        standing.status,
        standing.text()
    );

    for (index, row) in rows(function).iter().enumerate() {
        let case = row.case;
        let created_name = format!("created-{index}");

        let created = create_alias(
            &router,
            function,
            &with_routing(
                json!({ "Name": created_name, "FunctionVersion": row.function_version }),
                &row.weights,
            ),
        )
        .await;
        let updated = update_alias(
            &router,
            function,
            "standing",
            &with_routing(json!({ "FunctionVersion": row.function_version }), &row.weights),
        )
        .await;

        match &row.refusal {
            Some(expected) => {
                assert_refused(&format!("CreateAlias with {case}"), &created, expected);
                assert_refused(&format!("UpdateAlias with {case}"), &updated, expected);
                // The refused create stored no alias at all...
                let absent = get_alias(&router, function, &created_name).await;
                assert_eq!(
                    absent.status,
                    404,
                    "case {case:?}: a refused create must store no alias, got {} {}",
                    absent.status,
                    absent.text()
                );
                // ... and the refused update left the standing one as it was.
                let (version, routing) = held(function, "standing", &router).await;
                assert_eq!(
                    (version, routing),
                    (Some("1".to_string()), None),
                    "case {case:?}: a refused update must leave the alias routing nothing"
                );
            }
            None => {
                assert_eq!(
                    (created.status, updated.status),
                    (201, 200),
                    "case {case:?}: expected both writes to be served, got {} {} / {} {}",
                    created.status,
                    created.text(),
                    updated.status,
                    updated.text()
                );
                // The served update is readable back, so the refusals above are not passing
                // against a handler that refuses everything.
                let (version, routing) = held(function, "standing", &router).await;
                assert_eq!(
                    (version, routing),
                    (
                        Some(row.function_version.to_string()),
                        Some(json!({ "AdditionalVersionWeights": row.weights }))
                    ),
                    "case {case:?}: the served update must be readable back"
                );
                // Put the standing alias back where the refusal rows expect it.
                let reset = update_alias(
                    &router,
                    function,
                    "standing",
                    &json!({
                        "FunctionVersion": "1",
                        "RoutingConfig": { "AdditionalVersionWeights": {} },
                    }),
                )
                .await;
                assert_eq!(
                    reset.status,
                    200,
                    "case {case:?}: resetting the standing alias must succeed, got {} {}",
                    reset.status,
                    reset.text()
                );
            }
        }
    }
}

/// The criteria are about the configuration the alias ENDS UP with, so an update that states
/// only the weights is judged against the version the alias ALREADY invokes — the unpublished
/// one included.
#[tokio::test]
async fn an_update_that_states_only_the_weights_is_judged_against_the_version_held() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "routing-rule-held-version";
    create_function(&router, &engine, function, PUBLISHED_VERSIONS).await;

    // Two aliases routing nothing: one on the unpublished version, one on a published version.
    for (name, version) in [("on-latest", LATEST), ("on-published", "1")] {
        let created = create_alias(
            &router,
            function,
            &json!({ "Name": name, "FunctionVersion": version }),
        )
        .await;
        assert_eq!(
            created.status,
            201,
            "setup {name:?}: CreateAlias must succeed, got {} {}",
            created.status,
            created.text()
        );
    }

    // (case, the alias, the weights the update states, the refusal it earns)
    let cases: Vec<(&str, &str, Value, Option<Refusal>)> = vec![
        (
            "one second version on an alias that invokes the unpublished version",
            "on-latest",
            json!({ "1": 0.5 }),
            on_latest(),
        ),
        (
            "two second versions on that same alias",
            "on-latest",
            json!({ "1": 0.3, "2": 0.2 }),
            on_latest(),
        ),
        (
            "two second versions on an alias that invokes a published version",
            "on-published",
            json!({ "2": 0.3, "3": 0.2 }),
            too_many(),
        ),
        (
            "a second version the function never published, on that same alias",
            "on-published",
            json!({ UNPUBLISHED[1]: 0.5 }),
            not_found(function, UNPUBLISHED[1]),
        ),
        (
            "one second version the function published, on that same alias",
            "on-published",
            json!({ "2": 0.5 }),
            None,
        ),
    ];

    for (case, alias, weights, refusal) in cases {
        let answer = update_alias(
            &router,
            function,
            alias,
            &json!({ "RoutingConfig": { "AdditionalVersionWeights": weights } }),
        )
        .await;
        match &refusal {
            Some(expected) => {
                assert_refused(case, &answer, expected);
                let (version, routing) = held(function, alias, &router).await;
                assert_eq!(
                    routing, None,
                    "case {case:?}: a refused update must leave the alias routing nothing, it \
                     invokes {version:?}"
                );
            }
            None => {
                assert_eq!(
                    answer.status,
                    200,
                    "case {case:?}: expected 200, got {} {}",
                    answer.status,
                    answer.text()
                );
                let (_, routing) = held(function, alias, &router).await;
                assert_eq!(
                    routing,
                    Some(json!({ "AdditionalVersionWeights": weights })),
                    "case {case:?}: the served update must be readable back"
                );
            }
        }
    }
}
