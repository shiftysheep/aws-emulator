// SPDX-License-Identifier: CC0-1.0

//! The CONSTRAINTS a `CREATE TABLE` declares, which this data warehouse
//! CATALOGUES without enforcing.
//!
//! Amazon Redshift takes `PRIMARY KEY`, `UNIQUE` and `FOREIGN KEY` declarations
//! and records them, but it does not check them: its *CREATE TABLE* reference
//! states that uniqueness, primary-key and foreign-key constraints "are
//! informational only; they are not enforced by Amazon Redshift" — they are
//! there for the query planner, and a statement may write a duplicate of a
//! declared key or a row referencing nothing. `NOT NULL` is not one of them and
//! is left exactly as the declaration wrote it: the warehouse does enforce it.
//!
//! The engine behind this service enforces all three. So a `CREATE TABLE` is
//! handed to it with the three unenforced constraints REMOVED
//! ([`without_declared_constraints`], which takes them off the parsed statement
//! rather than out of its text), and what the declaration said is recorded here
//! ([`DeclaredConstraints`]) — because a client still reads those constraints
//! back out of the catalog, where `pg_constraint` reports one row per declared
//! constraint of a table ([`super::system_tables`]).
//!
//! It is the sibling of [`super::table_distribution`] and
//! [`super::column_encodings`]: the same shape, for the same reason — the engine
//! is handed a statement without a clause it would read differently, and what
//! that clause said is held beside the catalogue that publishes it. A record
//! whose relation the engine no longer holds is pruned with it, so what is held
//! is bounded by the relations the database itself holds.

use std::collections::{BTreeMap, BTreeSet};

use sqlparser::ast::{ColumnDef, ColumnOption, ColumnOptionDef, CreateTable, ObjectNamePart,
    Statement, TableConstraint};
use sqlparser::dialect::RedshiftSqlDialect;
use sqlparser::parser::Parser;

use super::table_distribution::relation_key;

/// How many tables one database keeps the declared constraints of.
///
/// The record is pruned to the relations the engine holds, so this is the
/// ceiling it cannot pass between two prunings rather than the size it settles
/// at — bounded like every other map this service grows on request. A table
/// whose entry had to make room for another reads back as a table that declared
/// no constraint, which is what an undeclared table reads back as anyway.
pub const MAX_CONSTRAINED_TABLES: usize = 4_096;

/// How many constraints ONE table's record keeps, bounded for the same reason:
/// a column list has room for as many as its text allows.
pub const MAX_CONSTRAINTS_PER_TABLE: usize = 256;

/// The schema a relation of no schema of its own is in, which is the schema its
/// constraints are catalogued under.
const DEFAULT_SCHEMA: &str = "public";

/// The keyword every statement that declares a constraint starts with.
const CREATE: &str = "create";

/// WHICH constraint one declaration is, of the three this warehouse catalogues
/// without enforcing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintKind {
    /// `PRIMARY KEY`.
    PrimaryKey,
    /// `UNIQUE`.
    Unique,
    /// `FOREIGN KEY` / `REFERENCES`.
    ForeignKey,
}

impl ConstraintKind {
    /// `pg_constraint.contype`: "the constraint type", one lower-case letter.
    ///
    /// Source: the PostgreSQL system catalog Amazon Redshift publishes —
    /// `p` for a primary key, `u` for a unique constraint and `f` for a foreign
    /// key.
    #[must_use]
    pub fn contype(self) -> &'static str {
        match self {
            Self::PrimaryKey => "p",
            Self::Unique => "u",
            Self::ForeignKey => "f",
        }
    }

    /// The suffix the server gives a constraint the statement did not name.
    ///
    /// Source: PostgreSQL's own naming of an unnamed constraint, which this
    /// server is derived from — `<table>_pkey` for a primary key,
    /// `<table>_<column…>_key` for a unique constraint and
    /// `<table>_<column…>_fkey` for a foreign key.
    fn suffix(self) -> &'static str {
        match self {
            Self::PrimaryKey => "pkey",
            Self::Unique => "key",
            Self::ForeignKey => "fkey",
        }
    }

    /// Whether a constraint of this kind names the columns in its own default
    /// name: a primary key is named after the table alone, the other two after
    /// the table and their columns.
    fn names_columns(self) -> bool {
        self != Self::PrimaryKey
    }
}

/// The relation a FOREIGN KEY refers to, and the columns of it that it refers
/// to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    /// The referenced relation's name parts, as the declaration wrote them.
    pub table: Vec<String>,
    /// The columns of it the declaration named, which may be none — a reference
    /// that names none refers to that relation's primary key.
    pub columns: Vec<String>,
}

/// ONE constraint a table declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Constraint {
    /// The constraint's name: the one the statement gave it, or the one the
    /// server gives an unnamed one.
    pub name: String,
    /// Which of the three it is.
    pub kind: ConstraintKind,
    /// The columns OF THIS TABLE it constrains, in the order the declaration
    /// names them.
    pub columns: Vec<String>,
    /// What a foreign key refers to, and `None` for the other two kinds.
    pub references: Option<Reference>,
}

/// What one `CREATE TABLE` declared: the table, and its constraints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    /// The table's name parts, as the statement wrote them.
    pub table: Vec<String>,
    /// The constraints it declared, column-level ones first in the order the
    /// columns are declared, then the table-level ones in the order the
    /// statement writes them.
    pub constraints: Vec<Constraint>,
}

/// The declared constraints of the tables of ONE database, by the key its schema
/// and its name make ([`relation_key`], the key the declared storage of a table
/// is held under too).
#[derive(Debug, Default, Clone)]
pub struct DeclaredConstraints {
    tables: BTreeMap<String, Vec<Constraint>>,
}

impl DeclaredConstraints {
    /// Record what a `CREATE TABLE` declared, replacing whatever was held under
    /// that key — a table created again declares its constraints again, and one
    /// created without any declares none.
    pub fn record(&mut self, declared: Declaration) {
        let Some(key) = declaration_key(&declared) else {
            return;
        };
        if !self.tables.contains_key(&key) && self.tables.len() >= MAX_CONSTRAINED_TABLES {
            if let Some(evicted) = self.tables.keys().next().cloned() {
                self.tables.remove(&evicted);
            }
        }
        self.tables.insert(key, declared.constraints);
    }

    /// The constraints the table `schema`.`table` declared, and none for a table
    /// nothing is held for.
    #[must_use]
    pub fn declared(&self, schema: &str, table: &str) -> &[Constraint] {
        self.tables
            .get(&relation_key(schema, table))
            .map_or(&[], Vec::as_slice)
    }

    /// Keep only the records of the relations `held` — the ones the ENGINE's own
    /// catalog holds now, each keyed by [`relation_key`] — and drop every other.
    ///
    /// What this record describes is a table of the database, so it lives
    /// exactly as long as that table does: a `DROP TABLE`, a `DROP SCHEMA
    /// CASCADE` and a `CREATE TABLE` the engine refused each leave a record
    /// naming a relation the database does not hold, and this is what takes it
    /// away.
    pub fn retain_relations(&mut self, held: &BTreeSet<String>) {
        self.tables.retain(|key, _| held.contains(key));
    }
}

/// The key the table a declaration names is held under: the name's last part is
/// the table, and the part before it the schema — the default schema for a name
/// that carries none.
fn declaration_key(declared: &Declaration) -> Option<String> {
    let (table, qualifier) = declared.table.split_last()?;
    Some(relation_key(
        qualifier.last().map_or(DEFAULT_SCHEMA, String::as_str),
        table,
    ))
}

/// Read `sql` as a `CREATE TABLE` and report the table it creates with the
/// constraints it declares, or `None` for every other statement.
///
/// Read off the PARSED statement, so a keyword inside a string literal or a
/// quoted identifier declares nothing. A statement that creates a TEMPORARY
/// table is not read: a temporary relation belongs to the connection that
/// created it and is held under that connection's own name, which is not a
/// table of the catalogue this record is read for.
#[must_use]
pub fn declared(sql: &str) -> Option<Declaration> {
    let create = created_table(sql)?;
    let table: Vec<String> = create
        .name
        .0
        .iter()
        .filter_map(ObjectNamePart::as_ident)
        .map(|part| part.value.clone())
        .collect();
    let name = table.last()?;
    let constraints = read_constraints(name, &create.columns, &create.constraints);
    Some(Declaration {
        table,
        constraints,
    })
}

/// The `CREATE TABLE` `sql` is, parsed as this dialect, or `None` for every
/// other statement.
///
/// The STORAGE attributes of this dialect are stripped first, for the same
/// reason the statement the engine runs has them stripped: they are no part of
/// the grammar the parser reads ([`super::warehouse_statements`]), which bounds
/// the length this reads at all.
fn created_table(sql: &str) -> Option<CreateTable> {
    // Only a `CREATE` statement declares a constraint, so nothing else is read
    // at all: this is called for every statement that ran.
    if !sql
        .trim_start()
        .get(..CREATE.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(CREATE))
    {
        return None;
    }
    let stripped = super::warehouse_statements::without_storage_attributes(sql);
    let text: &str = stripped.as_deref().unwrap_or(sql);
    let statements = Parser::parse_sql(&RedshiftSqlDialect {}, text).ok()?;
    let mut statements = statements.into_iter();
    let statement = statements.next()?;
    if statements.next().is_some() {
        return None;
    }
    match statement {
        Statement::CreateTable(create) if !create.temporary => Some(create),
        _ => None,
    }
}

/// The constraints one column list declares: the column-level ones in the order
/// the columns are declared, then the table-level ones in the order they are
/// written.
fn read_constraints(
    table: &str,
    columns: &[ColumnDef],
    declared: &[TableConstraint],
) -> Vec<Constraint> {
    let mut read: Vec<Constraint> = Vec::new();
    for column in columns {
        let held = column.name.value.clone();
        for option in &column.options {
            let named = option.name.as_ref().map(|name| name.value.clone());
            match &option.option {
                ColumnOption::Unique { is_primary, .. } => {
                    let kind = if *is_primary {
                        ConstraintKind::PrimaryKey
                    } else {
                        ConstraintKind::Unique
                    };
                    read.push(constraint(table, named, kind, vec![held.clone()], None));
                }
                ColumnOption::ForeignKey {
                    foreign_table,
                    referred_columns,
                    ..
                } => {
                    read.push(constraint(
                        table,
                        named,
                        ConstraintKind::ForeignKey,
                        vec![held.clone()],
                        Some(Reference {
                            table: name_parts(foreign_table),
                            columns: referred_columns
                                .iter()
                                .map(|column| column.value.clone())
                                .collect(),
                        }),
                    ));
                }
                _ => {}
            }
        }
    }
    for constrained in declared {
        match constrained {
            TableConstraint::PrimaryKey { name, columns, .. } => read.push(constraint(
                table,
                ident_name(name),
                ConstraintKind::PrimaryKey,
                index_columns(columns),
                None,
            )),
            TableConstraint::Unique { name, columns, .. } => read.push(constraint(
                table,
                ident_name(name),
                ConstraintKind::Unique,
                index_columns(columns),
                None,
            )),
            TableConstraint::ForeignKey {
                name,
                columns,
                foreign_table,
                referred_columns,
                ..
            } => read.push(constraint(
                table,
                ident_name(name),
                ConstraintKind::ForeignKey,
                columns.iter().map(|column| column.value.clone()).collect(),
                Some(Reference {
                    table: name_parts(foreign_table),
                    columns: referred_columns
                        .iter()
                        .map(|column| column.value.clone())
                        .collect(),
                }),
            )),
            _ => {}
        }
    }
    read.truncate(MAX_CONSTRAINTS_PER_TABLE);
    read
}

/// One constraint, under the name the statement gave it or the one the server
/// gives an unnamed one.
fn constraint(
    table: &str,
    named: Option<String>,
    kind: ConstraintKind,
    columns: Vec<String>,
    references: Option<Reference>,
) -> Constraint {
    let name = named.unwrap_or_else(|| default_name(table, kind, &columns));
    Constraint {
        name,
        kind,
        columns,
        references,
    }
}

/// The name the server gives a constraint the statement did not name:
/// `<table>_<column…>_<suffix>`, with the columns left out for a primary key,
/// which is named after its table alone.
fn default_name(table: &str, kind: ConstraintKind, columns: &[String]) -> String {
    let mut name = table.to_string();
    if kind.names_columns() {
        for column in columns {
            name.push('_');
            name.push_str(column);
        }
    }
    name.push('_');
    name.push_str(kind.suffix());
    name
}

/// A constraint's own name, when the statement gave it one.
fn ident_name(name: &Option<sqlparser::ast::Ident>) -> Option<String> {
    name.as_ref().map(|name| name.value.clone())
}

/// The parts of a relation's name, as the declaration wrote them.
fn name_parts(name: &sqlparser::ast::ObjectName) -> Vec<String> {
    name.0
        .iter()
        .filter_map(ObjectNamePart::as_ident)
        .map(|part| part.value.clone())
        .collect()
}

/// The columns a key's own column list names, read off the parsed list.
fn index_columns(columns: &[sqlparser::ast::IndexColumn]) -> Vec<String> {
    columns
        .iter()
        .filter_map(|column| match &column.column.expr {
            sqlparser::ast::Expr::Identifier(ident) => Some(ident.value.clone()),
            _ => None,
        })
        .collect()
}

/// Take the constraints this warehouse does not ENFORCE off the parsed
/// statement, and report whether any were there.
///
/// What is left is the declaration minus its keys: the columns, their types and
/// the options that describe their own values — `NOT NULL` and `DEFAULT` among
/// them — so the table the engine creates holds exactly what the statement
/// declared it to hold, and a statement writing a duplicate of a declared key is
/// carried out rather than refused.
///
/// What a PRIMARY KEY says about NULLS is NOT taken off with it. A primary key's
/// columns admit no null on a PostgreSQL-derived server — Amazon Redshift's
/// *CREATE TABLE* reference requires a primary key's columns to be declared
/// `NOT NULL`, and its catalogue reports them so — and that is a constraint on
/// each COLUMN's own values rather than a key over the table, so the columns a
/// primary key names are declared `NOT NULL` where the statement did not already
/// declare them so.
pub fn without_declared_constraints(statement: &mut Statement) -> bool {
    let Statement::CreateTable(create) = statement else {
        return false;
    };
    // The columns of a table-level primary key, read before the keys come off:
    // the declaration of each of them carries the `NOT NULL` that key implies.
    let mut keyed: Vec<String> = Vec::new();
    for constraint in &create.constraints {
        if let TableConstraint::PrimaryKey { columns, .. } = constraint {
            keyed.extend(index_columns(columns));
        }
    }
    let mut changed = false;
    for column in &mut create.columns {
        let before = column.options.len();
        // A column-level primary key implies the same `NOT NULL`.
        let primary = column.options.iter().any(|option| {
            matches!(
                option.option,
                ColumnOption::Unique {
                    is_primary: true,
                    ..
                }
            )
        }) || keyed
            .iter()
            .any(|named| named.eq_ignore_ascii_case(&column.name.value));
        column.options.retain(|option| {
            !matches!(
                option.option,
                ColumnOption::Unique { .. } | ColumnOption::ForeignKey { .. }
            )
        });
        changed = changed || column.options.len() != before;
        let declared_not_null = column
            .options
            .iter()
            .any(|option| matches!(option.option, ColumnOption::NotNull));
        if primary && !declared_not_null {
            column.options.push(ColumnOptionDef {
                name: None,
                option: ColumnOption::NotNull,
            });
            changed = true;
        }
    }
    let before = create.constraints.len();
    create.constraints.retain(|constraint| {
        !matches!(
            constraint,
            TableConstraint::PrimaryKey { .. }
                | TableConstraint::Unique { .. }
                | TableConstraint::ForeignKey { .. }
        )
    });
    changed || create.constraints.len() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `CREATE TABLE`, and the constraints the catalogue must then report
    /// for it.
    struct Row {
        case: &'static str,
        sql: &'static str,
        /// Each constraint, as `(name, contype, columns, referenced table)`.
        constraints: &'static [(&'static str, &'static str, &'static [&'static str], &'static str)],
    }

    /// The rows span what the rule generalises over: each of the three kinds, in
    /// its column-level and its table-level form, named and unnamed, over one
    /// column and over several, on a table of a schema and of none, beside a
    /// table that declares no constraint at all.
    ///
    /// Source for the forms: the Amazon Redshift *CREATE TABLE* reference's
    /// `column_constraints` ("[ UNIQUE ] [ PRIMARY KEY ] [ REFERENCES reftable
    /// [ ( refcolumn ) ] ]") and `table_constraints` ("[ UNIQUE ( column_name
    /// [, … ] ) ] [ PRIMARY KEY ( column_name [, … ] ) ] [ FOREIGN KEY (
    /// column_name [, … ] ) REFERENCES reftable [ ( refcolumn ) ] ]"), each
    /// optionally introduced by `CONSTRAINT constraint_name`.
    const ROWS: &[Row] = &[
        Row {
            case: "a column-level primary key",
            sql: "CREATE TABLE orders (id INTEGER PRIMARY KEY, code VARCHAR(8))",
            constraints: &[("orders_pkey", "p", &["id"], "")],
        },
        Row {
            case: "a column-level unique constraint",
            sql: "CREATE TABLE orders (id INTEGER, code VARCHAR(8) UNIQUE)",
            constraints: &[("orders_code_key", "u", &["code"], "")],
        },
        Row {
            case: "both on one table, each on its own column",
            sql: "CREATE TABLE orders (id INTEGER PRIMARY KEY, code VARCHAR(8) UNIQUE)",
            constraints: &[
                ("orders_pkey", "p", &["id"], ""),
                ("orders_code_key", "u", &["code"], ""),
            ],
        },
        Row {
            case: "a table-level primary key over several columns",
            sql: "CREATE TABLE sales (region VARCHAR(8), day DATE, PRIMARY KEY (region, day))",
            constraints: &[("sales_pkey", "p", &["region", "day"], "")],
        },
        Row {
            case: "a table-level unique constraint over several columns",
            sql: "CREATE TABLE sales (region VARCHAR(8), day DATE, UNIQUE (region, day))",
            constraints: &[("sales_region_day_key", "u", &["region", "day"], "")],
        },
        Row {
            case: "constraints the statement names itself",
            sql: "CREATE TABLE sales (region VARCHAR(8), day DATE, \
                  CONSTRAINT by_region PRIMARY KEY (region), \
                  CONSTRAINT by_day UNIQUE (day))",
            constraints: &[
                ("by_region", "p", &["region"], ""),
                ("by_day", "u", &["day"], ""),
            ],
        },
        Row {
            case: "a column-level reference to another table",
            sql: "CREATE TABLE lines (order_id INTEGER REFERENCES orders (id))",
            constraints: &[("lines_order_id_fkey", "f", &["order_id"], "orders")],
        },
        Row {
            case: "a table-level foreign key",
            sql: "CREATE TABLE lines (order_id INTEGER, \
                  FOREIGN KEY (order_id) REFERENCES orders (id))",
            constraints: &[("lines_order_id_fkey", "f", &["order_id"], "orders")],
        },
        Row {
            case: "a table of a schema of its own",
            sql: "CREATE TABLE reporting.totals (id INTEGER PRIMARY KEY)",
            constraints: &[("totals_pkey", "p", &["id"], "")],
        },
        Row {
            case: "a table that declares no constraint at all",
            sql: "CREATE TABLE plain (id INTEGER NOT NULL, label VARCHAR(16) DEFAULT 'x')",
            constraints: &[],
        },
        Row {
            case: "a key declared beside the storage attributes of this dialect",
            sql: "CREATE TABLE spread (id INTEGER PRIMARY KEY ENCODE az64, part INTEGER) \
                  DISTSTYLE KEY DISTKEY(part) SORTKEY(id)",
            constraints: &[("spread_pkey", "p", &["id"], "")],
        },
    ];

    /// RULE: the constraints a table's catalogue reports are the ones that
    /// table's own `CREATE TABLE` declared, under the name the statement gave
    /// them or the one the server gives an unnamed constraint.
    #[test]
    fn the_catalogue_reports_the_constraints_the_declaration_made() {
        for row in ROWS {
            let declaration = declared(row.sql)
                .unwrap_or_else(|| panic!("case {:?}: the CREATE TABLE must be read", row.case));
            let read: Vec<(String, &str, Vec<String>, String)> = declaration
                .constraints
                .iter()
                .map(|constraint| {
                    (
                        constraint.name.clone(),
                        constraint.kind.contype(),
                        constraint.columns.clone(),
                        constraint
                            .references
                            .as_ref()
                            .map(|reference| reference.table.join("."))
                            .unwrap_or_default(),
                    )
                })
                .collect();
            let expected: Vec<(String, &str, Vec<String>, String)> = row
                .constraints
                .iter()
                .map(|(name, contype, columns, referenced)| {
                    (
                        (*name).to_string(),
                        *contype,
                        columns.iter().map(|column| (*column).to_string()).collect(),
                        (*referenced).to_string(),
                    )
                })
                .collect();
            assert_eq!(
                read, expected,
                "case {:?}: expected {expected:?}, got {read:?}",
                row.case
            );
        }
    }

    /// A table nothing is held for reads back as a table that declared no
    /// constraint, and a record whose relation the engine no longer holds is
    /// pruned away.
    #[test]
    fn a_table_nothing_is_held_for_declares_no_constraint() {
        let mut held = DeclaredConstraints::default();
        held.record(
            declared("CREATE TABLE reporting.totals (id INTEGER PRIMARY KEY)")
                .expect("the CREATE TABLE is read"),
        );
        held.record(
            declared("CREATE TABLE plain (code VARCHAR(8) UNIQUE)")
                .expect("the CREATE TABLE is read"),
        );
        // The schema and the name are matched without regard to case, as the
        // engine resolves them.
        assert_eq!(
            held.declared("REPORTING", "Totals").len(),
            1,
            "case the recorded table: its one constraint is reported"
        );
        assert_eq!(
            held.declared("public", "plain").len(),
            1,
            "case a table of no schema: it is held under the default schema"
        );
        assert!(
            held.declared("staging", "totals").is_empty(),
            "case a table of another schema: nothing is held for it"
        );

        let catalog: BTreeSet<String> = [relation_key("public", "plain")].into_iter().collect();
        held.retain_relations(&catalog);
        assert_eq!(
            held.declared("public", "plain").len(),
            1,
            "case after the prune: the relation the catalog holds keeps its record"
        );
        assert!(
            held.declared("reporting", "totals").is_empty(),
            "case after the prune: the relation the catalog no longer holds has none"
        );
    }

    /// The statement the ENGINE runs carries no key: the three unenforced
    /// constraints are taken off it, the options that describe a column's own
    /// values stay, and the `NOT NULL` a primary key implies for each of its
    /// columns is declared.
    #[test]
    fn the_engine_runs_the_declaration_without_its_keys() {
        /// One statement, whether a key came off it, and the columns the
        /// statement the engine runs must declare `NOT NULL`.
        struct Row {
            sql: &'static str,
            stripped: bool,
            not_null: &'static [&'static str],
        }
        let cases = [
            Row {
                sql: "CREATE TABLE orders (id INTEGER PRIMARY KEY, code VARCHAR(8) UNIQUE)",
                stripped: true,
                not_null: &["id"],
            },
            Row {
                sql: "CREATE TABLE sales (region VARCHAR(8), day DATE, amount INTEGER, \
                      PRIMARY KEY (region, day))",
                stripped: true,
                not_null: &["region", "day"],
            },
            // A primary-key column the statement already declared NOT NULL
            // keeps the one declaration.
            Row {
                sql: "CREATE TABLE keyed (id INTEGER NOT NULL PRIMARY KEY)",
                stripped: true,
                not_null: &["id"],
            },
            // A unique constraint and a foreign key say nothing about nulls, so
            // neither leaves one behind.
            Row {
                sql: "CREATE TABLE lines (order_id INTEGER REFERENCES orders (id))",
                stripped: true,
                not_null: &[],
            },
            Row {
                sql: "CREATE TABLE codes (code VARCHAR(8) UNIQUE)",
                stripped: true,
                not_null: &[],
            },
            Row {
                sql: "CREATE TABLE plain (id INTEGER NOT NULL, label VARCHAR(16) DEFAULT 'x')",
                stripped: false,
                not_null: &["id"],
            },
        ];
        for case in cases {
            let sql = case.sql;
            let mut statements = Parser::parse_sql(&RedshiftSqlDialect {}, sql)
                .unwrap_or_else(|error| panic!("case {sql:?}: must parse, got {error}"));
            let [statement] = statements.as_mut_slice() else {
                panic!("case {sql:?}: one statement");
            };
            let stripped = without_declared_constraints(statement);
            assert_eq!(
                stripped, case.stripped,
                "case {sql:?}: expected the keys to be stripped: {}",
                case.stripped
            );
            let text = statement.to_string();
            let shouted = text.to_ascii_uppercase();
            for key in ["PRIMARY KEY", "UNIQUE", "REFERENCES", "FOREIGN KEY"] {
                assert!(
                    !shouted.contains(key),
                    "case {sql:?}: the engine's statement names no {key}, got {text:?}"
                );
            }
            // The columns the engine's statement declares NOT NULL are exactly
            // the ones a primary key named, plus the ones the statement
            // declared so itself.
            let Statement::CreateTable(create) = &*statement else {
                panic!("case {sql:?}: a CREATE TABLE");
            };
            let refusing: Vec<String> = create
                .columns
                .iter()
                .filter(|column| {
                    column
                        .options
                        .iter()
                        .any(|option| matches!(option.option, ColumnOption::NotNull))
                })
                .map(|column| column.name.value.clone())
                .collect();
            assert_eq!(
                refusing, case.not_null,
                "case {sql:?}: expected {:?} to admit no null, got {refusing:?}",
                case.not_null
            );
            // And what describes a column's own values is still declared.
            if !case.stripped {
                assert!(
                    shouted.contains("DEFAULT"),
                    "case {sql:?}: a declared DEFAULT stays, got {text:?}"
                );
            }
        }
    }
}
