// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the CloudWatch Logs Insights QL rules a `StartQuery` query string is
//! COMPILED against, and for the query language a saved definition's parameters belong to.
//!
//! Each rule is pinned over a TABLE of inputs rather than one request, and each table's rows
//! differ along what the rule generalises over — which command carries the operand, how many
//! operands or wildcards or names it writes, which operator the comparison uses, where in the
//! pipeline the stage stands, and which query language the definition is saved at:
//!
//! * a command written over a comma-separated LIST separates its items with those commas, so two
//!   operands standing side by side with nothing between them are no item of one and the parse
//!   stops at the second of them;
//! * a command whose operand is a list of FIELD references (`sort`, `dedup`) takes bare field
//!   names: a function call computes a value per record, and the clause that names a field a value
//!   is assigned to defines a field such a command never defines, so the grammar reads neither;
//! * a `filterIndex` comparison is answered from the index a log group keeps over the field it
//!   names, so it is written with an operator such an index answers (`=`, and the membership test
//!   over a list of values) and with no other;
//! * a `parse` written with a GLOB pattern extracts one field per `*` and names them in its `as`
//!   clause, so a pattern holding more wildcards than the clause names extracts a field under no
//!   name;
//! * the clustering command (`pattern`) is written ONCE in a pipeline: the commands over its
//!   clusters read what it produced, so a second clustering has no records of its own to cluster;
//! * the command that selects the log groups a query reads (`SOURCE`) selects what the whole
//!   pipeline reads from, so it OPENS the pipeline — and a request that names no log-group member
//!   whose query opens with anything else selects them nowhere;
//! * `PutQueryDefinition$parameters` is "supported only for Logs Insights QL queries", so a put
//!   that names parameters for a definition at any other query language is refused and stores
//!   nothing.
//!
//! Every case drives the service the way a client does — `POST /` with `X-Amz-Target:
//! Logs_20140328.<Operation>` through the router that mounts it — so a response a handler does not
//! compute cannot pass, and every refusal is checked to have minted no `queryId` and stored no
//! definition.

use serde_json::{json, Value};

use crate::harness::Logs;

/// The operations under test.
const START: &str = "StartQuery";
const PUT_DEFINITION: &str = "PutQueryDefinition";
const DESCRIBE_DEFINITIONS: &str = "DescribeQueryDefinitions";

/// The modelled code a query string that does not compile is refused under
/// (`smithy_query(query="operation",operation="StartQuery")` -> `MalformedQueryException`,
/// errorKind client, httpError 400).
const MALFORMED: &str = "MalformedQueryException";

/// The modelled code a put whose parameters do not belong to its query language is refused under
/// (`smithy_query(query="operation",operation="PutQueryDefinition")` ->
/// `InvalidParameterException`, errorKind client, httpError 400).
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The status both refusals are answered with.
const REFUSAL_STATUS: u16 = 400;

/// The query languages a definition may be saved at, as the model's `QueryLanguage` enum spells
/// them (`smithy_query(query="shape",shape="QueryLanguage")` -> `CWLI` | `PPL` | `SQL`), and the
/// one of them that IS Logs Insights QL.
const QUERY_LANGUAGES: [&str; 3] = ["CWLI", "PPL", "SQL"];
/// See [`QUERY_LANGUAGES`].
const LOGS_INSIGHTS_QL: &str = "CWLI";

/// Create `group` and answer a window to query it over, in the epoch SECONDS `StartQuery`'s range
/// is specified in — opening after the group was created, which is the window a query of the
/// anomalous or clustered shapes of a period is judged over.
async fn group_with_window(logs: &Logs, group: &str) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    let created = logs
        .describe_group(group)
        .await
        .and_then(|reported| reported.get("creationTime").and_then(Value::as_i64))
        .unwrap_or_else(|| panic!("the log group {group} reports its creationTime once created"))
        / 1_000;
    (created + 1, created + 60 * 60)
}

/// Start `query_string` over `group`, answering the status and the body.
async fn start(logs: &Logs, group: &str, window: (i64, i64), query_string: &str) -> (u16, Value) {
    logs.call(
        START,
        &json!({
            "logGroupName": group,
            "startTime": window.0,
            "endTime": window.1,
            "queryString": query_string,
        }),
    )
    .await
}

/// Assert that `query_string` is REFUSED as a malformed query that started nothing, answering the
/// refusal's message.
async fn refused(logs: &Logs, case: &str, group: &str, window: (i64, i64), query_string: &str) -> String {
    let (status, body) = start(logs, group, window, query_string).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected {query_string:?} to be refused with {REFUSAL_STATUS}, got \
         {status} with {body}"
    );
    let code = crate::harness::error_code(&body);
    assert_eq!(
        code, MALFORMED,
        "case {case:?}: expected {MALFORMED} for {query_string:?}, got {code} with {body}"
    );
    assert!(
        body.get("queryId").is_none(),
        "case {case:?}: a refused query mints no queryId, got {body}"
    );
    // "Details about this error are displayed in a QueryCompileError object": the detail says what
    // is wrong and locates the text at fault.
    assert!(
        body["queryCompileError"]["message"]
            .as_str()
            .is_some_and(|said| !said.is_empty()),
        "case {case:?}: the compile error says what is wrong, got {body}"
    );
    body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a refusal carries a message, got {body}"))
        .to_string()
}

/// Assert that `query_string` COMPILES: the start answers a `queryId`.
async fn accepted(logs: &Logs, case: &str, group: &str, window: (i64, i64), query_string: &str) {
    let (status, body) = start(logs, group, window, query_string).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {query_string:?} to compile, got {status} with {body}"
    );
    assert!(
        body["queryId"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: an accepted start answers a queryId, got {body}"
    );
}

/// RULE: the items of a command written over a comma-separated list are separated by those
/// commas, so two operands standing side by side with nothing between them do not compile.
#[tokio::test]
async fn a_list_commands_items_are_separated_by_its_commas() {
    let logs = Logs::new();
    const GROUP: &str = "/grammar/list-items";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the query string) — one row per command the language writes over such a list, over
    // system fields, bare names and an aggregation's operands.
    let refused_rows: [(&str, &str); 6] = [
        ("a projection of two system fields", "fields @message @logStream"),
        ("a projection of two bare names", "fields svc zone"),
        ("a display of two names", "fields svc, zone | display svc zone"),
        ("a deduplication by two names", "fields svc, zone | dedup svc zone"),
        ("an ordering by two names", "fields svc, zone | sort svc zone"),
        (
            "an aggregation grouped by two keys",
            "stats count(*) as n by svc zone",
        ),
    ];
    for (case, query_string) in refused_rows {
        refused(&logs, case, GROUP, window, query_string).await;
    }

    // What the rule does NOT refuse: the same lists written with their separators, the clause
    // keywords each command's own grammar writes between two words, and a call whose arguments
    // carry blanks of their own.
    let accepted_rows: [(&str, &str); 7] = [
        ("a projection of two system fields, separated", "fields @message, @logStream"),
        ("a projection naming one field", "fields @message"),
        ("an ordering with the order to sort in", "fields svc | sort svc asc"),
        (
            "an ordering of two keys, each with its order",
            "fields svc, zone | sort svc asc, zone desc",
        ),
        ("a projection with an alias clause", "fields @message as text"),
        (
            "an aggregation with an alias and a grouping clause",
            "stats count(*) as n by svc",
        ),
        (
            "an aggregation over a call whose arguments are spaced",
            "stats count_distinct( svc ) as seen by bin(1h)",
        ),
    ];
    for (case, query_string) in accepted_rows {
        accepted(&logs, case, GROUP, window, query_string).await;
    }
}

/// RULE: a command whose operand is a list of FIELD references takes bare field names — neither a
/// function call nor the clause that names a field a value is assigned to.
#[tokio::test]
async fn a_field_list_command_takes_bare_field_names() {
    let logs = Logs::new();
    const GROUP: &str = "/grammar/field-lists";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the query string) — both commands written over such a list, over a call of one and of
    // two arguments and over an alias clause.
    let refused_rows: [(&str, &str); 5] = [
        ("a deduplication over a call", "fields host | dedup tolower(host)"),
        (
            "a deduplication over a call of two arguments",
            "fields host, zone | dedup concat(host, zone)",
        ),
        ("a deduplication with an alias clause", "fields host | dedup host as h"),
        ("an ordering over a call", "fields host | sort tolower(host)"),
        ("an ordering with an alias clause", "fields host | sort host as h"),
    ];
    for (case, query_string) in refused_rows {
        refused(&logs, case, GROUP, window, query_string).await;
    }

    // What the rule does NOT refuse: the same commands over the fields they name.
    let accepted_rows: [(&str, &str); 4] = [
        ("a deduplication by one field", "fields host | dedup host"),
        ("a deduplication by two fields", "fields host, zone | dedup host, zone"),
        ("an ordering by one field", "fields host | sort host desc"),
        (
            "an ordering by a field created by an alias of an earlier stage",
            "fields tolower(host) as lower | sort lower asc",
        ),
    ];
    for (case, query_string) in accepted_rows {
        accepted(&logs, case, GROUP, window, query_string).await;
    }
}

/// RULE: a `filterIndex` comparison is answered from the field's index, so it is written with an
/// operator such an index answers — whether the field carries the value, or one of a list of them
/// — and with no other.
#[tokio::test]
async fn a_filter_index_comparison_uses_an_operator_an_index_answers() {
    let logs = Logs::new();
    const GROUP: &str = "/grammar/filter-index";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the comparison) — every other comparison operator the query syntax defines, written
    // as a sigil and as a word.
    let refused_rows: [(&str, &str); 6] = [
        ("a not-equal comparison", "filterIndex level != 5"),
        ("a not-equal comparison against text", "filterIndex tenant != 'alpha'"),
        ("a less-than comparison", "filterIndex level < 5"),
        ("a greater-or-equal comparison", "filterIndex level >= 5"),
        ("an equality written as two characters", "filterIndex level == 5"),
        ("a match against a pattern", "filterIndex tenant =~ /alpha/"),
    ];
    for (case, query_string) in refused_rows {
        refused(&logs, case, GROUP, window, query_string).await;
    }

    // What the rule does NOT refuse: the two comparisons an index answers.
    let accepted_rows: [(&str, &str); 3] = [
        ("an equality against text", "filterIndex tenant = 'alpha'"),
        ("an equality against a number", "filterIndex level = 5"),
        (
            "a membership test over a list of values",
            "filterIndex tenant in ['alpha', 'beta']",
        ),
    ];
    for (case, query_string) in accepted_rows {
        accepted(&logs, case, GROUP, window, query_string).await;
    }
}

/// RULE: a glob `parse` extracts one field per `*` of its pattern and its `as` clause names them,
/// so a pattern holding more wildcards than the clause names does not compile.
#[tokio::test]
async fn a_glob_parse_names_one_field_per_wildcard() {
    let logs = Logs::new();
    const GROUP: &str = "/grammar/glob-arity";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the query string) — the pattern holding one wildcard more than the clause names, and
    // two more, in each quoting form the language writes a literal in.
    let refused_rows: [(&str, &str); 4] = [
        (
            "two wildcards named once",
            r#"parse @message "svc=* lat=*" as svc"#,
        ),
        (
            "the same in single quotes",
            "parse @message 'svc=* lat=*' as svc",
        ),
        (
            "three wildcards named once",
            r#"parse @message "svc=* lat=* code=*" as svc"#,
        ),
        (
            "one wildcard named not at all",
            r#"parse @message "svc=*""#,
        ),
    ];
    for (case, query_string) in refused_rows {
        refused(&logs, case, GROUP, window, query_string).await;
    }

    // What the rule does NOT refuse: a clause naming one field per wildcard, at each count — and a
    // regular expression, which names its fields with its own capture groups rather than with the
    // clause.
    let accepted_rows: [(&str, &str); 4] = [
        ("one wildcard, one name", r#"parse @message "svc=*" as svc"#),
        (
            "two wildcards, two names",
            r#"parse @message "svc=* lat=*" as svc, lat"#,
        ),
        (
            "three wildcards, three names",
            r#"parse @message "svc=* lat=* code=*" as svc, lat, code"#,
        ),
        (
            "a regular expression naming its own capture group",
            r"parse @message /svc=(?<svc>\w+)/",
        ),
    ];
    for (case, query_string) in accepted_rows {
        accepted(&logs, case, GROUP, window, query_string).await;
    }
}

/// RULE: the clustering command is written once in a pipeline — the commands over its clusters
/// read what it produced, so a second clustering has no records of its own to cluster.
#[tokio::test]
async fn a_clustering_command_is_written_once_in_a_pipeline() {
    let logs = Logs::new();
    const GROUP: &str = "/grammar/clustering";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the query string) — the second clustering standing right after the first, after the
    // command that reports the anomalous ones among its clusters, and after the one that compares
    // them with the previous period.
    let refused_rows: [(&str, &str); 3] = [
        (
            "a clustering repeated at once",
            "pattern @message | pattern @message",
        ),
        (
            "a clustering after the anomalies of the first one",
            "pattern @message | anomaly | pattern @message",
        ),
        (
            "a clustering after the comparison of the first one",
            "pattern @message | diff | pattern @message",
        ),
    ];
    for (case, query_string) in refused_rows {
        let said = refused(&logs, case, GROUP, window, query_string).await;
        // Such a query PARSES, so the refusal states the COMPILE FAILURE of that command: the
        // prefix every compile failure of this service opens with, then the rule it broke.
        assert!(
            said.starts_with("Compile Error - Pattern compilation Failed : "),
            "case {case:?}: expected the compile failure of the clustering, got {said:?}"
        );
    }

    // What the rule does NOT refuse: one clustering, and the commands written over its clusters.
    let accepted_rows: [(&str, &str); 3] = [
        ("one clustering", "pattern @message"),
        ("one clustering and its anomalies", "pattern @message | anomaly"),
        (
            "one clustering and its comparison with the previous period",
            "pattern @message | diff",
        ),
    ];
    for (case, query_string) in accepted_rows {
        accepted(&logs, case, GROUP, window, query_string).await;
    }
}

/// RULE: the command that selects the log groups a query reads OPENS the pipeline, so a selection
/// standing after any command of it does not compile.
#[tokio::test]
async fn the_selection_of_log_groups_opens_the_pipeline() {
    let logs = Logs::new();
    const GROUP: &str = "/grammar/source-position";
    let window = group_with_window(&logs, GROUP).await;
    let selector = format!("SOURCE logGroups(namePrefix: [\"{GROUP}\"])");

    // (case, the query string) — the selection standing after an aggregation, after a projection
    // and after two stages. Each request names its log group as a parameter, so the clause that
    // parameter stands for opens the compiled query and the selection stands later still.
    let refused_rows: [(&str, String); 3] = [
        (
            "a selection after an aggregation",
            format!("stats count(*) as n | {selector}"),
        ),
        (
            "a selection after a projection",
            format!("fields @message | {selector}"),
        ),
        (
            "a selection after two stages",
            format!("fields @message | limit 10 | {selector}"),
        ),
    ];
    for (case, query_string) in &refused_rows {
        refused(&logs, case, GROUP, window, query_string).await;
    }

    // What the rule does NOT refuse: the selection OPENING the pipeline, which is where the
    // language writes it — and which selects the log groups the request then names nowhere else.
    for (case, query_string) in [
        ("a selection alone", selector.clone()),
        (
            "a selection opening a pipeline",
            format!("{selector} | fields @message"),
        ),
    ] {
        let (status, body) = logs
            .call(
                START,
                &json!({
                    "startTime": window.0,
                    "endTime": window.1,
                    "queryString": query_string,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {query_string:?} to compile, got {status} with {body}"
        );
        assert!(
            body["queryId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: an accepted start answers a queryId, got {body}"
        );
    }
}

/// One query parameter a definition can carry, as `PutQueryDefinition$parameters` models one.
fn parameter(name: &str) -> Value {
    json!({"name": name, "defaultValue": "1", "description": "a parameter"})
}

/// Every definition `DescribeQueryDefinitions` reports for this account.
async fn stored_definitions(logs: &Logs) -> Vec<Value> {
    let page = logs.ok(DESCRIBE_DEFINITIONS, &json!({})).await;
    page["queryDefinitions"]
        .as_array()
        .unwrap_or_else(|| panic!("a describe reports a queryDefinitions list, got {page}"))
        .clone()
}

/// RULE: query parameters are supported only for Logs Insights QL queries, so a put that names
/// them for a definition at any other query language is refused and stores nothing.
#[tokio::test]
async fn query_parameters_are_saved_only_for_logs_insights_ql() {
    let logs = Logs::new();

    // Each query language of the model's enum, with parameters named — and the one the member
    // belongs to, which stores them.
    for language in QUERY_LANGUAGES {
        let name = format!("parameters/{language}");
        let request = json!({
            "name": name,
            "queryString": "fields @message | limit 1",
            "queryLanguage": language,
            "parameters": [parameter("floor"), parameter("ceiling")],
        });
        let (status, body) = logs.call(PUT_DEFINITION, &request).await;
        if language == LOGS_INSIGHTS_QL {
            assert_eq!(
                status, 200,
                "case {language}: parameters belong to this query language, got {status} with \
                 {body}"
            );
            assert!(
                body["queryDefinitionId"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty()),
                "case {language}: a stored definition answers its id, got {body}"
            );
            continue;
        }
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {language}: expected the save to be refused, got {status} with {body}"
        );
        let code = crate::harness::error_code(&body);
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {language}: expected {INVALID_PARAMETER}, got {code} with {body}"
        );
        assert!(
            body.get("queryDefinitionId").is_none(),
            "case {language}: a refused save answers no id, got {body}"
        );
    }

    // Nothing of a refused save is stored: the one definition the account holds is the one the
    // query language of the parameters admitted.
    let stored = stored_definitions(&logs).await;
    let names: Vec<String> = stored
        .iter()
        .filter_map(|held| held.get("name").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        names,
        vec![format!("parameters/{LOGS_INSIGHTS_QL}")],
        "only the definition whose query language admits parameters is stored, got {stored:?}"
    );

    // A definition at another query language that names NO parameters is stored as it always was,
    // whether it leaves the member out or names an empty list: the rule is about parameters a put
    // names, not about the language.
    for (case, language, parameters) in [
        ("no parameters member at all", "SQL", None),
        ("an empty parameter list", "PPL", Some(json!([]))),
    ] {
        let mut request = json!({
            "name": format!("unparameterised/{language}"),
            "queryString": "fields @message | limit 1",
            "queryLanguage": language,
        });
        if let Some(parameters) = parameters {
            request["parameters"] = parameters;
        }
        let (status, body) = logs.call(PUT_DEFINITION, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a definition naming no parameters is saved, got {status} with {body}"
        );
    }

    // An UPDATE is held to the same rule, and leaves the definition it names as it was: the put
    // that names a `queryDefinitionId` replaces every value of that definition, so one that would
    // give it parameters outside Logs Insights QL stores nothing either.
    let held = logs
        .ok(
            PUT_DEFINITION,
            &json!({
                "name": "updated/cwli",
                "queryString": "fields @message | limit 1",
                "parameters": [parameter("floor")],
            }),
        )
        .await;
    let id = held["queryDefinitionId"]
        .as_str()
        .unwrap_or_else(|| panic!("a stored definition answers its id, got {held}"))
        .to_string();
    let (status, body) = logs
        .call(
            PUT_DEFINITION,
            &json!({
                "queryDefinitionId": id,
                "name": "updated/cwli",
                "queryString": "source = logs | head 1",
                "queryLanguage": "PPL",
                "parameters": [parameter("floor")],
            }),
        )
        .await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case the update: expected the update to be refused, got {status} with {body}"
    );
    let reported = stored_definitions(&logs).await;
    let updated = reported
        .iter()
        .find(|held| held.get("queryDefinitionId").and_then(Value::as_str) == Some(id.as_str()))
        .unwrap_or_else(|| panic!("case the update: the definition is still stored, got {reported:?}"));
    assert_eq!(
        updated.get("queryLanguage").and_then(Value::as_str),
        Some(LOGS_INSIGHTS_QL),
        "case the update: a refused update leaves the definition at its own query language, got \
         {updated}"
    );
}
