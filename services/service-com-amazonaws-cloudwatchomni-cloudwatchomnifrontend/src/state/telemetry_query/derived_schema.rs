// SPDX-License-Identifier: CC0-1.0

//! The relations a telemetry query DEFINES for itself, and whether every column it reads out of
//! one is a column that relation produces.
//!
//! A datastore is read schema-on-read — a field the reading names is a field of the record,
//! carrying no value where no record holds one ([`super::super::telemetry_records`]) — so no
//! column of a datastore is a column that does not exist. A relation the STATEMENT defines is
//! the other case: a sub-query in a `FROM` clause and a common table expression each carry the
//! projection they are written as, so the columns they produce are fixed by the statement
//! itself, and a column read out of one that it does not produce is a reference nothing can
//! resolve. The planner answers that before the statement runs, which is why it is read here, at
//! admission, rather than left to fail the run.
//!
//! What a relation produces is read only where the statement FIXES it: a projection whose every
//! item carries a name (an alias, or the column it reads), or an alias that declares the column
//! names itself. A projection that carries a wildcard, or an item with no name of its own, fixes
//! no column list, and neither does a relation the statement defines twice under one name — so
//! nothing read out of those is refused here, and whatever the engine makes of it is the run's
//! answer.

use std::collections::HashMap;
use std::ops::ControlFlow;

use ::sqlparser::ast::{
    Cte, Expr, Query, Select, SelectItem, SetExpr, Statement, TableAlias, TableFactor, Visit,
    Visitor,
};

/// The first column `statement` reads out of a relation it defines for itself that the relation
/// does not produce: the qualified column as the statement wrote it, and every column that
/// relation DOES produce, qualified the same way and in the order the relation projects them.
///
/// `None` when every such reference resolves, which is every statement that defines no relation
/// of its own among them.
pub(super) fn unproduced_column(statement: &Statement) -> Option<(String, Vec<String>)> {
    let defined = SchemaWalk::of(statement, SchemaPass::Relations).defined;
    if defined.is_empty() {
        return None;
    }
    for (qualifier, column) in SchemaWalk::of(statement, SchemaPass::Columns).qualified {
        let Some(Some(relation)) = defined.get(&folded(&qualifier)) else {
            continue;
        };
        if relation
            .columns
            .iter()
            .any(|produced| produced.eq_ignore_ascii_case(&column))
        {
            continue;
        }
        let valid = relation
            .columns
            .iter()
            .map(|produced| format!("{}.{produced}", relation.named))
            .collect();
        return Some((format!("{qualifier}.{column}"), valid));
    }
    None
}

/// One relation the statement defined for itself.
#[derive(Debug, Clone)]
struct DefinedRelation {
    /// The name the statement declared it under, which is how a refusal names its columns.
    named: String,
    /// The columns it produces, in the order its projection answers them.
    columns: Vec<String>,
}

/// Which pass of the reading a walk is.
///
/// Both passes are driven with ONE visitor because each is a walk of the same kind of parse
/// tree, and the parser's walk is compiled once per visitor type it is driven with. They are
/// separate passes because a relation is DEFINED further down the tree than the projection that
/// reads out of it, so every definition has to be in hand before any reference is judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SchemaPass {
    /// Collect the relations the statement defines for itself.
    Relations,
    /// Collect every qualified column the statement reads.
    Columns,
}

/// One pass of the reading.
#[derive(Debug)]
struct SchemaWalk {
    /// Which pass this walk is.
    pass: SchemaPass,
    /// The relations the statement defines, keyed by the name folded the way an unquoted
    /// identifier is matched; `None` for a relation whose columns the statement does not fix,
    /// and for one defined twice under the same name.
    defined: HashMap<String, Option<DefinedRelation>>,
    /// Every qualified column read, as `(qualifier, column)`, in the order the walk met them.
    qualified: Vec<(String, String)>,
}

impl SchemaWalk {
    /// What one walk of `statement` in `pass` collects.
    fn of(statement: &Statement, pass: SchemaPass) -> Self {
        let mut walk = Self {
            pass,
            defined: HashMap::new(),
            qualified: Vec::new(),
        };
        let _ = statement.visit(&mut walk);
        walk
    }

    /// Record that the statement defines a relation `named` producing `columns`, or that it
    /// defines one whose columns it does not fix (`None`).
    ///
    /// A name the statement defines TWICE is no one relation, so nothing read out of it is
    /// judged here: the second definition clears what the first recorded.
    fn define(&mut self, named: &str, columns: Option<Vec<String>>) {
        let defined = columns.map(|columns| DefinedRelation {
            named: named.to_string(),
            columns,
        });
        self.defined
            .entry(folded(named))
            .and_modify(|held| *held = None)
            .or_insert(defined);
    }

    /// Record every relation one query defines: its common table expressions, and the
    /// sub-queries its own `FROM` clauses read under a name.
    ///
    /// A sub-query nested inside one of those is reached by the walk itself, which visits every
    /// query of the statement.
    fn define_in(&mut self, query: &Query) {
        for cte in query.with.iter().flat_map(|with| with.cte_tables.iter()) {
            self.define(&cte.alias.name.value, cte_columns(cte));
        }
        // Read over an explicit list of the branches still to read rather than by calling
        // itself, so however many branches a set operation chains each costs one entry of that
        // list instead of one stack frame.
        let mut unread: Vec<&SetExpr> = vec![&query.body];
        while let Some(body) = unread.pop() {
            match body {
                SetExpr::Select(select) => self.define_read_by(select),
                SetExpr::SetOperation { left, right, .. } => {
                    unread.push(left);
                    unread.push(right);
                }
                _ => {}
            }
        }
    }

    /// Record every sub-query one select reads under a name, in its `FROM` clause and in each
    /// relation it joins to.
    fn define_read_by(&mut self, select: &Select) {
        for read in &select.from {
            self.define_factor(&read.relation);
            for join in &read.joins {
                self.define_factor(&join.relation);
            }
        }
    }

    /// Record one relation of a `FROM` clause: a sub-query read under a name, with the columns
    /// its projection fixes, and every other kind under the name it is read as, whose columns
    /// the statement does not fix.
    ///
    /// Every other kind is a table the reading resolves against the STORE, so it produces
    /// whatever that table does — but it still OCCUPIES the name it is read under, and that is
    /// why it is recorded: a name read as a plain table's alias in one scope clears whatever a
    /// sub-query of the same name fixed in another, so nothing qualified by it is judged
    /// against a column list that is not the one in scope.
    fn define_factor(&mut self, factor: &TableFactor) {
        match factor {
            TableFactor::Derived {
                subquery,
                alias: Some(alias),
                ..
            } => {
                let columns = declared_columns(alias).or_else(|| projected_columns(subquery));
                self.define(&alias.name.value, columns);
            }
            other => {
                if let Some(alias) = read_under(other) {
                    self.define(&alias.name.value, None);
                }
            }
        }
    }
}

impl Visitor for SchemaWalk {
    /// The walk never stops early: every query and every expression of the statement is read.
    type Break = ();

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<Self::Break> {
        if self.pass == SchemaPass::Relations {
            self.define_in(query);
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_expr(&mut self, expression: &Expr) -> ControlFlow<Self::Break> {
        if self.pass == SchemaPass::Columns {
            if let Expr::CompoundIdentifier(parts) = expression {
                // `<relation>.<column>`: a reference of any other arity names a column inside
                // something deeper than one relation of this statement, which is not what is
                // read here.
                if let [qualifier, column] = parts.as_slice() {
                    self.qualified
                        .push((qualifier.value.clone(), column.value.clone()));
                }
            }
        }
        ControlFlow::Continue(())
    }
}

/// The columns one common table expression produces: the ones its own alias declares, and
/// otherwise the ones the query it is defined by projects.
fn cte_columns(cte: &Cte) -> Option<Vec<String>> {
    declared_columns(&cte.alias).or_else(|| projected_columns(&cte.query))
}

/// The name a relation that is NOT a sub-query is read under, where it carries one.
///
/// A telemetry query's `FROM` names a table this account holds — a datastore or a view — or a
/// join of such, either of which may be read under a name of its own. A relation of any other
/// kind resolves against nothing this store holds ([`super::table_not_found_message`]), so a
/// query naming one never reaches a reading of its columns.
fn read_under(factor: &TableFactor) -> Option<&TableAlias> {
    match factor {
        TableFactor::Table { alias, .. } | TableFactor::NestedJoin { alias, .. } => alias.as_ref(),
        _ => None,
    }
}

/// The columns an alias declares for the relation it names, or `None` when it declares none.
fn declared_columns(alias: &TableAlias) -> Option<Vec<String>> {
    let declared: Vec<String> = alias
        .columns
        .iter()
        .map(|column| column.name.value.clone())
        .collect();
    (!declared.is_empty()).then_some(declared)
}

/// The columns one query projects, in the order it projects them, or `None` where the query
/// does not fix them: a branch that is not one select list, or a projection carrying an item
/// with no name of its own.
fn projected_columns(query: &Query) -> Option<Vec<String>> {
    let SetExpr::Select(select) = query.body.as_ref() else {
        return None;
    };
    let projected: Option<Vec<String>> = select.projection.iter().map(projected_name).collect();
    projected.filter(|columns| !columns.is_empty())
}

/// The name one projected item answers under: the alias it carries, the column it reads, or
/// `None` for an item the statement gives no name of its own — a wildcard, and an expression
/// written without an alias.
fn projected_name(item: &SelectItem) -> Option<String> {
    match item {
        SelectItem::ExprWithAlias { alias, .. } => Some(alias.value.clone()),
        SelectItem::UnnamedExpr(Expr::Identifier(ident)) => Some(ident.value.clone()),
        SelectItem::UnnamedExpr(Expr::CompoundIdentifier(parts)) => {
            parts.last().map(|ident| ident.value.clone())
        }
        _ => None,
    }
}

/// `named` folded the way an unquoted identifier is matched, which is how one relation is told
/// from another however the statement spells it.
fn folded(named: &str) -> String {
    named.to_ascii_lowercase()
}

#[cfg(test)]
mod tests;
