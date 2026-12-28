// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the identifiers this service does not take from the request: the one
//! it GENERATES per creation, and the one it DERIVES from the thing it identifies.
//!
//! RULE — an identifier the caller never sends is spelled in the form AWS issues for that
//! class of record, is stable across reads, and no two records or nodes of one scope share
//! one. A DATA QUALITY record carries the kind of record it is followed by a lowercase
//! hexadecimal token minted per creation (the grammar the service states for a data quality
//! run id in its own refusal, `dqrun-`, so a ruleset reads `dqruleset-<token>`) — a RUN id's
//! token is the 40 characters wide its issued form is recorded as, a ruleset identifier's the
//! 32 this store writes a token no issued width is recorded for — and
//! nothing of the names the request carried can be read out of it: the same names registered
//! again are a new record with a new identifier. A WORKFLOW GRAPH NODE is identified by the id
//! the workflow ASSIGNED it — "the unique Id assigned to the node within the workflow" — in
//! this service's spelling for the handle of a node or a run of its own (a kind tag and an
//! underscore over a 64-character lowercase hexadecimal token, the way a job run reads `jr_…`),
//! carrying nothing of the component it stands for: the
//! component's kind and name are reported beside it in `Node$Type` and `Node$Name`, and a node
//! that leaves the graph and is placed in it again is a new node of it, with a new id.
//!
//! The surfaces under test are the three whose identifier the caller cannot send: the
//! `Identifier` a data quality ruleset is created with, the `RunId` a data quality ruleset
//! evaluation run is started under — the handle every later read of that run addresses it by —
//! and the `Node$UniqueId` of a workflow's graph, which the graph's `Edge$SourceId` and
//! `Edge$DestinationId` reference.
//!
//! The rows differ along what the rule generalises over: for a ruleset, the form and length of
//! the name and which optional members the create registers; for a run, which `DataSource`
//! member carries the table, how many rulesets it evaluates and which optional members the
//! start names; for a graph, the type of the trigger the workflow is made of, how many
//! components it names, whether those are jobs or crawlers and whether the trigger waits on
//! them or initiates them.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// The role ARN every job and crawler below is registered with.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/sim2real-glue-job-role";

/// The fixed text a data quality RULESET identifier begins with, written out here rather than
/// read from the crate's own constant so this suite pins the grammar.
const RULESET_ID_PREFIX: &str = "dqruleset-";

/// The fixed text a data quality RUN identifier begins with, written out here for the same
/// reason. RECORDED grammar: the service states this prefix itself when it refuses a `RunId`
/// outside it, so a run id it mints has to carry it.
const RUN_ID_PREFIX: &str = "dqrun-";

/// How many hexadecimal characters the token of a data quality identifier carries: the width
/// recorded for the id of a data quality RUN, which is the one this service's run and result
/// ids are issued in, and the width this store writes a RULESET identifier's token in.
///
/// Written out here rather than read from the crate's own constants so this suite pins each
/// grammar.
const RUN_ID_TOKEN_WIDTH: usize = 40;
/// See [`RUN_ID_TOKEN_WIDTH`].
const RULESET_ID_TOKEN_WIDTH: usize = 32;

/// Whether `token` is `width` lowercase hexadecimal characters.
///
/// One copy, shared with every suite that reads an id this service assigned
/// ([`crate::catalog_structure`], [`crate::federated_catalog_definition`]), so the form such an
/// id is measured against is maintained here.
pub(crate) fn is_hex_token(token: &str, width: usize) -> bool {
    token.chars().count() == width
        && token
            .chars()
            .all(|digit| matches!(digit, '0'..='9' | 'a'..='f'))
}

/// Assert that `id`, reported for `member` by `operation`, is a data quality identifier of the
/// kind `prefix` names: the kind of record it names, then the token of `width` characters that
/// identifies the one record.
fn assert_data_quality_id_form(
    case: &str,
    operation: &str,
    member: &str,
    prefix: &str,
    width: usize,
    id: &str,
) {
    let token = id.strip_prefix(prefix);
    assert!(
        token.is_some_and(|token| is_hex_token(token, width)),
        "case {case}: {operation} must report {member} as {prefix:?} followed by \
         {width} lowercase hexadecimal characters, got {id:?}"
    );
}

/// How many hexadecimal characters an id this service ASSIGNS a resource of its own is
/// written in: 32, i.e. 128 bits — the width the Data Catalog answers its own `DatabaseId` in,
/// which is the one spelling this service gives such a value. Written out here rather than
/// read from the crate's own code so this suite pins the form.
///
/// One copy, shared with the suites that read a catalog's assigned identifier
/// ([`crate::catalog_structure`], [`crate::federated_catalog_definition`]).
pub(crate) const ASSIGNED_ID_WIDTH: usize = 32;

/// The fixed text every `Node$UniqueId` begins with, and how many hexadecimal characters its
/// token carries. RECORDED form: the kind of thing the id names followed by a 64-character
/// token, which is the spelling this service gives the handle of a run or a graph node of its
/// own (`jr_`, `wr_`). Written out here rather than read from the crate's own code so this
/// suite pins the form.
const NODE_ID_PREFIX: &str = "wnode_";
/// See [`NODE_ID_PREFIX`].
const NODE_ID_TOKEN_WIDTH: usize = 64;

/// Assert that the `UniqueId` of `node` is an identifier the workflow ASSIGNED it: an opaque
/// id in this service's own spelling, carrying nothing of the component the node stands for —
/// whose kind and name the node reports in their own members.
fn assert_assigned_node_id_form(case: &str, node: &Value, id: &str) {
    let node_type = node
        .get("Type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: every node reports a Type, got {node}"));
    let name = node
        .get("Name")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: every node reports a Name, got {node}"));
    assert!(
        id.strip_prefix(NODE_ID_PREFIX)
            .is_some_and(|token| is_hex_token(token, NODE_ID_TOKEN_WIDTH)),
        "case {case}: GetWorkflow must report Node.UniqueId as {NODE_ID_PREFIX:?} and \
         {NODE_ID_TOKEN_WIDTH} lowercase hexadecimal characters, got {id:?} for {node}"
    );
    assert!(
        !id.contains(node_type) && !id.contains(name),
        "case {case}: a Node.UniqueId carries nothing of the component it stands for, got \
         {id:?} for the {node_type} {name:?}"
    );
}

/// The `Identifier` an answer about a ruleset reports.
fn identifier_of(case: &str, operation: &str, body: &Value) -> String {
    body.get("Identifier")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case}: {operation} must report the ruleset's Identifier, got {body}")
        })
        .to_string()
}

/// Every identifier a data quality ruleset is assigned carries the grammar of this service's
/// data quality ids, is reported unchanged by the read of that ruleset, and is not a function
/// of what the create carried: a ruleset registered again under the same name, with the same
/// definition, is given another one.
#[tokio::test]
async fn a_ruleset_identifier_is_a_generated_data_quality_id() {
    let router = emulator();

    // (case, the create body)
    let rows: Vec<(&str, Value)> = vec![
        (
            "a ruleset targeting a table",
            json!({
                "Name": "id-form-orders",
                "Ruleset": "Rules = [ ColumnExists \"order_id\" ]",
                "Description": "the registered description",
                "TargetTable": { "DatabaseName": "sales", "TableName": "orders" },
            }),
        ),
        (
            "a ruleset targeting no table at all",
            json!({
                "Name": "id-form-untargeted",
                "Ruleset": "Rules = [ RowCount > 0 ]",
            }),
        ),
        (
            "a ruleset whose name is one character long",
            json!({
                "Name": "r",
                "Ruleset": "Rules = [ IsComplete \"id\" ]",
                "Tags": { "owner": "data-governance" },
            }),
        ),
        (
            "a ruleset whose name is long and hyphenated",
            json!({
                "Name": "id-form-a-rather-long-and-hyphenated-ruleset-name-0123456789",
                "Ruleset": "Rules = [ ColumnExists \"a\", ColumnExists \"b\" ]",
                "ClientToken": "id-form-token",
            }),
        ),
    ];

    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (case, create) in &rows {
        let created = ok(&router, "CreateDataQualityRuleset", create).await;
        let identifier = identifier_of(case, "CreateDataQualityRuleset", &created);
        assert_data_quality_id_form(
            case,
            "CreateDataQualityRuleset",
            "Identifier",
            RULESET_ID_PREFIX,
            RULESET_ID_TOKEN_WIDTH,
            &identifier,
        );
        assert!(
            seen.insert(identifier.clone()),
            "case {case}: two rulesets must not share an Identifier, got {identifier:?} again"
        );

        // The identity is the RECORD's, so the read of the ruleset reports the same value.
        let name = create["Name"].as_str().unwrap_or_default();
        let read = ok(
            &router,
            "GetDataQualityRuleset",
            &json!({ "Name": name }),
        )
        .await;
        assert_eq!(
            identifier_of(case, "GetDataQualityRuleset", &read),
            identifier,
            "case {case}: the read must report the identifier the create assigned, got {read}"
        );

        // Nothing of the request decides the value: the same create, after a delete, is a new
        // record and is given a new identifier.
        ok(
            &router,
            "DeleteDataQualityRuleset",
            &json!({ "Name": name }),
        )
        .await;
        let again = ok(&router, "CreateDataQualityRuleset", create).await;
        let recreated = identifier_of(case, "the create after a delete", &again);
        assert_data_quality_id_form(
            case,
            "the create after a delete",
            "Identifier",
            RULESET_ID_PREFIX,
            RULESET_ID_TOKEN_WIDTH,
            &recreated,
        );
        assert_ne!(
            recreated, identifier,
            "case {case}: a new record must be given a new identifier, got {recreated:?} twice"
        );
        assert!(
            seen.insert(recreated),
            "case {case}: an identifier must not be handed out twice, got it again in {again}"
        );
    }
}

/// Register the jobs and the crawler the trigger definitions below name, so their actions and
/// conditions resolve.
async fn register_components(router: &MultiServiceRouter, job: &str, other: &str, crawler: &str) {
    for name in [job, other] {
        ok(
            router,
            "CreateJob",
            &json!({
                "Name": name,
                "Role": ROLE_ARN,
                "Command": { "Name": "glueetl", "ScriptLocation": "s3://etl-scripts/etl.py" },
            }),
        )
        .await;
    }
    ok(
        router,
        "CreateCrawler",
        &json!({
            "Name": crawler,
            "Role": ROLE_ARN,
            "Targets": { "S3Targets": [{ "Path": "s3://sim2real-glue-crawler/data/" }] },
        }),
    )
    .await;
}

/// The `Graph` a `GetWorkflow` with `IncludeGraph` reports for `workflow`.
async fn graph_of(router: &MultiServiceRouter, case: &str, workflow: &str) -> Value {
    let body = ok(
        router,
        "GetWorkflow",
        &json!({ "Name": workflow, "IncludeGraph": true }),
    )
    .await;
    body["Workflow"]
        .get("Graph")
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: IncludeGraph must report a Graph, got {body}"))
}

/// The list `graph` reports under `member`.
fn listed(case: &str, graph: &Value, member: &str) -> Vec<Value> {
    graph
        .get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: Graph.{member} must be a list, got {graph}"))
        .clone()
}

/// The `UniqueId` of every node of `graph`, asserting the form of each.
fn node_ids(case: &str, graph: &Value) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for node in listed(case, graph, "Nodes") {
        let id = node
            .get("UniqueId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case}: every node reports a UniqueId, got {node}"))
            .to_string();
        assert_assigned_node_id_form(case, &node, &id);
        assert!(
            ids.insert(id.clone()),
            "case {case}: two nodes must not share a UniqueId, got {id:?} again in {graph}"
        );
    }
    ids
}

/// The `UniqueId` of the node of `graph` that stands for the component `name`.
fn node_id_of(case: &str, graph: &Value, name: &str) -> String {
    listed(case, graph, "Nodes")
        .iter()
        .find(|node| node.get("Name").and_then(Value::as_str) == Some(name))
        .and_then(|node| node.get("UniqueId").and_then(Value::as_str))
        .unwrap_or_else(|| {
            panic!("case {case}: the graph must hold a node for {name:?}, got {graph}")
        })
        .to_string()
}

/// Every node of a workflow's graph is addressed by an identifier the workflow assigned it,
/// the graph's edges reference exactly those identifiers, and a read assigns nothing — while a
/// workflow registered again under a name a deleted one held is a NEW workflow, so the nodes
/// of its graph are new nodes of it, with ids of their own.
#[tokio::test]
async fn a_graph_node_is_addressed_by_an_id_the_workflow_assigned_it() {
    let job = "id-form-first-job";
    let other_job = "id-form-second-job";
    let crawler = "id-form-crawler";

    // (case, the trigger bodies the workflow is made of)
    let rows: Vec<(&str, Vec<Value>)> = vec![
        (
            "an on-demand trigger running one job",
            vec![json!({
                "Name": "id-form-on-demand",
                "Type": "ON_DEMAND",
                "Actions": [{ "JobName": job }],
            })],
        ),
        (
            "a scheduled trigger running a job and a crawler",
            vec![json!({
                "Name": "id-form-scheduled",
                "Type": "SCHEDULED",
                "Schedule": "cron(15 12 * * ? *)",
                "Actions": [{ "JobName": job }, { "CrawlerName": crawler }],
            })],
        ),
        (
            "a conditional trigger waiting on one job and running another",
            vec![json!({
                "Name": "id-form-conditional",
                "Type": "CONDITIONAL",
                "Predicate": {
                    "Conditions": [
                        { "LogicalOperator": "EQUALS", "JobName": job, "State": "SUCCEEDED" },
                    ],
                },
                "Actions": [{ "JobName": other_job }],
            })],
        ),
        (
            "two triggers naming the same job",
            vec![
                json!({
                    "Name": "id-form-pair-first",
                    "Type": "ON_DEMAND",
                    "Actions": [{ "JobName": job }],
                }),
                json!({
                    "Name": "id-form-pair-second",
                    "Type": "ON_DEMAND",
                    "Actions": [{ "JobName": job }, { "JobName": other_job }],
                }),
            ],
        ),
    ];

    for (index, (case, triggers)) in rows.iter().enumerate() {
        let router = emulator();
        register_components(&router, job, other_job, crawler).await;
        let workflow = format!("id-form-workflow-{index}");
        ok(&router, "CreateWorkflow", &json!({ "Name": workflow })).await;
        for trigger in triggers {
            let mut body = trigger.clone();
            body["WorkflowName"] = json!(workflow);
            ok(&router, "CreateTrigger", &body).await;
        }

        let graph = graph_of(&router, case, &workflow).await;
        let ids = node_ids(case, &graph);
        assert!(
            !ids.is_empty(),
            "case {case}: the workflow's components are nodes of its graph, got {graph}"
        );
        let edges = listed(case, &graph, "Edges");
        assert!(
            !edges.is_empty(),
            "case {case}: the trigger reaches the components it names, got {graph}"
        );
        for edge in &edges {
            for member in ["SourceId", "DestinationId"] {
                let end = edge
                    .get(member)
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case}: an edge reports its {member}, got {edge}")
                    });
                assert!(
                    ids.contains(end),
                    "case {case}: {member} {end:?} must name a node of the graph, got {graph}"
                );
            }
        }

        // A read assigns nothing: the ids a later caller reads are the ones the write minted.
        let again = graph_of(&router, case, &workflow).await;
        assert_eq!(
            again, graph,
            "case {case}: two reads of an unchanged graph must agree, got {again}"
        );

        // The ids are the WORKFLOW's own: a workflow registered again under a name a
        // deleted one held is a new workflow resource, so the components attached to that
        // name are nodes of a new graph and each is given an id of its own.
        ok(&router, "DeleteWorkflow", &json!({ "Name": workflow })).await;
        ok(&router, "CreateWorkflow", &json!({ "Name": workflow })).await;
        let rebuilt = graph_of(&router, case, &workflow).await;
        let rebuilt_ids = node_ids(case, &rebuilt);
        assert_eq!(
            rebuilt_ids.len(),
            ids.len(),
            "case {case}: the components attached to the name are the graph of the workflow \
             registered under it, got {rebuilt}"
        );
        assert!(
            rebuilt_ids.is_disjoint(&ids),
            "case {case}: the nodes of the new workflow are its own, so none of them reuses \
             an id of the deleted one, got {rebuilt}"
        );
    }
}

/// The nodes a graph holds ids for are the nodes its triggers place in it: a component a
/// trigger no longer names leaves the graph, the components it still names keep the ids they
/// carry, and a component it newly names enters the graph as a node with an id of its own.
#[tokio::test]
async fn the_nodes_a_graph_holds_follow_the_triggers_attached_to_it() {
    let case = "a trigger whose action is repointed, then deleted and created again";
    let job = "id-form-lifecycle-first-job";
    let other_job = "id-form-lifecycle-second-job";
    let crawler = "id-form-lifecycle-crawler";
    let workflow = "id-form-lifecycle-workflow";
    let trigger = "id-form-lifecycle-trigger";

    let router = emulator();
    register_components(&router, job, other_job, crawler).await;
    ok(&router, "CreateWorkflow", &json!({ "Name": workflow })).await;
    ok(
        &router,
        "CreateTrigger",
        &json!({
            "Name": trigger,
            "Type": "ON_DEMAND",
            "WorkflowName": workflow,
            "Actions": [{ "JobName": job }],
        }),
    )
    .await;

    let placed = graph_of(&router, case, workflow).await;
    let first = node_ids(case, &placed);
    let trigger_id = node_id_of(case, &placed, trigger);
    let job_id = node_id_of(case, &placed, job);

    // The action is repointed at the other job: the trigger is the same node and keeps its
    // id, the job it no longer initiates is no node of the graph, and the one it now
    // initiates is a node with an id of its own.
    ok(
        &router,
        "UpdateTrigger",
        &json!({
            "Name": trigger,
            "TriggerUpdate": { "Actions": [{ "JobName": other_job }] },
        }),
    )
    .await;
    let repointed = graph_of(&router, case, workflow).await;
    let after = node_ids(case, &repointed);
    assert_eq!(
        node_id_of(case, &repointed, trigger),
        trigger_id,
        "case {case}: the trigger is the same node, so it keeps its id, got {repointed}"
    );
    assert!(
        !after.contains(&job_id),
        "case {case}: the job the trigger no longer names is no node of the graph, but \
         {job_id:?} is still reported in {repointed}"
    );
    let repointed_job_id = node_id_of(case, &repointed, other_job);
    assert!(
        !first.contains(&repointed_job_id),
        "case {case}: the component newly named is its own node, not one the graph already \
         held, got {repointed_job_id:?} twice"
    );

    // The trigger deleted takes the graph with it: nothing places a node any more.
    ok(&router, "DeleteTrigger", &json!({ "Name": trigger })).await;
    let emptied = graph_of(&router, case, workflow).await;
    assert!(
        node_ids(case, &emptied).is_empty() && listed(case, &emptied, "Edges").is_empty(),
        "case {case}: a workflow nothing is attached to has a graph with no nodes and no \
         edges, got {emptied}"
    );

    // And a trigger created again under that name enters the graph as a NODE OF ITS OWN: the
    // node left the graph with the trigger, so what the write places is a new node, given an
    // id of its own rather than the one a client held for the node that left.
    ok(
        &router,
        "CreateTrigger",
        &json!({
            "Name": trigger,
            "Type": "ON_DEMAND",
            "WorkflowName": workflow,
            "Actions": [{ "JobName": job }],
        }),
    )
    .await;
    let recreated = graph_of(&router, case, workflow).await;
    let recreated_trigger_id = node_id_of(case, &recreated, trigger);
    assert_ne!(
        recreated_trigger_id, trigger_id,
        "case {case}: a trigger attached again is a new node of the graph, so it is given an \
         id of its own, got {recreated}"
    );
}

// ---------------------------------------------------------------------------
// The id a data quality ruleset evaluation run is addressed by
// ---------------------------------------------------------------------------

/// Store `database` holding `table`, so a start whose data source addresses that table is
/// resolved rather than refused as the entity it would miss.
async fn store_evaluated_table(router: &MultiServiceRouter, database: &str, table: &str) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": database } }),
    )
    .await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": database,
            "TableInput": {
                "Name": table,
                "TableType": "EXTERNAL_TABLE",
                "StorageDescriptor": {
                    "Location": format!("s3://id-form-dq-data/{}/", table.to_lowercase()),
                    "Columns": [{ "Name": "id", "Type": "string" }],
                },
            },
        }),
    )
    .await;
}

/// Store a data quality ruleset under `name`, so a start may list it.
async fn store_evaluated_ruleset(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateDataQualityRuleset",
        &json!({ "Name": name, "Ruleset": "Rules = [ ColumnExists \"id\" ]" }),
    )
    .await;
}

/// Start an evaluation run and answer the `RunId` it reports.
async fn start_evaluation_run(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let started = ok(router, "StartDataQualityRulesetEvaluationRun", body).await;
    started
        .get("RunId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case}: the start must report the RunId it minted, got {started}")
        })
        .to_string()
}

/// The `RunId` the single read of `run_id` reports for that run.
async fn run_id_read_back(router: &MultiServiceRouter, case: &str, run_id: &str) -> String {
    let run = ok(
        router,
        "GetDataQualityRulesetEvaluationRun",
        &json!({ "RunId": run_id }),
    )
    .await;
    run.get("RunId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: the read must report the run's RunId, got {run}"))
        .to_string()
}

/// The `RunId` the BATCH read of `run_id` reports for that run — the second reader the handle
/// addresses, so the id is the record's and not one reader's.
async fn run_id_read_back_in_batch(
    router: &MultiServiceRouter,
    case: &str,
    run_id: &str,
) -> String {
    let answer = ok(
        router,
        "BatchGetDataQualityRulesetEvaluationRun",
        &json!({ "RunIds": [run_id] }),
    )
    .await;
    assert!(
        answer
            .get("RunsNotFound")
            .and_then(Value::as_array)
            .is_none_or(|missing| missing.is_empty()),
        "case {case}: the id the start minted addresses the run it started, got {answer}"
    );
    answer
        .get("Runs")
        .and_then(Value::as_array)
        .and_then(|runs| runs.first())
        .and_then(|run| run.get("RunId"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case}: the batch read must report the run under its id, got {answer}")
        })
        .to_string()
}

/// One row of the run-identifier table: the catalog state a start is resolved against and the
/// start itself. A named structure rather than a tuple, so every column reads as what it is.
struct RunIdCase<'a> {
    /// What this row varies, named in each of its assertions.
    case: &'a str,
    database: &'a str,
    table: &'a str,
    /// The rulesets stored before the start, which are the ones it lists.
    rulesets: &'a [&'a str],
    /// The `DataSource` the start carries.
    data_source: Value,
    /// The start members beyond the three `@required` ones.
    extra: Value,
}

/// Every `RunId` a ruleset evaluation run is started under carries the grammar of this
/// service's data quality run ids, is the handle BOTH reads of that run report it under, and is
/// not a function of what the start carried: the same start, made again, is another run with
/// another id, and no two runs share one.
#[tokio::test]
async fn an_evaluation_run_is_addressed_by_a_generated_data_quality_run_id() {
    let router = emulator();

    let rows: Vec<RunIdCase<'_>> = vec![
        RunIdCase {
            case: "a GlueTable, one ruleset and no optional member",
            database: "id_form_run_db",
            table: "events",
            rulesets: &["id-form-run-events"],
            data_source: json!({
                "GlueTable": { "DatabaseName": "id_form_run_db", "TableName": "events" }
            }),
            extra: json!({}),
        },
        RunIdCase {
            // The other member a `DataSource` carries a table in, several rulesets, and the
            // members a start may name beside the required ones.
            case: "a DataQualityGlueTable, three rulesets and every optional member named",
            database: "id_form_run_second_db",
            table: "orders",
            rulesets: &[
                "id-form-run-orders",
                "id-form-run-orders-extra",
                "id-form-run-orders-third",
            ],
            data_source: json!({
                "DataQualityGlueTable": {
                    "DatabaseName": "id_form_run_second_db",
                    "TableName": "orders",
                }
            }),
            extra: json!({
                "ClientToken": "id-form-run-token",
                "NumberOfWorkers": 2,
                "Timeout": 10,
                "AdditionalRunOptions": { "CloudWatchMetricsEnabled": true },
            }),
        },
        RunIdCase {
            // Mixed-case names and an explicit catalog id: the names the request spells are
            // the ones the run resolves, and none of them decides the id.
            case: "mixed-case names, a catalog id and a ruleset named in one character",
            database: "Id_Form_Run_Mixed",
            table: "Daily_Sales",
            rulesets: &["r"],
            data_source: json!({
                "GlueTable": {
                    "DatabaseName": "Id_Form_Run_Mixed",
                    "TableName": "Daily_Sales",
                    "CatalogId": crate::wire::ACCOUNT_ID,
                }
            }),
            extra: json!({ "Timeout": 1, "NumberOfWorkers": 1 }),
        },
    ];

    let mut seen: BTreeSet<String> = BTreeSet::new();
    for RunIdCase {
        case,
        database,
        table,
        rulesets,
        data_source,
        extra,
    } in &rows
    {
        store_evaluated_table(&router, database, table).await;
        for ruleset in *rulesets {
            store_evaluated_ruleset(&router, ruleset).await;
        }

        let mut body = json!({
            "DataSource": data_source,
            "Role": ROLE_ARN,
            "RulesetNames": rulesets,
        });
        for (member, value) in extra.as_object().into_iter().flatten() {
            body[member] = value.clone();
        }

        let run_id = start_evaluation_run(&router, case, &body).await;
        assert_data_quality_id_form(
            case,
            "StartDataQualityRulesetEvaluationRun",
            "RunId",
            RUN_ID_PREFIX,
            RUN_ID_TOKEN_WIDTH,
            &run_id,
        );
        assert!(
            seen.insert(run_id.clone()),
            "case {case}: two runs must not share a RunId, got {run_id:?} again"
        );
        // Nothing the start carried can be read out of the id: the names it named are
        // reported beside the run, in the members that hold them. What is read is the TOKEN
        // the prefix is followed by, because the prefix is the grammar of the kind of record
        // rather than anything of the request.
        let token = run_id.strip_prefix(RUN_ID_PREFIX).unwrap_or(&run_id);
        for named in rulesets
            .iter()
            .copied()
            .chain([*database, *table])
            .chain(extra.get("ClientToken").and_then(Value::as_str))
        {
            assert!(
                !token.contains(&named.to_lowercase()),
                "case {case}: a RunId carries nothing of the start that minted it, got \
                 {run_id:?} carrying {named:?}"
            );
        }

        // The identity is the RUN's, so every read of it answers under that id — the single
        // read and the batch read alike — and a read mints nothing of its own.
        for reader in ["the first read", "the read after it"] {
            let case = format!("{case}, {reader}");
            assert_eq!(
                run_id_read_back(&router, &case, &run_id).await,
                run_id,
                "case {case}: the read must report the run under the id the start minted"
            );
        }
        assert_eq!(
            run_id_read_back_in_batch(&router, case, &run_id).await,
            run_id,
            "case {case}: the batch read must report the run under the same id"
        );

        // Nothing of the request decides the value: the same start, made again, is another
        // run of the same rulesets over the same table and is given an id of its own. A
        // `ClientToken` stands for ONE start, so the repeat carries the next one.
        if body.get("ClientToken").is_some() {
            body["ClientToken"] = json!("id-form-run-token-again");
        }
        let again = start_evaluation_run(&router, case, &body).await;
        assert_data_quality_id_form(
            case,
            "the start made again",
            "RunId",
            RUN_ID_PREFIX,
            RUN_ID_TOKEN_WIDTH,
            &again,
        );
        assert_ne!(
            again, run_id,
            "case {case}: a second run is a record of its own, so it is given an id of its own"
        );
        assert!(
            seen.insert(again.clone()),
            "case {case}: an id must not be handed out twice, got {again:?} again"
        );
    }
}
