// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SIZE the Data Catalog holds a `CatalogId` to.
//!
//! RULE under test: an operation that addresses an entity inside the Data Catalog its
//! `CatalogId` selects refuses an id LONGER than the size that catalog admits for the member
//! with the operation's own `InvalidInputException` — HTTP 400, carrying the catalog's own
//! sentence naming that limit — and states it BEFORE the id is resolved, so ahead of the
//! grammar verdict, the catalog miss and the cross-account authorization refusal. It is never
//! answered as the cross-service constraint validator's `ValidationException`, which carries no
//! `Message` member of the modelled error at all.
//!
//! The limit is 255 BYTES: the `@length` maximum of the type the member targets
//! (`smithy_query(query="shape", shape="CatalogIdString")`, min 1 max 255), measured over the
//! QUALIFIED id the catalog resolves and stores — the account whose Data Catalog holds the
//! catalog, the account separator, then the catalog's own path — so a request naming a bare
//! path is measured with the qualification the catalog adds to it. The modelled `@length`
//! counts CHARACTERS, while the catalog's own sentence states BYTES, so an id of multi-byte
//! characters inside the modelled count can still be past the catalog's size.
//!
//! Each suite is a TABLE: the rows differ along the operation addressed and along what the rule
//! generalises over in an id — whether it carries an account prefix, how far past the limit it
//! is, how many path segments it has, how many bytes each of its characters takes, and whether
//! the id also breaks the id grammar.
//!
//! The same sentence answers the operations served only for an ACCOUNT-LEVEL Data Catalog — the
//! reads of a connection's entities — and it is stated ahead of the verdict those reads word for
//! an id naming a catalog held INSIDE one, which they answer only for an id the catalog reads.
//! Those reads keep the member on the centralized constraint walk, so a value past the CHARACTER
//! count the member's modelled type declares is that walk's own refusal rather than the catalog's
//! sentence. It answers the LISTINGS a catalog serves for itself as well — its databases, the
//! tables of one of its databases, its connections — which resolve the same id the same way.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use service_com_amazonaws_glue_awsglue::state::{messages, CATALOG_ID_SIZE_LIMIT_BYTES};

use crate::catalog_scoped_entity_refusals::{
    given_table, request_for, CATALOG_SCOPED_OPERATIONS, DATABASE, TABLE,
};
use crate::connection_entity_listing::given_connection;
use crate::partitions::{batch_create, get_partition};
use crate::wire::{call, constraint_message, emulator, error_code, error_message, ACCOUNT_ID};

/// The operations that address the VERSIONS of a table inside the catalog their `CatalogId`
/// names: the single-version read and delete, the batch delete and the listing
/// (`smithy_query(query="operation", operation="GetTableVersion,GetTableVersions,DeleteTableVersion,BatchDeleteTableVersion")`).
///
/// They resolve a Data Catalog exactly as the entity operations
/// [`CATALOG_SCOPED_OPERATIONS`] names do, so the rule holds for them too; they are listed
/// apart only because the suite those operations are tabled in is about an entity INSIDE the
/// table rather than about the table's own history.
const TABLE_VERSION_OPERATIONS: &[&str] = &[
    "GetTableVersion",
    "GetTableVersions",
    "DeleteTableVersion",
    "BatchDeleteTableVersion",
];

/// Every operation this rule is asserted over.
fn operations() -> Vec<&'static str> {
    CATALOG_SCOPED_OPERATIONS
        .iter()
        .chain(TABLE_VERSION_OPERATIONS.iter())
        .copied()
        .collect()
}

/// What the catalog adds to a bare catalog path to qualify it: the served account's own id and
/// the separator between it and the path.
fn qualification() -> usize {
    ACCOUNT_ID.len() + 1
}

/// The whole sentence the catalog refuses an over-long id with, written out here as a literal
/// rather than read off the service's own renderer, so this suite pins the WORDING instead of
/// restating it: fixed text naming the member as the model spells it, then the limit in bytes,
/// and no trailing full stop.
#[test]
fn the_size_refusal_is_worded_as_the_catalog_words_it() {
    assert_eq!(
        CATALOG_ID_SIZE_LIMIT_BYTES, 255,
        "the catalog's size limit is the one the member's modelled type declares, got {CATALOG_ID_SIZE_LIMIT_BYTES}"
    );
    assert_eq!(
        messages::catalog_id_above_size_limit(CATALOG_ID_SIZE_LIMIT_BYTES),
        "CatalogId cannot exceed the size limit of 255 bytes",
        "unexpected wording for a CatalogId past the catalog's size limit"
    );
}

/// An id past the size the Data Catalog admits is refused by every operation that resolves
/// one, with that catalog's own sentence — not with the constraint validator's envelope, not
/// with the grammar verdict, and never as the database the request also named.
#[tokio::test]
async fn an_id_past_the_catalogs_size_is_the_catalogs_own_refusal() {
    let router = emulator();
    given_table(&router).await;

    let expected = messages::catalog_id_above_size_limit(CATALOG_ID_SIZE_LIMIT_BYTES);
    // A nested path whose every SEGMENT is well inside the length a catalog name may have, so
    // the row crosses the size of the whole id and nothing else.
    let nested: Vec<String> = (0..8)
        .map(|index| format!("segment{index}{}", "s".repeat(22)))
        .collect();
    let rows: Vec<(&str, String)> = vec![
        (
            "a bare path one byte past the limit once qualified",
            "7".repeat(CATALOG_ID_SIZE_LIMIT_BYTES - qualification() + 1),
        ),
        (
            "a bare path far past the limit",
            "p".repeat(CATALOG_ID_SIZE_LIMIT_BYTES * 2),
        ),
        (
            "an account-qualified id one byte past the limit",
            format!(
                "{ACCOUNT_ID}:{}",
                "7".repeat(CATALOG_ID_SIZE_LIMIT_BYTES - qualification() + 1)
            ),
        ),
        ("a nested path of short segments", nested.join("/")),
        (
            // 2 bytes per character: inside the CHARACTER count the member's modelled type
            // declares, past the BYTE size the catalog states.
            "a path of multi-byte characters inside the modelled character count",
            "é".repeat(CATALOG_ID_SIZE_LIMIT_BYTES / 2 + 3),
        ),
        (
            // The size verdict is stated ahead of the grammar one, so an id that breaks both
            // is refused for its size.
            "an id past the limit that also carries upper case",
            "P".repeat(CATALOG_ID_SIZE_LIMIT_BYTES + 1),
        ),
    ];

    for (case, catalog_id) in &rows {
        for operation in operations() {
            let (status, body) = call(&router, operation, &request_for(operation, catalog_id)).await;
            assert_eq!(
                status, 400,
                "case {case} / {operation}: expected 400 for an id of {} bytes, got {status} \
                 with {body}",
                catalog_id.len()
            );
            assert!(
                error_code(&body).ends_with("InvalidInputException"),
                "case {case} / {operation}: expected InvalidInputException for an id of {} \
                 bytes, got {}",
                catalog_id.len(),
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                expected,
                "case {case} / {operation}: expected the catalog's own size sentence, got {:?}",
                error_message(&body)
            );
            assert!(
                !error_message(&body).contains(DATABASE),
                "case {case} / {operation}: a refusal of the id must not name the database, got \
                 {:?}",
                error_message(&body)
            );
        }
    }
}

/// An id the catalog DOES read is no invalid input: once it fits, the same operations answer
/// what the id addresses instead — here the catalog's own miss, because nothing was created
/// under the path these rows name.
///
/// The rows sit on the published bound: exactly at it and one byte under, both measured over
/// the qualified id.
#[tokio::test]
async fn an_id_within_the_catalogs_size_is_read_as_an_address() {
    let router = emulator();
    given_table(&router).await;

    let refused = messages::catalog_id_above_size_limit(CATALOG_ID_SIZE_LIMIT_BYTES);
    for (case, catalog_id) in [
        (
            "a bare path exactly at the limit once qualified",
            "7".repeat(CATALOG_ID_SIZE_LIMIT_BYTES - qualification()),
        ),
        (
            "a bare path one byte under it",
            "7".repeat(CATALOG_ID_SIZE_LIMIT_BYTES - qualification() - 1),
        ),
    ] {
        for operation in operations() {
            let (status, body) = call(&router, operation, &request_for(operation, &catalog_id)).await;
            assert_eq!(
                status, 400,
                "case {case} / {operation}: an id naming no catalog must still be refused, got \
                 {status} with {body}"
            );
            assert_ne!(
                error_message(&body),
                refused,
                "case {case} / {operation}: the size sentence answers only an id PAST the limit"
            );
            assert!(
                error_code(&body).ends_with("EntityNotFoundException"),
                "case {case} / {operation}: expected the catalog miss, got {}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                messages::CATALOG_NOT_FOUND,
                "case {case} / {operation}: expected the catalog miss, got {:?}",
                error_message(&body)
            );
        }
    }
}

/// How many CHARACTERS the member's modelled type admits: the `@length` maximum of
/// `CatalogIdString` (`smithy_query(query="shape", shape="CatalogIdString")`, min 1 max 255),
/// which the request boundary measures over the value as the request spelled it — where the
/// catalog's own size is measured in BYTES over the QUALIFIED id.
const MODELLED_ID_MAXIMUM_CHARACTERS: usize = 255;

/// A request for one of the reads of a connection's entities, addressing the staged connection
/// in the catalog `catalog_id` names.
///
/// Source for each member list: `smithy_query(query="operation",
/// operation="DescribeEntity,ListEntities")` on this crate's model.
fn entity_read_for(operation: &str, catalog_id: &str) -> serde_json::Value {
    let mut request = serde_json::json!({
        "ConnectionName": ENTITY_CONNECTION,
        "CatalogId": catalog_id,
    });
    if operation == "DescribeEntity" {
        request["EntityName"] = serde_json::json!("orders");
    }
    request
}

/// The connection every row of the entity reads names, which EXISTS — so no row is answered as
/// the connection's own miss and each turns on the `CatalogId` alone.
const ENTITY_CONNECTION: &str = "store";

/// The operations served only for an ACCOUNT-LEVEL Data Catalog: the reads of a connection's
/// entities, which address a connection the account's own Data Catalog holds.
const ACCOUNT_CATALOG_OPERATIONS: &[&str] = &["DescribeEntity", "ListEntities"];

/// Those operations state the same size refusal, and state it AHEAD of the verdict they word
/// for an id that addresses a catalog held INSIDE a Data Catalog: the catalog reads no id past
/// its size at all, so which catalog that id would address is not a question those reads can
/// reach for one.
///
/// The rows are the id forms the size rule generalises over — a bare path, an account-qualified
/// one, a nested path, multi-byte characters, an id that also breaks the id grammar — every one
/// of them INSIDE the character count the member's modelled type declares
/// ([`MODELLED_ID_MAXIMUM_CHARACTERS`]) and past the BYTE size the catalog reads; plus the forms
/// that sit on that size's bound, exactly at it and well under it, which these reads DO read and
/// so answer with their own sentence naming the catalog the id resolved to.
#[tokio::test]
async fn the_size_refusal_precedes_the_custom_catalog_verdict() {
    let router = emulator();
    given_connection(&router, ENTITY_CONNECTION, "DYNAMODB").await;

    let too_long = messages::catalog_id_above_size_limit(CATALOG_ID_SIZE_LIMIT_BYTES);
    // A nested path whose every SEGMENT is well inside the length a catalog name may have, so
    // the row crosses the size of the whole id and nothing else.
    let nested: Vec<String> = (0..8)
        .map(|index| format!("segment{index}{}", "s".repeat(22)))
        .collect();
    let at_the_bound = "7".repeat(CATALOG_ID_SIZE_LIMIT_BYTES - qualification());
    // Each row: the case, the id submitted, and the sentence the reads must answer it with.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a bare path one byte past the limit once qualified",
            "7".repeat(CATALOG_ID_SIZE_LIMIT_BYTES - qualification() + 1),
            too_long.clone(),
        ),
        (
            "a bare path at the modelled character count, far past the limit once qualified",
            "p".repeat(MODELLED_ID_MAXIMUM_CHARACTERS),
            too_long.clone(),
        ),
        (
            // 2 bytes per character: inside the CHARACTER count the member's modelled type
            // declares, past the BYTE size the catalog states, with the account named too.
            "an account-qualified id of multi-byte characters",
            format!(
                "{ACCOUNT_ID}:{}",
                "é".repeat(CATALOG_ID_SIZE_LIMIT_BYTES / 2 + 3)
            ),
            too_long.clone(),
        ),
        (
            "a nested path of short segments",
            nested.join("/"),
            too_long.clone(),
        ),
        (
            "a bare path of multi-byte characters inside the modelled character count",
            "é".repeat(CATALOG_ID_SIZE_LIMIT_BYTES / 2 + 3),
            too_long.clone(),
        ),
        (
            // The size verdict is stated ahead of the grammar one here too.
            "an id past the limit that also carries upper case",
            "P".repeat(CATALOG_ID_SIZE_LIMIT_BYTES - qualification() + 1),
            too_long.clone(),
        ),
        (
            // On the bound: the catalog reads this id, so the read words its own verdict about
            // the catalog the id names instead.
            "a bare path exactly at the limit once qualified",
            at_the_bound.clone(),
            messages::custom_catalog_not_supported(&format!("{ACCOUNT_ID}:{at_the_bound}")),
        ),
        (
            "a short bare path well under the limit",
            "analytics".to_string(),
            messages::custom_catalog_not_supported(&format!("{ACCOUNT_ID}:analytics")),
        ),
    ];

    for (case, catalog_id, expected) in &rows {
        assert!(
            catalog_id.chars().count() <= MODELLED_ID_MAXIMUM_CHARACTERS,
            "case {case}: the row must stay inside the modelled character count, got {}",
            catalog_id.chars().count()
        );
        for operation in ACCOUNT_CATALOG_OPERATIONS {
            let (status, body) =
                call(&router, operation, &entity_read_for(operation, catalog_id)).await;
            assert_eq!(
                status, 400,
                "case {case} / {operation}: expected 400 for an id of {} bytes, got {status} \
                 with {body}",
                catalog_id.len()
            );
            assert!(
                error_code(&body).ends_with("InvalidInputException"),
                "case {case} / {operation}: expected InvalidInputException for an id of {} \
                 bytes, got {}",
                catalog_id.len(),
                error_code(&body)
            );
            assert_eq!(
                &error_message(&body),
                expected,
                "case {case} / {operation}: unexpected refusal for an id of {} bytes, got {:?}",
                catalog_id.len(),
                error_message(&body)
            );
        }
    }
}

/// The catalog's own sentence answers an id the request boundary ADMITS: a value past the
/// character count the member's modelled type declares ([`MODELLED_ID_MAXIMUM_CHARACTERS`]) is
/// refused by the centralized constraint walk instead, with the validation envelope over the
/// member the id travelled in — a different error class, carrying its wording in the member a
/// constraint refusal states ([`crate::wire::constraint_message`]) rather than in the modelled
/// `Message`.
///
/// The rows differ along how far past that count the value reaches and along which characters
/// it carries.
#[tokio::test]
async fn an_id_past_the_modelled_character_count_keeps_the_constraint_envelope() {
    let router = emulator();
    given_connection(&router, ENTITY_CONNECTION, "DYNAMODB").await;

    for (case, catalog_id) in [
        (
            "one character past the modelled count",
            "7".repeat(MODELLED_ID_MAXIMUM_CHARACTERS + 1),
        ),
        (
            "far past the modelled count",
            "p".repeat(MODELLED_ID_MAXIMUM_CHARACTERS * 2),
        ),
        (
            "past the modelled count in multi-byte characters",
            "é".repeat(MODELLED_ID_MAXIMUM_CHARACTERS + 1),
        ),
    ] {
        for operation in ACCOUNT_CATALOG_OPERATIONS {
            let (status, body) =
                call(&router, operation, &entity_read_for(operation, &catalog_id)).await;
            assert_eq!(
                status, 400,
                "case {case} / {operation}: expected 400 for an id of {} characters, got {status} \
                 with {body}",
                catalog_id.chars().count()
            );
            assert!(
                error_code(&body).ends_with("ValidationException"),
                "case {case} / {operation}: expected the constraint envelope, got {} in {body}",
                error_code(&body)
            );
            assert!(
                constraint_message(&body).contains(&format!(
                    "at 'catalogId' failed to satisfy constraint: Member must have length less \
                     than or equal to {MODELLED_ID_MAXIMUM_CHARACTERS}"
                )),
                "case {case} / {operation}: the clause must name the member and its own bound, \
                 got {:?}",
                constraint_message(&body)
            );
        }
    }
}

/// The LISTINGS a Data Catalog serves for the catalog its `CatalogId` names, rather than for an
/// entity inside it: the databases of that catalog, the tables of one of its databases and its
/// connections (`smithy_query(query="operation",
/// operation="GetDatabases,GetTables,GetConnections")`, each modelling the
/// `InvalidInputException` the size refusal is stated as).
const CATALOG_LISTING_OPERATIONS: &[&str] = &["GetDatabases", "GetTables", "GetConnections"];

/// A request for one of [`CATALOG_LISTING_OPERATIONS`] addressed to the catalog `catalog_id`
/// names, carrying every member that operation requires.
fn catalog_listing_for(operation: &str, catalog_id: &str) -> serde_json::Value {
    let mut request = serde_json::json!({ "CatalogId": catalog_id });
    if operation == "GetTables" {
        request["DatabaseName"] = serde_json::json!(DATABASE);
    }
    request
}

/// The listings state the same sentence for the same reason: the id they were addressed by is
/// judged before the catalog is resolved, so an id past the size the catalog reads is refused
/// ahead of the grammar verdict and ahead of the catalog's own miss — and never as the cross
/// service constraint envelope, which carries no `Message` of the modelled error at all.
///
/// The rows are the same id forms, each inside the character count the member's modelled type
/// declares, plus one on the bound — which these listings DO read, and so answer with the
/// catalog's own miss.
#[tokio::test]
async fn the_catalog_listings_state_the_same_size_refusal() {
    let router = emulator();
    given_table(&router).await;

    let expected = messages::catalog_id_above_size_limit(CATALOG_ID_SIZE_LIMIT_BYTES);
    let nested: Vec<String> = (0..8)
        .map(|index| format!("segment{index}{}", "s".repeat(22)))
        .collect();
    let rows: Vec<(&str, String)> = vec![
        (
            "a bare path one byte past the limit once qualified",
            "7".repeat(CATALOG_ID_SIZE_LIMIT_BYTES - qualification() + 1),
        ),
        (
            "a bare path at the modelled character count",
            "p".repeat(MODELLED_ID_MAXIMUM_CHARACTERS),
        ),
        ("a nested path of short segments", nested.join("/")),
        (
            "a path of multi-byte characters inside the modelled character count",
            "é".repeat(CATALOG_ID_SIZE_LIMIT_BYTES / 2 + 3),
        ),
        (
            "an id past the limit that also carries upper case",
            "P".repeat(CATALOG_ID_SIZE_LIMIT_BYTES - qualification() + 1),
        ),
    ];

    for (case, catalog_id) in &rows {
        for operation in CATALOG_LISTING_OPERATIONS {
            let (status, body) =
                call(&router, operation, &catalog_listing_for(operation, catalog_id)).await;
            assert_eq!(
                status, 400,
                "case {case} / {operation}: expected 400 for an id of {} bytes, got {status} \
                 with {body}",
                catalog_id.len()
            );
            assert!(
                error_code(&body).ends_with("InvalidInputException"),
                "case {case} / {operation}: expected InvalidInputException for an id of {} \
                 bytes, got {}",
                catalog_id.len(),
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                expected,
                "case {case} / {operation}: expected the catalog's own size sentence, got {:?}",
                error_message(&body)
            );
        }
    }

    // On the bound the id is one the catalog reads, so each listing answers what it addresses:
    // the miss of a catalog this account holds nothing under.
    let at_the_bound = "7".repeat(CATALOG_ID_SIZE_LIMIT_BYTES - qualification());
    for operation in CATALOG_LISTING_OPERATIONS {
        let (status, body) =
            call(&router, operation, &catalog_listing_for(operation, &at_the_bound)).await;
        assert_eq!(
            status, 400,
            "case {operation}: an id naming no catalog must still be refused, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {operation}: expected the catalog miss, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::CATALOG_NOT_FOUND,
            "case {operation}: expected the catalog miss, got {:?}",
            error_message(&body)
        );
    }
}

/// The refusal is a verdict on the REQUEST, so it is stated before anything is read or
/// written: a partition created under the served catalog is still served, element for element,
/// after every one of the writes above was refused for its id.
#[tokio::test]
async fn an_over_long_id_reaches_no_state() {
    let router = emulator();
    given_table(&router).await;
    let value = "2026-03-01";

    // Staged and read back through this crate's shared partition helpers, so the suite drives
    // the same requests every other partition suite does.
    batch_create(
        &router,
        DATABASE,
        TABLE,
        &[serde_json::json!({ "Values": [value] })],
    )
    .await;
    let over_long = "7".repeat(CATALOG_ID_SIZE_LIMIT_BYTES - qualification() + 1);
    for operation in operations() {
        let (status, _) = call(&router, operation, &request_for(operation, &over_long)).await;
        assert_eq!(status, 400, "case {operation}: the over-long id must be refused");
    }

    let (status, body) = get_partition(&router, DATABASE, TABLE, &[value]).await;
    assert_eq!(
        status, 200,
        "the staged partition must still be served, got {status} with {body}"
    );
    assert_eq!(
        body["Partition"]["Values"],
        serde_json::json!([value]),
        "a request refused for its id must have changed nothing, got {body}"
    );
}

