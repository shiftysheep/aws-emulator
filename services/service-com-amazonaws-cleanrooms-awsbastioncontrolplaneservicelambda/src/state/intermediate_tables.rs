// SPDX-License-Identifier: CC0-1.0

//! The INTERMEDIATE TABLES a membership holds.
//!
//! An intermediate table is "created in a membership" and "owned by the member with the
//! CAN_QUERY ability" (`smithy_query(query="doc",shape="CreateIntermediateTable")`), so it is a
//! sub-resource of ONE membership, addressed under it by every operation that reaches one, and
//! created only by the account the collaboration granted that ability.
//!
//! What is stored is the modelled [`IntermediateTable`] as-is, like every other membership
//! sub-resource of this service: every one of its members is absolute (nothing about it depends
//! on who is asking), so a read reports it without deriving anything per caller. The members a
//! table carries only once an analysis has RUN over it — its `schema`, which
//! `IntermediateTable$schema` documents as "available after the table has been successfully
//! populated", its active `intermediateTableVersion` and the base tables that version read —
//! are therefore absent on a table nothing has populated yet, rather than asserted empty.
//!
//! Insertion order is kept in `intermediate_table_order`, like every other resource of this
//! service, so a listing pages deterministically; `intermediate_table_by_name` is the index that
//! makes a repeat create under one name a conflict rather than a second resource.

use super::*;

use crate::ops::types::{
    IntermediateTable, IntermediateTableColumn, IntermediateTableSummary,
    PopulationAnalysisConfiguration,
};

/// The largest number of intermediate tables the store holds, for the same reason as
/// [`MAX_COLLABORATIONS`]: `CreateIntermediateTable` is the only operation that adds one, every
/// one it adds lives for the life of the process so `GetIntermediateTable` can still answer for
/// it, and past the cap the service answers the `ServiceQuotaExceededException` (HTTP 402)
/// `CreateIntermediateTable` declares. The number is the EMULATOR's own bound, not a published
/// AWS default.
pub const MAX_INTERMEDIATE_TABLES: usize = 5_000;

/// The `IntermediateTableStatus` a table that has only been CREATED reports (model shape
/// `IntermediateTableStatus`: CREATED | POPULATE_STARTED | POPULATE_SUCCESS | POPULATE_FAILED |
/// DISALLOWED_BY_DATA_PROVIDER | BASE_TABLE_REMOVED | RETENTION_PERIOD_EXPIRED).
///
/// The catalog's other six statuses are reached by something happening TO the table — a
/// population analysis being started and settling, the data provider disallowing it, a base
/// table going away, the retention period running out — so a table a create has just minted
/// stays in this one until one of those does. Nothing the clock owes moves it: populating the
/// table is a call (`PopulateIntermediateTable`), not a transition.
pub const INTERMEDIATE_TABLE_STATUS_CREATED: &str = "CREATED";

/// The input member whose value identifies the analysis that populates the table, named as a
/// refusal about that member names it.
pub const POPULATION_ANALYSIS_SQL_MEMBER: &str = "populationAnalysisConfiguration.sqlParameters";

/// The retention a created intermediate table reports when the create states none.
///
/// `CreateIntermediateTable$retentionInDays` ("the number of days to retain populated data
/// versions", `@range` 1..365) is optional, while `IntermediateTable$retentionInDays` is "the
/// number of days that populated data is retained before expiring" — the lifetime the service
/// will actually expire populated data by. A table therefore always HAS a retention: a create
/// that names one keeps that value, and one that names none is created at the service's own
/// default rather than with the lifetime of its materialized data left unstated. Thirty days is
/// that default, inside the member's modelled range.
pub const DEFAULT_RETENTION_IN_DAYS: i32 = 30;

/// The input member a refusal about the columns an update restates names.
pub const INTERMEDIATE_TABLE_COLUMNS_MEMBER: &str = "columns";

/// `arn:aws:cleanrooms:<region>:<account>:membership/<membership id>/intermediatetable/<id>`,
/// the form the model's `IntermediateTableArn` pattern declares — a table is a sub-resource of
/// the membership it was created under, so its ARN is nested in that membership's.
pub fn intermediate_table_arn(region: &str, membership_id: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("membership/{membership_id}/intermediatetable/{id}"),
    )
}

/// The message `CreateIntermediateTable` reports when the membership already holds a table under
/// the name the request carries.
///
/// The display name identifies a table within its membership, so the conflict is reported as the
/// stored table already existing in that membership — in the one sentence every
/// membership-scoped create of this service reports
/// ([`resource_exists_in_membership_message`]), with the id the service minted for the table that
/// is in the way read from the store. The resource CLASS in that sentence is
/// [`INTERMEDIATE_TABLE_CONFLICT_CLASS`].
pub fn intermediate_table_exists_message(intermediate_table_id: &str, membership_id: &str) -> String {
    resource_exists_in_membership_message(
        &resource_with_id(INTERMEDIATE_TABLE_CONFLICT_CLASS, intermediate_table_id),
        membership_id,
    )
}

/// How a conflict about an intermediate table names the resource class that is in the way.
///
/// UNVERIFIED against the model: the `ResourceType` catalog names no intermediate table at all
/// (`smithy_query(query="shape",shape="ResourceType")`), and no documentation of the operation
/// states the sentence, so this class name is the wording the service states such a conflict by
/// rather than a quote from the model — a later reader should treat it as a choice, not a
/// published value.
const INTERMEDIATE_TABLE_CONFLICT_CLASS: &str = "IntermediateTableItem";

/// The message every operation that addresses a stored intermediate table reports when the
/// identifier names none under the membership in the path.
///
/// The sentence names the resource class, then the membership the lookup was scoped to, and
/// closes with the remediation that would let the call through: `The intermediate table: <id>
/// does not exist for membership: <id>. Confirm the intermediate table exists and try again.` —
/// the frame this service states every missing membership sub-resource in, the one
/// [`id_mapping_table_not_found_message`] carries for the same kind of miss. Everything but the
/// two identifiers is fixed text, and the two are the request's own identifiers, verbatim, in
/// that order: a table is a sub-resource of ONE membership, so the membership is what says the
/// lookup failed in that membership's namespace rather than that the id exists nowhere.
pub fn intermediate_table_not_found_message(
    intermediate_table_id: &str,
    membership_id: &str,
) -> String {
    format!(
        "The intermediate table: {intermediate_table_id} does not exist for membership: \
         {membership_id}. Confirm the intermediate table exists and try again."
    )
}

/// Why `configuration` identifies no single analysis to populate the table with, or `None` when
/// it identifies exactly one.
///
/// `PopulationAnalysisSqlParameters` carries the SQL either inline (`queryString`) or by
/// reference (`analysisTemplateArn`) and BOTH members are optional in the shape, so a
/// configuration naming neither, or both, identifies no one analysis. The rule is the one
/// [`sql_analysis_selection_refusal`] states for every shape of this service that carries the
/// pair, so this adds only what the analysis is FOR. The job variant states its reference in a
/// required member, so the model already settles it.
pub fn population_analysis_refusal(
    configuration: &PopulationAnalysisConfiguration,
) -> Option<SqlAnalysisSelection> {
    let PopulationAnalysisConfiguration::sqlParameters(sql) = configuration else {
        return None;
    };
    sql_analysis_selection_refusal(
        sql.query_string.as_deref(),
        sql.analysis_template_arn.as_deref(),
        POPULATION_ANALYSIS_SQL_MEMBER,
        "the analysis that populates the intermediate table",
    )
}

/// Why the columns `restated` cannot be retyped on `table`, or `None` when every one of them
/// names a column the table holds.
///
/// `UpdateIntermediateTable$columns` is "the list of columns with updated type definitions. Only
/// the type of existing columns can be updated", so a restated column is resolved by NAME
/// against the table's OWN columns — the ones `IntermediateTableSchema$columns` holds, which
/// `IntermediateTable$schema` documents as "available after the table has been successfully
/// populated". That splits the refusal in two: a table nothing has populated holds no column at
/// all, so the whole request asks for something only a population can make
/// ([`intermediate_table_not_populated_message`]), while a populated table holds a known set and
/// the refusal is about the names that are not in it
/// ([`intermediate_table_column_not_found_message`]). A request restating no column at all asks
/// for no retyping, so neither applies.
pub fn intermediate_table_column_refusal(
    table: &IntermediateTable,
    restated: &[IntermediateTableColumn],
) -> Option<String> {
    if restated.is_empty() {
        return None;
    }
    let held: Vec<&str> = table
        .schema
        .iter()
        .flat_map(|schema| schema.columns.iter())
        .map(|column| column.name.as_str())
        .collect();
    if held.is_empty() {
        return Some(intermediate_table_not_populated_message(&table.id));
    }
    let unknown: Vec<String> = restated
        .iter()
        .filter(|column| !held.contains(&column.name.as_str()))
        .map(|column| column.name.clone())
        .collect();
    if unknown.is_empty() {
        return None;
    }
    Some(intermediate_table_column_not_found_message(
        &table.id, &unknown,
    ))
}

/// The message an update reports when it restates columns of a table that holds none yet.
///
/// The sentence states what cannot be done, why, and the call that would make it possible: `You
/// can't update columns for intermediate table <id> because it has not been populated yet.
/// Populate the table first, then update column types.` Everything but the identifier is fixed
/// text, and the identifier is the table the update addressed.
pub fn intermediate_table_not_populated_message(intermediate_table_id: &str) -> String {
    format!(
        "You can't update columns for intermediate table {intermediate_table_id} because it has \
         not been populated yet. Populate the table first, then update column types."
    )
}

/// The message an update reports when it restates a column a POPULATED table holds none of.
///
/// UNVERIFIED: no documentation of `UpdateIntermediateTable` states this sentence, so it is the
/// wording the emulator refuses such a column by rather than a quoted published one — a later
/// reader should treat it as a choice. What it states is the documented rule: only the type of a
/// column the table already has can be updated, so the refusal names the columns that are not
/// the table's and the table they were restated on.
pub fn intermediate_table_column_not_found_message(
    intermediate_table_id: &str,
    unknown: &[String],
) -> String {
    format!(
        "The intermediate table: {intermediate_table_id} has no column: {}. Only the type of \
         existing columns can be updated.",
        unknown.join(", ")
    )
}

/// Write the type each column of `restated` states onto the column of that name in `table`'s
/// schema, leaving every other column, and every column the schema holds that the update does
/// not restate, as it was.
///
/// "Only the type of existing columns can be updated": the NAME is what resolves a restated
/// column to a stored one, so a name the schema does not hold writes nothing (the caller refuses
/// such a request through [`unknown_intermediate_table_columns`] before reaching here).
pub fn retype_intermediate_table_columns(
    table: &mut IntermediateTable,
    restated: &[IntermediateTableColumn],
) {
    let Some(schema) = table.schema.as_mut() else {
        return;
    };
    for column in schema.columns.iter_mut() {
        if let Some(update) = restated.iter().find(|stated| stated.name == column.name) {
            column.r#type = update.r#type.clone();
        }
    }
}

/// The modelled `IntermediateTableSummary` for a stored table: the same resource projected onto
/// the summary shape, which carries every member of the table that identifies it, places it and
/// states its condition, and drops what only the full read carries (its description's
/// neighbours: the KMS key, the population analysis configuration, the child resources, the base
/// tables, the active version, the status reason and the column schema).
pub fn intermediate_table_summary(table: &IntermediateTable) -> IntermediateTableSummary {
    IntermediateTableSummary {
        id: table.id.clone(),
        arn: table.arn.clone(),
        name: table.name.clone(),
        description: table.description.clone(),
        membership_arn: table.membership_arn.clone(),
        membership_id: table.membership_id.clone(),
        collaboration_arn: table.collaboration_arn.clone(),
        collaboration_id: table.collaboration_id.clone(),
        create_time: table.create_time,
        update_time: table.update_time,
        status: table.status.clone(),
        retention_in_days: table.retention_in_days,
        analysis_rule_types: table.analysis_rule_types.clone(),
    }
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The table `membership_id` holds under `name`, if any. The display name is the label a
    /// membership's intermediate tables are told apart by, so two of one membership cannot share
    /// one.
    pub fn intermediate_table_named(
        &self,
        membership_id: &str,
        name: &str,
    ) -> Option<&IntermediateTable> {
        let id = self
            .intermediate_table_by_name
            .get(&(membership_id.to_string(), name.to_string()))?;
        self.intermediate_tables.get(id)
    }

    /// The table `id` names, scoped to `membership_id`: a table is a sub-resource of exactly one
    /// membership, so one of another membership names nothing here.
    pub fn intermediate_table_in(&self, membership_id: &str, id: &str) -> Option<&IntermediateTable> {
        self.intermediate_tables
            .get(id)
            .filter(|table| table.membership_id == membership_id)
    }

    /// Every table of `membership_id` in creation order — the order a listing pages in.
    pub fn intermediate_tables_of_membership(&self, membership_id: &str) -> Vec<&IntermediateTable> {
        self.intermediate_table_order
            .iter()
            .filter_map(|id| self.intermediate_tables.get(id))
            .filter(|table| table.membership_id == membership_id)
            .collect()
    }

    /// Store `table` and index it by the name its membership holds it under.
    pub fn insert_intermediate_table(&mut self, table: IntermediateTable) {
        let id = table.id.clone();
        self.intermediate_table_by_name
            .insert((table.membership_id.clone(), table.name.clone()), id.clone());
        self.intermediate_tables.insert(id.clone(), table);
        self.intermediate_table_order.push(id);
    }

    /// Drop the intermediate table `id` — the record, its order entry, its name index entry and
    /// its tags — and answer whether one was held.
    pub fn remove_intermediate_table(&mut self, id: &str) -> bool {
        let Some(table) = self.intermediate_tables.remove(id) else {
            return false;
        };
        self.intermediate_table_order.retain(|held| held != id);
        // The uniqueness entry goes with the record, so the membership can hold a new table
        // under this name afterwards.
        self.intermediate_table_by_name
            .remove(&(table.membership_id.clone(), table.name.clone()));
        // Tags are keyed by the resource's ARN, so they go with the resource rather than staying
        // reachable through an ARN nothing is stored at.
        self.tags.remove(&table.arn);
        // A version is a version OF this table, so the populated data goes with it rather than
        // staying behind ([`Self::remove_intermediate_table_versions_of`]).
        self.remove_intermediate_table_versions_of(id);
        // An analysis rule is addressed under the table it belongs to, so it goes with the table
        // rather than staying reachable through an identifier nothing is stored at.
        self.remove_intermediate_table_analysis_rules_of(id);
        true
    }

    /// Drop every intermediate table of `membership_id`.
    ///
    /// A table is a sub-resource of ONE membership (every operation that addresses one does so
    /// under that membership), so it is not reachable once the membership is gone: it goes with
    /// it rather than staying behind, counting against the store's cap, holding its tags alive
    /// and being served by a membership-scoped listing. The same rule the ID mapping tables of a
    /// membership follow ([`Self::remove_id_mapping_tables_of`]).
    pub fn remove_intermediate_tables_of(&mut self, membership_id: &str) {
        let ids: Vec<String> = self
            .intermediate_tables
            .values()
            .filter(|table| table.membership_id == membership_id)
            .map(|table| table.id.clone())
            .collect();
        for id in ids {
            self.remove_intermediate_table(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{json, Value};

    use crate::state::test_emulator::{at, error_code, error_message, Emulator};
    use crate::state::{caller_account_id, membership_not_found_message};

    /// A collaboration whose creator holds `abilities`, and the creator's membership in it, as
    /// every row below needs.
    async fn collaboration_and_membership(
        emulator: &Emulator,
        name: &str,
        abilities: &[&str],
    ) -> (String, String) {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "intermediate-owner",
                    "creatorMemberAbilities": abilities,
                    "members": [],
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateCollaboration({name:?}) answered {collaboration}"
        );
        let collaboration_id = at(&collaboration, "/collaboration/id").to_string();

        let (status, membership) = emulator
            .cleanrooms(
                "POST",
                "/memberships",
                Some(json!({
                    "collaborationIdentifier": collaboration_id,
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(status, 200, "CreateMembership answered {membership}");
        let membership_id = at(&membership, "/membership/id").to_string();
        (collaboration_id, membership_id)
    }

    /// Create one intermediate table in `membership_id`.
    async fn create(emulator: &Emulator, membership_id: &str, body: Value) -> (u16, Value) {
        emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/intermediateTables"),
                Some(body),
            )
            .await
    }

    /// Read one intermediate table back through `GetIntermediateTable`.
    async fn get(emulator: &Emulator, membership_id: &str, table_id: &str) -> (u16, Value) {
        emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/intermediateTables/{table_id}"),
                None,
            )
            .await
    }

    /// A create persists the table it reports, whichever shape the request takes: the response is
    /// the stored resource, and a read of the same identifier reports it unchanged.
    ///
    /// The rows differ along everything the create generalises over — which member of the
    /// `PopulationAnalysisConfiguration` union names the analysis, whether the optional
    /// description, KMS key, retention and tags are carried, and the published bounds of
    /// `retentionInDays` (range 1..365, from
    /// `smithy_query(query="operation",operation="CreateIntermediateTable")`).
    #[tokio::test]
    async fn create_persists_the_intermediate_table_a_read_reports() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-create", &["CAN_QUERY"]).await;
        let template_arn = format!(
            "arn:aws:cleanrooms:us-east-1:{}:membership/{membership_id}/analysistemplate/{}",
            ::engine::emulator_account_id(),
            "11111111-1111-1111-1111-111111111111"
        );

        struct Row {
            label: &'static str,
            body: Value,
            description: Option<&'static str>,
            kms_key_arn: Option<&'static str>,
            retention_in_days: Option<i64>,
            /// The tags the create persists for this row, as a sorted map — empty for a row
            /// that carries none.
            tags: BTreeMap<String, String>,
        }

        let rows = vec![
            Row {
                label: "sql query string only",
                body: json!({
                    "name": "inline sql",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "queryString": "SELECT a FROM people" }
                    },
                }),
                description: None,
                kms_key_arn: None,
                // A create that names no retention gets the service's default, so the lifetime
                // populated data expires by is stated on every table.
                retention_in_days: Some(super::DEFAULT_RETENTION_IN_DAYS as i64),
                tags: BTreeMap::new(),
            },
            Row {
                label: "sql by analysis template reference, every option carried",
                body: json!({
                    "name": "sql by reference",
                    "description": "the reference row",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "analysisTemplateArn": template_arn }
                    },
                    "kmsKeyArn": "arn:aws:kms:us-east-1:111122223333:key/abc-123",
                    "retentionInDays": 365,
                    "tags": { "owner": "analytics", "env": "test" },
                }),
                description: Some("the reference row"),
                kms_key_arn: Some("arn:aws:kms:us-east-1:111122223333:key/abc-123"),
                retention_in_days: Some(365),
                tags: BTreeMap::from([
                    ("owner".to_string(), "analytics".to_string()),
                    ("env".to_string(), "test".to_string()),
                ]),
            },
            Row {
                label: "job parameters, retention at the lower bound",
                body: json!({
                    "name": "job analysis",
                    "populationAnalysisConfiguration": {
                        "jobParameters": { "analysisTemplateArn": template_arn }
                    },
                    "retentionInDays": 1,
                }),
                description: None,
                kms_key_arn: None,
                retention_in_days: Some(1),
                tags: BTreeMap::new(),
            },
        ];

        for row in &rows {
            let label = row.label;
            let name = row.body["name"].as_str().expect("the row's name").to_string();
            let (status, created) = create(&emulator, &membership_id, row.body.clone()).await;
            assert_eq!(status, 200, "case {label:?}: create answered {created}");

            let table = &created["intermediateTable"];
            let id = at(table, "/id").to_string();
            assert_eq!(
                id.len(),
                36,
                "case {label:?}: the id must be a UUID, got {id:?}"
            );
            assert_eq!(
                at(table, "/arn"),
                format!(
                    "arn:aws:cleanrooms:us-east-1:{}:membership/{membership_id}/intermediatetable/{id}",
                    ::engine::emulator_account_id()
                ),
                "case {label:?}: the ARN must nest the table in its membership, got {table}"
            );
            assert_eq!(
                at(table, "/name"),
                name,
                "case {label:?}: the created table must carry the requested name, got {table}"
            );
            assert_eq!(
                at(table, "/membershipId"),
                membership_id,
                "case {label:?}: the table must report its membership, got {table}"
            );
            assert_eq!(
                at(table, "/collaborationId"),
                collaboration_id,
                "case {label:?}: the table must report its collaboration, got {table}"
            );
            assert_eq!(
                at(table, "/status"),
                "CREATED",
                "case {label:?}: a table nothing has populated is CREATED, got {table}"
            );
            assert_eq!(
                table.get("description").and_then(Value::as_str),
                row.description,
                "case {label:?}: expected description {:?}, got {table}",
                row.description
            );
            assert_eq!(
                table.get("kmsKeyArn").and_then(Value::as_str),
                row.kms_key_arn,
                "case {label:?}: expected kmsKeyArn {:?}, got {table}",
                row.kms_key_arn
            );
            assert_eq!(
                table.get("retentionInDays").and_then(Value::as_i64),
                row.retention_in_days,
                "case {label:?}: expected retentionInDays {:?}, got {table}",
                row.retention_in_days
            );
            assert_eq!(
                table["populationAnalysisConfiguration"],
                row.body["populationAnalysisConfiguration"],
                "case {label:?}: the table must report the analysis it was configured with, got \
                 {table}"
            );
            assert!(
                table.get("schema").is_none() && table.get("intermediateTableVersion").is_none(),
                "case {label:?}: a table nothing has populated reports no schema and no active \
                 version, got {table}"
            );

            // The response is the PERSISTED resource: a read of the same identifier reports it.
            let (status, read) = get(&emulator, &membership_id, &id).await;
            assert_eq!(status, 200, "case {label:?}: get answered {read}");
            assert_eq!(
                read["intermediateTable"], *table,
                "case {label:?}: the read must report the created table, got {read}"
            );

            // The tags the create carried are persisted in the ONE ARN-keyed tag set the
            // tagging slice reads and writes, under the ARN the service minted for the table —
            // so the create's tags and a later tag write are one set and not two. The table is
            // a resource that slice resolves at that ARN, like every other kind this service
            // persists an ARN for.
            let arn = at(table, "/arn").to_string();
            let store = emulator.store();
            let (held, stored_tags) = {
                let guard = store.lock();
                (
                    guard.holds_resource_at_arn(&arn),
                    BTreeMap::from_iter(guard.tags_of(&arn)),
                )
            };
            assert!(
                held,
                "case {label:?}: the tagging slice must resolve the created table at {arn}"
            );
            assert_eq!(
                stored_tags, row.tags,
                "case {label:?}: expected the tags the create carried, got {stored_tags:?}"
            );
        }

        // Each row is one stored table of the membership, in creation order.
        let stored = emulator.store();
        let held: Vec<String> = stored
            .lock()
            .intermediate_tables_of_membership(&membership_id)
            .iter()
            .map(|table| table.name.clone())
            .collect();
        assert_eq!(
            held,
            vec![
                "inline sql".to_string(),
                "sql by reference".to_string(),
                "job analysis".to_string()
            ],
            "the membership must hold one table per create, in creation order, got {held:?}"
        );
    }

    /// The name identifies a table within its membership, so a second create under a name the
    /// membership already holds is refused as a conflict instead of minting a second table — and
    /// the same name in ANOTHER membership is a different table.
    #[tokio::test]
    async fn a_repeat_name_in_one_membership_is_a_conflict() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-conflict", &["CAN_QUERY"]).await;
        let (_, other_membership_id) =
            collaboration_and_membership(&emulator, "intermediate-conflict-other", &["CAN_QUERY"])
                .await;

        let body = json!({
            "name": "shared name",
            "populationAnalysisConfiguration": {
                "sqlParameters": { "queryString": "SELECT a FROM people" }
            },
        });

        let (status, created) = create(&emulator, &membership_id, body.clone()).await;
        assert_eq!(status, 200, "the first create answered {created}");
        let first_id = at(&created["intermediateTable"], "/id").to_string();

        let (status, refused) = create(&emulator, &membership_id, body.clone()).await;
        assert_eq!(status, 409, "the repeat create answered {refused}");
        assert_eq!(
            error_code(&refused),
            "ConflictException",
            "the repeat create must be a conflict, got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            format!(
                "The IntermediateTableItem with id: {first_id}: with membership id: \
                 {membership_id} already exists."
            ),
            "the conflict must name the stored table that is in the way, got {refused}"
        );
        assert_eq!(
            refused.get("resourceId").and_then(Value::as_str),
            Some(first_id.as_str()),
            "the conflict must carry the stored table's id, got {refused}"
        );

        // The same name under another membership is another table, not a conflict.
        let (status, elsewhere) = create(&emulator, &other_membership_id, body).await;
        assert_eq!(
            status, 200,
            "the same name in another membership answered {elsewhere}"
        );
        assert_ne!(
            at(&elsewhere["intermediateTable"], "/id"),
            first_id,
            "the table of the other membership must be its own resource, got {elsewhere}"
        );
    }

    /// Every way a create can fail to name a table this service can store, and the refusal each
    /// one answers.
    #[tokio::test]
    async fn a_create_that_names_no_storable_table_is_refused() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-refusals", &["CAN_QUERY"]).await;
        let unknown_membership = "00000000-0000-0000-0000-000000000000";

        // `(case label, the membership addressed, the request body, the status and error code
        // it must answer)`.
        let rows: Vec<(&str, String, Value, u16, &str)> = vec![
            (
                "unknown membership",
                unknown_membership.to_string(),
                json!({
                    "name": "orphan",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "queryString": "SELECT a FROM people" }
                    },
                }),
                404,
                "ResourceNotFoundException",
            ),
            (
                "sql parameters naming neither query nor template",
                membership_id.clone(),
                json!({
                    "name": "no analysis",
                    "populationAnalysisConfiguration": { "sqlParameters": {} },
                }),
                400,
                "ValidationException",
            ),
            (
                "sql parameters naming both query and template",
                membership_id.clone(),
                json!({
                    "name": "two analyses",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": {
                            "queryString": "SELECT a FROM people",
                            "analysisTemplateArn": format!(
                                "arn:aws:cleanrooms:us-east-1:{}:membership/{membership_id}/analysistemplate/11111111-1111-1111-1111-111111111111",
                                ::engine::emulator_account_id()
                            ),
                        }
                    },
                }),
                400,
                "ValidationException",
            ),
            (
                "retention below the modelled range",
                membership_id.clone(),
                json!({
                    "name": "retention zero",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "queryString": "SELECT a FROM people" }
                    },
                    "retentionInDays": 0,
                }),
                400,
                "ValidationException",
            ),
            (
                "retention past the modelled range",
                membership_id.clone(),
                json!({
                    "name": "retention too long",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "queryString": "SELECT a FROM people" }
                    },
                    "retentionInDays": 366,
                }),
                400,
                "ValidationException",
            ),
        ];

        for (label, membership, body, expected_status, expected_code) in rows {
            let (status, refused) = create(&emulator, &membership, body).await;
            assert_eq!(
                status, expected_status,
                "case {label:?}: expected HTTP {expected_status}, got {status}: {refused}"
            );
            assert_eq!(
                error_code(&refused),
                expected_code,
                "case {label:?}: expected {expected_code}, got {refused}"
            );
            assert!(
                !error_message(&refused).is_empty(),
                "case {label:?}: the refusal must carry a message, got {refused}"
            );
        }

        // Nothing a refused create named was stored.
        let stored = emulator.store();
        let held = stored.lock().intermediate_tables_of_membership(&membership_id).len();
        assert_eq!(
            held, 0,
            "a refused create must store nothing, but the membership holds {held} tables"
        );
    }

    /// Creating a table is the CAN_QUERY ability the collaboration granted: an account without it
    /// owns no intermediate table and cannot create one.
    #[tokio::test]
    async fn a_member_without_can_query_cannot_create_one() {
        let emulator = Emulator::new();
        let (_, membership_id) = collaboration_and_membership(
            &emulator,
            "intermediate-no-query",
            &["CAN_RECEIVE_RESULTS"],
        )
        .await;

        let (status, refused) = create(
            &emulator,
            &membership_id,
            json!({
                "name": "not mine",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
            }),
        )
        .await;
        assert_eq!(status, 403, "the create answered {refused}");
        assert_eq!(
            error_code(&refused),
            "AccessDeniedException",
            "a member without CAN_QUERY must be refused, got {refused}"
        );
    }

    /// The tags a create persists live with the table: while the table is stored they are
    /// reachable at the ARN the service minted for it, and they go when the table does — a
    /// membership's deletion takes the intermediate tables created in it, so no tag set is left
    /// behind under an ARN nothing is stored at.
    #[tokio::test]
    async fn the_tags_a_create_persists_live_with_the_table() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-tags", &["CAN_QUERY"]).await;

        let (status, created) = create(
            &emulator,
            &membership_id,
            json!({
                "name": "tagged table",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
                "tags": { "env": "test", "owner": "fixer" },
            }),
        )
        .await;
        assert_eq!(status, 200, "the create answered {created}");
        let id = at(&created["intermediateTable"], "/id").to_string();
        let arn = at(&created["intermediateTable"], "/arn").to_string();

        let store = emulator.store();
        let (held, tags) = {
            let guard = store.lock();
            (
                guard.holds_resource_at_arn(&arn),
                BTreeMap::from_iter(guard.tags_of(&arn)),
            )
        };
        assert!(held, "the tagging slice must resolve the table at {arn}");
        assert_eq!(
            tags,
            BTreeMap::from([
                ("env".to_string(), "test".to_string()),
                ("owner".to_string(), "fixer".to_string()),
            ]),
            "the create's tags must be the stored set, got {tags:?}"
        );

        // The membership the table was created in goes away: its collaboration is deleted
        // first, because the creator cannot leave a live collaboration of its own.
        for (label, path) in [
            ("DeleteCollaboration", format!("/collaborations/{collaboration_id}")),
            ("DeleteMembership", format!("/memberships/{membership_id}")),
        ] {
            let (status, body) = emulator.cleanrooms("DELETE", &path, None).await;
            assert_eq!(status, 204, "case {label:?}: expected HTTP 204, got {status}: {body}");
        }

        let (held, tags) = {
            let guard = store.lock();
            (
                guard.holds_resource_at_arn(&arn),
                BTreeMap::from_iter(guard.tags_of(&arn)),
            )
        };
        assert!(
            !held,
            "no resource may be held at {arn} once the membership that held the table is gone"
        );
        assert!(
            tags.is_empty(),
            "the table's tags must go with it, but {arn} still reports {tags:?}"
        );

        let (status, read) = get(&emulator, &membership_id, &id).await;
        assert_eq!(status, 404, "the table must be gone with its membership, got {read}");
    }

    /// A table is a sub-resource of ONE membership: it is not readable through another
    /// membership, and an identifier no create minted names nothing.
    #[tokio::test]
    async fn a_read_is_scoped_to_the_membership_that_holds_the_table() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-read", &["CAN_QUERY"]).await;
        let (_, other_membership_id) =
            collaboration_and_membership(&emulator, "intermediate-read-other", &["CAN_QUERY"]).await;

        let (status, created) = create(
            &emulator,
            &membership_id,
            json!({
                "name": "readable",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
            }),
        )
        .await;
        assert_eq!(status, 200, "the create answered {created}");
        let id = at(&created["intermediateTable"], "/id").to_string();

        for (label, membership, table_id, expected_status) in [
            ("the membership that holds it", membership_id.clone(), id.clone(), 200),
            (
                "another membership",
                other_membership_id.clone(),
                id.clone(),
                404,
            ),
            (
                "an id nothing was minted for",
                membership_id.clone(),
                "00000000-0000-0000-0000-000000000000".to_string(),
                404,
            ),
            (
                "an unknown membership",
                "99999999-9999-9999-9999-999999999999".to_string(),
                id.clone(),
                404,
            ),
        ] {
            let (status, body) = get(&emulator, &membership, &table_id).await;
            assert_eq!(
                status, expected_status,
                "case {label:?}: expected HTTP {expected_status}, got {status}: {body}"
            );
            if expected_status == 404 {
                assert_eq!(
                    error_code(&body),
                    "ResourceNotFoundException",
                    "case {label:?}: expected a 404 error, got {body}"
                );
            }
        }
    }

    /// Update one intermediate table.
    async fn update(
        emulator: &Emulator,
        membership_id: &str,
        table_id: &str,
        body: Value,
    ) -> (u16, Value) {
        emulator
            .cleanrooms(
                "PATCH",
                &format!("/memberships/{membership_id}/intermediateTables/{table_id}"),
                Some(body),
            )
            .await
    }

    /// Delete one intermediate table.
    async fn delete(emulator: &Emulator, membership_id: &str, table_id: &str) -> (u16, Value) {
        emulator
            .cleanrooms(
                "DELETE",
                &format!("/memberships/{membership_id}/intermediateTables/{table_id}"),
                None,
            )
            .await
    }

    /// An update writes the members it states onto the STORED table and leaves every member it
    /// states nothing for as it was, so the table it answers is the one a following read reports.
    ///
    /// The rows are applied one after another to a single table, and differ along everything the
    /// update generalises over: which of the mutable members the request states (either, both,
    /// neither), a restated value replacing one the create set, a restated value replacing one a
    /// previous update set, and a description at the published `@length` ceiling of
    /// `ResourceDescription` (max 255, from
    /// `smithy_query(query="operation",operation="UpdateIntermediateTable")`).
    #[tokio::test]
    async fn an_update_writes_what_it_states_and_keeps_what_it_does_not() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-update", &["CAN_QUERY"]).await;

        let (status, created) = create(
            &emulator,
            &membership_id,
            json!({
                "name": "updatable table",
                "description": "first description",
                "kmsKeyArn": "arn:aws:kms:us-east-1:111122223333:key/first-key",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
                "retentionInDays": 7,
            }),
        )
        .await;
        assert_eq!(status, 200, "the create answered {created}");
        let id = at(&created["intermediateTable"], "/id").to_string();
        let created_at = at(&created["intermediateTable"], "/createTime").to_string();

        let ceiling_description = "d".repeat(255);
        let rows: Vec<(&str, Value, &str, &str)> = vec![
            (
                "the description the create set is replaced",
                json!({ "description": "second description" }),
                "second description",
                "arn:aws:kms:us-east-1:111122223333:key/first-key",
            ),
            (
                "only the KMS key is stated, so the description stands",
                json!({ "kmsKeyArn": "arn:aws:kms:us-east-1:111122223333:key/second-key" }),
                "second description",
                "arn:aws:kms:us-east-1:111122223333:key/second-key",
            ),
            (
                "both mutable members are stated at once",
                json!({
                    "description": "third description",
                    "kmsKeyArn": "arn:aws:kms:us-east-1:111122223333:key/third-key",
                }),
                "third description",
                "arn:aws:kms:us-east-1:111122223333:key/third-key",
            ),
            (
                "an update that states nothing changes nothing",
                json!({}),
                "third description",
                "arn:aws:kms:us-east-1:111122223333:key/third-key",
            ),
            (
                "a description at the modelled length ceiling",
                json!({ "description": ceiling_description }),
                ceiling_description.as_str(),
                "arn:aws:kms:us-east-1:111122223333:key/third-key",
            ),
        ];

        for (label, body, expected_description, expected_key) in &rows {
            let (status, updated) = update(&emulator, &membership_id, &id, body.clone()).await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected HTTP 200, got {status}: {updated}"
            );
            let table = &updated["intermediateTable"];
            assert_eq!(
                at(table, "/description"),
                *expected_description,
                "case {label:?}: expected description {expected_description:?}, got {table}"
            );
            assert_eq!(
                at(table, "/kmsKeyArn"),
                *expected_key,
                "case {label:?}: expected kmsKeyArn {expected_key:?}, got {table}"
            );
            // Nothing the update does not state moves: the identity the create minted, the name
            // it was created under and the retention it was created with all stand.
            assert_eq!(
                at(table, "/id"),
                id,
                "case {label:?}: the update must answer the same table, got {table}"
            );
            assert_eq!(
                at(table, "/name"),
                "updatable table",
                "case {label:?}: the name is not an updatable member, got {table}"
            );
            assert_eq!(
                at(table, "/createTime"),
                created_at,
                "case {label:?}: the create time must not move, got {table}"
            );
            assert_eq!(
                table.get("retentionInDays").and_then(Value::as_i64),
                Some(7),
                "case {label:?}: the retention the create set must stand, got {table}"
            );

            // The response is the PERSISTED resource: a read of the same identifier reports it.
            let (status, read) = get(&emulator, &membership_id, &id).await;
            assert_eq!(status, 200, "case {label:?}: get answered {read}");
            assert_eq!(
                read["intermediateTable"], *table,
                "case {label:?}: the read must report what the update wrote, got {read}"
            );
        }
    }

    /// An update addresses a stored table under the membership that holds it: an identifier no
    /// table of that membership was minted for, and a table of another membership, name nothing
    /// to update.
    #[tokio::test]
    async fn an_update_is_scoped_to_the_membership_that_holds_the_table() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-update-scope", &["CAN_QUERY"])
                .await;
        let (_, other_membership_id) = collaboration_and_membership(
            &emulator,
            "intermediate-update-scope-other",
            &["CAN_QUERY"],
        )
        .await;

        let (status, created) = create(
            &emulator,
            &membership_id,
            json!({
                "name": "scoped table",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
            }),
        )
        .await;
        assert_eq!(status, 200, "the create answered {created}");
        let id = at(&created["intermediateTable"], "/id").to_string();

        for (label, membership, table_id) in [
            (
                "a table of another membership",
                other_membership_id.clone(),
                id.clone(),
            ),
            (
                "an id nothing was minted for",
                membership_id.clone(),
                "00000000-0000-0000-0000-000000000000".to_string(),
            ),
        ] {
            let (status, refused) = update(
                &emulator,
                &membership,
                &table_id,
                json!({ "description": "not mine" }),
            )
            .await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {label:?}: expected a not-found error, got {refused}"
            );
            assert_eq!(
                error_message(&refused),
                format!(
                    "The intermediate table: {table_id} does not exist for membership: \
                     {membership}. Confirm the intermediate table exists and try again."
                ),
                "case {label:?}: the refusal must name both identifiers, got {refused}"
            );
        }

        // Nothing a refused update named was written.
        let (status, read) = get(&emulator, &membership_id, &id).await;
        assert_eq!(status, 200, "the table must still be readable, got {read}");
        assert!(
            read["intermediateTable"].get("description").is_none(),
            "a refused update must write nothing, got {read}"
        );
    }

    /// `UpdateIntermediateTable$columns` retypes the columns the table's schema already holds, by
    /// name, and a column the table holds none of is refused rather than added.
    #[tokio::test]
    async fn an_update_retypes_only_the_columns_the_table_holds() {
        use crate::ops::types::{Column, IntermediateTableSchema};

        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-columns", &["CAN_QUERY"]).await;

        let (status, created) = create(
            &emulator,
            &membership_id,
            json!({
                "name": "columned table",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
            }),
        )
        .await;
        assert_eq!(status, 200, "the create answered {created}");
        let id = at(&created["intermediateTable"], "/id").to_string();

        // A column exists only once the table has been populated, which no call here does: the
        // schema a population would leave is seeded straight onto the stored record, so the rule
        // under test is the retyping and not how a schema comes to be.
        let (status, refused) = update(
            &emulator,
            &membership_id,
            &id,
            json!({ "columns": [{ "name": "customer_id", "type": "BIGINT" }] }),
        )
        .await;
        assert_eq!(
            status, 400,
            "a table with no schema holds no column to retype, got {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "expected a validation refusal, got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            format!(
                "You can't update columns for intermediate table {id} because it has not been \
                 populated yet. Populate the table first, then update column types."
            ),
            "the refusal must say the table holds no column yet, got {refused}"
        );

        {
            let store = emulator.store();
            let mut guard = store.lock();
            let table = guard
                .intermediate_tables
                .get_mut(&id)
                .expect("the created table is stored");
            table.schema = Some(IntermediateTableSchema {
                columns: vec![
                    Column {
                        name: "customer_id".to_string(),
                        r#type: "INT".to_string(),
                    },
                    Column {
                        name: "amount".to_string(),
                        r#type: "DECIMAL".to_string(),
                    },
                ],
            });
        }

        let (status, updated) = update(
            &emulator,
            &membership_id,
            &id,
            json!({ "columns": [{ "name": "customer_id", "type": "BIGINT" }] }),
        )
        .await;
        assert_eq!(status, 200, "the retyping answered {updated}");
        let columns = &updated["intermediateTable"]["schema"]["columns"];
        assert_eq!(
            *columns,
            json!([
                { "name": "customer_id", "type": "BIGINT" },
                { "name": "amount", "type": "DECIMAL" },
            ]),
            "only the restated column's type may move, got {updated}"
        );

        let (status, read) = get(&emulator, &membership_id, &id).await;
        assert_eq!(status, 200, "get answered {read}");
        assert_eq!(
            read["intermediateTable"], updated["intermediateTable"],
            "the read must report the retyped table, got {read}"
        );

        let (status, refused) = update(
            &emulator,
            &membership_id,
            &id,
            json!({ "columns": [{ "name": "not_a_column", "type": "BIGINT" }] }),
        )
        .await;
        assert_eq!(
            status, 400,
            "a column the schema holds none of cannot be added, got {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "expected a validation refusal, got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            format!(
                "The intermediate table: {id} has no column: not_a_column. Only the type of \
                 existing columns can be updated."
            ),
            "the refusal must name the column the schema holds none of, got {refused}"
        );

        // A column a populated table does hold, restated beside one it does not, is refused as a
        // whole: the update is not applied in part.
        let (status, partly) = update(
            &emulator,
            &membership_id,
            &id,
            json!({
                "columns": [
                    { "name": "amount", "type": "BIGINT" },
                    { "name": "not_a_column", "type": "BIGINT" },
                ]
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "one unknown column refuses the whole retyping, got {partly}"
        );

        // The refused update wrote nothing.
        let (status, after) = get(&emulator, &membership_id, &id).await;
        assert_eq!(status, 200, "get answered {after}");
        assert_eq!(
            after["intermediateTable"]["schema"]["columns"], *columns,
            "a refused retyping must leave the schema as it was, got {after}"
        );
    }

    /// A delete removes the table: every read of the identifier afterwards misses, the name it
    /// held is free again, and a repeat of the delete reports the same miss a read reports,
    /// because the identifier then names no table of this membership. A table of another
    /// membership is not reachable to delete either.
    #[tokio::test]
    async fn a_delete_removes_the_table_and_every_later_read_misses() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-delete", &["CAN_QUERY"]).await;
        let (_, other_membership_id) =
            collaboration_and_membership(&emulator, "intermediate-delete-other", &["CAN_QUERY"])
                .await;

        let mut ids = Vec::new();
        for name in ["deleted table", "kept table"] {
            let (status, created) = create(
                &emulator,
                &membership_id,
                json!({
                    "name": name,
                    "description": "a table to delete",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "queryString": "SELECT a FROM people" }
                    },
                }),
            )
            .await;
            assert_eq!(status, 200, "the create of {name:?} answered {created}");
            ids.push(at(&created["intermediateTable"], "/id").to_string());
        }
        let (deleted_id, kept_id) = (ids[0].clone(), ids[1].clone());

        // A membership that holds no such table deletes nothing: the delete misses as a read
        // under that membership would, and the table stands, readable where it really lives.
        let (status, body) = delete(&emulator, &other_membership_id, &deleted_id).await;
        assert_eq!(
            status, 404,
            "a delete through a membership that holds no such table answered {status}: {body}"
        );
        let (status, read) = get(&emulator, &membership_id, &deleted_id).await;
        assert_eq!(
            status, 200,
            "the table must survive a delete addressed to another membership, got {read}"
        );

        let (status, body) = delete(&emulator, &membership_id, &deleted_id).await;
        assert_eq!(status, 204, "the delete answered {status}: {body}");

        // The read of a deleted identifier misses, in the sentence this service states a missing
        // membership sub-resource in.
        let (status, missed) = get(&emulator, &membership_id, &deleted_id).await;
        assert_eq!(status, 404, "the deleted table answered {status}: {missed}");
        assert_eq!(
            error_code(&missed),
            "ResourceNotFoundException",
            "expected a not-found error, got {missed}"
        );
        assert_eq!(
            error_message(&missed),
            format!(
                "The intermediate table: {deleted_id} does not exist for membership: \
                 {membership_id}. Confirm the intermediate table exists and try again."
            ),
            "the refusal must name both identifiers, got {missed}"
        );

        // The delete being `@idempotent` makes repeating it safe, not a miss successful: once
        // the identifier names no table of this membership, the delete reports what a read of
        // it reports.
        let (status, body) = delete(&emulator, &membership_id, &deleted_id).await;
        assert_eq!(status, 404, "a repeat delete answered {status}: {body}");
        assert_eq!(
            error_message(&body),
            error_message(&missed),
            "a repeat delete must refuse what the read refuses, got {body}"
        );

        // Only the table the delete named went: the membership's other table stands.
        let (status, kept) = get(&emulator, &membership_id, &kept_id).await;
        assert_eq!(status, 200, "the other table must stand, got {kept}");

        // The name the deleted table held is free again, so a create under it is no conflict.
        let (status, recreated) = create(
            &emulator,
            &membership_id,
            json!({
                "name": "deleted table",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "the name the deleted table held must be free again, got {recreated}"
        );
        assert_ne!(
            at(&recreated["intermediateTable"], "/id"),
            deleted_id,
            "the re-created table is a new resource, got {recreated}"
        );

        // A membership nothing was minted for is a miss of its own, as it is on every
        // membership-scoped call.
        let (status, refused) = delete(
            &emulator,
            "99999999-9999-9999-9999-999999999999",
            &kept_id,
        )
        .await;
        assert_eq!(status, 404, "an unknown membership answered {status}: {refused}");
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "expected a not-found error, got {refused}"
        );
    }

    /// An intermediate table "is owned by the member with the CAN_QUERY ability" and "only the
    /// intermediate table owner" may update or delete it: a membership whose collaboration
    /// granted no such ability is refused on both.
    #[tokio::test]
    async fn only_a_member_with_can_query_may_update_or_delete_one() {
        let emulator = Emulator::new();
        let (_, owner_membership_id) =
            collaboration_and_membership(&emulator, "intermediate-owner", &["CAN_QUERY"]).await;
        let (status, created) = create(
            &emulator,
            &owner_membership_id,
            json!({
                "name": "owned table",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
            }),
        )
        .await;
        assert_eq!(status, 200, "the create answered {created}");
        let owned_id = at(&created["intermediateTable"], "/id").to_string();

        // A membership whose collaboration granted no CAN_QUERY ability owns no intermediate
        // table: its create is refused, so the table the two calls below address is seeded onto
        // the store under it rather than created through the API.
        let (_, other_membership_id) = collaboration_and_membership(
            &emulator,
            "intermediate-not-owner",
            &["CAN_RECEIVE_RESULTS"],
        )
        .await;
        let id = crate::state::new_uuid();
        {
            let store = emulator.store();
            let mut guard = store.lock();
            let membership = guard
                .memberships
                .get(&other_membership_id)
                .cloned()
                .expect("the membership is stored");
            let mut table = guard
                .intermediate_tables
                .get(&owned_id)
                .cloned()
                .expect("the created table is stored");
            table.id = id.clone();
            table.name = "not mine".to_string();
            table.membership_id = membership.id.clone();
            table.membership_arn = membership.arn.clone();
            table.collaboration_id = membership.collaboration_id.clone();
            table.collaboration_arn = membership.collaboration_arn.clone();
            guard.insert_intermediate_table(table);
        }

        for (label, method) in [
            ("UpdateIntermediateTable", "PATCH"),
            ("DeleteIntermediateTable", "DELETE"),
        ] {
            let body = (method == "PATCH").then(|| json!({ "description": "not mine" }));
            let (status, refused) = emulator
                .cleanrooms(
                    method,
                    &format!("/memberships/{other_membership_id}/intermediateTables/{id}"),
                    body,
                )
                .await;
            assert_eq!(
                status, 403,
                "case {label:?}: expected HTTP 403, got {status}: {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "AccessDeniedException",
                "case {label:?}: expected an authorization refusal, got {refused}"
            );
        }

        // Neither refusal touched either table.
        for (label, membership, table_id) in [
            ("the owner's table", owner_membership_id.clone(), owned_id),
            ("the seeded table", other_membership_id.clone(), id),
        ] {
            let (status, read) = get(&emulator, &membership, &table_id).await;
            assert_eq!(status, 200, "case {label:?}: the table must stand, got {read}");
        }
    }

    /// A membership belongs to the ONE account that joined the collaboration with it, and every
    /// write addressed under a membership reaches only the caller's own: one another account
    /// holds names nothing, whatever it contains, and the refusal says no more than the one an
    /// identifier nothing was minted for gets — so a caller cannot tell a membership of another
    /// account from one that does not exist, nor reach the tables under it.
    #[tokio::test]
    async fn a_membership_another_account_holds_reaches_no_intermediate_table() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-tenancy", &["CAN_QUERY"]).await;

        let (status, created) = create(
            &emulator,
            &membership_id,
            json!({
                "name": "another account's table",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
            }),
        )
        .await;
        assert_eq!(status, 200, "the create answered {created}");
        let id = at(&created["intermediateTable"], "/id").to_string();

        // The membership index is what records WHO holds a membership, so re-keying its entry is
        // what makes the stored membership another account's: every emulated caller presents one
        // account, so there is no other way to state a membership this caller does not hold.
        let other_account = "210987654321";
        {
            let store = emulator.store();
            let mut guard = store.lock();
            guard
                .membership_by_collaboration
                .remove(&(collaboration_id.clone(), caller_account_id().to_string()));
            guard.membership_by_collaboration.insert(
                (collaboration_id.clone(), other_account.to_string()),
                membership_id.clone(),
            );
        }

        for (label, method, path, body) in [
            (
                "CreateIntermediateTable",
                "POST",
                format!("/memberships/{membership_id}/intermediateTables"),
                Some(json!({
                    "name": "not mine either",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "queryString": "SELECT a FROM people" }
                    },
                })),
            ),
            (
                "UpdateIntermediateTable",
                "PATCH",
                format!("/memberships/{membership_id}/intermediateTables/{id}"),
                Some(json!({ "description": "not mine" })),
            ),
            (
                "DeleteIntermediateTable",
                "DELETE",
                format!("/memberships/{membership_id}/intermediateTables/{id}"),
                None,
            ),
        ] {
            let (status, refused) = emulator.cleanrooms(method, &path, body).await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {label:?}: expected a not-found refusal, got {refused}"
            );
            assert_eq!(
                error_message(&refused),
                membership_not_found_message(&membership_id, caller_account_id()),
                "case {label:?}: the refusal must say no more than a missing membership does, \
                 got {refused}"
            );
        }

        // Nothing the refused calls named was written: the table is still the one table stored
        // under that membership, with the description its create left on it.
        let held: Vec<String> = {
            let store = emulator.store();
            let guard = store.lock();
            guard
                .intermediate_tables_of_membership(&membership_id)
                .iter()
                .map(|table| table.id.clone())
                .collect()
        };
        assert_eq!(
            held,
            vec![id],
            "the refused calls must neither create nor remove a table, got {held:?}"
        );
    }
}
