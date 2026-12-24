// SPDX-License-Identifier: CC0-1.0

//! What a relation name QUALIFIED by the client's own schema resolves to in a statement the
//! cluster's engine runs.
//!
//! RULE: `public` is PostgreSQL's "default schema, in which user objects are created", and it
//! is on the search path of every session, so `public.<relation>` names exactly the relation
//! the bare name names — in every position a statement names one: what a query reads from, the
//! table a column reference is qualified by, the relation a subquery reads, and the relation an
//! insert, an update and a delete address. A statement under either spelling therefore leaves
//! the database in the same state, which the OTHER spelling reads back. A relation nothing
//! created is in no answer whichever spelling names it.
//!
//! The rows below span what the rule generalises over: the spelling (bare, schema-qualified,
//! schema-qualified in a column reference, schema-qualified inside a subquery, and under an
//! alias that replaces either spelling) and the kind of statement that names the relation (a
//! read, an insert, an update, a delete), with every write read back under the spelling it was
//! not written with.
//!
//! The statements travel over the cluster's Data API door, so the suite needs Amazon RDS, the
//! service that answers the Data API, Secrets Manager and AWS KMS on one engine — the mounting
//! `cluster_data_api_and_engine_surfaces.rs` already keeps, which is why nothing here stands up
//! a second one. This rule used to be driven beside the router
//! (`core/router/tests/all/rds_data_api_catalog_relations.rs`, now retired): it needs only
//! services this crate's own test target mounts, so it belongs here. The `information_schema`
//! half of that suite is `tests/all/engine_information_schema.rs`, which spans a wider table of
//! views, types, nullability and the undefined-relation refusal.
//!
//! Sources: PostgreSQL's "Schemas" chapter for `public` and the search path;
//! `smithy_query(query="operation", operation="ExecuteStatement")` on the rdsdata model for the
//! call's own members.

use serde_json::Value;

use crate::cluster_data_api_and_engine_surfaces::{
    available_cluster, emulator, execute, Cluster, Row, Wire,
};
use smithy_server_runtime::MultiServiceRouter;

/// The cluster every statement below runs on: an Aurora PostgreSQL cluster whose Data API door
/// is on, which is the engine the Data API serves.
const CLUSTER: Row = Row {
    case: "an Aurora PostgreSQL cluster addressed through its Data API door",
    identifier: "emu-public-schema-pg",
    engine: "aurora-postgresql",
    master_username: "pgadmin",
    database: "appdb",
    wire: Wire::Postgres,
    catalog_query: "SELECT count(*) FROM pg_class",
};

/// The statements the cluster's database starts with: one table and one row in it.
const SEED: &[&str] = &[
    "CREATE TABLE widgets (id BIGINT PRIMARY KEY, name TEXT NOT NULL)",
    "INSERT INTO widgets (id, name) VALUES (1, 'bolt')",
];

/// The first column of every record of a served answer, as text.
fn first_column(answered: &Value) -> Vec<String> {
    answered["records"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|record| {
            let fields = record.as_array().cloned().unwrap_or_default();
            fields
                .first()
                .map(|field| match &field["stringValue"] {
                    Value::String(text) => text.clone(),
                    _ => field["longValue"].to_string(),
                })
                .unwrap_or_default()
        })
        .collect()
}

/// Run `sql` on the cluster's Data API door, which must be served.
async fn run(router: &MultiServiceRouter, cluster: &Cluster, case: &str, sql: &str) -> Value {
    execute(router, case, cluster, CLUSTER.database, sql, None).await
}

#[tokio::test]
async fn the_client_schema_names_what_the_bare_name_names() {
    let router = emulator();
    let cluster = available_cluster(&router, &CLUSTER).await;
    for statement in SEED {
        run(&router, &cluster, "the seed", statement).await;
    }

    // Every spelling of the relation in a READ answers the one stored row.
    for (case, sql) in [
        ("the bare name", "SELECT name FROM widgets"),
        ("the client schema", "SELECT name FROM public.widgets"),
        (
            "the client schema in a column reference",
            "SELECT public.widgets.name FROM public.widgets",
        ),
        (
            "the client schema in a subquery",
            "SELECT name FROM widgets WHERE id IN (SELECT id FROM public.widgets)",
        ),
    ] {
        let answered = run(&router, &cluster, case, sql).await;
        let reported = first_column(&answered);
        assert_eq!(
            reported,
            vec!["bolt".to_string()],
            "case {case:?}: expected the stored row, got {reported:?} from {sql}"
        );
    }

    // A relation an ALIAS stands for is the one the name resolved to, qualified or not: the
    // alias replaces the whole name, so a column reference under it reaches the same relation.
    for (case, sql) in [
        (
            "an alias over the bare name",
            "SELECT held.name FROM widgets AS held WHERE held.name = 'bolt'",
        ),
        (
            "an alias over the client schema",
            "SELECT held.name FROM public.widgets AS held WHERE held.name = 'bolt'",
        ),
        (
            "an alias over a catalog view",
            "SELECT held.table_name FROM information_schema.tables AS held \
             WHERE held.table_name = 'widgets'",
        ),
    ] {
        let answered = run(&router, &cluster, case, sql).await;
        let reported = first_column(&answered);
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected the one row the alias names, got {reported:?} from {sql}"
        );
    }

    // A statement that ADDRESSES the relation under the qualified spelling leaves what the BARE
    // spelling reads back.
    for (case, sql, expected) in [
        (
            "an insert into the client schema",
            "INSERT INTO public.widgets (id, name) VALUES (2, 'nut')",
            vec!["bolt".to_string(), "nut".to_string()],
        ),
        (
            "an update of the client schema",
            "UPDATE public.widgets SET name = 'washer' WHERE name = 'nut'",
            vec!["bolt".to_string(), "washer".to_string()],
        ),
        (
            "a delete from the client schema",
            "DELETE FROM public.widgets WHERE name = 'washer'",
            vec!["bolt".to_string()],
        ),
    ] {
        run(&router, &cluster, case, sql).await;
        let answered = run(
            &router,
            &cluster,
            case,
            "SELECT name FROM widgets ORDER BY name",
        )
        .await;
        let reported = first_column(&answered);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the rows {expected:?} after {sql}, got {reported:?}"
        );
    }

    // ...and a write made under the BARE spelling is read back under the qualified one, so
    // neither spelling is a relation of its own.
    let case = "an insert under the bare name";
    run(
        &router,
        &cluster,
        case,
        "INSERT INTO widgets (id, name) VALUES (3, 'rivet')",
    )
    .await;
    let answered = run(
        &router,
        &cluster,
        case,
        "SELECT name FROM public.widgets ORDER BY name",
    )
    .await;
    let reported = first_column(&answered);
    assert_eq!(
        reported,
        vec!["bolt".to_string(), "rivet".to_string()],
        "case {case:?}: the qualified spelling must read the row the bare spelling wrote, got \
         {reported:?}"
    );

    // A relation nothing created is in no answer under either spelling — the qualification
    // selects a relation, it does not invent one.
    for (case, sql) in [
        (
            "a relation nothing created, bare",
            "SELECT table_name FROM information_schema.tables WHERE table_name = 'sprockets'",
        ),
        (
            "a relation nothing created, qualified",
            "SELECT table_name FROM information_schema.tables \
             WHERE table_schema = 'public' AND table_name = 'sprockets'",
        ),
    ] {
        let answered = run(&router, &cluster, case, sql).await;
        let reported = first_column(&answered);
        assert!(
            reported.is_empty(),
            "case {case:?}: expected no record, got {reported:?} from {sql}"
        );
    }
}
