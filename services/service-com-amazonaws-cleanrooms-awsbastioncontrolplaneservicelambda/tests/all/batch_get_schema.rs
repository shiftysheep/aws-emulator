// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `BatchGetSchema`: the batched form of the schema read.
//!
//! The rule under test: a batched read of a collaboration's relations answers HTTP 200 and
//! reports one row per requested name, in request order — the relation the collaboration
//! holds under that name, projected exactly as the single read of it projects it, or an
//! error row carrying that name, the HTTP status of the refusal that single read answers
//! (404) and the sentence that read states the same lookup failure in. A name that resolves
//! to nothing is NOT a failed call; only a decision about the collaboration itself — one the
//! caller is no party to — refuses the whole call, with the 403 every collaboration-scoped
//! read answers with. The read changes nothing a later caller sees.
//!
//! The rows vary what the rule generalises over: how many names one request carries (one,
//! several, and the model's maximum of twenty-five), their order, the mix of names that
//! resolve and names that do not, the WAYS a name can resolve to nothing (a name never
//! contributed, a name whose association was deleted, a name only another collaboration
//! holds), and the `TableReference` behind the relations that do resolve — so a relation
//! whose dataset declares its column types and one whose dataset does not are both read in
//! the same batch. Each expectation is read off the single read of the same name rather
//! than restated, so the two cannot drift.
//!
//! Every request goes over the wire through the same `MultiServiceRouter` the production
//! router uses.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{
    account_id, collaboration_owned_elsewhere, error_code, error_message, minimal_collaboration,
    Emulator,
};
use super::cleanrooms_configured_table::{create_body, table_reference, COLUMN_NAMES};

/// The published bounds of `BatchGetSchemaInput$names` (model shape `TableAliasList`,
/// len 1..25).
const MIN_NAMES: usize = 1;
const MAX_NAMES: usize = 25;

/// The type a column reads as when the configured table's stored `TableReference` declares
/// none for it: the catalog-independent type of a column of unknown physical type. Written
/// out here rather than read from the service's own constant, so a change to that constant
/// is caught by this suite.
const UNDECLARED_COLUMN_TYPE: &str = "string";

impl Emulator {
    /// `POST /collaborations/{collaborationIdentifier}/batch-schema`.
    async fn batch_get_schema(&self, collaboration_id: &str, names: &[String]) -> (u16, Value) {
        self.call(
            "POST",
            &format!("/collaborations/{collaboration_id}/batch-schema"),
            Some(json!({ "names": names })),
        )
        .await
    }

    /// `GET /collaborations/{collaborationIdentifier}/schemas/{name}` — the SINGLE read of
    /// one batch row, the oracle every expectation below is read off.
    async fn read_one_schema(&self, collaboration_id: &str, name: &str) -> (u16, Value) {
        self.call(
            "GET",
            &format!("/collaborations/{collaboration_id}/schemas/{name}"),
            None,
        )
        .await
    }
}

/// One relation to contribute: the alias it reaches the collaboration under, the
/// `TableReference` member of the configured table behind it, and how many of its columns
/// that table allows.
#[derive(Clone, Copy)]
struct Relation {
    alias: &'static str,
    table_type: &'static str,
    column_count: usize,
}

/// A collaboration joined by one membership with `relations` contributed to it in order:
/// the collaboration id, the membership id, and the association id of each relation.
async fn given_relations(
    emulator: &Emulator,
    collaboration_name: &str,
    relations: &[Relation],
) -> (String, String, Vec<String>) {
    let (status, created) = emulator
        .create_collaboration(minimal_collaboration(collaboration_name))
        .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateCollaboration 200, got {status} with {created}"
    );
    let collaboration_id = created["collaboration"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no collaboration.id in {created}"))
        .to_string();

    let (status, joined) = emulator
        .create_membership(json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateMembership 200, got {status} with {joined}"
    );
    let membership_id = joined["membership"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no membership.id in {joined}"))
        .to_string();

    let mut association_ids = Vec::with_capacity(relations.len());
    for relation in relations {
        let alias = relation.alias;
        let (status, table) = emulator
            .create_configured_table(create_body(
                &format!("{collaboration_name}_{alias}_table"),
                relation.table_type,
                "DIRECT_QUERY",
                None,
                relation.column_count,
            ))
            .await;
        assert_eq!(
            status, 200,
            "setup {alias:?}: expected CreateConfiguredTable 200, got {status} with {table}"
        );
        let table_id = table["configuredTable"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("setup {alias:?}: no configuredTable.id in {table}"))
            .to_string();

        let (status, associated) = emulator
            .call(
                "POST",
                &format!("/memberships/{membership_id}/configuredTableAssociations"),
                Some(json!({
                    "name": alias,
                    "configuredTableIdentifier": table_id,
                    "roleArn": format!("arn:aws:iam::{}:role/clean-rooms-batch", account_id()),
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {alias:?}: expected CreateConfiguredTableAssociation 200, got {status} \
             with {associated}"
        );
        association_ids.push(
            associated["configuredTableAssociation"]["id"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("setup {alias:?}: no configuredTableAssociation.id in {associated}")
                })
                .to_string(),
        );
    }

    (collaboration_id, membership_id, association_ids)
}

/// The `name` of every row of one of the answer's two lists, in the order it carries them.
fn names_of(rows: &Value) -> Vec<String> {
    rows.as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| row["name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The type the relation over `table_type` must report for `column`: the one that member of
/// the `TableReference` union declares for it, else [`UNDECLARED_COLUMN_TYPE`]. Read from
/// the SAME reference the create carried, so the expectation cannot drift from the request.
fn expected_column_type(table_type: &str, column: &str) -> String {
    table_reference(table_type)["snowflake"]["tableSchema"]["v1"]
        .as_array()
        .and_then(|columns| {
            columns
                .iter()
                .find(|declared| declared["columnName"].as_str() == Some(column))
        })
        .and_then(|declared| declared["columnType"].as_str())
        .unwrap_or(UNDECLARED_COLUMN_TYPE)
        .to_string()
}

/// One row of the table: what one request names, and which of those names the answer must
/// report as schemas and which as error rows, each in the order the request names them.
struct BatchCase {
    case: String,
    requested: Vec<String>,
    found: Vec<String>,
    missing: Vec<String>,
}

/// The relations the collaboration under test holds: two datasets that declare their
/// columns' types and two that do not, with the allowed-column count varying.
const HELD_RELATIONS: [Relation; 3] = [
    Relation {
        alias: "orders_glue",
        table_type: "GLUE",
        column_count: 2,
    },
    Relation {
        alias: "orders_snowflake",
        table_type: "SNOWFLAKE",
        column_count: 3,
    },
    Relation {
        alias: "orders_athena",
        table_type: "ATHENA",
        column_count: 1,
    },
];

/// The relation contributed and then withdrawn, so a name the service itself minted a
/// relation for still resolves to nothing.
const WITHDRAWN: Relation = Relation {
    alias: "withdrawn_relation",
    table_type: "GLUE",
    column_count: 2,
};

/// A relation only ANOTHER collaboration of the same caller holds: a name identifies one
/// relation within ONE collaboration, so it resolves to nothing through this one.
const ELSEWHERE: Relation = Relation {
    alias: "elsewhere_relation",
    table_type: "SNOWFLAKE",
    column_count: 2,
};

/// RULE: the batch reports one row per requested name, in request order — the relation the
/// collaboration holds under that name, projected as the single read projects it, or an
/// error row carrying that name, the status of the refusal the single read answers, and
/// that read's own sentence.
#[tokio::test]
async fn a_batched_schema_read_answers_every_requested_name_exactly_once() {
    let emulator = Emulator::new();
    let contributed = [
        HELD_RELATIONS[0],
        HELD_RELATIONS[1],
        HELD_RELATIONS[2],
        WITHDRAWN,
    ];
    let (collaboration_id, membership_id, association_ids) =
        given_relations(&emulator, "batch-schema-collab", &contributed).await;

    // The relation whose association is deleted: the alias was minted as a relation of this
    // collaboration and no longer is, so a read of it resolves to nothing the way a
    // never-contributed name does.
    let withdrawn_id = &association_ids[contributed.len() - 1];
    let (status, deleted) = emulator
        .call(
            "DELETE",
            &format!("/memberships/{membership_id}/configuredTableAssociations/{withdrawn_id}"),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "setup: expected DeleteConfiguredTableAssociation 204, got {status} with {deleted}"
    );

    // A relation of ANOTHER collaboration, so one way of missing is "held, but elsewhere".
    given_relations(&emulator, "batch-schema-other-collab", &[ELSEWHERE]).await;

    let held: Vec<String> = HELD_RELATIONS
        .iter()
        .map(|relation| relation.alias.to_string())
        .collect();
    let every_miss: Vec<String> = vec![
        "never_contributed".to_string(),
        WITHDRAWN.alias.to_string(),
        ELSEWHERE.alias.to_string(),
    ];

    // The maximum of twenty-five names the model admits: every held relation, every way of
    // missing, and enough further never-contributed names to fill the list.
    let mut maximum = held.clone();
    maximum.extend(every_miss.iter().cloned());
    let mut filler = Vec::new();
    while maximum.len() < MAX_NAMES {
        let name = format!("absent_{:02}", maximum.len());
        filler.push(name.clone());
        maximum.push(name);
    }

    let mut rows = vec![
        BatchCase {
            case: format!("one name that resolves, {MIN_NAMES} name"),
            requested: vec![held[1].clone()],
            found: vec![held[1].clone()],
            missing: vec![],
        },
        BatchCase {
            case: "every held relation".to_string(),
            requested: held.clone(),
            found: held.clone(),
            missing: vec![],
        },
        BatchCase {
            case: "the held relations in reverse order".to_string(),
            requested: held.iter().rev().cloned().collect(),
            found: held.iter().rev().cloned().collect(),
            missing: vec![],
        },
        BatchCase {
            case: "a held name after a missing one".to_string(),
            requested: vec![every_miss[0].clone(), held[0].clone()],
            found: vec![held[0].clone()],
            missing: vec![every_miss[0].clone()],
        },
        BatchCase {
            case: "held and missing names interleaved".to_string(),
            requested: vec![
                held[0].clone(),
                every_miss[1].clone(),
                held[2].clone(),
                every_miss[2].clone(),
            ],
            found: vec![held[0].clone(), held[2].clone()],
            missing: vec![every_miss[1].clone(), every_miss[2].clone()],
        },
        BatchCase {
            case: "every way a name resolves to nothing".to_string(),
            requested: every_miss.clone(),
            found: vec![],
            missing: every_miss.clone(),
        },
        BatchCase {
            case: format!("the maximum of {MAX_NAMES} names"),
            requested: maximum.clone(),
            found: held.clone(),
            missing: {
                let mut missing = every_miss.clone();
                missing.extend(filler.iter().cloned());
                missing
            },
        },
    ];
    // Each way of missing on its own, so no row's answer depends on the company it keeps.
    for miss in &every_miss {
        rows.push(BatchCase {
            case: format!("the single missing name {miss}"),
            requested: vec![miss.clone()],
            found: vec![],
            missing: vec![miss.clone()],
        });
    }

    for BatchCase {
        case,
        requested,
        found,
        missing,
    } in &rows
    {
        let (status, answer) = emulator.batch_get_schema(&collaboration_id, requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {answer}"
        );
        assert_eq!(
            &names_of(&answer["schemas"]),
            found,
            "case {case:?}: expected the schemas {found:?}, got {answer}"
        );
        assert_eq!(
            &names_of(&answer["errors"]),
            missing,
            "case {case:?}: expected error rows for {missing:?}, got {answer}"
        );
        // Every requested name is answered exactly once, as one row or the other.
        assert_eq!(
            found.len() + missing.len(),
            requested.len(),
            "case {case:?}: expected every requested name answered once, got {answer}"
        );

        for (index, name) in found.iter().enumerate() {
            let (read_status, read) = emulator.read_one_schema(&collaboration_id, name).await;
            assert_eq!(
                read_status, 200,
                "case {case:?}: the single read of {name} answered {read_status} with {read}"
            );
            assert_eq!(
                answer["schemas"][index], read["schema"],
                "case {case:?}: expected the batched {name} to be the single read's schema, \
                 got {answer} against {read}"
            );
        }

        for (index, name) in missing.iter().enumerate() {
            let row = &answer["errors"][index];

            // The refusal the single read of the same name answers — the status the row's
            // code reports and the sentence its message carries, read off that refusal
            // rather than restated here.
            let (refused_status, refused) = emulator.read_one_schema(&collaboration_id, name).await;
            assert_eq!(
                refused_status, 404,
                "case {case:?}: the single read of {name} answered {refused_status} with \
                 {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException for {name}, got {refused}"
            );
            let code = row["code"].as_str().unwrap_or_default();
            assert_eq!(
                code,
                refused_status.to_string(),
                "case {case:?}: expected the code {refused_status} for {name}, got {code:?} \
                 in {row}"
            );
            assert!(
                !code.is_empty() && code.chars().all(|c| c.is_ascii_digit()),
                "case {case:?}: expected the status digits for {name}, got {code:?} in {row}"
            );
            assert_eq!(
                row["message"].as_str(),
                Some(error_message(&refused).as_str()),
                "case {case:?}: expected the single read's sentence for {name}, got {row}"
            );
        }
    }

    // The batched reads changed nothing a later caller sees: every held relation still
    // reads back, the withdrawn one is still gone, and the batch answers the same rows.
    let (status, first) = emulator.batch_get_schema(&collaboration_id, &held).await;
    assert_eq!(
        status, 200,
        "expected BatchGetSchema 200, got {status} with {first}"
    );
    let (status, again) = emulator.batch_get_schema(&collaboration_id, &held).await;
    assert_eq!(
        status, 200,
        "expected the repeated BatchGetSchema 200, got {status} with {again}"
    );
    assert_eq!(
        again["schemas"], first["schemas"],
        "case {:?}: expected the batched read to be unchanged, got {again} against {first}",
        "repeated"
    );
    let (status, withdrawn) = emulator
        .read_one_schema(&collaboration_id, WITHDRAWN.alias)
        .await;
    assert_eq!(
        status, 404,
        "the withdrawn relation must stay withdrawn, got {status} with {withdrawn}"
    );
}

/// RULE: a relation's columns are typed as the dataset behind its configured table declares
/// them, whichever `TableReference` member that is — so a batch that reads a relation over a
/// reference carrying its own schema and one over a reference this service holds no schema
/// of reports each one's own column types, in the order the table allows the columns.
#[tokio::test]
async fn a_batched_schema_reports_each_relations_own_column_types() {
    let emulator = Emulator::new();
    let (collaboration_id, _, _) =
        given_relations(&emulator, "batch-schema-columns", &HELD_RELATIONS).await;

    let requested: Vec<String> = HELD_RELATIONS
        .iter()
        .map(|relation| relation.alias.to_string())
        .collect();
    let (status, answer) = emulator
        .batch_get_schema(&collaboration_id, &requested)
        .await;
    assert_eq!(
        status, 200,
        "expected BatchGetSchema 200, got {status} with {answer}"
    );

    for (index, relation) in HELD_RELATIONS.iter().enumerate() {
        let case = format!(
            "{} over a {} reference",
            relation.alias, relation.table_type
        );
        let columns = answer["schemas"][index]["columns"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no columns in {answer}"))
            .clone();
        assert_eq!(
            columns.len(),
            relation.column_count,
            "case {case:?}: expected one column per allowed column, got {answer}"
        );
        for (position, column) in columns.iter().enumerate() {
            let allowed = COLUMN_NAMES[position];
            assert_eq!(
                column["name"].as_str(),
                Some(allowed),
                "case {case:?}: expected the allowed columns in order, got {answer}"
            );
            let expected = expected_column_type(relation.table_type, allowed);
            assert_eq!(
                column["type"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected {allowed} typed {expected:?}, got {column}"
            );
        }
    }
}

/// RULE: a collaboration-scoped read is refused for a collaboration the caller is no party
/// to, and that decision is about the COLLABORATION, so it refuses the whole batch rather
/// than filling the per-row error list.
#[tokio::test]
async fn a_batched_schema_read_of_an_unreachable_collaboration_is_refused_whole() {
    let emulator = Emulator::new();
    let elsewhere =
        collaboration_owned_elsewhere(&emulator, "batch-schema-not-a-party", None).await;

    let requested = vec!["orders_glue".to_string(), "never_contributed".to_string()];
    let (status, refused) = emulator.batch_get_schema(&elsewhere, &requested).await;
    assert_eq!(
        status, 403,
        "case {:?}: expected the collaboration-scoped refusal, got {status} with {refused}",
        "not a party"
    );
    assert_eq!(
        error_code(&refused),
        "AccessDeniedException",
        "case {:?}: expected AccessDeniedException, got {refused}",
        "not a party"
    );
    assert!(
        refused.get("schemas").is_none() && refused.get("errors").is_none(),
        "case {:?}: a refused batch reports no rows at all, got {refused}",
        "not a party"
    );
}

/// RULE: `names` carries between one and twenty-five names, so a list one past either
/// published bound is refused before any row is answered.
#[tokio::test]
async fn a_batched_schema_read_keeps_its_requested_names_inside_the_declared_bounds() {
    let emulator = Emulator::new();
    let (collaboration_id, _, _) =
        given_relations(&emulator, "batch-schema-bounds", &[HELD_RELATIONS[0]]).await;

    // One past each published bound: an empty list, and one name more than the maximum.
    for count in [MIN_NAMES - 1, MAX_NAMES + 1] {
        let requested: Vec<String> = (0..count).map(|index| format!("absent_{index}")).collect();
        let (status, refused) = emulator
            .batch_get_schema(&collaboration_id, &requested)
            .await;
        assert_eq!(
            status, 400,
            "case {count} names: expected a refusal, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {count} names: expected ValidationException, got {refused}"
        );
    }

    // Each published bound itself is served.
    for count in [MIN_NAMES, MAX_NAMES] {
        let mut requested = vec![HELD_RELATIONS[0].alias.to_string()];
        while requested.len() < count {
            let name = format!("absent_{:02}", requested.len());
            requested.push(name);
        }
        let (status, answer) = emulator
            .batch_get_schema(&collaboration_id, &requested)
            .await;
        assert_eq!(
            status, 200,
            "case {count} names: expected 200, got {status} with {answer}"
        );
        assert_eq!(
            names_of(&answer["schemas"]).len() + names_of(&answer["errors"]).len(),
            count,
            "case {count} names: expected every name answered once, got {answer}"
        );
    }
}
