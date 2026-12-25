// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how many content imports ONE package takes at a time, driven over
//! the real wire path: a `restJson1` HTTP request through the multi-service router into the
//! mounted service, so what is asserted is what a client sees rather than what a handler
//! returns.
//!
//! ONE rule:
//!
//! > a package takes ONE content import at a time. While the copy an accepted import started
//! > is still outstanding the package is not in a state to take another, so an `UpdatePackage`
//! > issued inside that window is refused with HTTP 400, the modelled `BaseException` and the
//! > service's fixed sentence for that condition, and records no version; the IDENTICAL call,
//! > re-issued once a read has found the package available again, is accepted and recorded as
//! > the next numbered version.
//!
//! What a client depends on: a competing writer is TOLD its import did not go in, rather than
//! being answered as though it had, so the version history a client audits matches the
//! imports it was told were accepted — and the refusal is a window that closes by itself, so
//! the retry behind it succeeds.
//!
//! The rows span what the rule generalises over: how many writers ask at once (two, three and
//! five), which call opened the window (an update's import and the CREATE's own), the
//! `PackageType` the package carries, and whether the writers are issued one straight after
//! another or released together on the same runtime. Nothing here sleeps for the window: every
//! wait polls the CONDITION a read reports ([`settled_package`]), so a case cannot depend on
//! how fast the host runs.
//!
//! The harness, the create and the reads come from [`super::domain_lifecycle`] and
//! [`super::package_associations`]; this suite adds no second copy of any of them. What a
//! package's version sequence IS, and what an import answers, are
//! [`super::package_versions`]' and [`super::package_copy_window`]'s own cases.
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::PACKAGE_STATUS_COPYING;

use super::domain_lifecycle::{error_code, Answer, Emulator, PREFIX};
use super::package_associations::{
    create_importing_package, create_package, member, settled_package, PACKAGE_BUCKET,
    PACKAGE_CONTENT, PACKAGE_TYPES,
};

/// The sentence the service refuses an import of a package that is not in a state to take one
/// with — HTTP 400, error code `BaseException`.
///
/// The whole message, spelled out here rather than imported from the handler: the WORDING is
/// the requirement, so an expectation that read the constant the handler states would agree
/// with any rewording of it. It carries no value of the request — neither the package nor the
/// status it is in appears in it.
const NOT_IN_DESIRED_STATE: &str = "Operation not allowed. The package is not in desired state.";

/// One row: how many writers ask to import content at once, and the `PackageType` of the
/// package they ask on.
struct Row {
    case: &'static str,
    writers: usize,
    package_type: &'static str,
}

/// The table — the rows differ along how many writers race for one package and the type that
/// package carries, so the rule is asserted over a set rather than over the one count a
/// recorded client happened to use.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two writers",
            writers: 2,
            package_type: PACKAGE_TYPES[0],
        },
        Row {
            case: "three writers",
            writers: 3,
            package_type: PACKAGE_TYPES[1],
        },
        Row {
            case: "five writers",
            writers: 5,
            package_type: PACKAGE_TYPES[2],
        },
    ]
}

/// `UpdatePackage`: `POST /2021-01-01/packages/update`, carrying its own Amazon S3 location
/// and commit message, with NOTHING waited for first — the call every row issues.
///
/// The object it imports is put at that location before the call ([`Emulator::given_object`]),
/// because an import from a location that holds no object is refused on its own terms.
async fn import(emulator: &Emulator, package_id: &str, key: &str, message: &str) -> Answer {
    emulator.given_object(PACKAGE_BUCKET, key, PACKAGE_CONTENT);
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/update"),
            Some(json!({
                "PackageID": package_id,
                "PackageSource": { "S3BucketName": PACKAGE_BUCKET, "S3Key": key },
                "CommitMessage": message,
            })),
        )
        .await
}

/// The Amazon S3 key the `index`th import of `package_id` takes its content from: one per
/// import, so no two of a row's writers name the same location.
fn source_key(package_id: &str, index: usize) -> String {
    format!("packages/{package_id}-import-{index}.txt")
}

/// The commit message the `index`th import of a row supplies, which is how an accepted import
/// is told apart from a refused one in the history.
fn commit_message(index: usize) -> String {
    format!("import {index}")
}

/// Assert `answer` is the refusal an import of a package that is not in a state to take one
/// earns: the status, the modelled error and the sentence, all three.
fn assert_not_in_desired_state(answer: &Answer, case: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case}: expected HTTP 400 while the package's own copy is outstanding, got {} \
         with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        error_code(answer),
        "BaseException",
        "case {case}: expected the modelled BaseException, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(NOT_IN_DESIRED_STATE),
        "case {case}: expected the service's fixed sentence for that condition, got {:?}",
        answer.body
    );
}

/// Whether the copy of `package_id`'s last import is still outstanding at this instant, read
/// through the store a handler reads and reached the way a handler reaches it.
///
/// It materialises what the clock already owes the record, which is exactly the first step
/// every handler takes, so this reads the state the NEXT call will decide on without being a
/// state of its own. That is what lets a case judge a writer's answer as an implication of
/// the store rather than as a count that depends on how fast the host ran the calls before it.
fn copy_outstanding(emulator: &Emulator, package_id: &str) -> bool {
    let store = emulator.store();
    let mut guard = store.lock();
    guard.settle_packages(SystemTime::now());
    guard
        .packages
        .get(package_id)
        .map(|package| package.status == PACKAGE_STATUS_COPYING)
        .unwrap_or_else(|| panic!("expected the store to hold the package {package_id}"))
}

/// `GetPackageVersionHistory`: `GET /2021-01-01/packages/{PackageID}/history`.
async fn history(emulator: &Emulator, package_id: &str, case: &str) -> Vec<Value> {
    let answer = emulator
        .call(
            "GET",
            &format!("{PREFIX}/packages/{package_id}/history"),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from GetPackageVersionHistory, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageVersionHistoryList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected a PackageVersionHistoryList, got {:?}",
                answer.body
            )
        })
        .clone()
}

/// The commit messages the history holds, oldest entry first — the order the imports that
/// recorded them were accepted in.
async fn recorded_messages(emulator: &Emulator, package_id: &str, case: &str) -> Vec<Value> {
    let mut entries = history(emulator, package_id, case).await;
    entries.sort_by(|left, right| {
        left["CreatedAt"]
            .as_f64()
            .unwrap_or_default()
            .total_cmp(&right["CreatedAt"].as_f64().unwrap_or_default())
    });
    entries
        .iter()
        .map(|entry| entry["CommitMessage"].clone())
        .collect()
}

/// RULE: of the writers that ask to import content while one package's copy is outstanding,
/// only the one that found the package in its available state is admitted — every writer that
/// asks while that copy is outstanding is refused with the status, the error and the sentence
/// the service states for a package that is not in a state to take an import, and records
/// nothing.
///
/// Judged as an IMPLICATION on each writer rather than as a count, so the row holds however
/// fast the host runs: what the store holds for the package at the instant a writer asks —
/// the copy outstanding, or landed — decides which answer that writer must get, and the
/// history afterwards is pinned against exactly the writers that were admitted.
#[tokio::test]
async fn a_package_admits_one_content_import_at_a_time() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        // A package of its own per row, with the copy its create started already landed, so
        // the window the writers below race for is the one the FIRST of them opens.
        let package_id =
            create_package(&emulator, &format!("one-writer-{index}"), row.package_type).await;

        let mut admitted: Vec<Value> = Vec::new();
        for writer in 0..row.writers {
            let case = format!("{} (writer {writer})", row.case);
            // Read the way a handler reads it, at the instant this writer asks: a copy the
            // clock has already landed leaves the package in its available state, and one
            // still outstanding leaves it copying.
            let outstanding = copy_outstanding(&emulator, &package_id);
            let answer = import(
                &emulator,
                &package_id,
                &source_key(&package_id, writer),
                &commit_message(writer),
            )
            .await;
            if outstanding {
                assert_not_in_desired_state(&answer, &case);
                continue;
            }
            assert_eq!(
                answer.status, 200,
                "case {case}: a writer that found the package available is admitted, got {} \
                 with {:?}",
                answer.status, answer.body
            );
            admitted.push(json!(commit_message(writer)));
        }
        assert!(
            !admitted.is_empty(),
            "case {}: expected the writer that opened the window to be admitted",
            row.case
        );

        // The admitted imports are the ONLY versions the history gained: a refused writer
        // recorded none, so what the package's history holds is what the calls reported.
        settled_package(&emulator, &package_id).await;
        let mut expected = vec![Value::Null];
        expected.extend(admitted);
        assert_eq!(
            recorded_messages(&emulator, &package_id, row.case).await,
            expected,
            "case {}: expected the create's version and one entry per admitted import, got the \
             history above",
            row.case
        );
    }
}

/// RULE, the half a client acts on: the refusal is a window that closes by itself, so a
/// writer refused for it is admitted when it re-issues the identical call once a read has
/// found the package available again — leaving one history entry per accepted import, in the
/// order they were accepted, and the package available at the last of them.
///
/// The refusal half is judged by the same implication as the case above, so the row turns on
/// the state the store holds rather than on how fast the host runs; the RETRY half is
/// unconditional, because it is issued only once a read has found the copy landed.
#[tokio::test]
async fn every_refused_import_is_admitted_once_the_copy_it_raced_has_landed() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        let package_id =
            create_package(&emulator, &format!("retried-writer-{index}"), row.package_type).await;

        // One round per writer: the writer that opens the window, the one that asks inside
        // it, and that one's retry.
        let mut admitted: Vec<Value> = Vec::new();
        for writer in 1..row.writers {
            let case = format!("{} (writer {writer})", row.case);
            let first = import(
                &emulator,
                &package_id,
                &source_key(&package_id, 0),
                &commit_message(0),
            )
            .await;
            assert_eq!(
                first.status, 200,
                "case {case}: expected the writer that found the package available to be \
                 admitted, got {} with {:?}",
                first.status, first.body
            );
            admitted.push(json!(commit_message(0)));

            let outstanding = copy_outstanding(&emulator, &package_id);
            let answered = import(
                &emulator,
                &package_id,
                &source_key(&package_id, writer),
                &commit_message(writer),
            )
            .await;
            if outstanding {
                assert_not_in_desired_state(&answered, &case);

                // ... and the IDENTICAL call is admitted once the copy it raced has landed,
                // which is the condition this wait polls for.
                settled_package(&emulator, &package_id).await;
                let retried = import(
                    &emulator,
                    &package_id,
                    &source_key(&package_id, writer),
                    &commit_message(writer),
                )
                .await;
                assert_eq!(
                    retried.status, 200,
                    "case {case}: expected the retry to be admitted once the copy it raced had \
                     landed, got {} with {:?}",
                    retried.status, retried.body
                );
            } else {
                assert_eq!(
                    answered.status, 200,
                    "case {case}: a writer that found the package available is admitted, got {} \
                     with {:?}",
                    answered.status, answered.body
                );
            }
            admitted.push(json!(commit_message(writer)));
            settled_package(&emulator, &package_id).await;
        }

        // One entry per accepted import, in the order they were accepted, beside the create's
        // own version, which carries no commit message.
        let mut expected = vec![Value::Null];
        expected.extend(admitted);
        assert_eq!(
            recorded_messages(&emulator, &package_id, row.case).await,
            expected,
            "case {}: expected one history entry per accepted import, in the order they were \
             accepted",
            row.case
        );
    }
}

/// RULE, over the call that OPENED the window: it is the package's own import that is
/// outstanding, whichever call started it — so an import issued while the CREATE's copy is
/// still outstanding is refused with the same sentence, and the identical call is admitted
/// once that copy has landed.
#[tokio::test]
async fn an_import_racing_the_creates_own_copy_is_refused_and_admitted_after_it() {
    let emulator = Emulator::new();

    for (index, package_type) in PACKAGE_TYPES.iter().enumerate() {
        let case = format!("an import racing the create of a {package_type} package");
        // The create, with its copy left outstanding: this is the one row whose window no
        // update opened.
        let package_id =
            create_importing_package(&emulator, &format!("racing-create-{index}"), package_type)
                .await;

        let outstanding = copy_outstanding(&emulator, &package_id);
        let answered = import(
            &emulator,
            &package_id,
            &source_key(&package_id, 1),
            &commit_message(1),
        )
        .await;
        let mut admitted_messages: Vec<Value> = Vec::new();
        if outstanding {
            assert_not_in_desired_state(&answered, &case);
        } else {
            assert_eq!(
                answered.status, 200,
                "case {case}: a writer that found the create's copy landed is admitted, got {} \
                 with {:?}",
                answered.status, answered.body
            );
            admitted_messages.push(json!(commit_message(1)));
        }

        settled_package(&emulator, &package_id).await;
        let admitted = import(
            &emulator,
            &package_id,
            &source_key(&package_id, 1),
            &commit_message(1),
        )
        .await;
        assert_eq!(
            admitted.status, 200,
            "case {case}: expected the identical import to be admitted once the create's copy \
             had landed, got {} with {:?}",
            admitted.status, admitted.body
        );
        assert_eq!(
            member(&admitted.body["PackageDetails"], "PackageStatus", &case),
            PACKAGE_STATUS_COPYING,
            "case {case}: the admitted import reports the copy it started, got {:?}",
            admitted.body
        );

        settled_package(&emulator, &package_id).await;
        admitted_messages.push(json!(commit_message(1)));
        let mut expected = vec![Value::Null];
        expected.extend(admitted_messages);
        assert_eq!(
            recorded_messages(&emulator, &package_id, &case).await,
            expected,
            "case {case}: expected the create's version and one entry per admitted import"
        );
    }
}

/// RULE, with the writers RELEASED TOGETHER rather than issued one after another: three
/// imports of one package in flight on the same runtime still leave exactly one admitted and
/// the rest refused for the package not being in a state to take them.
#[tokio::test]
async fn concurrent_imports_of_one_package_leave_exactly_one_admitted() {
    let emulator = Emulator::new();
    let case = "three concurrent writers";
    let package_id = create_package(&emulator, "concurrent-writers", PACKAGE_TYPES[0]).await;

    let keys: Vec<String> = (0..3).map(|writer| source_key(&package_id, writer)).collect();
    let messages: Vec<String> = (0..3).map(commit_message).collect();
    let (first, second, third) = tokio::join!(
        import(&emulator, &package_id, &keys[0], &messages[0]),
        import(&emulator, &package_id, &keys[1], &messages[1]),
        import(&emulator, &package_id, &keys[2], &messages[2]),
    );

    let answers = [first, second, third];
    let admitted: Vec<&Answer> = answers
        .iter()
        .filter(|answer| answer.status == 200)
        .collect();
    assert_eq!(
        admitted.len(),
        1,
        "case {case}: expected exactly one of the three to be admitted, got {:?}",
        answers
            .iter()
            .map(|answer| (answer.status, answer.body.clone()))
            .collect::<Vec<_>>()
    );
    for (writer, answer) in answers.iter().enumerate() {
        if answer.status != 200 {
            assert_not_in_desired_state(answer, &format!("{case} (writer {writer})"));
        }
    }

    // The one that was admitted is the one the history gained, so a client reading it back
    // sees exactly the import it was told went in.
    let winner = member(&admitted[0].body["PackageDetails"], "PackageID", case);
    assert_eq!(
        winner, package_id,
        "case {case}: the admitted import answers the package it was made on"
    );
    settled_package(&emulator, &package_id).await;
    let recorded = recorded_messages(&emulator, &package_id, case).await;
    assert_eq!(
        recorded.len(),
        2,
        "case {case}: expected the create's version and the one admitted import, got \
         {recorded:?}"
    );
}
