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
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use service_com_amazonaws_glue_awsglue::state::{messages, CATALOG_ID_SIZE_LIMIT_BYTES};

use crate::catalog_scoped_entity_refusals::{
    given_table, request_for, CATALOG_SCOPED_OPERATIONS, DATABASE, TABLE,
};
use crate::partitions::{batch_create, get_partition};
use crate::wire::{call, emulator, error_code, error_message, ACCOUNT_ID};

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

