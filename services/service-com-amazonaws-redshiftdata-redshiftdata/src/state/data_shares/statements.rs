// SPDX-License-Identifier: CC0-1.0

//! The DATASHARING statements of Amazon Redshift's dialect, read from the token
//! stream.
//!
//! A datashare is created, filled and granted on the PRODUCER's database with
//! SQL — `CREATE DATASHARE`, `ALTER DATASHARE … ADD`, `GRANT USAGE ON
//! DATASHARE` — and nothing but SQL creates one: the control plane only
//! authorizes, associates and reports the shares a database already holds. The
//! dialect-aware parser this crate reads a statement with models none of these
//! statements, exactly as it models no `LOCK`, so they are read here from the
//! tokens that dialect's own tokenizer produced ([`super::super::redshift_sql`]
//! is where that happens, and this module is the grammar it hands them to) — a
//! keyword inside a string literal or a comment is part of that literal or
//! comment and starts no statement.
//!
//! What is read is the FORM of the statement; what it DOES is
//! [`super::WarehouseDataShares`]'s, which is where the shares of one warehouse
//! live.
//!
//! Source for the grammars and for every default below: the Amazon Redshift
//! *SQL reference* entries for `CREATE DATASHARE`, `ALTER DATASHARE`, `DROP
//! DATASHARE`, `GRANT` and `REVOKE`.

use sqlparser::tokenizer::Token;

use crate::state::redshift_sql::{is_keyword, qualified_name};

/// One statement of the datasharing vocabulary, as the caller wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataShareStatement {
    /// `CREATE DATASHARE <name> [ [ SET ] PUBLICACCESSIBLE [=] { TRUE | FALSE }
    /// ] [ MANAGEDBY { ADX | AWS } ]`: define a datashare on this database.
    Create {
        /// The datashare to create.
        name: String,
        /// `PUBLICACCESSIBLE`: whether the share may be shared with a publicly
        /// accessible consumer. [`DEFAULT_PUBLICACCESSIBLE`] when the statement
        /// names none.
        publicly_accessible: bool,
        /// `MANAGEDBY`: the entity that manages the share, as the statement
        /// wrote it, and `None` for a share the statement leaves to Amazon
        /// Redshift itself.
        managed_by: Option<String>,
    },
    /// `ALTER DATASHARE <name> { ADD | REMOVE } <objects>`: put the objects of
    /// this database into the share, or take them out of it.
    ChangeObjects {
        /// The datashare to change.
        name: String,
        /// Whether the statement ADDS the objects, as opposed to removing them.
        add: bool,
        /// The objects it names, in its order.
        objects: Vec<SharedObject>,
    },
    /// `ALTER DATASHARE <name> [ SET ] PUBLICACCESSIBLE [=] { TRUE | FALSE }`.
    SetPubliclyAccessible {
        /// The datashare to change.
        name: String,
        /// What the statement makes of the property.
        publicly_accessible: bool,
    },
    /// `DROP DATASHARE <name>`.
    Drop {
        /// The datashare to drop.
        name: String,
    },
    /// `GRANT USAGE ON DATASHARE <name> TO <consumer>`: let a data consumer use
    /// the share, which is what makes it a datashare of the account the control
    /// plane reports.
    Grant {
        /// The datashare granted.
        name: String,
        /// The consumer it is granted to.
        consumer: DataShareConsumer,
    },
    /// `REVOKE USAGE ON DATASHARE <name> FROM <consumer>`: take that back.
    Revoke {
        /// The datashare revoked.
        name: String,
        /// The consumer it is revoked from.
        consumer: DataShareConsumer,
    },
}

impl DataShareStatement {
    /// The datashare this statement acts on, as the caller named it.
    #[must_use]
    pub fn data_share(&self) -> &str {
        match self {
            Self::Create { name, .. }
            | Self::ChangeObjects { name, .. }
            | Self::SetPubliclyAccessible { name, .. }
            | Self::Drop { name }
            | Self::Grant { name, .. }
            | Self::Revoke { name, .. } => name,
        }
    }

    /// The verb this statement is reported under, which is its own.
    #[must_use]
    pub fn verb(&self) -> &'static str {
        match self {
            Self::Create { .. } => "CREATE DATASHARE",
            Self::ChangeObjects { .. } | Self::SetPubliclyAccessible { .. } => "ALTER DATASHARE",
            Self::Drop { .. } => "DROP DATASHARE",
            Self::Grant { .. } => "GRANT",
            Self::Revoke { .. } => "REVOKE",
        }
    }

    /// The SCHEMAS this statement names, which are the schemas of the database
    /// it has to hold: the schema an object belongs to is named either on its
    /// own or as the qualifier of the relation.
    #[must_use]
    pub fn named_schemas(&self) -> Vec<String> {
        let Self::ChangeObjects { objects, .. } = self else {
            return Vec::new();
        };
        objects.iter().filter_map(SharedObject::schema).collect()
    }
}

/// One object of the database a datashare carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SharedObject {
    /// `SCHEMA <name>`.
    Schema(String),
    /// `TABLE <schema>.<name>`, with the name's parts as the statement wrote
    /// them — a table or a view, which Amazon Redshift shares under the same
    /// clause.
    Table(Vec<String>),
    /// `ALL TABLES IN SCHEMA <name>`.
    AllTablesInSchema(String),
    /// `ALL FUNCTIONS IN SCHEMA <name>`.
    AllFunctionsInSchema(String),
}

impl SharedObject {
    /// The schema this object belongs to, where the statement names one: a
    /// relation's leading qualifier, or the schema the clause itself names.
    #[must_use]
    pub fn schema(&self) -> Option<String> {
        match self {
            Self::Schema(name)
            | Self::AllTablesInSchema(name)
            | Self::AllFunctionsInSchema(name) => Some(name.clone()),
            // "the name of the table … to be added to the datashare, qualified
            // by the schema it belongs to": an unqualified name names no schema
            // of its own.
            Self::Table(parts) => (parts.len() > 1).then(|| parts[parts.len() - 2].clone()),
        }
    }

    /// The key this object is held under in a datashare's contents, so one
    /// object added twice is in the share once.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Schema(name) => format!("schema {}", name.to_ascii_lowercase()),
            Self::Table(parts) => format!("table {}", parts.join(".").to_ascii_lowercase()),
            Self::AllTablesInSchema(name) => {
                format!("all tables in schema {}", name.to_ascii_lowercase())
            }
            Self::AllFunctionsInSchema(name) => {
                format!("all functions in schema {}", name.to_ascii_lowercase())
            }
        }
    }
}

/// Who a datashare's usage was granted to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataShareConsumer {
    /// `ACCOUNT '<account id>' [ VIA DATA CATALOG ]`: another Amazon Web
    /// Services account.
    Account {
        /// The account, as the statement wrote it.
        account: String,
        /// `VIA DATA CATALOG`: the consumer reaches the share through its Glue
        /// Data Catalog rather than through a namespace of its own.
        via_data_catalog: bool,
    },
    /// `NAMESPACE '<namespace identifier>'`: one namespace, which is how a
    /// consumer inside the producer's own account is named.
    Namespace {
        /// The namespace identifier, as the statement wrote it.
        namespace: String,
    },
}

impl DataShareConsumer {
    /// The consumer as a datashare's own records name it: the account or the
    /// namespace the grant named, which is what the control plane reports as the
    /// consumer an association is with.
    #[must_use]
    pub fn identifier(&self) -> &str {
        match self {
            Self::Account { account, .. } => account,
            Self::Namespace { namespace } => namespace,
        }
    }

    /// `VIA DATA CATALOG`: whether the grant named the consumer's Glue Data
    /// Catalog rather than the consumer itself.
    #[must_use]
    pub fn via_data_catalog(&self) -> bool {
        matches!(
            self,
            Self::Account {
                via_data_catalog: true,
                ..
            }
        )
    }

    /// Whether the grant named a NAMESPACE rather than a whole account.
    #[must_use]
    pub fn is_namespace(&self) -> bool {
        matches!(self, Self::Namespace { .. })
    }
}

/// `PUBLICACCESSIBLE` of a datashare whose `CREATE DATASHARE` names none:
/// "specifies whether the datashare can be shared to clusters that are publicly
/// accessible. The default is FALSE".
pub const DEFAULT_PUBLICACCESSIBLE: bool = false;

/// Read `tokens` as one statement of this vocabulary, or answer `None` for a
/// statement that is not one of them — and for one whose form this grammar does
/// not admit, which is then the engine's to report on rather than this module's
/// to guess at.
#[must_use]
pub fn parse(tokens: &[Token]) -> Option<DataShareStatement> {
    let head = tokens.first()?;
    if is_keyword(head, "create") && is_keyword(tokens.get(1)?, "datashare") {
        return create(tokens.get(2..)?);
    }
    if is_keyword(head, "alter") && is_keyword(tokens.get(1)?, "datashare") {
        return alter(tokens.get(2..)?);
    }
    if is_keyword(head, "drop") && is_keyword(tokens.get(1)?, "datashare") {
        let (name, rest) = single_name(tokens.get(2..)?)?;
        return rest.is_empty().then_some(DataShareStatement::Drop { name });
    }
    if is_keyword(head, "grant") {
        return usage(tokens.get(1..)?, true);
    }
    if is_keyword(head, "revoke") {
        return usage(tokens.get(1..)?, false);
    }
    None
}

/// `CREATE DATASHARE <name> [ [ SET ] PUBLICACCESSIBLE [=] { TRUE | FALSE } ] [
/// MANAGEDBY { ADX | AWS } ]`.
fn create(tokens: &[Token]) -> Option<DataShareStatement> {
    let (name, mut rest) = single_name(tokens)?;
    let mut publicly_accessible = DEFAULT_PUBLICACCESSIBLE;
    let mut managed_by = None;
    while let Some(head) = rest.first() {
        // `SET` only introduces the property that admits it, so a statement
        // writing it anywhere else is not read at all.
        let head = if is_keyword(head, "set") {
            rest = &rest[1..];
            rest.first()?
        } else {
            head
        };
        if is_keyword(head, "publicaccessible") {
            let (value, tail) = boolean(&rest[1..])?;
            publicly_accessible = value;
            rest = tail;
            continue;
        }
        if is_keyword(head, "managedby") {
            let entity = word(rest.get(1)?)?;
            managed_by = Some(entity);
            rest = &rest[2..];
            continue;
        }
        return None;
    }
    Some(DataShareStatement::Create {
        name,
        publicly_accessible,
        managed_by,
    })
}

/// `ALTER DATASHARE <name> { { ADD | REMOVE } <objects> | [ SET ]
/// PUBLICACCESSIBLE [=] { TRUE | FALSE } }`.
fn alter(tokens: &[Token]) -> Option<DataShareStatement> {
    let (name, rest) = single_name(tokens)?;
    let head = rest.first()?;
    if is_keyword(head, "add") || is_keyword(head, "remove") {
        let (objects, rest) = objects(&rest[1..])?;
        return rest.is_empty().then_some(DataShareStatement::ChangeObjects {
            name,
            add: is_keyword(head, "add"),
            objects,
        });
    }
    let rest = if is_keyword(head, "set") {
        &rest[1..]
    } else {
        rest
    };
    if !is_keyword(rest.first()?, "publicaccessible") {
        return None;
    }
    let (publicly_accessible, rest) = boolean(&rest[1..])?;
    rest.is_empty()
        .then_some(DataShareStatement::SetPubliclyAccessible {
            name,
            publicly_accessible,
        })
}

/// `{ GRANT | REVOKE } USAGE ON DATASHARE <name> { TO | FROM } <consumer>`.
fn usage(tokens: &[Token], granting: bool) -> Option<DataShareStatement> {
    if !is_keyword(tokens.first()?, "usage")
        || !is_keyword(tokens.get(1)?, "on")
        || !is_keyword(tokens.get(2)?, "datashare")
    {
        return None;
    }
    let (name, rest) = single_name(tokens.get(3..)?)?;
    let moved = if granting { "to" } else { "from" };
    if !is_keyword(rest.first()?, moved) {
        return None;
    }
    let (consumer, rest) = consumer(&rest[1..])?;
    if !rest.is_empty() {
        return None;
    }
    Some(if granting {
        DataShareStatement::Grant { name, consumer }
    } else {
        DataShareStatement::Revoke { name, consumer }
    })
}

/// `{ ACCOUNT '<account id>' [ VIA DATA CATALOG ] | NAMESPACE '<namespace>' }`,
/// and what follows it.
fn consumer(tokens: &[Token]) -> Option<(DataShareConsumer, &[Token])> {
    let head = tokens.first()?;
    if is_keyword(head, "namespace") {
        let namespace = scalar(tokens.get(1)?)?;
        return Some((DataShareConsumer::Namespace { namespace }, &tokens[2..]));
    }
    if !is_keyword(head, "account") {
        return None;
    }
    let account = scalar(tokens.get(1)?)?;
    let mut rest = &tokens[2..];
    let mut via_data_catalog = false;
    if rest.first().is_some_and(|token| is_keyword(token, "via")) {
        if !is_keyword(rest.get(1)?, "data") || !is_keyword(rest.get(2)?, "catalog") {
            return None;
        }
        via_data_catalog = true;
        rest = &rest[3..];
    }
    Some((
        DataShareConsumer::Account {
            account,
            via_data_catalog,
        },
        rest,
    ))
}

/// `{ SCHEMA <name> | TABLE <name> | ALL TABLES IN SCHEMA <name> | ALL FUNCTIONS
/// IN SCHEMA <name> } [, …]`, and what follows the list.
///
/// The KIND is named once and the names that follow it are a list, which is how
/// `ALTER DATASHARE` states each of its clauses.
fn objects(tokens: &[Token]) -> Option<(Vec<SharedObject>, &[Token])> {
    let head = tokens.first()?;
    if is_keyword(head, "schema") {
        let (names, rest) = name_list(&tokens[1..])?;
        return Some((names.into_iter().map(SharedObject::Schema).collect(), rest));
    }
    if is_keyword(head, "table") {
        let (names, rest) = qualified_name_list(&tokens[1..])?;
        return Some((names.into_iter().map(SharedObject::Table).collect(), rest));
    }
    if !is_keyword(head, "all") {
        return None;
    }
    let kind = tokens.get(1)?;
    if !is_keyword(tokens.get(2)?, "in") || !is_keyword(tokens.get(3)?, "schema") {
        return None;
    }
    let (names, rest) = name_list(tokens.get(4..)?)?;
    if is_keyword(kind, "tables") {
        return Some((
            names
                .into_iter()
                .map(SharedObject::AllTablesInSchema)
                .collect(),
            rest,
        ));
    }
    if is_keyword(kind, "functions") {
        return Some((
            names
                .into_iter()
                .map(SharedObject::AllFunctionsInSchema)
                .collect(),
            rest,
        ));
    }
    None
}

/// `[=] { TRUE | FALSE }`, and what follows it.
fn boolean(tokens: &[Token]) -> Option<(bool, &[Token])> {
    let rest = match tokens.first() {
        Some(Token::Eq) => &tokens[1..],
        _ => tokens,
    };
    let value = rest.first()?;
    let flag = if is_keyword(value, "true") {
        true
    } else if is_keyword(value, "false") {
        false
    } else {
        return None;
    };
    Some((flag, &rest[1..]))
}

/// One bare name, and what follows it.
fn single_name(tokens: &[Token]) -> Option<(String, &[Token])> {
    let (parts, rest) = qualified_name(tokens)?;
    let [name] = parts.as_slice() else {
        return None;
    };
    Some((name.clone(), rest))
}

/// A comma-separated list of bare names, and what follows it.
fn name_list(tokens: &[Token]) -> Option<(Vec<String>, &[Token])> {
    let mut names: Vec<String> = Vec::new();
    let mut rest = tokens;
    loop {
        let (name, tail) = single_name(rest)?;
        names.push(name);
        rest = tail;
        match rest.first() {
            Some(Token::Comma) => rest = &rest[1..],
            _ => return Some((names, rest)),
        }
    }
}

/// A comma-separated list of (possibly qualified) names, and what follows it.
fn qualified_name_list(tokens: &[Token]) -> Option<(Vec<Vec<String>>, &[Token])> {
    let mut names: Vec<Vec<String>> = Vec::new();
    let mut rest = tokens;
    loop {
        let (parts, tail) = qualified_name(rest)?;
        names.push(parts);
        rest = tail;
        match rest.first() {
            Some(Token::Comma) => rest = &rest[1..],
            _ => return Some((names, rest)),
        }
    }
}

/// The unquoted word `token` carries — the entity a `MANAGEDBY` names.
fn word(token: &Token) -> Option<String> {
    match token {
        Token::Word(word) if word.quote_style.is_none() => Some(word.value.clone()),
        _ => None,
    }
}

/// The value `token` carries where an identifier of a consumer is written: a
/// string literal, as both clauses write one, or a bare number for an account
/// written without quotes.
fn scalar(token: &Token) -> Option<String> {
    match token {
        Token::SingleQuotedString(value) | Token::DoubleQuotedString(value) => Some(value.clone()),
        Token::Number(value, _) => Some(value.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::redshift_sql::significant_tokens;

    /// Read `sql` as this vocabulary reads it, through the dialect's own
    /// tokenizer — the same token stream the translation hands this grammar.
    fn read(sql: &str) -> Option<DataShareStatement> {
        parse(&significant_tokens(sql)?)
    }

    /// RULE: every form of the datasharing grammar is read, over a table
    /// spanning the statements, their optional clauses and the forms a consumer
    /// is named by.
    #[test]
    fn every_form_of_the_datasharing_grammar_is_read() {
        let cases: Vec<(&str, &str, DataShareStatement)> = vec![
            (
                "a share of no properties",
                "CREATE DATASHARE salesshare",
                DataShareStatement::Create {
                    name: "salesshare".to_string(),
                    publicly_accessible: false,
                    managed_by: None,
                },
            ),
            (
                "a share open to publicly accessible consumers",
                "CREATE DATASHARE salesshare SET PUBLICACCESSIBLE TRUE",
                DataShareStatement::Create {
                    name: "salesshare".to_string(),
                    publicly_accessible: true,
                    managed_by: None,
                },
            ),
            (
                "the same property written with an equals sign and no SET",
                "CREATE DATASHARE salesshare PUBLICACCESSIBLE = true",
                DataShareStatement::Create {
                    name: "salesshare".to_string(),
                    publicly_accessible: true,
                    managed_by: None,
                },
            ),
            (
                "a share managed by a managing entity",
                "CREATE DATASHARE salesshare MANAGEDBY ADX",
                DataShareStatement::Create {
                    name: "salesshare".to_string(),
                    publicly_accessible: false,
                    managed_by: Some("ADX".to_string()),
                },
            ),
            (
                "a schema put into a share",
                "ALTER DATASHARE salesshare ADD SCHEMA public",
                DataShareStatement::ChangeObjects {
                    name: "salesshare".to_string(),
                    add: true,
                    objects: vec![SharedObject::Schema("public".to_string())],
                },
            ),
            (
                "two tables at once",
                "ALTER DATASHARE salesshare ADD TABLE public.orders, public.items",
                DataShareStatement::ChangeObjects {
                    name: "salesshare".to_string(),
                    add: true,
                    objects: vec![
                        SharedObject::Table(vec!["public".to_string(), "orders".to_string()]),
                        SharedObject::Table(vec!["public".to_string(), "items".to_string()]),
                    ],
                },
            ),
            (
                "every table of a schema",
                "ALTER DATASHARE salesshare ADD ALL TABLES IN SCHEMA sales",
                DataShareStatement::ChangeObjects {
                    name: "salesshare".to_string(),
                    add: true,
                    objects: vec![SharedObject::AllTablesInSchema("sales".to_string())],
                },
            ),
            (
                "every function of a schema",
                "ALTER DATASHARE salesshare ADD ALL FUNCTIONS IN SCHEMA sales",
                DataShareStatement::ChangeObjects {
                    name: "salesshare".to_string(),
                    add: true,
                    objects: vec![SharedObject::AllFunctionsInSchema("sales".to_string())],
                },
            ),
            (
                "an object taken back out",
                "ALTER DATASHARE salesshare REMOVE SCHEMA sales",
                DataShareStatement::ChangeObjects {
                    name: "salesshare".to_string(),
                    add: false,
                    objects: vec![SharedObject::Schema("sales".to_string())],
                },
            ),
            (
                "a property changed on a share that exists",
                "ALTER DATASHARE salesshare SET PUBLICACCESSIBLE FALSE",
                DataShareStatement::SetPubliclyAccessible {
                    name: "salesshare".to_string(),
                    publicly_accessible: false,
                },
            ),
            (
                "a share dropped",
                "DROP DATASHARE salesshare",
                DataShareStatement::Drop {
                    name: "salesshare".to_string(),
                },
            ),
            (
                "usage granted to another account",
                "GRANT USAGE ON DATASHARE salesshare TO ACCOUNT '123456789012'",
                DataShareStatement::Grant {
                    name: "salesshare".to_string(),
                    consumer: DataShareConsumer::Account {
                        account: "123456789012".to_string(),
                        via_data_catalog: false,
                    },
                },
            ),
            (
                "usage granted to an account that reaches it through its catalog",
                "GRANT USAGE ON DATASHARE salesshare TO ACCOUNT '123456789012' VIA DATA CATALOG",
                DataShareStatement::Grant {
                    name: "salesshare".to_string(),
                    consumer: DataShareConsumer::Account {
                        account: "123456789012".to_string(),
                        via_data_catalog: true,
                    },
                },
            ),
            (
                "the same catalog clause written in lower case throughout",
                "grant usage on datashare salesshare to account '444455556666' via data catalog",
                DataShareStatement::Grant {
                    name: "salesshare".to_string(),
                    consumer: DataShareConsumer::Account {
                        account: "444455556666".to_string(),
                        via_data_catalog: true,
                    },
                },
            ),
            (
                "an account written without quotes",
                "GRANT USAGE ON DATASHARE salesshare TO ACCOUNT 123456789012",
                DataShareStatement::Grant {
                    name: "salesshare".to_string(),
                    consumer: DataShareConsumer::Account {
                        account: "123456789012".to_string(),
                        via_data_catalog: false,
                    },
                },
            ),
            (
                "usage granted to one namespace",
                "GRANT USAGE ON DATASHARE salesshare TO NAMESPACE \
                 '13b8833d-17c6-4f16-8fe4-1a018f5ed00d'",
                DataShareStatement::Grant {
                    name: "salesshare".to_string(),
                    consumer: DataShareConsumer::Namespace {
                        namespace: "13b8833d-17c6-4f16-8fe4-1a018f5ed00d".to_string(),
                    },
                },
            ),
            (
                "usage revoked from an account",
                "REVOKE USAGE ON DATASHARE salesshare FROM ACCOUNT '123456789012'",
                DataShareStatement::Revoke {
                    name: "salesshare".to_string(),
                    consumer: DataShareConsumer::Account {
                        account: "123456789012".to_string(),
                        via_data_catalog: false,
                    },
                },
            ),
            (
                "a statement written in lower case throughout",
                "create datashare salesshare",
                DataShareStatement::Create {
                    name: "salesshare".to_string(),
                    publicly_accessible: false,
                    managed_by: None,
                },
            ),
        ];
        for (case, sql, expected) in cases {
            let read = read(sql);
            assert_eq!(
                read.as_ref(),
                Some(&expected),
                "case {case:?}: expected {sql} to be read as {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE, the other half: a statement this grammar does not admit is NOT
    /// read, so the engine is what reports on it — including every statement of
    /// another family that opens with the same keyword.
    #[test]
    fn a_statement_of_another_family_is_not_read_as_a_datashare_statement() {
        for case in [
            "CREATE TABLE orders (id INT)",
            "CREATE DATABASE reporting",
            "DROP TABLE orders",
            "ALTER TABLE orders ADD COLUMN total INT",
            "GRANT USAGE ON SCHEMA public TO GROUP analysts",
            "REVOKE SELECT ON public.orders FROM GROUP analysts",
            "GRANT USAGE ON DATASHARE salesshare TO SOMETHINGELSE 'x'",
            "CREATE DATASHARE salesshare WITH SOMETHING",
            "ALTER DATASHARE salesshare ADD WIDGET public.orders",
            "SELECT 'CREATE DATASHARE salesshare'",
            "-- CREATE DATASHARE salesshare",
        ] {
            let read = read(case);
            assert!(
                read.is_none(),
                "case {case:?}: expected no datashare statement, got {read:?}"
            );
        }
    }

    /// RULE, the accessors the control plane reads a consumer through: a grant
    /// names WHICH consumer by both the identifier it writes and the way that
    /// consumer reaches the share, so the two forms of one account — reaching the
    /// share directly, and reaching it through that account's Glue Data Catalog —
    /// are read apart, and a namespace is read apart from an account.
    ///
    /// The forms themselves are the table above's, which pins each statement's
    /// whole `DataShareConsumer`; what this adds is the three accessors the
    /// control plane names a consumer by, over the rows that differ along what
    /// those accessors distinguish.
    #[test]
    fn a_granted_consumer_carries_the_form_it_reaches_the_share_by() {
        // (case, the statement, the identifier it writes, `VIA DATA CATALOG`,
        // whether it names a namespace)
        let cases = [
            (
                "an account",
                "GRANT USAGE ON DATASHARE salesshare TO ACCOUNT '123456789012'",
                "123456789012",
                false,
                false,
            ),
            (
                "the same account through its Glue Data Catalog",
                "GRANT USAGE ON DATASHARE salesshare TO ACCOUNT '123456789012' VIA DATA CATALOG",
                "123456789012",
                true,
                false,
            ),
            (
                "a namespace, which no catalog reaches",
                "GRANT USAGE ON DATASHARE salesshare TO NAMESPACE \
                 '13b8833d-17c6-4f16-8fe4-1a018f5ed00d'",
                "13b8833d-17c6-4f16-8fe4-1a018f5ed00d",
                false,
                true,
            ),
            (
                "the same clause revoking it again",
                "REVOKE USAGE ON DATASHARE salesshare FROM ACCOUNT '123456789012' VIA DATA CATALOG",
                "123456789012",
                true,
                false,
            ),
        ];
        for (case, sql, identifier, via_data_catalog, is_namespace) in cases {
            let statement = read(sql).unwrap_or_else(|| panic!("case {case:?}: {sql} must be read"));
            let consumer = match &statement {
                DataShareStatement::Grant { consumer, .. }
                | DataShareStatement::Revoke { consumer, .. } => consumer,
                other => panic!("case {case:?}: expected a grant or a revoke, got {other:?}"),
            };
            let read = (
                consumer.identifier(),
                consumer.via_data_catalog(),
                consumer.is_namespace(),
            );
            assert_eq!(
                read,
                (identifier, via_data_catalog, is_namespace),
                "case {case:?}: expected the consumer {identifier:?} \
                 (catalog {via_data_catalog}, namespace {is_namespace}), got {read:?}"
            );
        }
    }

    /// RULE: the schemas a statement names are the ones the database must hold —
    /// the schema a clause names on its own, and the qualifier of a relation.
    #[test]
    fn the_schemas_a_statement_names_are_read_off_its_objects() {
        let cases = [
            ("a schema of its own", "ALTER DATASHARE s ADD SCHEMA sales", vec!["sales"]),
            (
                "the qualifier of a relation",
                "ALTER DATASHARE s ADD TABLE sales.orders",
                vec!["sales"],
            ),
            (
                "one schema per named relation",
                "ALTER DATASHARE s ADD TABLE sales.orders, reporting.totals",
                vec!["sales", "reporting"],
            ),
            (
                "the schema of every table clause",
                "ALTER DATASHARE s ADD ALL TABLES IN SCHEMA sales, reporting",
                vec!["sales", "reporting"],
            ),
            (
                "a relation nothing qualifies",
                "ALTER DATASHARE s ADD TABLE orders",
                Vec::new(),
            ),
            ("a statement that names no object", "DROP DATASHARE s", Vec::new()),
        ];
        for (case, sql, expected) in cases {
            let statement = read(sql).unwrap_or_else(|| panic!("case {case:?}: {sql} must be read"));
            let named = statement.named_schemas();
            assert_eq!(
                named, expected,
                "case {case:?}: expected the schemas {expected:?}, got {named:?}"
            );
        }
    }
}
