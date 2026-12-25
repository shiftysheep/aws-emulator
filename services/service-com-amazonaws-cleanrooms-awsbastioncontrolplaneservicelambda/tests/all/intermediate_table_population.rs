// SPDX-License-Identifier: CC0-1.0

//! `PopulateIntermediateTable` RUNS the stored query of an intermediate table, and what that
//! run computed is what the table then holds — driven across the services the question spans,
//! mounted on ONE engine exactly as `core/router/src/lib.rs` mounts them.
//!
//! RULE: a populate starts the analysis the table's stored `populationAnalysisConfiguration`
//! names and records a new version of the table, reporting both — the `analysisId` resolves to
//! that analysis and the `versionId` to a version the table lists. The version is
//! POPULATE_STARTED until the analysis settles, and then reports the outcome of that run:
//! POPULATE_SUCCESS for a statement the engine answered, where the table reports the same, holds
//! the schema of the columns that statement answered with, points at the version as its active
//! one and depends on the base tables the statement read — and POPULATE_FAILED for a statement it
//! refused, where the table reports the analysis's own sentence as the reason. The rows the run
//! computed are the DATA of the version: a later analysis of the same membership that names the
//! table reads them.
//!
//! Three crates have to agree for that to hold (Clean Rooms runs the statement, Glue holds the
//! catalog the base relations resolve in, and Amazon S3 holds the data under those tables), and
//! THIS crate carries all three, so the suite is mounted here rather than in the router's one
//! test target.
//!
//! Nothing here asserts a value this emulator invented: every identifier is the one the service
//! minted and reported, and the rows a populated table holds are read back through a protected
//! query over it whose result object the object store itself serves.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cleanrooms_protected_query_execution::{
    cleanrooms, cleanrooms_try, emulator, given_association, given_bucket, given_membership,
    given_object, given_table, glue, listed_keys, object_body, ran, Exposed, DATABASE, DATA_BUCKET,
    PATIENCE, POLL, RESULTS_BUCKET,
};

/// The rows staged behind the one base table every case here reads.
const ROWS_CSV: &str = "id,value,joinkey\n1,10,A\n2,20,B\n3,30,C\n";

/// The `IntermediateTableVersionStatus` a version is still being populated in (model shape
/// `IntermediateTableVersionStatus`: POPULATE_STARTED | POPULATE_SUCCESS | POPULATE_FAILED |
/// RETENTION_PERIOD_EXPIRED).
const PENDING_VERSION_STATUS: &str = "POPULATE_STARTED";

/// Stage the data, the catalog table over it and a collaboration that exposes it, and answer the
/// membership and collaboration the cases run in.
async fn given_relation(router: &MultiServiceRouter, case: &str) -> (String, String) {
    given_bucket(router, case, DATA_BUCKET).await;
    given_bucket(router, case, RESULTS_BUCKET).await;
    given_object(router, case, DATA_BUCKET, "rows/rows.csv", ROWS_CSV).await;
    glue(
        router,
        case,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    given_table(
        router,
        case,
        "rows",
        "rows",
        &[("id", "int"), ("value", "int"), ("joinkey", "string")],
    )
    .await;
    let (membership_id, collaboration_id) = given_membership(router, case).await;
    given_association(
        router,
        case,
        &membership_id,
        &Exposed {
            table: "rows",
            alias: "rows_assoc",
            // `secret` is allowed by neither the configured table nor any rule, so a statement
            // that reads it is one the engine answers the way it answers a column that is not
            // there.
            allowed_columns: &["id", "value", "joinkey"],
            join_columns: &["joinkey"],
            list_columns: &["id", "value"],
        },
    )
    .await;
    (membership_id, collaboration_id)
}

/// Create an intermediate table of `membership_id` whose stored query is `sql`, and answer its
/// id.
async fn given_intermediate_table(
    router: &MultiServiceRouter,
    case: &str,
    membership_id: &str,
    name: &str,
    sql: &str,
) -> String {
    let created = cleanrooms(
        router,
        case,
        "POST",
        &format!("/memberships/{membership_id}/intermediateTables"),
        Some(&json!({
            "name": name,
            "populationAnalysisConfiguration": { "sqlParameters": { "queryString": sql } },
        })),
    )
    .await;
    created["intermediateTable"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no intermediateTable.id in {created}"))
        .to_string()
}

/// Populate `table_id` and answer what the call reported.
async fn populate(
    router: &MultiServiceRouter,
    case: &str,
    membership_id: &str,
    table_id: &str,
) -> Value {
    cleanrooms(
        router,
        case,
        "POST",
        &format!("/memberships/{membership_id}/intermediateTables/{table_id}/populate"),
        Some(&json!({})),
    )
    .await
}

/// Every version `table_id` holds, as `ListIntermediateTableVersions` reports them.
async fn versions(
    router: &MultiServiceRouter,
    case: &str,
    membership_id: &str,
    table_id: &str,
    query: &str,
) -> Value {
    cleanrooms(
        router,
        case,
        "GET",
        &format!(
            "/memberships/{membership_id}/intermediateTables/{table_id}/versions{query}"
        ),
        None,
    )
    .await
}

/// The version `version_id` once its population is no longer under way. Waits for the
/// CONDITION, never for a fixed time.
async fn settled_version(
    router: &MultiServiceRouter,
    case: &str,
    membership_id: &str,
    table_id: &str,
    version_id: &str,
) -> Value {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let listed = versions(router, case, membership_id, table_id, "").await;
        let version = listed["intermediateTableVersionSummaries"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: no intermediateTableVersionSummaries in {listed}")
            })
            .iter()
            .find(|summary| summary["versionId"].as_str() == Some(version_id))
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: {version_id} is not in {listed}"));
        if version["status"].as_str() != Some(PENDING_VERSION_STATUS) {
            return version;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the population never settled, last read {version}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// The intermediate table as a read of it reports it.
async fn read_table(
    router: &MultiServiceRouter,
    case: &str,
    membership_id: &str,
    table_id: &str,
) -> Value {
    let read = cleanrooms(
        router,
        case,
        "GET",
        &format!("/memberships/{membership_id}/intermediateTables/{table_id}"),
        None,
    )
    .await;
    read["intermediateTable"].clone()
}

/// One population: the statement the table stores, and what running it over the staged data
/// leaves behind.
struct Population<'case> {
    case: &'case str,
    sql: &'case str,
    /// The columns the statement answers with, as `(name, type)` of the schema the table then
    /// holds — empty for a statement the engine refuses, which populates nothing.
    columns: &'case [(&'case str, &'case str)],
    /// Whether the analysis the populate starts succeeds.
    succeeds: bool,
}

/// The whole round trip, over statements that differ in how many columns they answer, of what
/// type, how many rows they compute and whether the analysis rules let them run at all: each
/// populate records a version of the table, and the version and its table report what the run
/// of that statement reached.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_population_runs_the_stored_query_and_reports_the_version_it_populated() {
    let router = emulator();
    let (membership_id, _) = given_relation(&router, "setup").await;

    // The TYPES below are the ones the engine that answered the statement declares for its
    // columns, which for a column read straight out of a relation is the class that relation's
    // catalog type was loaded in and for a computed column is the class of the values it
    // answered.
    let populations = [
        Population {
            case: "two columns read out of the relation",
            sql: "SELECT DISTINCT id, value FROM rows_assoc",
            columns: &[("id", "INTEGER"), ("value", "INTEGER")],
            succeeds: true,
        },
        Population {
            case: "one text column",
            sql: "SELECT DISTINCT joinkey FROM rows_assoc",
            columns: &[("joinkey", "TEXT")],
            succeeds: true,
        },
        Population {
            case: "a computed column",
            sql: "SELECT COUNT(*) AS total FROM rows_assoc",
            columns: &[("total", "INTEGER")],
            succeeds: true,
        },
        Population {
            case: "a statement that matches no row",
            sql: "SELECT DISTINCT id FROM rows_assoc WHERE value > 100",
            columns: &[("id", "INTEGER")],
            succeeds: true,
        },
        Population {
            case: "a statement reading a column no analysis rule exposes",
            sql: "SELECT DISTINCT secret FROM rows_assoc",
            columns: &[],
            succeeds: false,
        },
    ];

    for (position, population) in populations.iter().enumerate() {
        let Population {
            case,
            sql,
            columns,
            succeeds,
        } = *population;
        let table_id = given_intermediate_table(
            &router,
            case,
            &membership_id,
            &format!("population_{position}"),
            sql,
        )
        .await;

        let started = populate(&router, case, &membership_id, &table_id).await;
        let analysis_id = started["analysisId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no analysisId in {started}"))
            .to_string();
        let version_id = started["versionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no versionId in {started}"))
            .to_string();
        assert_eq!(
            started["analysisType"].as_str(),
            Some("QUERY"),
            "case {case:?}: a table whose population is SQL is populated by a QUERY analysis, \
             got {started}"
        );
        // A version is identified by the UTC instant it was populated at, stated to the
        // millisecond — not by a UUID, which is what this service's other resources carry.
        let minted = ::chrono::DateTime::parse_from_rfc3339(&version_id).unwrap_or_else(|error| {
            panic!("case {case:?}: the version id {version_id:?} is not a UTC instant: {error}")
        });
        assert_eq!(
            minted.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
            version_id,
            "case {case:?}: the version id is that instant to the millisecond, got {version_id:?}"
        );

        // BACKED: the analysis the call reports is one this service really holds, which is what
        // "use GetProtectedQuery with the returned analysis ID to track progress" asks of it.
        let (status, analysis) = cleanrooms_try(
            &router,
            "GET",
            &format!("/memberships/{membership_id}/protectedQueries/{analysis_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the reported analysis {analysis_id} must resolve, got {status} with \
             {analysis}"
        );
        assert_eq!(
            analysis["protectedQuery"]["resultConfiguration"]["outputConfiguration"]
                ["intermediateTable"]["id"]
                .as_str(),
            Some(table_id.as_str()),
            "case {case:?}: the analysis writes into the table it populates, got {analysis}"
        );

        let settled = settled_version(&router, case, &membership_id, &table_id, &version_id).await;
        assert_eq!(
            settled["tableId"].as_str(),
            Some(table_id.as_str()),
            "case {case:?}: the version belongs to the table it populated, got {settled}"
        );
        assert_eq!(
            settled["analysisId"].as_str(),
            Some(analysis_id.as_str()),
            "case {case:?}: the version names the analysis that populated it, got {settled}"
        );
        assert_eq!(
            settled["status"].as_str(),
            Some(if succeeds {
                "POPULATE_SUCCESS"
            } else {
                "POPULATE_FAILED"
            }),
            "case {case:?}: the version reports the outcome of its own analysis, got {settled}"
        );

        let table = read_table(&router, case, &membership_id, &table_id).await;
        if !succeeds {
            assert_eq!(
                table["status"].as_str(),
                Some("POPULATE_FAILED"),
                "case {case:?}: a table whose population failed reports it, got {table}"
            );
            // The reason is the ANALYSIS's own sentence about the statement it refused, so the
            // two are one value rather than two sentences that can drift apart.
            let refused = cleanrooms(
                &router,
                case,
                "GET",
                &format!("/memberships/{membership_id}/protectedQueries/{analysis_id}"),
                None,
            )
            .await;
            assert_eq!(
                table["statusReason"].as_str(),
                refused["protectedQuery"]["error"]["message"].as_str(),
                "case {case:?}: the table reports the analysis's own reason, got {table} for \
                 {refused}"
            );
            assert!(
                table.get("schema").is_none() && table.get("intermediateTableVersion").is_none(),
                "case {case:?}: a population that failed leaves the table with no data, got \
                 {table}"
            );
            continue;
        }

        assert_eq!(
            table["status"].as_str(),
            Some("POPULATE_SUCCESS"),
            "case {case:?}: a table its population succeeded for reports it, got {table}"
        );
        assert!(
            table.get("statusReason").is_none(),
            "case {case:?}: a population that succeeded explains nothing, got {table}"
        );
        let expected: Vec<Value> = columns
            .iter()
            .map(|(name, data_type)| json!({ "name": name, "type": data_type }))
            .collect();
        assert_eq!(
            table["schema"]["columns"],
            Value::Array(expected),
            "case {case:?}: the schema is the columns the statement answered with, got {table}"
        );
        assert_eq!(
            table["intermediateTableVersion"]["versionId"].as_str(),
            Some(version_id.as_str()),
            "case {case:?}: the populated version is the table's active one, got {table}"
        );
        assert_eq!(
            table["intermediateTableVersion"]["analysisId"].as_str(),
            Some(analysis_id.as_str()),
            "case {case:?}: the active version names its analysis, got {table}"
        );
        assert_eq!(
            table["intermediateTableVersion"]["expirationTime"],
            settled["expirationTime"],
            "case {case:?}: the version expires when the listing says it does, got {table}"
        );
        // The base tables the statement READ, which for every case here is the one associated
        // relation, named directly by the stored query.
        assert_eq!(
            table["tableDependencies"]
                .as_array()
                .map(|dependencies| dependencies.len()),
            Some(1),
            "case {case:?}: the version depends on the relation its statement read, got {table}"
        );
        let dependency = &table["tableDependencies"][0];
        assert_eq!(
            (
                dependency["name"].as_str(),
                dependency["type"].as_str(),
                dependency["parentType"].as_str()
            ),
            (Some("rows_assoc"), Some("TABLE"), Some("DIRECT")),
            "case {case:?}: the dependency is the relation the statement named, got {table}"
        );
    }
}

/// "Makes the results available for querying": the rows a population computed are the DATA of
/// the table, so a later analysis of the same membership that names it reads exactly those
/// rows — and a table populated FROM it depends on it directly and on its own base tables
/// indirectly.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_populated_intermediate_table_holds_the_rows_its_analysis_computed() {
    let router = emulator();
    let case = "a populated table read by a later analysis";
    let (membership_id, _) = given_relation(&router, case).await;

    let table_id = given_intermediate_table(
        &router,
        case,
        &membership_id,
        "population_rows",
        "SELECT DISTINCT id, value FROM rows_assoc",
    )
    .await;
    let started = populate(&router, case, &membership_id, &table_id).await;
    let version_id = started["versionId"].as_str().expect("the version id");
    let settled = settled_version(&router, case, &membership_id, &table_id, version_id).await;
    assert_eq!(
        settled["status"].as_str(),
        Some("POPULATE_SUCCESS"),
        "case {case:?}: the population must succeed, got {settled}"
    );

    // BACKED: a protected query over the populated table answers the rows the population
    // computed, written as an object the store itself serves.
    let query = ran(
        &router,
        case,
        &membership_id,
        "SELECT id, value FROM population_rows ORDER BY id",
    )
    .await;
    assert_eq!(
        query["status"].as_str(),
        Some("SUCCESS"),
        "case {case:?}: a statement over the populated table is answered, got {query}"
    );
    let location = query["result"]["output"]["s3"]["location"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no result location in {query}"));
    let folder = location
        .strip_prefix(&format!("s3://{RESULTS_BUCKET}/"))
        .unwrap_or_else(|| panic!("case {case:?}: {location} is not under the results bucket"));
    let keys = listed_keys(&router, case, RESULTS_BUCKET, folder).await;
    assert_eq!(
        keys.len(),
        1,
        "case {case:?}: the run wrote one result object under {folder:?}, got {keys:?}"
    );
    let body = object_body(&router, case, RESULTS_BUCKET, &keys[0]).await;
    assert_eq!(
        body.lines().collect::<Vec<&str>>(),
        vec!["id,value", "1,10", "2,20", "3,30"],
        "case {case:?}: the populated table holds the rows its own analysis computed, got \
         {body:?}"
    );

    // A table populated FROM that one depends on it directly, and on the base tables it read
    // indirectly: "an indirect dependency is a table referenced through another intermediate
    // table".
    let chained_id = given_intermediate_table(
        &router,
        case,
        &membership_id,
        "population_chained",
        "SELECT id FROM population_rows WHERE value > 15",
    )
    .await;
    let chained = populate(&router, case, &membership_id, &chained_id).await;
    let chained_version = chained["versionId"].as_str().expect("the version id");
    let settled = settled_version(
        &router,
        case,
        &membership_id,
        &chained_id,
        chained_version,
    )
    .await;
    assert_eq!(
        settled["status"].as_str(),
        Some("POPULATE_SUCCESS"),
        "case {case:?}: the chained population must succeed, got {settled}"
    );
    let table = read_table(&router, case, &membership_id, &chained_id).await;
    let dependencies: Vec<(Option<&str>, Option<&str>, Option<&str>)> = table
        ["tableDependencies"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no tableDependencies in {table}"))
        .iter()
        .map(|dependency| {
            (
                dependency["name"].as_str(),
                dependency["type"].as_str(),
                dependency["parentType"].as_str(),
            )
        })
        .collect();
    assert_eq!(
        dependencies,
        vec![
            (
                Some("population_rows"),
                Some("INTERMEDIATE_TABLE"),
                Some("DIRECT")
            ),
            (Some("rows_assoc"), Some("TABLE"), Some("INDIRECT")),
        ],
        "case {case:?}: the chained table depends on the one it read and on its base table, got \
         {table}"
    );
}

/// "Each call creates a new version": a second populate of one table records a second version
/// beside the first, and the table reports the LATEST one as its active version.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_populate_records_a_new_version_and_the_table_reports_the_latest() {
    let router = emulator();
    let case = "two populations of one table";
    let (membership_id, _) = given_relation(&router, case).await;

    let table_id = given_intermediate_table(
        &router,
        case,
        &membership_id,
        "population_twice",
        "SELECT DISTINCT id FROM rows_assoc",
    )
    .await;

    let mut recorded: Vec<String> = Vec::new();
    for _ in 0..2 {
        let started = populate(&router, case, &membership_id, &table_id).await;
        let version_id = started["versionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no versionId in {started}"))
            .to_string();
        let settled = settled_version(&router, case, &membership_id, &table_id, &version_id).await;
        assert_eq!(
            settled["status"].as_str(),
            Some("POPULATE_SUCCESS"),
            "case {case:?}: each population must succeed, got {settled}"
        );
        recorded.push(version_id);
    }
    assert_ne!(
        recorded[0], recorded[1],
        "case {case:?}: each call creates a NEW version, got {recorded:?}"
    );

    let listed = versions(&router, case, &membership_id, &table_id, "").await;
    let summaries = listed["intermediateTableVersionSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no summaries in {listed}"));
    assert_eq!(
        summaries
            .iter()
            .map(|summary| summary["versionId"].as_str().unwrap_or_default())
            .collect::<Vec<&str>>(),
        recorded.iter().map(String::as_str).collect::<Vec<&str>>(),
        "case {case:?}: both versions are listed in creation order, got {listed}"
    );
    assert!(
        listed.get("nextToken").is_none(),
        "case {case:?}: a listing that reported everything hands out no token, got {listed}"
    );

    // One row at a time: the token a page hands out resumes at the next version.
    let first = versions(&router, case, &membership_id, &table_id, "?maxResults=1").await;
    assert_eq!(
        first["intermediateTableVersionSummaries"][0]["versionId"].as_str(),
        Some(recorded[0].as_str()),
        "case {case:?}: the first page is the first version, got {first}"
    );
    let token = first["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no nextToken in {first}"));
    let second = versions(
        &router,
        case,
        &membership_id,
        &table_id,
        &format!("?maxResults=1&nextToken={token}"),
    )
    .await;
    assert_eq!(
        second["intermediateTableVersionSummaries"][0]["versionId"].as_str(),
        Some(recorded[1].as_str()),
        "case {case:?}: the token resumes at the second version, got {second}"
    );

    let table = read_table(&router, case, &membership_id, &table_id).await;
    assert_eq!(
        table["intermediateTableVersion"]["versionId"].as_str(),
        Some(recorded[1].as_str()),
        "case {case:?}: the table reports its latest population, got {table}"
    );
}

/// A column the intermediate table's own analysis rule disallows in query output is not readable
/// through the populated table at all: a statement naming it is answered the way one naming a
/// column that is not there is, and one reading only the allowed columns is answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_column_the_tables_analysis_rule_disallows_is_not_readable() {
    let router = emulator();
    let case = "a disallowed output column of a populated table";
    let (membership_id, _) = given_relation(&router, case).await;

    let table_id = given_intermediate_table(
        &router,
        case,
        &membership_id,
        "population_ruled",
        "SELECT DISTINCT id, value FROM rows_assoc",
    )
    .await;
    let started = populate(&router, case, &membership_id, &table_id).await;
    let version_id = started["versionId"].as_str().expect("the version id");
    let settled = settled_version(&router, case, &membership_id, &table_id, version_id).await;
    assert_eq!(
        settled["status"].as_str(),
        Some("POPULATE_SUCCESS"),
        "case {case:?}: the population must succeed, got {settled}"
    );

    // "The list of columns that are not allowed in the query output"
    // (`IntermediateTableAnalysisRuleCustom$disallowedOutputColumns`).
    cleanrooms(
        &router,
        case,
        "POST",
        &format!("/memberships/{membership_id}/intermediateTables/{table_id}/analysisRule"),
        Some(&json!({
            "analysisRuleType": "CUSTOM",
            "analysisRulePolicy": {
                "v1": {
                    "custom": {
                        "allowedAnalyses": ["ANY_QUERY"],
                        "disallowedOutputColumns": ["value"],
                    },
                },
            },
        })),
    )
    .await;

    let refused = ran(
        &router,
        case,
        &membership_id,
        "SELECT id, value FROM population_ruled",
    )
    .await;
    assert_eq!(
        refused["status"].as_str(),
        Some("FAILED"),
        "case {case:?}: a statement reading a disallowed column is not answered, got {refused}"
    );

    let answered = ran(
        &router,
        case,
        &membership_id,
        "SELECT id FROM population_ruled ORDER BY id",
    )
    .await;
    assert_eq!(
        answered["status"].as_str(),
        Some("SUCCESS"),
        "case {case:?}: the columns the rule allows are still readable, got {answered}"
    );
}

/// A populate is addressed under the membership that holds the table and the table itself, so a
/// request naming either of them wrongly reaches no table to populate — and nothing is recorded
/// for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_populate_of_a_table_nothing_holds_is_refused() {
    let router = emulator();
    let case = "a populate of a table nothing holds";
    let (membership_id, _) = given_relation(&router, case).await;
    let table_id = given_intermediate_table(
        &router,
        case,
        &membership_id,
        "population_held",
        "SELECT DISTINCT id FROM rows_assoc",
    )
    .await;

    // A well-formed identifier the service minted nothing under, for both labels of the URI.
    let unknown = "00000000-0000-4000-8000-000000000000";
    let cases = [
        ("an unknown membership", unknown.to_string(), table_id.clone()),
        (
            "an unknown table",
            membership_id.clone(),
            unknown.to_string(),
        ),
    ];
    for (label, membership, table) in cases {
        let (status, refused) = cleanrooms_try(
            &router,
            "POST",
            &format!("/memberships/{membership}/intermediateTables/{table}/populate"),
            Some(&json!({})),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {label:?}: expected HTTP 404, got {status} with {refused}"
        );
    }

    // Nothing was recorded for either refusal: the table still holds no version at all.
    let listed = versions(&router, case, &membership_id, &table_id, "").await;
    assert_eq!(
        listed["intermediateTableVersionSummaries"]
            .as_array()
            .map(Vec::len),
        Some(0),
        "case {case:?}: a refused populate records no version, got {listed}"
    );
}
