// SPDX-License-Identifier: CC0-1.0

//! The system CATALOGUE of a database's table definitions, driven over the wire
//! through the shared harness in [`super::emulator`]: every call below is a real
//! `POST /` with `X-Amz-Target: RedshiftData.<Operation>`, so what is asserted
//! is the emulator's HTTP behaviour and not a handler's return value.
//!
//! The rules under test:
//!
//! * a Redshift database CATALOGUES the keys its tables declare and ENFORCES
//!   none of them — the *CREATE TABLE* reference states that uniqueness,
//!   primary-key and foreign-key constraints "are informational only; they are
//!   not enforced by Amazon Redshift" — so `pg_constraint` reports one row per
//!   declared constraint of a table, and a statement writing a duplicate of a
//!   declared key is carried out;
//! * a Redshift database publishes the standard `information_schema` views over
//!   its own table metadata, so `information_schema.tables` reports the tables
//!   and views the database holds and `information_schema.columns` one row per
//!   column of each of them, with `character_maximum_length` the declared
//!   maximum length of a character column;
//! * a character type's published maximum is part of the type — "up to 65535
//!   bytes" for `VARCHAR` and 4096 for `CHAR` (the *Character types* chapter) —
//!   so a statement declaring one wider than it names no type the warehouse has
//!   and is refused rather than run.
//!
//! Each is asserted over a TABLE of declarations rather than one case: the rows
//! differ in which kind of key is declared, in its column-level and its
//! table-level form, named and unnamed, over one column and over several, and —
//! for the second rule — in the type and the declared width of each column,
//! including a declaration that names no width at all.

use serde_json::{json, Value};

use super::emulator::{id_of, list, wait_for_terminal, Emulator, WAIT_SECONDS};

/// The connection every submission below is made with: one documented
/// authorization combination (a provisioned cluster as a database user).
fn connection() -> Value {
    json!({"ClusterIdentifier": "my-cluster", "Database": "dev", "DbUser": "awsuser"})
}

/// Run `sql` and wait for it to end, whatever it ends as.
async fn ended(emulator: &Emulator, case: &str, sql: &str) -> Value {
    let mut request = connection();
    request["Sql"] = json!(sql);
    request["WaitTimeSeconds"] = json!(WAIT_SECONDS);
    let submitted = emulator.ok("ExecuteStatement", &request).await;
    wait_for_terminal(emulator, case, &id_of(&submitted)).await
}

/// Run `sql`, wait for it, and require that it FINISHED.
async fn finished(emulator: &Emulator, case: &str, sql: &str) -> Value {
    let described = ended(emulator, case, sql).await;
    assert_eq!(
        described["Status"], "FINISHED",
        "case {case}: [{sql}] must FINISH, got {described}"
    );
    described
}

/// The rows `sql` answers, each cell rendered as the text it carries.
async fn rows(emulator: &Emulator, case: &str, sql: &str) -> Vec<Vec<String>> {
    let described = finished(emulator, case, sql).await;
    let fetched = emulator
        .ok("GetStatementResult", &json!({"Id": described["Id"]}))
        .await;
    list(&fetched, "Records")
        .iter()
        .map(|record| {
            record
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .map(cell)
                .collect()
        })
        .collect()
}

/// One field of a result record as the text it carries, with the null field
/// rendered as the word this suite compares a null against.
fn cell(field: &Value) -> String {
    if field["isNull"].as_bool() == Some(true) {
        return NULL_CELL.to_string();
    }
    for member in ["stringValue", "longValue", "doubleValue", "booleanValue"] {
        match field.get(member) {
            Some(Value::String(text)) => return text.clone(),
            Some(Value::Null) | None => {}
            Some(other) => return other.to_string(),
        }
    }
    field.to_string()
}

/// How this suite spells a field the result set reports as null.
const NULL_CELL: &str = "NULL";

/// One table and the constraints its declaration must be catalogued as.
struct Keyed {
    case: &'static str,
    /// The table's name.
    table: &'static str,
    /// The statement that creates it.
    create: &'static str,
    /// Each catalogued constraint, as `(conname, contype, conkey)`, in
    /// constraint-name order — which is the order the reads below ask for.
    constraints: &'static [(&'static str, &'static str, &'static str)],
    /// A pair of statements that write the SAME value of the declared key
    /// twice. Both are carried out, because the key is informational.
    duplicates: &'static [&'static str],
}

/// The declarations the first rule is asserted over.
///
/// Source for the forms: the Amazon Redshift *CREATE TABLE* reference's
/// `column_constraints` and `table_constraints`; for the `contype` letter and
/// the `conkey` column numbers, the `pg_constraint` relation of the PostgreSQL
/// release Amazon Redshift is derived from — `p` a primary key, `u` a unique
/// constraint, `f` a foreign key, and `conkey` the positions of the constrained
/// columns in their table, counted from one.
const KEYED: &[Keyed] = &[
    Keyed {
        case: "a column-level primary key and a column-level unique constraint",
        table: "orders",
        create: "CREATE TABLE orders (id INTEGER PRIMARY KEY, code VARCHAR(8) UNIQUE, \
                 amount INTEGER)",
        constraints: &[
            ("orders_code_key", "u", "{2}"),
            ("orders_pkey", "p", "{1}"),
        ],
        duplicates: &[
            "INSERT INTO orders VALUES (1, 'abc', 10)",
            "INSERT INTO orders VALUES (1, 'abc', 20)",
        ],
    },
    Keyed {
        case: "a table-level primary key over several columns",
        table: "sales",
        create: "CREATE TABLE sales (region VARCHAR(8), day DATE, amount INTEGER, \
                 PRIMARY KEY (region, day))",
        constraints: &[("sales_pkey", "p", "{1,2}")],
        duplicates: &[
            "INSERT INTO sales VALUES ('west', '2024-01-01', 1)",
            "INSERT INTO sales VALUES ('west', '2024-01-01', 2)",
        ],
    },
    Keyed {
        case: "a table-level unique constraint the statement names itself",
        table: "regions",
        create: "CREATE TABLE regions (name VARCHAR(16), code VARCHAR(4), \
                 CONSTRAINT by_code UNIQUE (code))",
        constraints: &[("by_code", "u", "{2}")],
        duplicates: &[
            "INSERT INTO regions VALUES ('west', 'w')",
            "INSERT INTO regions VALUES ('east', 'w')",
        ],
    },
    Keyed {
        case: "a table that declares no key at all",
        table: "plain",
        create: "CREATE TABLE plain (id INTEGER NOT NULL, label VARCHAR(16))",
        constraints: &[],
        duplicates: &[
            "INSERT INTO plain VALUES (7, 'x')",
            "INSERT INTO plain VALUES (7, 'y')",
        ],
    },
    Keyed {
        case: "a key declared beside this dialect's own storage attributes",
        table: "spread",
        create: "CREATE TABLE spread (id INTEGER PRIMARY KEY ENCODE az64, part INTEGER) \
                 DISTSTYLE KEY DISTKEY(part) SORTKEY(id)",
        constraints: &[("spread_pkey", "p", "{1}")],
        duplicates: &[
            "INSERT INTO spread VALUES (3, 1)",
            "INSERT INTO spread VALUES (3, 2)",
        ],
    },
];

/// RULE: the catalogue reports the keys a table's own `CREATE TABLE` declared,
/// and the database enforces none of them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_declared_keys_are_catalogued_and_enforced_by_nothing() {
    let emulator = Emulator::new();
    for keyed in KEYED {
        finished(&emulator, keyed.case, keyed.create).await;
    }
    // The table a foreign key refers to is created before the key itself, which
    // is the order a reference to an existing table is declared in.
    finished(
        &emulator,
        "a foreign key",
        "CREATE TABLE lines (order_id INTEGER, qty INTEGER, \
         FOREIGN KEY (order_id) REFERENCES orders (id))",
    )
    .await;

    for keyed in KEYED {
        let read = rows(
            &emulator,
            keyed.case,
            &format!(
                "SELECT conname, contype::VARCHAR, conkey FROM pg_constraint \
                 WHERE conrelid = '{}'::regclass ORDER BY conname",
                keyed.table
            ),
        )
        .await;
        let expected: Vec<Vec<String>> = keyed
            .constraints
            .iter()
            .map(|(name, contype, conkey)| {
                vec![
                    (*name).to_string(),
                    (*contype).to_string(),
                    (*conkey).to_string(),
                ]
            })
            .collect();
        assert_eq!(
            read, expected,
            "case {:?}: the catalogue reports {expected:?} for {}, got {read:?}",
            keyed.case, keyed.table
        );

        // And the key constrains nothing: both statements writing the same key
        // value are carried out, and both rows are there afterwards.
        for statement in keyed.duplicates {
            finished(&emulator, keyed.case, statement).await;
        }
        let held = rows(
            &emulator,
            keyed.case,
            &format!("SELECT count(*) FROM {}", keyed.table),
        )
        .await;
        assert_eq!(
            held,
            vec![vec![keyed.duplicates.len().to_string()]],
            "case {:?}: every row written into {} is stored, got {held:?}",
            keyed.case,
            keyed.table
        );
    }

    // A FOREIGN KEY is catalogued the same way, and carries the table and the
    // columns it refers to beside its own.
    let referencing = rows(
        &emulator,
        "a foreign key",
        "SELECT conname, contype::VARCHAR, conkey, confkey, confupdtype, confmatchtype \
         FROM pg_constraint WHERE conrelid = 'lines'::regclass",
    )
    .await;
    assert_eq!(
        referencing,
        vec![vec![
            "lines_order_id_fkey".to_string(),
            "f".to_string(),
            "{1}".to_string(),
            "{1}".to_string(),
            "a".to_string(),
            "u".to_string(),
        ]],
        "case a foreign key: the catalogue reports the reference, got {referencing:?}"
    );
    // It refers to the relation the catalogue reports that table under, so a
    // join over the two ids finds it.
    let joined = rows(
        &emulator,
        "a foreign key",
        "SELECT t.\"table\" FROM pg_constraint c JOIN svv_table_info t \
         ON t.table_id = c.confrelid WHERE c.contype::VARCHAR = 'f'",
    )
    .await;
    assert_eq!(
        joined,
        vec![vec!["orders".to_string()]],
        "case a foreign key: its referenced id is the id the catalogue reports orders under, \
         got {joined:?}"
    );

    // A name the database holds no relation under resolves to no relation at
    // all, which is the refusal the cast answers rather than an id of its own.
    let absent = ended(
        &emulator,
        "an absent relation",
        "SELECT contype FROM pg_constraint WHERE conrelid = 'nothing_here'::regclass",
    )
    .await;
    assert_eq!(
        absent["Status"], "FAILED",
        "case an absent relation: the cast resolves nothing, got {absent}"
    );
    assert_eq!(
        absent["Error"], "ERROR: relation \"nothing_here\" does not exist",
        "case an absent relation: expected the undefined-relation sentence, got {absent}"
    );
}

/// One column of a table, and what `information_schema.columns` must report for
/// it.
struct Declared {
    /// The column, as the `CREATE TABLE` declares it.
    declaration: &'static str,
    /// The `data_type` the view reports: the standard name of the declared type,
    /// without the width or precision, which the view carries in columns of
    /// their own.
    data_type: &'static str,
    /// The `character_maximum_length` it reports, and the word a null is
    /// rendered as for a column that declares no character width.
    maximum_length: &'static str,
}

/// The columns the second rule is asserted over.
///
/// Source for the type names and the aliases each may be declared under: the
/// Amazon Redshift *Data types* chapter, whose published names the catalogue
/// spells the standard way. `character_maximum_length` is "the declared maximum
/// length" of a character type, so a declaration that names no length carries
/// none — which is what the view reports for it.
const DECLARED: &[Declared] = &[
    Declared {
        declaration: "small VARCHAR(10)",
        data_type: "character varying",
        maximum_length: "10",
    },
    Declared {
        declaration: "widest VARCHAR(65535)",
        data_type: "character varying",
        maximum_length: "65535",
    },
    // A declaration that names no length declares no maximum length.
    Declared {
        declaration: "unsized VARCHAR",
        data_type: "character varying",
        maximum_length: NULL_CELL,
    },
    // An alias of the same family, which the catalogue reports under the
    // standard name.
    Declared {
        declaration: "aliased NVARCHAR(32)",
        data_type: "character varying",
        maximum_length: "32",
    },
    Declared {
        declaration: "fixed CHAR(8)",
        data_type: "character",
        maximum_length: "8",
    },
    Declared {
        declaration: "shortest CHAR",
        data_type: "character",
        maximum_length: NULL_CELL,
    },
    // Not a character column: it declares no character width, which the view
    // reports as no value.
    Declared {
        declaration: "count INTEGER",
        data_type: "integer",
        maximum_length: NULL_CELL,
    },
    Declared {
        declaration: "amount DECIMAL(9,2)",
        data_type: "numeric",
        maximum_length: NULL_CELL,
    },
    Declared {
        declaration: "day DATE",
        data_type: "date",
        maximum_length: NULL_CELL,
    },
];

/// RULE: `information_schema.columns` reports one row per column of each table
/// the database holds, with each column's standard type name and the maximum
/// length a character column's declaration named.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_standard_catalogue_reports_each_columns_declared_width() {
    let case = "the standard catalogue";
    let emulator = Emulator::new();
    let columns: Vec<&str> = DECLARED
        .iter()
        .map(|declared| declared.declaration)
        .collect();
    finished(
        &emulator,
        case,
        &format!("CREATE TABLE shapes ({})", columns.join(", ")),
    )
    .await;

    let read = rows(
        &emulator,
        case,
        "SELECT column_name, data_type, character_maximum_length \
         FROM information_schema.columns WHERE table_name = 'shapes' ORDER BY ordinal_position",
    )
    .await;
    let expected: Vec<Vec<String>> = DECLARED
        .iter()
        .map(|declared| {
            let name = declared
                .declaration
                .split_whitespace()
                .next()
                .unwrap_or_default();
            vec![
                name.to_string(),
                declared.data_type.to_string(),
                declared.maximum_length.to_string(),
            ]
        })
        .collect();
    assert_eq!(
        read, expected,
        "case {case}: expected {expected:?}, got {read:?}"
    );

    // The view names the database, the schema and the table each column belongs
    // to, and reports a column's position and whether a NULL is allowed in it.
    finished(
        &emulator,
        case,
        "CREATE TABLE required (id INTEGER NOT NULL, label VARCHAR(4))",
    )
    .await;
    let placed = rows(
        &emulator,
        case,
        "SELECT table_catalog, table_schema, column_name, ordinal_position, is_nullable \
         FROM information_schema.columns WHERE table_name = 'required' \
         ORDER BY ordinal_position",
    )
    .await;
    assert_eq!(
        placed,
        vec![
            vec![
                "dev".to_string(),
                "public".to_string(),
                "id".to_string(),
                "1".to_string(),
                "NO".to_string(),
            ],
            vec![
                "dev".to_string(),
                "public".to_string(),
                "label".to_string(),
                "2".to_string(),
                "YES".to_string(),
            ],
        ],
        "case {case}: the view places each column in its own table, got {placed:?}"
    );

    // A table of a schema of its own is reported in that schema.
    finished(&emulator, case, "CREATE SCHEMA reporting").await;
    finished(
        &emulator,
        case,
        "CREATE TABLE reporting.totals (total DECIMAL(12,2))",
    )
    .await;
    let qualified = rows(
        &emulator,
        case,
        "SELECT table_schema, column_name, numeric_precision, numeric_scale \
         FROM information_schema.columns WHERE table_name = 'totals'",
    )
    .await;
    assert_eq!(
        qualified,
        vec![vec![
            "reporting".to_string(),
            "total".to_string(),
            "12".to_string(),
            "2".to_string(),
        ]],
        "case {case}: a table of a schema is reported in it, got {qualified:?}"
    );

    // And the view is reachable under its QUALIFIED name alone: a search path
    // does not carry this schema, so a bare `columns` is the caller's own
    // relation of that name.
    finished(&emulator, case, "CREATE TABLE columns (mine INTEGER)").await;
    finished(&emulator, case, "INSERT INTO columns VALUES (1), (2)").await;
    let own = rows(&emulator, case, "SELECT count(*) FROM columns").await;
    assert_eq!(
        own,
        vec![vec!["2".to_string()]],
        "case {case}: a bare name is the caller's own relation, got {own:?}"
    );

    // The catalogue's view of the relations themselves reports each of them
    // under its own schema, a stored table as a base table and a view as a
    // view.
    finished(
        &emulator,
        case,
        "CREATE VIEW required_ids AS SELECT id FROM required",
    )
    .await;
    let listed = rows(
        &emulator,
        case,
        "SELECT table_catalog, table_schema, table_name, table_type \
         FROM information_schema.tables WHERE table_name IN ('required', 'required_ids', \
         'totals') ORDER BY table_name",
    )
    .await;
    assert_eq!(
        listed,
        vec![
            vec![
                "dev".to_string(),
                "public".to_string(),
                "required".to_string(),
                "BASE TABLE".to_string(),
            ],
            vec![
                "dev".to_string(),
                "public".to_string(),
                "required_ids".to_string(),
                "VIEW".to_string(),
            ],
            vec![
                "dev".to_string(),
                "reporting".to_string(),
                "totals".to_string(),
                "BASE TABLE".to_string(),
            ],
        ],
        "case {case}: the catalogue lists each relation under its schema, got {listed:?}"
    );

    // A TEMPORARY relation belongs to the connection that created it and is no
    // table of the database's catalogue, so the views report neither it nor its
    // columns.
    finished(&emulator, case, "CREATE TEMP TABLE scratch (held INTEGER)").await;
    let temporary = rows(
        &emulator,
        case,
        "SELECT count(*) FROM information_schema.tables WHERE table_name = 'scratch'",
    )
    .await;
    assert_eq!(
        temporary,
        vec![vec!["0".to_string()]],
        "case {case}: a temporary relation is no table of this catalogue, got {temporary:?}"
    );
    let temporary_columns = rows(
        &emulator,
        case,
        "SELECT count(*) FROM information_schema.columns WHERE column_name = 'held'",
    )
    .await;
    assert_eq!(
        temporary_columns,
        vec![vec!["0".to_string()]],
        "case {case}: nor are its columns, got {temporary_columns:?}"
    );
}

/// RULE: a character type's published maximum is part of the type, so a
/// statement declaring one wider than it names no type the warehouse has and is
/// refused rather than run.
///
/// The rows span both character families, each at its published maximum, one
/// byte past it and well past it, and at each of the places a statement names a
/// type: a `CREATE TABLE`'s column, an `ALTER TABLE`'s added column and the
/// target of a cast.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_character_type_wider_than_its_maximum_is_refused() {
    let case = "a declaration past the maximum";
    let emulator = Emulator::new();
    finished(&emulator, case, "CREATE TABLE widened (id INTEGER)").await;

    // The declarations a statement may make, at each published maximum.
    for (index, declarable) in ["VARCHAR(65535)", "CHAR(4096)", "VARCHAR", "CHAR"]
        .iter()
        .enumerate()
    {
        finished(
            &emulator,
            case,
            &format!("CREATE TABLE at_maximum_{index} (wide {declarable})"),
        )
        .await;
    }

    let refusals: &[(&str, &str)] = &[
        (
            "CREATE TABLE too_wide (wide VARCHAR(65536))",
            "ERROR: length for type varchar cannot exceed 65535",
        ),
        (
            "CREATE TABLE too_wide (wide CHARACTER VARYING(100000))",
            "ERROR: length for type varchar cannot exceed 65535",
        ),
        (
            "CREATE TABLE too_wide (wide CHAR(4097))",
            "ERROR: length for type bpchar cannot exceed 4096",
        ),
        (
            "ALTER TABLE widened ADD COLUMN wide VARCHAR(70000)",
            "ERROR: length for type varchar cannot exceed 65535",
        ),
        (
            "SELECT 'x'::VARCHAR(65536)",
            "ERROR: length for type varchar cannot exceed 65535",
        ),
    ];
    for (sql, expected) in refusals {
        let described = ended(&emulator, case, sql).await;
        assert_eq!(
            described["Status"], "FAILED",
            "case {case}: [{sql}] names no type the warehouse has, got {described}"
        );
        assert_eq!(
            described["Error"], *expected,
            "case {case}: [{sql}] expected {expected:?}, got {described}"
        );
    }

    // Nothing was created by a refused declaration: the table it named is not
    // there afterwards.
    let absent = ended(&emulator, case, "SELECT count(*) FROM too_wide").await;
    assert_eq!(
        absent["Error"], "ERROR: relation \"too_wide\" does not exist",
        "case {case}: a refused declaration creates nothing, got {absent}"
    );
}
