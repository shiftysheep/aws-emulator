// SPDX-License-Identifier: CC0-1.0

//! The PLAN an `EXPLAIN` answers with: one column, named the way Athena names it, carrying
//! the plan the engine that would run the statement computed for it.
//!
//! `EXPLAIN <statement>` is a statement Athena serves: it ends SUCCEEDED and its result set
//! carries exactly ONE column, named `Query Plan`, whose rows are the lines of the plan. The
//! engine under [`super`] (SQLite) has an `EXPLAIN` of its own that answers something else
//! entirely — the INSTRUCTIONS of its virtual machine, eight columns of them (`addr`,
//! `opcode`, `p1` …) — so a client reading the plan was handed a result set of the wrong
//! arity, named after a different engine's registers.
//!
//! What this module does is put the statement where the engine answers a PLAN rather than
//! instructions, in the two halves every reading beside it is built from
//! ([`super::typed_literals`], [`super::table_functions`]):
//!
//! * the rewriting that asks the engine for the plan ([`as_plan_query`]): an `EXPLAIN` of a
//!   statement becomes the engine's own plan request over the SAME statement, so what runs is
//!   the statement's plan and not its instructions — and the form that asks for the plan of a
//!   RUN (`EXPLAIN ANALYZE`) carries the statement to run beside that request;
//! * the rendering of what came back ([`as_query_plan`]): the engine's plan nodes, each a
//!   line under the node it hangs off, in the one column Athena answers a plan in.
//!
//! Athena answers a DISTRIBUTED plan, which it writes as one section per FRAGMENT of the
//! plan: a header line naming the fragment and how its output is distributed, the
//! measurements of a fragment that RAN, and the plan's nodes written under it. The engine
//! under [`super`] runs a statement as ONE fragment in this process, whose output goes
//! straight to the caller, so the plan answered here is that one fragment's header with the
//! engine's own nodes under it ([`PLAN_FRAGMENT`]).
//!
//! The plan is the ENGINE's own: its nodes are what the engine decided to do with the
//! statement over the relations the catalog resolved for it, and the rows a run of it
//! produced are the rows that run really produced. Nothing is synthesised from the
//! statement's text, and a statement the engine cannot plan fails exactly as it does when it
//! is run.

use ::sqlparser::ast::Statement as SqlStatement;

use super::StoredResultSet;
use crate::ops::types::{Datum, Row};
use crate::state::catalog_sql::statement::parse_statements;

/// The one column an `EXPLAIN` result set carries.
///
/// RECORDED behaviour: a client that runs `EXPLAIN <query>` and reads the result metadata
/// back is answered one `ColumnInfo` under this name.
pub const QUERY_PLAN_COLUMN: &str = "Query Plan";

/// How the engine under [`super`] is asked for the PLAN of a statement rather than for the
/// instructions it compiles to.
const PLAN_REQUEST: &str = "EXPLAIN QUERY PLAN ";

/// How deep one plan node is written under the node it hangs off.
const PLAN_INDENT: &str = "    ";

/// The header the plan's one FRAGMENT is written under: which fragment it is, and how the
/// rows it produces are distributed.
///
/// Athena writes a distributed plan as a section per fragment under such a header, numbered
/// from the fragment that hands the result over. The engine under [`super`] runs a statement
/// as one fragment in this process, which hands its rows straight to the caller — a single
/// destination — so the plan has this one fragment and the nodes hang under it.
const PLAN_FRAGMENT: &str = "Fragment 0 [SINGLE]";

/// What the OUTPUT of a fragment that ran is reported under, which Athena writes beside the
/// rows it produced: the measurement a plan of a RUN carries and a plan of nothing does not.
const FRAGMENT_OUTPUT: &str = "Output";

/// How deep a rendered plan node is written at most.
///
/// The EMULATOR's own bound: how many nodes a plan has is decided by the statement the caller
/// submitted, and a chain of them would otherwise be written at an indent that grows with the
/// plan's own length. A node deeper than this is written at this depth.
const MAX_PLAN_DEPTH: usize = 64;

/// The column of the engine's plan that carries WHAT a node does.
const PLAN_DETAIL_COLUMN: usize = 3;

/// The column of the engine's plan that carries a node's own number.
const PLAN_NODE_COLUMN: usize = 0;

/// The column of the engine's plan that carries the number of the node it hangs off.
const PLAN_PARENT_COLUMN: usize = 1;

/// What one statement that asks for a PLAN asks the engine for.
#[derive(Debug, Clone)]
pub(super) struct PlanRequest {
    /// How the engine is asked for the plan of the statement.
    pub request: String,
    /// The statement the plan is OF, as the engine reads it — what the form that asks for
    /// the plan of a run executes before the plan is asked for.
    pub statement: String,
    /// Whether the statement also RUNS the statement it plans (`EXPLAIN ANALYZE`), which is
    /// what makes its plan a plan of a run and its execution read the data.
    pub runs: bool,
}

/// What `sql` asks the engine for the PLAN of, or `None` when it is no `EXPLAIN` at all — in
/// which case the submitted statement is what the engine runs.
pub(super) fn as_plan_query(sql: &str) -> Option<PlanRequest> {
    // The check is on the submitted text first, so a statement that explains nothing is not
    // parsed again here.
    if !sql.trim_start().get(..1).is_some_and(|first| {
        first.eq_ignore_ascii_case("e")
    }) {
        return None;
    }
    let mut statements = parse_statements(sql)?;
    if statements.len() != 1 {
        return None;
    }
    // Both forms: the one that only plans the statement, and the one that runs it as well
    // ("EXPLAIN ANALYZE"), whose plan is the plan of that run.
    let SqlStatement::Explain {
        statement, analyze, ..
    } = statements.remove(0)
    else {
        return None;
    };
    let statement = statement.to_string();
    Some(PlanRequest {
        request: format!("{PLAN_REQUEST}{statement}"),
        statement,
        runs: analyze,
    })
}

/// The engine's plan as the result set an `EXPLAIN` answers with: one column under
/// [`QUERY_PLAN_COLUMN`], whose first row opens the plan's fragment ([`PLAN_FRAGMENT`]),
/// whose next row reports what a fragment that RAN produced (`produced_rows`, `None` for a
/// plan of no run), and whose every further row is one plan node, written under the node it
/// hangs off.
pub(super) fn as_query_plan(
    plan: &StoredResultSet,
    produced_rows: Option<i64>,
) -> StoredResultSet {
    let nodes: Vec<PlanNode> = plan.rows.iter().filter_map(PlanNode::of).collect();
    let mut rows = vec![plan_line(PLAN_FRAGMENT.to_string())];
    if let Some(produced) = produced_rows {
        rows.push(plan_line(format!(
            "{PLAN_INDENT}{FRAGMENT_OUTPUT}: {produced} rows"
        )));
    }
    rows.extend(nodes.iter().map(|node| {
        plan_line(format!(
            "{}{}",
            // One deeper than the fragment header the node hangs under.
            PLAN_INDENT.repeat(node.depth(&nodes).min(MAX_PLAN_DEPTH).saturating_add(1)),
            node.detail
        ))
    }));
    StoredResultSet {
        column_info: vec![super::column_metadata(
            QUERY_PLAN_COLUMN,
            Some(super::ColumnType::UNBOUNDED_VARCHAR),
        )],
        rows,
    }
}

/// One line of the plan, as the one column a plan is answered in carries it.
fn plan_line(text: String) -> Row {
    Row {
        data: Some(vec![Datum {
            var_char_value: Some(text),
        }]),
    }
}

/// The number the engine gives the ROOT of a plan, which the nodes at its top level hang
/// off.
const ROOT_NODE: i64 = 0;

/// One node of the engine's own plan: its number, the node it hangs off, and what it does.
#[derive(Debug, Clone)]
struct PlanNode {
    /// The node's own number.
    id: i64,
    /// The number of the node it hangs off, [`ROOT_NODE`] for a node at the top level.
    parent: i64,
    /// What the node does, as the engine wrote it.
    detail: String,
}

impl PlanNode {
    /// The node one row of the engine's plan states, or `None` for a row carrying none.
    fn of(row: &Row) -> Option<Self> {
        let data = row.data.as_ref()?;
        let text = |column: usize| -> Option<&str> {
            data.get(column)?.var_char_value.as_deref()
        };
        let numbered = |column: usize| -> i64 {
            text(column)
                .and_then(|number| number.parse().ok())
                .unwrap_or(ROOT_NODE)
        };
        Some(Self {
            id: numbered(PLAN_NODE_COLUMN),
            parent: numbered(PLAN_PARENT_COLUMN),
            detail: text(PLAN_DETAIL_COLUMN).unwrap_or_default().to_string(),
        })
    }

    /// How deep this node hangs: how many nodes stand between it and the root of the plan.
    ///
    /// Walked no further than the plan has nodes, so a numbering that is not a tree is still
    /// rendered rather than walked for ever.
    fn depth(&self, nodes: &[Self]) -> usize {
        let mut depth = 0;
        let mut above = self.parent;
        while above != ROOT_NODE && depth < nodes.len() {
            depth += 1;
            let Some(parent) = nodes.iter().find(|node| node.id == above) else {
                break;
            };
            above = parent.parent;
        }
        depth
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the plan-request table: what the row is about, the statement submitted, and
    /// the request it becomes with whether it runs what it plans (`None` where the statement
    /// asks for no plan at all).
    type RequestCase = (&'static str, &'static str, Option<(&'static str, bool)>);

    /// RULE: a statement that asks for a plan is put where the engine answers a plan, with
    /// the statement it plans beside it, and every other statement is handed on exactly as
    /// submitted.
    ///
    /// The rows differ along what the statement explains, whether it asks for a run as well,
    /// and whether it asks for a plan at all.
    #[test]
    fn a_statement_that_asks_for_a_plan_is_put_where_the_engine_answers_one() {
        // (case, the statement submitted, the plan request it becomes and whether it runs
        // what it plans)
        let cases: Vec<RequestCase> = vec![
            (
                "a plan of a projection",
                "EXPLAIN SELECT 1",
                Some(("EXPLAIN QUERY PLAN SELECT 1", false)),
            ),
            (
                "a plan of a read of a relation",
                "EXPLAIN SELECT id FROM \"shop.items\" WHERE id > 1",
                Some((
                    "EXPLAIN QUERY PLAN SELECT id FROM \"shop.items\" WHERE id > 1",
                    false,
                )),
            ),
            (
                "the same statement written in lower case",
                "explain select 1",
                Some(("EXPLAIN QUERY PLAN SELECT 1", false)),
            ),
            ("a projection", "SELECT 1", None),
            ("a statement that names no plan", "SHOW TABLES", None),
            (
                "a plan that also runs the statement",
                "EXPLAIN ANALYZE SELECT 1",
                Some(("EXPLAIN QUERY PLAN SELECT 1", true)),
            ),
            (
                "a plan of a read that also runs it",
                "EXPLAIN ANALYZE SELECT id FROM \"shop.items\"",
                Some(("EXPLAIN QUERY PLAN SELECT id FROM \"shop.items\"", true)),
            ),
            ("text that is no statement at all", "EXPLAIN", None),
        ];

        for (case, sql, expected) in &cases {
            let read = as_plan_query(sql);
            let actual = read
                .as_ref()
                .map(|plan| (plan.request.as_str(), plan.runs));
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            // The statement the plan is OF is what the form that runs it executes, so it is
            // the planned statement itself rather than the request for its plan.
            if let Some(plan) = read {
                assert!(
                    plan.request.ends_with(&plan.statement),
                    "case {case:?}: expected the request to ask for the plan of \
                     {:?}, got {:?}",
                    plan.statement,
                    plan.request
                );
            }
        }
    }

    /// RULE: the plan is answered as ONE column, named the way Athena names it, opening with
    /// the plan's fragment, reporting what a fragment that RAN produced, and carrying one row
    /// per plan node, each written under the node it hangs off.
    #[test]
    fn the_plan_is_one_column_of_nodes_each_under_the_node_it_hangs_off() {
        // A plan of three nodes: a root node, a node under it, and a node under that one.
        let engine_plan = StoredResultSet {
            column_info: Vec::new(),
            rows: vec![
                plan_row("2", "0", "SCAN shop.items"),
                plan_row("3", "2", "USE TEMP B-TREE FOR GROUP BY"),
                plan_row("4", "3", "LIST SUBQUERY"),
            ],
        };

        // (case, the rows a run of the plan produced, the lines the plan is answered as)
        let cases: Vec<(&str, Option<i64>, Vec<&str>)> = vec![
            (
                "a plan of no run",
                None,
                vec![
                    PLAN_FRAGMENT,
                    "    SCAN shop.items",
                    "        USE TEMP B-TREE FOR GROUP BY",
                    "            LIST SUBQUERY",
                ],
            ),
            (
                "a plan of a run, which reports what it produced",
                Some(3),
                vec![
                    PLAN_FRAGMENT,
                    "    Output: 3 rows",
                    "    SCAN shop.items",
                    "        USE TEMP B-TREE FOR GROUP BY",
                    "            LIST SUBQUERY",
                ],
            ),
        ];

        for (case, produced, expected) in &cases {
            let plan = as_query_plan(&engine_plan, *produced);
            let names: Vec<&str> = plan
                .column_info
                .iter()
                .map(|column| column.name.as_str())
                .collect();
            assert_eq!(
                names,
                vec![QUERY_PLAN_COLUMN],
                "case {case:?}: expected one {QUERY_PLAN_COLUMN:?} column, got {names:?}"
            );
            let lines: Vec<&str> = plan
                .rows
                .iter()
                .filter_map(|row| {
                    row.data
                        .as_ref()
                        .and_then(|data| data.first())
                        .and_then(|datum| datum.var_char_value.as_deref())
                })
                .collect();
            assert_eq!(
                &lines, expected,
                "case {case:?}: expected the lines {expected:?}, got {lines:?}"
            );
        }
    }

    /// One row of the engine's own plan: the node's number, the node it hangs off, a column
    /// the engine does not use, and what the node does.
    fn plan_row(node: &str, parent: &str, detail: &str) -> Row {
        Row {
            data: Some(
                [node, parent, "0", detail]
                    .iter()
                    .map(|value| Datum {
                        var_char_value: Some((*value).to_string()),
                    })
                    .collect(),
            ),
        }
    }
}
