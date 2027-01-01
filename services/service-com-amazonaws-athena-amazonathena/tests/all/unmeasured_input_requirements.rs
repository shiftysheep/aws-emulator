// SPDX-License-Identifier: CC0-1.0

//! The input requirements no walk AHEAD of a handler measures, and the two error classes a
//! request is refused in before any handler of this service runs — driven over the same router
//! the emulator boots.
//!
//! THE RULES UNDER TEST:
//!
//! * a listing whose `MaxResults` shape admits a page of NO results refuses such a request
//!   with this service's own page-size sentence, naming the member and the minimum that
//!   member's shape declares — while a listing bounded by a shape whose minimum is a result or
//!   more keeps AWS's validation wording, naming that shape's own number;
//! * a MAP's key is held to the constraints its key shape declares, wherever this service takes
//!   a map: a key outside them is refused at the MAP member, carrying the key shape's whole
//!   requirement set and quoting neither the key nor the map;
//! * the connection-grant read holds its `SessionId` to the ceiling that read's own validation
//!   enforces, before the id is resolved against anything the account holds — so an id past it
//!   is the length constraint it broke rather than the authorization refusal a shorter unknown
//!   id keeps;
//! * a value the modelled member it is bound to cannot be READ from never becomes an input at
//!   all, so it is refused in the WIRE PROTOCOL's own class (`SerializationException`) naming
//!   the class of value sent and the type it could not become — not in the constraint class a
//!   value that WAS read and then broke a rule is refused in.
//!
//! The rows differ along what each rule generalises over: which operation and which member
//! carried the value, which side of a bound it falls on, which JSON class it was sent as, and —
//! for the two wire forms this service answers — which form the request named.
//!
//! Nothing here waits on the wall clock: every assertion is about what one call answers.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    ERROR_CODE_INVALID_INPUT, ERROR_CODE_INVALID_REQUEST, ERROR_CODE_UNAUTHORIZED,
    SESSION_NOT_FOUND,
};

use crate::harness::{assert_refusal, call, error_code, message, router, rpc};

/// One map holding `key`, as a request writes a `ParametersMap`: the value is immaterial to
/// every rule below, which is about the KEY.
fn one_entry(key: &str) -> Value {
    let mut map = serde_json::Map::new();
    map.insert(key.to_string(), json!("a value"));
    Value::Object(map)
}

/// The `@range` minimum of `MaxNamedQueriesCount` and `MaxQueryExecutionsCount`
/// (`smithy_query(query="shape",shape="MaxNamedQueriesCount")`, range 0..50), the two shapes of
/// this model whose page size admits a page of no results. Written out here rather than read
/// off the implementation, so a sentence naming another number fails the row.
const ZERO_ADMITTING_PAGE_MINIMUM: i64 = 0;

/// The ceiling the connection-grant read's own validation holds a `SessionId` to, which is
/// narrower than the modelled `@length` maximum of 256
/// (`smithy_query(query="shape",shape="SessionId")`).
const MAX_GRANTED_SESSION_ID: usize = 64;

/// The `@length` bounds of `KeyString`, the key shape of every `ParametersMap` of this model
/// (`smithy_query(query="shape",shape="KeyString")`, length 1..255 and the expression below).
const MAX_MAP_KEY: usize = 255;

/// AWS's validation envelope over one clause about `member` and the numeric `requirement` it
/// broke.
fn value_clause(member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must have value {requirement}"
    )
}

/// The clause a map at `member` holding a key outside its key shape's constraints is refused
/// with: the whole requirement set a key has to satisfy, with the expression as this service
/// publishes it (its whole-value anchors dropped), and the MAP that member held where a
/// response document can carry its rendering.
fn map_key_clause(member: &str, quoted: Option<&str>) -> String {
    let value = match quoted {
        Some(map) => format!("Value '{map}' at"),
        None => "Value at".to_string(),
    };
    format!(
        "1 validation error detected: {value} '{member}' failed to satisfy constraint: Map \
         keys must satisfy constraint: [Member must have length less than or equal to 255, \
         Member must have length greater than or equal to 1, Member must satisfy regular \
         expression pattern: \
         [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*]"
    )
}

/// RULE: a page of no results at all is refused with this service's own page-size sentence,
/// naming the minimum the addressed member's shape declares; a listing whose shape admits no
/// such page keeps AWS's validation wording.
#[tokio::test]
async fn a_page_of_no_results_is_refused_with_the_services_own_sentence() {
    let router = router();

    /// The sentence a page size below the smallest page a listing returns is refused with.
    fn below_the_minimum(minimum: i64) -> String {
        format!("MaxResults is less than minimum allowed length {minimum}")
    }

    // (case, the operation, the request, the sentence it must be refused with)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a page of no saved queries",
            "ListNamedQueries",
            json!({ "MaxResults": 0 }),
            below_the_minimum(ZERO_ADMITTING_PAGE_MINIMUM),
        ),
        (
            "a page of no query executions, bounded by another shape with the same minimum",
            "ListQueryExecutions",
            json!({ "MaxResults": 0 }),
            below_the_minimum(ZERO_ADMITTING_PAGE_MINIMUM),
        ),
        (
            // Below the minimum its shape declares, so the boundary refuses it before any
            // handler runs: that is a numeric bound and nothing else.
            "a page size below the minimum the shape declares",
            "ListNamedQueries",
            json!({ "MaxResults": -1 }),
            value_clause("maxResults", "greater than or equal to 0"),
        ),
        (
            // A listing whose shape admits no page of no results: the same request is a
            // broken numeric bound there, named with that shape's own number.
            "a page of no workgroups",
            "ListWorkGroups",
            json!({ "MaxResults": 0 }),
            value_clause("maxResults", "greater than or equal to 1"),
        ),
        (
            "a page of no data catalogs, whose shape starts at two",
            "ListDataCatalogs",
            json!({ "MaxResults": 0 }),
            value_clause("maxResults", "greater than or equal to 2"),
        ),
    ];

    for (case, operation, body, expected) in &rows {
        let (status, refused) = call(&router, operation, body).await;
        assert_refusal(case, status, &refused, ERROR_CODE_INVALID_INPUT, expected);
    }

    // Every page size that asks for at least one result is answered, and so is a request
    // naming no page size at all.
    for (case, body) in [
        ("the smallest page a listing returns", json!({ "MaxResults": 1 })),
        ("a page of several results", json!({ "MaxResults": 7 })),
        ("the largest page the model admits", json!({ "MaxResults": 50 })),
        ("a request naming no page size", json!({})),
    ] {
        for operation in ["ListNamedQueries", "ListQueryExecutions"] {
            let (status, answered) = call(&router, operation, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?} on {operation}: expected the listing to answer, got {status} \
                 with {answered:?}"
            );
        }
    }
}

/// RULE: a map key outside the constraints its key shape declares is refused at the map member,
/// wherever this service takes a map; every key the shape admits is accepted.
#[tokio::test]
async fn a_map_key_outside_its_key_shape_is_refused_at_the_map_member() {
    let router = router();

    /// A request carrying `map` as the additional configs of an engine configuration.
    fn with_configs(map: Value) -> Value {
        json!({ "AdditionalConfigs": map })
    }

    let over_long = "k".repeat(MAX_MAP_KEY + 1);
    // The keys no key shape of this model admits: past the length maximum, below its minimum,
    // and outside the character class the expression writes — one a response document carries
    // and one it does not, which is what decides whether the clause quotes the map.
    let outside: Vec<(&str, String)> = vec![
        ("one character past the maximum", over_long.clone()),
        ("far past the maximum", "k".repeat(4_096)),
        ("a key of no characters at all", String::new()),
        (
            "a key holding the newline the class excludes",
            "note\nkey".to_string(),
        ),
        (
            "a key holding a control character the class excludes",
            "note\u{1}key".to_string(),
        ),
    ];

    /// What a clause quotes of the map one key sat in: its rendering, and nothing where a
    /// response document cannot carry it (a control character other than the tab, the newline
    /// and the carriage return).
    fn quoted(key: &str) -> Option<String> {
        let rendered = format!("{{{key}=a value}}");
        (!rendered
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\t' | '\n' | '\r')))
        .then_some(rendered)
    }

    // (case, the operation, the request the key is written into, the member a clause names)
    for (outside_case, key) in &outside {
        let rows: Vec<(&str, &str, Value, &str)> = vec![
            (
                "a query submission's additional configs",
                "StartQueryExecution",
                json!({
                    "QueryString": "SELECT 1",
                    "EngineConfiguration": with_configs(one_entry(key)),
                }),
                "engineConfiguration.additionalConfigs",
            ),
            (
                "a query submission's Spark properties",
                "StartQueryExecution",
                json!({
                    "QueryString": "SELECT 1",
                    "EngineConfiguration": { "SparkProperties": one_entry(key) },
                }),
                "engineConfiguration.sparkProperties",
            ),
            (
                "the properties of a query submission's second classification",
                "StartQueryExecution",
                json!({
                    "QueryString": "SELECT 1",
                    "EngineConfiguration": {
                        "Classifications": [
                            { "Name": "athena-query-engine-properties", "Properties": {} },
                            {
                                "Name": "athena-query-engine-properties",
                                "Properties": one_entry(key),
                            },
                        ],
                    },
                }),
                "engineConfiguration.classifications.2.member.properties",
            ),
            (
                "a session start's additional configs",
                "StartSession",
                json!({
                    "WorkGroup": "primary",
                    "EngineConfiguration": with_configs(one_entry(key)),
                }),
                "engineConfiguration.additionalConfigs",
            ),
            (
                "a data catalog create's parameters",
                "CreateDataCatalog",
                json!({
                    "Name": "a-catalog",
                    "Type": "LAMBDA",
                    "Parameters": one_entry(key),
                }),
                "parameters",
            ),
            (
                "a data catalog update's parameters",
                "UpdateDataCatalog",
                json!({
                    "Name": "a-catalog",
                    "Type": "LAMBDA",
                    "Parameters": one_entry(key),
                }),
                "parameters",
            ),
            (
                "a workgroup create's engine configuration",
                "CreateWorkGroup",
                json!({
                    "Name": "a-work-group",
                    "Configuration": {
                        "EngineConfiguration": with_configs(one_entry(key)),
                    },
                }),
                "configuration.engineConfiguration.additionalConfigs",
            ),
            (
                "a workgroup update's engine configuration",
                "UpdateWorkGroup",
                json!({
                    "WorkGroup": "primary",
                    "ConfigurationUpdates": {
                        "EngineConfiguration": with_configs(one_entry(key)),
                    },
                }),
                "configurationUpdates.engineConfiguration.additionalConfigs",
            ),
        ];
        for (where_case, operation, body, member) in &rows {
            let case = format!("{where_case} with {outside_case}");
            let (status, refused) = call(&router, operation, body).await;
            assert_refusal(
                &case,
                status,
                &refused,
                ERROR_CODE_INVALID_INPUT,
                &map_key_clause(member, quoted(key).as_deref()),
            );
        }
    }

    // A key the shape ADMITS is not refused at the map member at all: the request goes on to
    // be judged on everything else it carries. The rows span the longest key the shape admits,
    // the shortest, the tab the class names and a character outside ASCII it admits.
    for (case, key) in [
        ("the longest key the shape admits", "k".repeat(MAX_MAP_KEY)),
        ("the shortest key the shape admits", "k".to_string()),
        ("a key holding the tab the class names", "a\tb".to_string()),
        ("a key outside ASCII the class admits", "clé".to_string()),
    ] {
        let (_, answered) = call(
            &router,
            "StartQueryExecution",
            &json!({
                "QueryString": "SELECT 1",
                "EngineConfiguration": with_configs(one_entry(&key)),
            }),
        )
        .await;
        assert!(
            !message(&answered).contains("Map keys"),
            "case {case:?}: the key must be admitted rather than refused, got {answered:?}"
        );
    }
}

/// RULE: the connection-grant read holds its `SessionId` to the ceiling its own validation
/// enforces, and states a breach as that length constraint — quoting the value — rather than as
/// the authorization refusal an id that ceiling admits keeps.
#[tokio::test]
async fn an_over_long_session_id_is_refused_as_the_length_constraint_it_broke() {
    let router = router();

    /// The clause an id of `session_id` is refused with: AWS's validation envelope, quoting the
    /// value, naming the member and the ceiling it broke.
    fn expected_clause(session_id: &str) -> String {
        format!(
            "1 validation error detected: Value '{session_id}' at 'sessionId' failed to \
             satisfy constraint: Member must have length less than or equal to \
             {MAX_GRANTED_SESSION_ID}"
        )
    }

    // The rows differ along how far past the ceiling the id is and what it is made of, so the
    // clause cannot be carrying one recorded id.
    let past: Vec<(&str, String)> = vec![
        (
            "one character past the ceiling",
            "s".repeat(MAX_GRANTED_SESSION_ID + 1),
        ),
        (
            "far past the ceiling",
            "0123456789-_".repeat(32)[..200].to_string(),
        ),
        (
            "the longest id the model admits",
            "s".repeat(256),
        ),
    ];
    for (case, session_id) in &past {
        let (status, refused) = call(
            &router,
            "GetSessionEndpoint",
            &json!({ "SessionId": session_id }),
        )
        .await;
        assert_refusal(
            case,
            status,
            &refused,
            ERROR_CODE_INVALID_REQUEST,
            &expected_clause(session_id),
        );
    }

    // An id the ceiling ADMITS is judged on the SESSION it names instead, which this account
    // holds none of — the reference class, and a different sentence.
    for (case, session_id) in [
        ("an id at the ceiling", "s".repeat(MAX_GRANTED_SESSION_ID)),
        ("a single character", "s".to_string()),
        (
            "a UUID nothing minted",
            "00000000-0000-4000-8000-000000000000".to_string(),
        ),
    ] {
        let (status, refused) = call(
            &router,
            "GetSessionEndpoint",
            &json!({ "SessionId": session_id }),
        )
        .await;
        assert_refusal(
            case,
            status,
            &refused,
            ERROR_CODE_UNAUTHORIZED,
            SESSION_NOT_FOUND,
        );
    }

    // The ceiling belongs to THAT read's own validation: every other session-addressed
    // operation is answered about the session an id of the modelled length names.
    for operation in ["GetSession", "GetSessionStatus", "ListExecutors"] {
        let (status, refused) = call(
            &router,
            operation,
            &json!({ "SessionId": "s".repeat(MAX_GRANTED_SESSION_ID + 1) }),
        )
        .await;
        assert_refusal(
            operation,
            status,
            &refused,
            ERROR_CODE_UNAUTHORIZED,
            SESSION_NOT_FOUND,
        );
    }
}

/// RULE: a value no modelled member it is bound to can be read from is refused in the wire
/// protocol's own class, naming the class of value sent and the type it could not become; a
/// value that WAS read and then broke a modelled rule keeps this service's constraint class.
#[tokio::test]
async fn an_unreadable_value_is_refused_as_a_serialization_failure() {
    let router = router();

    /// The class the deserialization layer refuses a request under — a shape no operation of
    /// this model declares, because the value never reached one.
    const SERIALIZATION_EXCEPTION: &str = "SerializationException";

    /// This service's own class for a value that WAS read and then broke a modelled rule.
    const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

    // (case, the operation, the body, the sentence the refusal states). The rows span the
    // JSON classes a body can carry against a string member, an enumerated member, an integer
    // one and a structure one.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a number where a string is modelled",
            "CreateSystemTableConfiguration",
            json!({ "TableName": "ALL", "KmsKeyArn": 7 }),
            "NUMBER_VALUE can not be converted to a String",
        ),
        (
            "a flag where a string is modelled",
            "CreateDataCatalog",
            json!({ "Name": true, "Type": "LAMBDA" }),
            "BOOLEAN_VALUE can not be converted to a String",
        ),
        (
            "an object where an enumerated member is modelled",
            "CreateSystemTableConfiguration",
            json!({ "TableName": { "Name": "ALL" } }),
            "OBJECT_VALUE can not be converted to a String",
        ),
        (
            "a list where a string is modelled",
            "StartQueryExecution",
            json!({ "QueryString": ["SELECT 1"] }),
            "ARRAY_VALUE can not be converted to a String",
        ),
        (
            "a string where a structure is modelled",
            "StartQueryExecution",
            json!({ "QueryString": "SELECT 1", "EngineConfiguration": "none" }),
            "STRING_VALUE can not be converted to a Structure",
        ),
    ];

    for (case, operation, body, expected) in &rows {
        let (status, refused) = call(&router, operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            SERIALIZATION_EXCEPTION,
            "case {case:?}: expected the deserialization layer's class, got {refused:?}"
        );
        assert_eq!(
            &message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {refused:?}"
        );
    }

    // The SAME request in the other wire form this service answers is refused alike: the
    // operation is resolved with the protocol the request itself names.
    let (status, _media_type, refused) = rpc(
        &router,
        "CreateSystemTableConfiguration",
        &json!({ "TableName": "ALL", "KmsKeyArn": 7 }),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, SERIALIZATION_EXCEPTION.to_string()),
        "case the RPC wire form: expected the same refusal, got {status} with {refused:?}"
    );

    // A value that WAS read and then broke a modelled rule is the constraint class, not this
    // one: the two layers stay apart.
    let (status, refused) = call(
        &router,
        "CreateSystemTableConfiguration",
        &json!({ "TableName": "ALL", "KmsKeyArn": "too-short" }),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, INVALID_REQUEST_EXCEPTION.to_string()),
        "case a value outside its modelled constraint: expected the constraint class, got \
         {status} with {refused:?}"
    );
    assert!(
        message(&refused).contains("validation error")
            && message(&refused).contains("failed to satisfy constraint:"),
        "case a value outside its modelled constraint: expected the validation wording, got \
         {refused:?}"
    );

    // A body every member of which reads cleanly is served by the operation it addressed.
    let (status, answered) = call(
        &router,
        "ListNamedQueries",
        &json!({ "WorkGroup": "primary", "MaxResults": 5 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case a readable body: expected the listing to answer, got {status} with {answered:?}"
    );
}
