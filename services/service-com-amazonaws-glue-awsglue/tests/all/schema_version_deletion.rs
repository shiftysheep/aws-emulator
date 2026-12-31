// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DeleteSchemaVersions`: which versions a `Versions` string names,
//! which of them the operation removes, and how it refuses a value it cannot act on.
//!
//! The rules under test:
//!
//! 1. `Versions` names "a single version number, 5 a range, 5-8 : deletes versions 5, 6, 7,
//!    8" (`smithy_query operation=DeleteSchemaVersions`), so the operation removes exactly
//!    the versions the inclusive span names and leaves every other one in place.
//! 2. A value that spells no version number or range of them is refused with the
//!    operation's OWN modelled `InvalidInputException` (HTTP 400) and a `Message` naming the
//!    offending parameter — never with the cross-service `ValidationException`, which this
//!    operation does not model, and never with a body carrying no `Message` at all. Which
//!    sentence that `Message` carries follows the fault: a value outside the character set the
//!    member admits is refused for its characters, and one made of the digits that form admits
//!    naming a number past the highest a schema version is numbered with is refused as that
//!    number.
//! 3. The two documented prohibitions refuse the whole request and delete nothing: a span
//!    containing the schema set's check-pointed version, and one naming its first version.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the form
//! and value of `Versions` (one number, a range, a reversed range, a span past the versions
//! held, and every class of malformed value), which version the schema set is
//! check-pointed at, which versions it holds, and the form `SchemaId` addresses it by.
//! Every call goes over the wire through the shared [`crate::wire`] harness.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    ComAmazonawsGlueAwsglueState, RegistryEntry, SchemaEntry, SchemaVersionEntry,
    DEFAULT_COMPATIBILITY, DEFAULT_REGISTRY_NAME, NO_SCHEMA_VERSION, SCHEMA_STATUS_AVAILABLE,
    SCHEMA_VERSION_STATUS_AVAILABLE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator_on, error_code, error_message, ok, ACCOUNT_ID};

/// The schema set every suite here addresses.
const SCHEMA: &str = "payments";

/// The version numbers the span suite's schema set is seeded holding, and so the numbers it
/// has assigned: every one of them above the first version, so neither documented
/// prohibition is in play for a span inside this history.
const SEEDED_VERSIONS: &[i64] = &[2, 3, 4, 5, 6];

/// The whole `Message` a `Versions` value outside the character set the member admits is
/// refused with, written out here rather than read from the crate's own constructor so this
/// suite pins the wording and the member it names: the member carries NUMBERS and the range
/// separator, so a value outside that set is refused for the characters it carries.
const VERSIONS_NOT_VALID: &str = "The parameter value contains one or more characters that are \
                                  not valid. Parameter Name: Versions";

/// The whole `Message` a `Versions` value made of the digits the member's form admits that
/// names a number past the highest a schema version is numbered with is refused with: the
/// service words that fault as the NUMBER it is, naming the same member. Written out here so
/// this suite pins the wording.
const VERSIONS_INVALID_NUMBER: &str = "Invalid Number. Parameter Name: Versions";

/// The whole `Message` a `SchemaId` resolving to no schema set is refused with: fixed text
/// naming neither the schema addressed nor the registry it was addressed in. Written out
/// here so this suite pins the wording.
const SCHEMA_NOT_FOUND: &str = "Schema is not found.";

/// The whole `Message` a span reaching the schema set's check-pointed version is refused
/// with: fixed text naming neither the version nor the span. Written out here rather than
/// read from the crate's own constant so this suite pins the wording.
const CHECKPOINT_NOT_DELETABLE: &str = "Cannot delete checkpoint version.";

/// An Avro record definition, which is what each seeded version carries.
fn definition(version_number: i64) -> String {
    format!(
        r#"{{"type":"record","name":"Payment","fields":[{{"name":"v{version_number}","type":"string"}}]}}"#
    )
}

/// A router over a shared engine holding the default registry with the schema set [`SCHEMA`]
/// in it, carrying one version per entry of `version_numbers` and check-pointed at
/// `checkpoint`.
///
/// The versions are seeded straight into the store because this suite is about the DELETE:
/// it arranges the history it deletes from rather than driving the registration of each
/// version, which has its own suite.
fn emulator_holding(
    version_numbers: &[i64],
    checkpoint: i64,
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    {
        let state = engine.state::<ComAmazonawsGlueAwsglueState>();
        let mut store = state.lock();
        let mut registry = RegistryEntry::new(DEFAULT_REGISTRY_NAME, None, None, SystemTime::now());
        registry.schemas.insert(
            SCHEMA.to_string(),
            SchemaEntry {
                name: SCHEMA.to_string(),
                registry_name: DEFAULT_REGISTRY_NAME.to_string(),
                description: None,
                data_format: "AVRO".to_string(),
                compatibility: DEFAULT_COMPATIBILITY.to_string(),
                status: SCHEMA_STATUS_AVAILABLE.to_string(),
                checkpoint,
                created_time: SystemTime::now(),
                updated_time: SystemTime::now(),
                tags: Default::default(),
                versions: version_numbers
                    .iter()
                    .map(|number| {
                        SchemaVersionEntry::new(
                            *number,
                            definition(*number),
                            SCHEMA_VERSION_STATUS_AVAILABLE,
                            SystemTime::now(),
                        )
                    })
                    .collect(),
                // The highest number the seeded history ever assigned, which is what the
                // next registration would count from however many of them a delete removes.
                highest_version_number: version_numbers
                    .iter()
                    .copied()
                    .max()
                    .unwrap_or(NO_SCHEMA_VERSION),
                // Nothing has deleted it.
                removed_at: None,
            },
        );
        store
            .registries
            .insert(DEFAULT_REGISTRY_NAME.to_string(), registry);
    }
    (router, engine)
}

/// The version numbers the store still holds for [`SCHEMA`], in the order it holds them.
fn held_versions(engine: &Arc<engine::InMemoryEngine>) -> Vec<i64> {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let store = state.lock();
    store
        .schema(DEFAULT_REGISTRY_NAME, SCHEMA)
        .expect("the seeded schema set is held")
        .versions
        .iter()
        .map(|version| version.version_number)
        .collect()
}

/// A `DeleteSchemaVersions` body addressing [`SCHEMA`] by name.
fn delete_body(versions: &str) -> Value {
    json!({ "SchemaId": { "SchemaName": SCHEMA }, "Versions": versions })
}

/// A span names exactly the versions it covers: those are the ones the schema set loses and
/// every other one stays, which a `GetSchema` read confirms through `LatestSchemaVersion`.
///
/// The rows differ along the form and reach of the span: one number in the middle, one at
/// the end, a range of two, a range reaching past the versions held, a degenerate range
/// (`3-3`), a reversed range (which covers nothing), and a span naming only versions the
/// set does not hold.
#[tokio::test]
async fn a_version_span_deletes_exactly_the_versions_it_names() {
    // (case, the `Versions` value, the version numbers left afterwards, the version numbers
    // the answer reports a per-version error for — the ones the span named that the set holds
    // no version under)
    let rows: Vec<(&str, &str, Vec<i64>, Vec<i64>)> = vec![
        ("one version in the middle", "3", vec![2, 4, 5, 6], vec![]),
        ("the latest version", "6", vec![2, 3, 4, 5], vec![]),
        ("a range of two", "3-4", vec![2, 5, 6], vec![]),
        (
            "a range reaching past the last version",
            "4-20",
            vec![2, 3],
            (7..=20).collect(),
        ),
        ("a degenerate range", "3-3", vec![2, 4, 5, 6], vec![]),
        (
            // `[1-9][0-9]*-[1-9][0-9]*` admits a descending pair, which covers no version
            // at all, so the set is left as it was.
            "a reversed range, which covers nothing",
            "6-3",
            vec![2, 3, 4, 5, 6],
            vec![],
        ),
        (
            "a version the set does not hold",
            "9",
            vec![2, 3, 4, 5, 6],
            vec![9],
        ),
    ];

    for (case, versions, remaining, absent) in rows {
        // Check-pointed below every version held, and holding no version 1, so neither
        // documented prohibition is in play for these rows.
        let (router, engine) = emulator_holding(SEEDED_VERSIONS, NO_SCHEMA_VERSION);
        let answered = ok(&router, "DeleteSchemaVersions", &delete_body(versions)).await;
        let reported: Vec<i64> = answered["SchemaVersionErrors"]
            .as_array()
            .map(|errors| {
                errors
                    .iter()
                    .filter_map(|error| error["VersionNumber"].as_i64())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            reported, absent,
            "case {case:?}: the answer reports one per-version error per version the span \
             named that the set does not hold, expected {absent:?}, got {answered}"
        );

        let held = held_versions(&engine);
        assert_eq!(
            held, remaining,
            "case {case:?}: expected the set to hold {remaining:?}, got {held:?}"
        );

        // `GetSchema` takes a COMPLETE reference, so the read-back names the registry too.
        let read = ok(
            &router,
            "GetSchema",
            &json!({ "SchemaId": { "SchemaName": SCHEMA, "RegistryName": DEFAULT_REGISTRY_NAME } }),
        )
        .await;
        // A version NUMBER is assigned once and never reused, so deleting versions frees
        // neither their numbers nor the numbers above them: the schema set keeps reporting
        // the highest number it ever assigned, whichever of those versions it still holds.
        let assigned = SEEDED_VERSIONS
            .iter()
            .copied()
            .max()
            .expect("the seeded history holds a version");
        assert_eq!(
            read["LatestSchemaVersion"],
            json!(assigned),
            "case {case:?}: expected LatestSchemaVersion {assigned}, got {read}"
        );
        assert_eq!(
            read["NextSchemaVersion"],
            json!(assigned + 1),
            "case {case:?}: expected NextSchemaVersion {}, got {read}",
            assigned + 1
        );
    }
}

/// A `Versions` value outside the character set the member admits is refused with the
/// operation's own `InvalidInputException` stating that the value's characters are not valid
/// and naming the parameter, and deletes nothing.
///
/// The rows span every class of value outside that set: the empty string, a zero and a
/// leading zero, a negative number, digits with trailing or leading junk, a decimal, a
/// separator the form does not use, a half-written range, a range of three ends, and inner or
/// surrounding whitespace.
#[tokio::test]
async fn a_versions_value_outside_the_form_is_the_services_own_input_error() {
    let rows: Vec<(&str, String)> = vec![
        ("the empty string", String::new()),
        ("a zero", "0".to_string()),
        ("a leading zero", "03".to_string()),
        ("a negative number", "-3".to_string()),
        ("a decimal", "3.5".to_string()),
        ("digits with trailing text", "3abc".to_string()),
        ("text with trailing digits", "abc3".to_string()),
        ("no digits at all", "latest".to_string()),
        ("a comma-separated list", "3,4".to_string()),
        ("a half-written range", "3-".to_string()),
        ("a range with no low end", "-4".to_string()),
        ("a range of three ends", "3-4-5".to_string()),
        ("inner whitespace", "3 - 4".to_string()),
        ("surrounding whitespace", " 3 ".to_string()),
    ];

    for (case, versions) in rows {
        let (router, engine) = emulator_holding(&[2, 3, 4, 5, 6], NO_SCHEMA_VERSION);
        let (status, body) = call(&router, "DeleteSchemaVersions", &delete_body(&versions)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {body}"
        );
        assert!(
            !error_code(&body).contains("ValidationException"),
            "case {case:?}: this operation models no ValidationException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            VERSIONS_NOT_VALID,
            "case {case:?}: expected Message {VERSIONS_NOT_VALID:?}, got {:?}",
            error_message(&body)
        );
        let held = held_versions(&engine);
        assert_eq!(
            held,
            vec![2, 3, 4, 5, 6],
            "case {case:?}: a refused request must delete nothing, got {held:?}"
        );
    }
}

/// One row of [`a_versions_number_past_the_highest_version_is_refused_as_an_invalid_number`]:
/// the case name, the `Versions` value the request carries, and either the version numbers a
/// served request must report as absent or the `Message` a refused one must carry.
type NumberRow = (&'static str, String, Result<Vec<i64>, &'static str>);

/// A `Versions` value made of the digits the member's form admits that names a number past the
/// highest a schema version is numbered with is refused as the NUMBER it spells — a sentence
/// of its own, naming the same member — while a value outside that character set keeps the
/// character-set sentence. Either way the operation's own `InvalidInputException` answers and
/// nothing is deleted.
///
/// The rows differ along where the oversized number sits (named alone, at either end of a
/// range, at both ends, and a run of digits far past any counter) and along the published
/// bound of a version number itself: the highest number a version carries is served, the first
/// number past it is refused. The last rows are values outside the character set, which earn
/// the other sentence.
#[tokio::test]
async fn a_versions_number_past_the_highest_version_is_refused_as_an_invalid_number() {
    // The highest number a schema version is numbered with, and the first number past it: the
    // `@range` the model declares for a schema version number
    // (`smithy_query(query="shape",shape="VersionLongNumber")`, range 1..100000), which every
    // member carrying one targets.
    const HIGHEST: &str = "100000";
    const PAST_THE_HIGHEST: &str = "100001";

    // The ends of the span the served range row names, whose high end is that highest number:
    // the schema set holds none of those versions, so every one of them comes back as an
    // absent-version entry. The span covers exactly the versions one call may name.
    const SERVED_LOW: i64 = 99_976;
    const SERVED_HIGH: i64 = 100_000;

    // One row per class, as [`NumberRow`] spells them.
    let rows: Vec<NumberRow> = vec![
        (
            "the highest version number named alone",
            HIGHEST.to_string(),
            Ok(vec![SERVED_HIGH]),
        ),
        (
            "the highest version number at a range's high end",
            format!("{SERVED_LOW}-{HIGHEST}"),
            Ok((SERVED_LOW..=SERVED_HIGH).collect()),
        ),
        (
            "one past the highest version number named alone",
            PAST_THE_HIGHEST.to_string(),
            Err(VERSIONS_INVALID_NUMBER),
        ),
        (
            "one past the highest version number at a range's high end",
            format!("3-{PAST_THE_HIGHEST}"),
            Err(VERSIONS_INVALID_NUMBER),
        ),
        (
            "one past the highest version number at a range's low end",
            format!("{PAST_THE_HIGHEST}-3"),
            Err(VERSIONS_INVALID_NUMBER),
        ),
        (
            "both ends past the highest version number",
            format!("{PAST_THE_HIGHEST}-{PAST_THE_HIGHEST}"),
            Err(VERSIONS_INVALID_NUMBER),
        ),
        (
            "a run of digits no counter can hold",
            "9".repeat(30),
            Err(VERSIONS_INVALID_NUMBER),
        ),
        (
            "a value outside the character set",
            "3abc".to_string(),
            Err(VERSIONS_NOT_VALID),
        ),
        (
            "junk before a number no counter can hold",
            format!("x{}", "9".repeat(30)),
            Err(VERSIONS_NOT_VALID),
        ),
    ];

    for (case, versions, expected) in rows {
        let (router, engine) = emulator_holding(SEEDED_VERSIONS, NO_SCHEMA_VERSION);
        let (status, body) = call(&router, "DeleteSchemaVersions", &delete_body(&versions)).await;
        let message = match expected {
            // A number the member admits is acted on: the schema set holds no version under it,
            // so the call is served and reports each version it named as absent.
            Ok(absent) => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the request to be served, got {status} with {body}"
                );
                assert_eq!(
                    reported_version_numbers(&body),
                    absent,
                    "case {case:?}: expected the versions {absent:?} reported absent, got {body}"
                );
                let held = held_versions(&engine);
                assert_eq!(
                    held,
                    SEEDED_VERSIONS.to_vec(),
                    "case {case:?}: a span the set holds none of deletes nothing, got {held:?}"
                );
                continue;
            }
            Err(message) => message,
        };
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            message,
            "case {case:?}: expected Message {message:?}, got {:?}",
            error_message(&body)
        );
        assert!(
            !error_message(&body).contains(&versions),
            "case {case:?}: the sentence withholds the value sent, got {:?}",
            error_message(&body)
        );
        let held = held_versions(&engine);
        assert_eq!(
            held,
            SEEDED_VERSIONS.to_vec(),
            "case {case:?}: a refused request must delete nothing, got {held:?}"
        );
    }
}

/// The `VersionNumber` of each `SchemaVersionErrors` entry the answer carries, in the order it
/// carries them.
fn reported_version_numbers(answered: &Value) -> Vec<i64> {
    answered["SchemaVersionErrors"]
        .as_array()
        .map(|errors| {
            errors
                .iter()
                .filter_map(|error| error["VersionNumber"].as_i64())
                .collect()
        })
        .unwrap_or_default()
}

/// The `ErrorDetails$ErrorCode` every per-version entry carries for a version number the span
/// named that the schema set holds no version under: the class says the thing the entry's own
/// `VersionNumber` names was not found, which is a verdict on ONE version and not on the schema
/// set the `SchemaId` resolved to. Written out here rather than read from the crate so this
/// suite pins it.
const VERSION_MISS_CODE: &str = "ResourceNotFoundException";

/// The whole `ErrorDetails$ErrorMessage` of such an entry: fixed text naming nothing of the
/// request — not the version, not the schema set and not the registry — because the entry
/// already states which version it is about in its own `VersionNumber`.
const VERSION_MISS_MESSAGE: &str = "Version number not found";

/// Every per-version entry a served delete reports is the SAME record whichever version number
/// earned it and however the request addressed the schema set: the entry names the version in
/// `VersionNumber` and states the miss in `ErrorDetails`, with no detail of the request in the
/// text.
///
/// The rows differ along what the rule generalises over: how many versions the span names and
/// in what form (one number, a range, a range that overlaps the versions held and one that
/// overlaps none of them, a span at the widest one call may name), where the absent numbers sit
/// relative to the history, and whether the `SchemaId` addresses the set by name or by this
/// endpoint's ARN.
#[tokio::test]
async fn every_absent_version_is_reported_with_the_one_per_version_miss_record() {
    let local_arn =
        format!("arn:aws:glue:us-east-1:{ACCOUNT_ID}:schema/{DEFAULT_REGISTRY_NAME}/{SCHEMA}");

    // (case, the `SchemaId` member, the `Versions` value, the version numbers the answer must
    // report an entry for)
    let rows: Vec<(&str, Value, String, Vec<i64>)> = vec![
        (
            "one number the set holds no version under",
            json!({ "SchemaName": SCHEMA }),
            "9".to_string(),
            vec![9],
        ),
        (
            "a range half inside the history",
            json!({ "SchemaName": SCHEMA }),
            "4-9".to_string(),
            (7..=9).collect(),
        ),
        (
            "a range entirely past the history",
            json!({ "SchemaName": SCHEMA }),
            "20-24".to_string(),
            (20..=24).collect(),
        ),
        (
            // 25 versions is the widest span one call may name, so the row sits on that bound.
            "the widest span one call may name",
            json!({ "SchemaName": SCHEMA }),
            "30-54".to_string(),
            (30..=54).collect(),
        ),
        (
            "addressed by this endpoint's ARN",
            json!({ "SchemaArn": local_arn }),
            "11-13".to_string(),
            (11..=13).collect(),
        ),
    ];

    for (case, schema_id, versions, absent) in rows {
        let (router, _engine) = emulator_holding(SEEDED_VERSIONS, NO_SCHEMA_VERSION);
        let answered = ok(
            &router,
            "DeleteSchemaVersions",
            &json!({ "SchemaId": schema_id, "Versions": versions }),
        )
        .await;
        assert_eq!(
            reported_version_numbers(&answered),
            absent,
            "case {case:?}: expected one entry per version the span named that the set holds \
             none of ({absent:?}), got {answered}"
        );
        let entries = answered["SchemaVersionErrors"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for entry in &entries {
            let number = entry["VersionNumber"].as_i64();
            assert_eq!(
                entry["ErrorDetails"]["ErrorCode"].as_str(),
                Some(VERSION_MISS_CODE),
                "case {case:?}: the entry for version {number:?} must report ErrorCode \
                 {VERSION_MISS_CODE:?}, got {entry}"
            );
            assert_eq!(
                entry["ErrorDetails"]["ErrorMessage"].as_str(),
                Some(VERSION_MISS_MESSAGE),
                "case {case:?}: the entry for version {number:?} must report ErrorMessage \
                 {VERSION_MISS_MESSAGE:?}, got {entry}"
            );
        }
    }
}

/// A span that reaches the schema set's check-pointed version refuses the WHOLE request and
/// deletes nothing — "you have to remove the checkpoint first using the
/// DeleteSchemaCheckpoint API before using this API" — with the operation's own
/// `InvalidInputException` and the fixed sentence the service words that collision with.
///
/// The rows differ along where the checkpoint sits relative to the span: at its low end, in
/// its middle, at its high end, named alone, and outside it (which is served).
#[tokio::test]
async fn a_span_containing_the_checkpoint_deletes_nothing() {
    // (case, the checkpoint, the `Versions` value, whether the request is served)
    let rows: Vec<(&str, i64, &str, bool)> = vec![
        ("the checkpoint named alone", 4, "4", false),
        ("the checkpoint at the span's low end", 4, "4-6", false),
        ("the checkpoint inside the span", 4, "3-5", false),
        ("the checkpoint at the span's high end", 4, "2-4", false),
        ("a span below the checkpoint", 6, "3-5", true),
        ("a span above the checkpoint", 2, "3-5", true),
        ("a schema set with no checkpoint", NO_SCHEMA_VERSION, "3-5", true),
    ];

    for (case, checkpoint, versions, served) in rows {
        let (router, engine) = emulator_holding(&[2, 3, 4, 5, 6], checkpoint);
        let (status, body) = call(&router, "DeleteSchemaVersions", &delete_body(versions)).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the request to be served, got {status} with {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            CHECKPOINT_NOT_DELETABLE,
            "case {case:?}: expected Message {CHECKPOINT_NOT_DELETABLE:?}, got {:?}",
            error_message(&body)
        );
        let held = held_versions(&engine);
        assert_eq!(
            held,
            vec![2, 3, 4, 5, 6],
            "case {case:?}: a refused request must delete nothing, got {held:?}"
        );
    }
}

/// A span that names the schema set's FIRST version refuses the whole request and deletes
/// nothing — "the first schema version can only be deleted by the DeleteSchema API".
///
/// The rows differ along which version is first (version 1, and a higher one for a set
/// whose earlier versions are already gone) and along how the span reaches it: named alone,
/// at the span's low end, and inside it — beside a span that starts just past it, which is
/// served.
#[tokio::test]
async fn a_span_naming_the_first_version_deletes_nothing() {
    // (case, the versions held, the `Versions` value, whether the request is served)
    let rows: Vec<(&str, Vec<i64>, &str, bool)> = vec![
        ("version 1 named alone", vec![1, 2, 3], "1", false),
        ("version 1 at the span's low end", vec![1, 2, 3], "1-2", false),
        ("version 1 inside a wider span", vec![1, 2, 3], "1-9", false),
        ("the span starting just past version 1", vec![1, 2, 3], "2-3", true),
        (
            "the first version of a set whose earlier ones are gone",
            vec![4, 5, 6],
            "4",
            false,
        ),
        (
            "a span reaching that first version from below",
            vec![4, 5, 6],
            "2-4",
            false,
        ),
        (
            "a span above that first version",
            vec![4, 5, 6],
            "5-6",
            true,
        ),
    ];

    for (case, held_before, versions, served) in rows {
        let (router, engine) = emulator_holding(&held_before, NO_SCHEMA_VERSION);
        let (status, body) = call(&router, "DeleteSchemaVersions", &delete_body(versions)).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the request to be served, got {status} with {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {body}"
        );
        let first = held_before.first().copied().unwrap_or(NO_SCHEMA_VERSION);
        assert!(
            error_message(&body).contains(&first.to_string()),
            "case {case:?}: expected the refusal to name version {first}, got {:?}",
            error_message(&body)
        );
        let held = held_versions(&engine);
        assert_eq!(
            held, held_before,
            "case {case:?}: a refused request must delete nothing, got {held:?}"
        );
    }
}

/// One row of [`the_schema_id_is_resolved_before_the_span_is_acted_on`]: a `SchemaId` and
/// what the operation answers for it.
struct ReferenceRow {
    /// The case name every assertion of the row reports.
    case: &'static str,
    /// The `SchemaId` member the request carries.
    schema_id: Value,
    /// The error code the refusal carries, or `None` for a reference that resolves.
    code: Option<&'static str>,
    /// The `Message` the refusal carries, for a row that is refused.
    message: String,
}

/// `SchemaId` addresses the schema set the versions belong to, and is resolved before the
/// span is acted on: a reference naming neither of its two members is the operation's input
/// error, and one that resolves to a schema set this endpoint holds none of is its entity
/// miss.
///
/// The rows differ along the form of the reference: by name, by this endpoint's ARN, by both
/// together, by neither, by a name no schema has, by an ARN of another account and by one
/// that is no schema ARN at all.
#[tokio::test]
async fn the_schema_id_is_resolved_before_the_span_is_acted_on() {
    let local_arn = format!("arn:aws:glue:us-east-1:{ACCOUNT_ID}:schema/{DEFAULT_REGISTRY_NAME}/{SCHEMA}");
    let foreign_arn =
        format!("arn:aws:glue:us-east-1:123456789012:schema/{DEFAULT_REGISTRY_NAME}/{SCHEMA}");
    let not_a_schema_arn = format!("arn:aws:glue:us-east-1:{ACCOUNT_ID}:table/db/t");

    // (case, the `SchemaId` member, the expected error code and `Message` — `None` for a
    // reference that resolves and is served)
    let rows: Vec<ReferenceRow> = vec![
        ReferenceRow {
            case: "by name",
            schema_id: json!({ "SchemaName": SCHEMA }),
            code: None,
            message: String::new(),
        },
        ReferenceRow {
            case: "by name and registry name",
            schema_id: json!({ "SchemaName": SCHEMA, "RegistryName": DEFAULT_REGISTRY_NAME }),
            code: None,
            message: String::new(),
        },
        ReferenceRow {
            case: "by this endpoint's ARN",
            schema_id: json!({ "SchemaArn": local_arn }),
            code: None,
            message: String::new(),
        },
        ReferenceRow {
            case: "by both members naming the same schema",
            schema_id: json!({ "SchemaArn": local_arn, "SchemaName": SCHEMA }),
            code: Some("InvalidInputException"),
            message: "One of (registryName and schemaName) or schemaArn has to be provided, \
                      both cannot be provided."
                .to_string(),
        },
        ReferenceRow {
            case: "naming neither member",
            schema_id: json!({}),
            code: Some("InvalidInputException"),
            message: "At least one of (registryName and schemaName) or schemaArn has to be \
                      provided."
                .to_string(),
        },
        ReferenceRow {
            case: "a name no schema set has",
            schema_id: json!({ "SchemaName": "no-such-schema" }),
            code: Some("EntityNotFoundException"),
            message: SCHEMA_NOT_FOUND.to_string(),
        },
        ReferenceRow {
            case: "an ARN of another account",
            schema_id: json!({ "SchemaArn": foreign_arn }),
            code: Some("EntityNotFoundException"),
            message: SCHEMA_NOT_FOUND.to_string(),
        },
        ReferenceRow {
            case: "an ARN that is no schema ARN",
            schema_id: json!({ "SchemaArn": not_a_schema_arn }),
            code: Some("InvalidInputException"),
            message: "The parameter value contains one or more characters that are not \
                      valid. Parameter Name: schemaArn"
                .to_string(),
        },
    ];

    for row in &rows {
        let case = row.case;
        let (router, engine) = emulator_holding(&[2, 3, 4], NO_SCHEMA_VERSION);
        let (status, body) = call(
            &router,
            "DeleteSchemaVersions",
            &json!({ "SchemaId": row.schema_id, "Versions": "3" }),
        )
        .await;
        match row.code {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the request to be served, got {status} with {body}"
                );
                let held = held_versions(&engine);
                assert_eq!(
                    held,
                    vec![2, 4],
                    "case {case:?}: expected version 3 to be deleted, got {held:?}"
                );
            }
            Some(code) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the request to be refused, got {status} with {body}"
                );
                assert!(
                    error_code(&body).contains(code),
                    "case {case:?}: expected {code}, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    row.message,
                    "case {case:?}: expected Message {:?}, got {:?}",
                    row.message,
                    error_message(&body)
                );
                let held = held_versions(&engine);
                assert_eq!(
                    held,
                    vec![2, 3, 4],
                    "case {case:?}: a refused request must delete nothing, got {held:?}"
                );
            }
        }
    }
}
