// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListSchemas`: the relations a collaboration holds, as a listing
//! reports them.
//!
//! The rule under test: a collaboration's relations ARE the configured table associations of
//! its memberships (`crate::state::schemas`), so this listing reports one summary per such
//! association, in the order they reached the collaboration, with every member equal to what
//! a read of that same relation reports; `schemaType` filters that listing by the type each
//! relation reports, so a type none of them has selects none; and a collaboration holding no
//! relation — because it never held one, or because the association that contributed the last
//! one was deleted — lists SUCCESSFULLY with an empty `schemaSummaries`, the required list its
//! output declares.
//!
//! The rows vary what the rule generalises over: how many relations the collaboration holds,
//! the page size (both published bounds of `maxResults` and one past each), the filter
//! value — every type this model publishes, a type it does not publish, and a published type
//! spelled in another case, since the value is compared as the request sent it — and WHICH
//! collaboration the request addresses, since a relation belongs to the one collaboration its
//! membership joined.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{
    account_id, error_code, error_message, minimal_collaboration, Emulator, REGION,
};
use super::cleanrooms_configured_table::create_body;

/// Every value the model publishes for the schema type
/// (`smithy_query(query="shape",shape="SchemaType")`).
const PUBLISHED_SCHEMA_TYPES: [&str; 3] = ["TABLE", "ID_MAPPING_TABLE", "INTERMEDIATE_TABLE"];

/// The type a relation a configured table association contributes reports.
const RELATION_SCHEMA_TYPE: &str = "TABLE";

/// The published bounds of `ListSchemas$maxResults` (`range 1..100`).
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// The members `SchemaSummary` carries, as the model declares them
/// (`smithy_query(query="shape",shape="SchemaSummary")`): the relation's own values, without
/// the ones only a full read carries.
const SUMMARY_MEMBERS: [&str; 11] = [
    "name",
    "type",
    "creatorAccountId",
    "createTime",
    "updateTime",
    "collaborationId",
    "collaborationArn",
    "analysisRuleTypes",
    "analysisMethod",
    "resourceArn",
    "selectedAnalysisMethods",
];

impl Emulator {
    async fn list_schemas(&self, collaboration_id: &str, query: &str) -> (u16, Value) {
        self.call(
            "GET",
            &format!("/collaborations/{collaboration_id}/schemas{query}"),
            None,
        )
        .await
    }

    async fn read_schema(&self, collaboration_id: &str, name: &str) -> (u16, Value) {
        self.call(
            "GET",
            &format!("/collaborations/{collaboration_id}/schemas/{name}"),
            None,
        )
        .await
    }

    async fn delete_configured_table_association(
        &self,
        membership_id: &str,
        association_id: &str,
    ) -> (u16, Value) {
        self.call(
            "DELETE",
            &format!(
                "/memberships/{membership_id}/configuredTableAssociations/{association_id}"
            ),
            None,
        )
        .await
    }
}

/// A collaboration joined by one membership, with `aliases` contributed to it in that order:
/// the collaboration id, the membership id, and the association id of each alias.
async fn given_relations(emulator: &Emulator, aliases: &[&str]) -> (String, String, Vec<String>) {
    given_relations_named(emulator, "schema-listing-collab", aliases).await
}

/// As [`given_relations`], for a collaboration of the given name — so one emulator can hold
/// MORE THAN ONE collaboration, each with relations of its own.
async fn given_relations_named(
    emulator: &Emulator,
    collaboration_name: &str,
    aliases: &[&str],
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

    let mut association_ids = Vec::with_capacity(aliases.len());
    for alias in aliases {
        let (status, table) = emulator
            .create_configured_table(create_body(
                &format!("{collaboration_name}_{alias}_table"),
                "GLUE",
                "DIRECT_QUERY",
                None,
                2,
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
                    "roleArn": format!("arn:aws:iam::{}:role/clean-rooms-listing", account_id()),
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

/// The `name` of every summary of `body`, in the order the listing reported them.
fn listed_names(body: &Value) -> Vec<String> {
    body["schemaSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("no schemaSummaries array in {body}"))
        .iter()
        .map(|summary| summary["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// RULE: the listing reports one summary per relation the collaboration holds, in the order
/// they reached it, and each summary's members are the ones a READ of that relation reports —
/// so a listing and a read of one relation cannot disagree.
#[tokio::test]
async fn list_schemas_reports_every_relation_as_the_read_of_it_does() {
    let emulator = Emulator::new();
    let aliases = ["orders_one", "orders_two", "orders_three"];
    let (collaboration_id, membership_id, association_ids) =
        given_relations(&emulator, &aliases).await;

    let (status, listed) = emulator.list_schemas(&collaboration_id, "").await;
    assert_eq!(
        status, 200,
        "expected ListSchemas 200, got {status} with {listed}"
    );
    assert_eq!(
        listed_names(&listed),
        aliases.to_vec(),
        "case {:?}: expected the relations in creation order, got {listed}",
        "every relation"
    );
    assert_eq!(
        listed["nextToken"],
        Value::Null,
        "case {:?}: a listing that reported everything hands out no token, got {listed}",
        "every relation"
    );

    for (position, alias) in aliases.iter().enumerate() {
        let summary = listed["schemaSummaries"][position].clone();
        let (status, read) = emulator.read_schema(&collaboration_id, alias).await;
        assert_eq!(
            status, 200,
            "case {alias:?}: expected GetSchema 200, got {status} with {read}"
        );
        for member in SUMMARY_MEMBERS {
            assert_eq!(
                summary[member], read["schema"][member],
                "case {alias:?}: expected the summary's {member} to be the read's, got \
                 {summary} against {read}"
            );
        }
        assert_eq!(
            summary["type"].as_str(),
            Some(RELATION_SCHEMA_TYPE),
            "case {alias:?}: a relation a configured table association contributes is a \
             {RELATION_SCHEMA_TYPE}, got {summary}"
        );
        assert_eq!(
            summary["resourceArn"].as_str(),
            Some(
                format!(
                    "arn:aws:cleanrooms:{REGION}:{}:membership/{membership_id}/configuredtableassociation/{}",
                    account_id(),
                    association_ids[position]
                )
                .as_str()
            ),
            "case {alias:?}: expected the association's own ARN, got {summary}"
        );
    }

    // A read changes nothing about what the next caller sees.
    let (status, again) = emulator.list_schemas(&collaboration_id, "").await;
    assert_eq!(
        status, 200,
        "expected the repeated ListSchemas 200, got {status} with {again}"
    );
    assert_eq!(
        again["schemaSummaries"], listed["schemaSummaries"],
        "case {:?}: expected the listing to be unchanged, got {again}",
        "repeated"
    );
}

/// RULE: `schemaType` filters the listing by the type each relation reports — the value
/// compared as the request sent it — so every relation shows under the type it has, and a
/// type none of them has (including one this model does not publish, which the service serves
/// rather than refuses) selects none while the call still succeeds.
#[tokio::test]
async fn list_schemas_filters_on_the_requested_schema_type() {
    let emulator = Emulator::new();
    let aliases = ["filtered_one", "filtered_two"];
    let (collaboration_id, _, _) = given_relations(&emulator, &aliases).await;

    // Every published value, a type the published set does not hold, and a published value
    // spelled in another case.
    let mut cases: Vec<(String, Vec<String>)> = PUBLISHED_SCHEMA_TYPES
        .iter()
        .map(|schema_type| {
            let selected = match *schema_type == RELATION_SCHEMA_TYPE {
                true => aliases.iter().map(|alias| alias.to_string()).collect(),
                false => Vec::new(),
            };
            ((*schema_type).to_string(), selected)
        })
        .collect();
    cases.push(("VIEW".to_string(), Vec::new()));
    cases.push((RELATION_SCHEMA_TYPE.to_ascii_lowercase(), Vec::new()));

    for (schema_type, expected) in &cases {
        let (status, listed) = emulator
            .list_schemas(&collaboration_id, &format!("?schemaType={schema_type}"))
            .await;
        assert_eq!(
            status, 200,
            "case {schema_type:?}: expected ListSchemas 200, got {status} with {listed}"
        );
        assert_eq!(
            &listed_names(&listed),
            expected,
            "case {schema_type:?}: expected {expected:?}, got {listed}"
        );
    }
}

/// RULE: the listing pages by `maxResults`, a token resumes at the row after the page it was
/// handed out with, and the page size stays inside the range the model declares for it — a
/// size one past either published bound is refused, which is the requirement the admitted
/// filter value above does not relax.
#[tokio::test]
async fn list_schemas_pages_every_relation_exactly_once() {
    let emulator = Emulator::new();
    let aliases = ["paged_one", "paged_two", "paged_three"];
    let (collaboration_id, _, _) = given_relations(&emulator, &aliases).await;

    // Both published bounds of `maxResults`, and a size between them.
    for page_size in [MIN_MAX_RESULTS, 2, MAX_MAX_RESULTS] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let query = match token.as_deref() {
                Some(token) => format!("?maxResults={page_size}&nextToken={token}"),
                None => format!("?maxResults={page_size}"),
            };
            let (status, listed) = emulator.list_schemas(&collaboration_id, &query).await;
            assert_eq!(
                status, 200,
                "case maxResults={page_size}: expected ListSchemas 200, got {status} \
                 with {listed}"
            );
            let page = listed_names(&listed);
            assert!(
                page.len() <= page_size as usize,
                "case maxResults={page_size}: expected at most {page_size} rows, got {listed}"
            );
            walked.extend(page);
            token = listed["nextToken"].as_str().map(|token| token.to_string());
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked,
            aliases.to_vec(),
            "case maxResults={page_size}: expected every relation exactly once, got {walked:?}"
        );
    }

    // One past each published bound is outside the declared range.
    for page_size in [MIN_MAX_RESULTS - 1, MAX_MAX_RESULTS + 1] {
        let (status, refused) = emulator
            .list_schemas(&collaboration_id, &format!("?maxResults={page_size}"))
            .await;
        assert_eq!(
            status, 400,
            "case maxResults={page_size}: expected a refusal, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case maxResults={page_size}: expected ValidationException, got {refused}"
        );
    }

    // A token this listing never handed out names no row to resume at.
    let (status, refused) = emulator
        .list_schemas(&collaboration_id, "?nextToken=bm90LWEtdG9rZW4=")
        .await;
    assert_eq!(
        status, 400,
        "case {:?}: expected a refusal, got {status} with {refused}",
        "an unknown token"
    );
}

/// RULE: a relation leaves the collaboration with the association that contributes it, so
/// after the delete the listing no longer reports it and a read of it is the modelled 404 —
/// and a collaboration left holding no relation lists successfully with an EMPTY
/// `schemaSummaries`, which is what its required output member carries.
#[tokio::test]
async fn deleting_the_association_withdraws_its_relation_from_the_listing() {
    let emulator = Emulator::new();
    let aliases = ["withdrawn_one", "withdrawn_two"];
    let (collaboration_id, membership_id, association_ids) =
        given_relations(&emulator, &aliases).await;

    // Each relation is withdrawn in turn: the listing reports exactly the ones still
    // contributed, down to none at all.
    for (position, alias) in aliases.iter().enumerate() {
        let (status, deleted) = emulator
            .delete_configured_table_association(&membership_id, &association_ids[position])
            .await;
        assert_eq!(
            status, 204,
            "case {alias:?}: expected DeleteConfiguredTableAssociation 204, got {status} \
             with {deleted}"
        );

        let (status, listed) = emulator.list_schemas(&collaboration_id, "").await;
        assert_eq!(
            status, 200,
            "case {alias:?}: expected ListSchemas 200, got {status} with {listed}"
        );
        let expected: Vec<String> = aliases[position + 1..]
            .iter()
            .map(|alias| alias.to_string())
            .collect();
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {alias:?}: expected {expected:?} still contributed, got {listed}"
        );
        assert!(
            listed["schemaSummaries"].is_array(),
            "case {alias:?}: `schemaSummaries` is required, so it is present even when \
             empty, got {listed}"
        );

        // And the relation the delete withdrew is unreadable, in the modelled refusal.
        let (status, read) = emulator.read_schema(&collaboration_id, alias).await;
        assert_eq!(
            status, 404,
            "case {alias:?}: expected GetSchema 404 after the delete, got {status} with {read}"
        );
        assert_eq!(
            error_code(&read),
            "ResourceNotFoundException",
            "case {alias:?}: expected ResourceNotFoundException, got {read}"
        );
        assert_eq!(
            error_message(&read),
            format!(
                "No such schema with collaborationId: {collaboration_id} and name: {alias}"
            ),
            "case {alias:?}: expected the schema-not-found sentence, got {read}"
        );
    }

    // The collaboration now holds no relation at all, and still lists successfully.
    let (status, listed) = emulator.list_schemas(&collaboration_id, "").await;
    assert_eq!(
        status, 200,
        "case {:?}: expected ListSchemas 200, got {status} with {listed}",
        "no relation left"
    );
    assert_eq!(
        listed["schemaSummaries"],
        json!([]),
        "case {:?}: expected an empty list, got {listed}",
        "no relation left"
    );
}

/// RULE: a relation reaches a collaboration through a membership IN that collaboration, so a
/// listing reports the relations of the collaboration the request ADDRESSES and no others —
/// even where two collaborations each hold a relation under the SAME name, since a name
/// identifies one relation within ONE collaboration and resolves there to that
/// collaboration's own association.
#[tokio::test]
async fn list_schemas_reports_only_the_addressed_collaborations_relations() {
    /// A relation name each collaboration below holds one of.
    const SHARED: &str = "shared_relation";

    let emulator = Emulator::new();
    // Two collaborations of the same caller, differing in how many relations they hold and
    // in whether a relation of theirs is named like one of the other's.
    let (first_id, first_membership, first_associations) =
        given_relations_named(&emulator, "schema-listing-first", &[SHARED, "only_in_first"]).await;
    let (second_id, second_membership, second_associations) =
        given_relations_named(&emulator, "schema-listing-second", &[SHARED]).await;

    for (label, collaboration_id, membership_id, association_ids, expected) in [
        (
            "two relations, the first of them shared",
            &first_id,
            &first_membership,
            &first_associations,
            vec![SHARED, "only_in_first"],
        ),
        (
            "one relation, shared",
            &second_id,
            &second_membership,
            &second_associations,
            vec![SHARED],
        ),
    ] {
        let (status, listed) = emulator.list_schemas(collaboration_id, "").await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected ListSchemas 200, got {status} with {listed}"
        );
        assert_eq!(
            listed_names(&listed),
            expected
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<String>>(),
            "case {label:?}: expected only this collaboration's relations, got {listed}"
        );

        // The shared relation this listing reports is THIS collaboration's own.
        let summary = listed["schemaSummaries"][0].clone();
        assert_eq!(
            summary["collaborationId"].as_str(),
            Some(collaboration_id.as_str()),
            "case {label:?}: expected the addressed collaboration, got {summary}"
        );
        let own_arn = format!(
            "arn:aws:cleanrooms:{REGION}:{}:membership/{membership_id}/configuredtableassociation/{}",
            account_id(),
            association_ids[0]
        );
        assert_eq!(
            summary["resourceArn"].as_str(),
            Some(own_arn.as_str()),
            "case {label:?}: expected this collaboration's own association, got {summary}"
        );

        // And a read of that name in this collaboration resolves to the same relation.
        let (status, read) = emulator.read_schema(collaboration_id, SHARED).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetSchema 200, got {status} with {read}"
        );
        assert_eq!(
            read["schema"]["resourceArn"].as_str(),
            Some(own_arn.as_str()),
            "case {label:?}: expected the read to resolve the listed relation, got {read}"
        );
    }
}
