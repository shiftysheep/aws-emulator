// SPDX-License-Identifier: CC0-1.0

use super::*;

/// What one statement is to the two engines this API serves.
struct Grammar {
    case: &'static str,
    sql: &'static str,
    /// What an Aurora MySQL cluster answers: `None` where MySQL's grammar reads the
    /// statement, else the sentence that engine refuses it with.
    on_mysql: Option<&'static str>,
    /// And what an Aurora PostgreSQL one answers, the same way.
    on_postgresql: Option<&'static str>,
}

/// RULE: a statement is read in the GRAMMAR OF THE ENGINE THE ADDRESSED CLUSTER RUNS
/// and in no other, so a form only the other family spells is a statement that engine
/// cannot parse — refused in that engine's own words for a statement it could not
/// read, with its own vendor error code and SQLSTATE, and never planned or run.
///
/// The rows differ along which family spells the form (one only PostgreSQL has, one
/// only MySQL has, one both have and one neither has), along the clause the form is
/// written in, and along the engine the cluster runs.
#[test]
fn a_statement_is_read_in_the_grammar_of_the_engine_the_cluster_runs() {
    let rows: &[Grammar] = &[
        // PostgreSQL's cast operator, which MySQL's grammar has no operator for: the
        // MySQL server quotes the statement from where it stopped reading it.
        Grammar {
            case: "PostgreSQL's cast operator in an inserted value",
            sql: "INSERT INTO items (v) VALUES ('5'::int)",
            on_mysql: Some(
                "You have an error in your SQL syntax; check the manual that corresponds \
                     to your MySQL server version for the right syntax to use near '::int)' at \
                     line 1; Error code: 1064; SQLState: 42000",
            ),
            on_postgresql: None,
        },
        Grammar {
            case: "PostgreSQL's cast operator in a projection",
            sql: "SELECT v::text FROM items",
            on_mysql: Some(
                "You have an error in your SQL syntax; check the manual that corresponds \
                     to your MySQL server version for the right syntax to use near '::text FROM \
                     items' at line 1; Error code: 1064; SQLState: 42000",
            ),
            on_postgresql: None,
        },
        // PostgreSQL's containment operator, which MySQL documents no operator for.
        Grammar {
            case: "PostgreSQL's containment operator in a condition",
            sql: "SELECT id FROM items WHERE tags @> '{red}'",
            on_mysql: Some(
                "You have an error in your SQL syntax; check the manual that corresponds \
                     to your MySQL server version for the right syntax to use near '@> '{red}'' \
                     at line 1; Error code: 1064; SQLState: 42000",
            ),
            on_postgresql: None,
        },
        // MySQL's identity attribute and its upsert, which PostgreSQL's grammar has no
        // reading for: PostgreSQL names the token it stopped on and where it is written.
        Grammar {
            case: "MySQL's identity column attribute",
            sql: "CREATE TABLE items (id INT AUTO_INCREMENT, v INT NOT NULL)",
            on_mysql: None,
            on_postgresql: Some(
                "ERROR: syntax error at or near \"AUTO_INCREMENT\"; Position: 28; \
                     SQLState: 42601",
            ),
        },
        Grammar {
            case: "MySQL's upsert",
            sql: "INSERT INTO items (id, v) VALUES (1, 2) ON DUPLICATE KEY UPDATE v = 3",
            on_mysql: None,
            on_postgresql: Some(
                "ERROR: syntax error at or near \"DUPLICATE\"; Position: 44; SQLState: 42601",
            ),
        },
        // MySQL's own delimiter for an object name, which PostgreSQL has none of.
        Grammar {
            case: "MySQL's backtick-delimited name",
            sql: "SELECT `v` FROM items",
            on_mysql: None,
            on_postgresql: Some(
                "ERROR: syntax error at or near \"`\"; Position: 8; SQLState: 42601",
            ),
        },
        // A statement both families spell runs on either cluster, which is what keeps
        // every statement that is not one family's own answered by the engine.
        Grammar {
            case: "a query both families spell",
            sql: "SELECT v FROM items WHERE v > 1 ORDER BY v",
            on_mysql: None,
            on_postgresql: None,
        },
        Grammar {
            case: "a definition both families spell",
            sql: "CREATE TABLE items (id INT PRIMARY KEY, v INT NOT NULL)",
            on_mysql: None,
            on_postgresql: None,
        },
        // A name that merely SPELLS one family's attribute is the name it is, on either
        // cluster: the statement declares no such attribute.
        Grammar {
            case: "a column named as MySQL's identity attribute",
            sql: "CREATE TABLE items (auto_increment INT PRIMARY KEY)",
            on_mysql: None,
            on_postgresql: None,
        },
        // A JSON extraction operator BOTH families document is not one family's own, so
        // it is read as the statement it is on either cluster.
        Grammar {
            case: "the JSON extraction operator both families document",
            sql: "SELECT doc -> 'a' FROM items",
            on_mysql: None,
            on_postgresql: None,
        },
        // And a verb NEITHER family has is each engine's own parse error.
        Grammar {
            case: "a verb no engine has",
            sql: "SELEKT 1",
            on_mysql: Some(
                "You have an error in your SQL syntax; check the manual that corresponds \
                     to your MySQL server version for the right syntax to use near 'SELEKT 1' \
                     at line 1; Error code: 1064; SQLState: 42000",
            ),
            on_postgresql: Some(
                "ERROR: syntax error at or near \"SELEKT\"; Position: 1; SQLState: 42601",
            ),
        },
    ];

    let mut answered_otherwise: Vec<String> = Vec::new();
    for row in rows {
        for (engine, expected) in [
            (super::super::EngineFamily::MySql, row.on_mysql),
            (super::super::EngineFamily::PostgreSql, row.on_postgresql),
        ] {
            let read = read(row.sql, engine);
            let answered = match &read {
                Ok(_) => None,
                Err(SqlError::Engine(message)) => Some(message.as_str()),
                Err(other) => {
                    answered_otherwise.push(format!(
                        "case {:?} on {engine:?}: expected {expected:?}, got {other:?}",
                        row.case
                    ));
                    continue;
                }
            };
            if answered != expected {
                answered_otherwise.push(format!(
                    "case {:?} on {engine:?}: expected {expected:?}, got {answered:?}",
                    row.case
                ));
            }
        }
    }
    assert!(
        answered_otherwise.is_empty(),
        "the grammar of the cluster's engine must decide every statement: \
             {answered_otherwise:#?}"
    );
}

/// RULE: the parse error MySQL words quotes the statement from where the server
/// stopped reading it and no more than its own limit of that text, and names the LINE
/// it stopped on — so a statement that goes wrong on its second line is reported on
/// that line.
///
/// The rows differ along where in the statement the grammar stops (its first line, a
/// later line, and past text longer than the quote the server echoes).
#[test]
fn the_mysql_parse_error_quotes_the_statement_from_where_it_stopped() {
    let quote_chars = super::super::mysql::parse_error_quote_chars();
    let long_name = "x".repeat(quote_chars * 2);
    // (case, the statement, the text the sentence quotes, the line it names)
    let rows: Vec<(&str, String, String, usize)> = vec![
        (
            "a statement that stops on its first line",
            "SELECT FROM items".to_string(),
            "items".to_string(),
            1,
        ),
        (
            "a statement that stops on its second line",
            "SELECT 1,\nFROM items".to_string(),
            "items".to_string(),
            2,
        ),
        (
            "a statement whose remainder is longer than the quote",
            format!("SELECT FROM {long_name}"),
            long_name[..quote_chars].to_string(),
            1,
        ),
    ];
    let mut answered_otherwise: Vec<String> = Vec::new();
    for (case, sql, quoted, line) in rows {
        let expected = format!(
            "You have an error in your SQL syntax; check the manual that corresponds to \
                 your MySQL server version for the right syntax to use near '{quoted}' at line \
                 {line}; Error code: 1064; SQLState: 42000"
        );
        match read(&sql, super::super::EngineFamily::MySql) {
            Err(SqlError::Engine(message)) if message == expected => {}
            other => answered_otherwise.push(format!(
                "case {case:?}: expected {expected:?}, got {other:?}"
            )),
        }
    }
    assert!(
        answered_otherwise.is_empty(),
        "the parse error must quote the statement from where the server stopped: \
             {answered_otherwise:#?}"
    );
}
