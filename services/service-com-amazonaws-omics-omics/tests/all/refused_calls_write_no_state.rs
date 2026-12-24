// SPDX-License-Identifier: CC0-1.0

//! What a call this service REFUSES leaves behind, read back through the listings of the
//! storage plane.
//!
//! RULE: a mutation refused because the resource its path names is not one the registry
//! holds writes nothing at all — neither the job it would have started nor anything that job
//! would have produced — so every listing of this service reports only what calls it ACCEPTED
//! produced: a reference store lists one reference per source of an accepted import job and
//! nothing from a refused one, and a sequence store lists one export job per accepted start.
//!
//! Every case drives the real wire path — restJson1 serialization, the modelled-constraint
//! walk and the handlers — so what is asserted is what a signed AWS SDK request observes. The
//! reference import READS its source out of the object store that holds it, so the harness is
//! the one `reference_imports` owns: this service mounted beside Amazon S3 on ONE engine with
//! the genome staged through Amazon S3's own `PutObject`.
//!
//! The rows differ along what the rule generalises over: WHICH mutation is refused (a
//! reference import and a read set export, the two families whose listings this suite reads),
//! the width and value of the store id no registry holds across the published 10..36 length
//! of the modelled store ids, whether that id was never minted or belonged to a store a
//! delete took away, how many sources the refused request names, and whether it carried a
//! `clientToken`.

use serde_json::{json, Value};

use crate::private_workflow_runs::{error_code, page_of};
use crate::reference_imports::{
    create_store as create_reference_store, emulator_with_bucket, settled_job, stage,
    start_import as start_reference_import, BUCKET, ROLE_ARN,
};
use crate::run_output_objects::Emulator;

/// The published bounds of the modelled `ReferenceStoreId` / `SequenceStoreId` length
/// (10..36, `^[0-9]+$`), which the unheld ids below span.
/// Source: `smithy_query(query="shape", shape="ReferenceStoreId,SequenceStoreId")`.
const STORE_ID_WIDTH: (usize, usize) = (10, 36);

/// A read set id no sequence store holds, at the minimum width of the modelled `ReadSetId`
/// (len 10..36, `^[0-9]+$`): an export naming it is a job the store really holds, settling in
/// the modelled `FAILED`, which is what an ACCEPTED start contributes to the listing here.
/// Source: `smithy_query(query="shape", shape="ReadSetId")`.
const UNHELD_READ_SET_ID: &str = "9999999999";

/// The sentence this service refuses a reference-store id no registry holds with.
const REFERENCE_STORE_ABSENT: &str = "The specified reference store does not exist.";

/// The sentence this service refuses a sequence-store id no registry holds with.
const SEQUENCE_STORE_ABSENT: &str = "The specified sequence store does not exist.";

/// One FASTA per accepted import, each its own object: `>chrN\n` is 6 bytes and the record
/// holds four bases on one line.
fn fasta(n: usize) -> String {
    format!(">chr{n}\nACGT\n")
}

/// `POST /sequencestore` — `CreateSequenceStore`, answering the store's id.
async fn create_sequence_store(emulator: &Emulator, name: &str) -> String {
    let (status, body) = emulator
        .call("POST", "/sequencestore", Some(&json!({ "name": name })))
        .await;
    assert_eq!(
        status, 200,
        "case {name:?}: expected 200 from CreateSequenceStore, got {body:?}"
    );
    body.get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: the create reported no id, got {body:?}"))
        .to_string()
}

/// `POST /sequencestore/{store}/exportjob` — `StartReadSetExportJob`.
async fn start_export(emulator: &Emulator, store: &str, body: &Value) -> (u16, Value) {
    emulator
        .call(
            "POST",
            &format!("/sequencestore/{store}/exportjob"),
            Some(body),
        )
        .await
}

/// The ids one listing page carries, in the order it carried them.
///
/// A page that produced no item states its item member with null rather than with an empty
/// array — the rule `tests/all/collection_member_presence.rs` pins — so `page_of` reads such
/// a member as the page of nothing it stands for, and a response carrying no member at all
/// fails there.
async fn listed_ids(emulator: &Emulator, case: &str, uri: &str, member: &str) -> Vec<String> {
    let (status, body) = emulator.call("POST", uri, Some(&json!({}))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from the listing of {member}, got {body:?}"
    );
    page_of(case, member, &body)
        .iter()
        .map(|item| {
            item.get("id")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: a listed item carried no id: {item:?}"))
                .to_string()
        })
        .collect()
}

/// Every collection this suite watches, as `(the listing's label, its ids)`: the references
/// and the import jobs of the held reference store, and the export jobs of the held sequence
/// store.
async fn held_collections(
    emulator: &Emulator,
    case: &str,
    reference_store: &str,
    sequence_store: &str,
) -> Vec<(&'static str, Vec<String>)> {
    vec![
        (
            "ListReferences",
            listed_ids(
                emulator,
                case,
                &format!("/referencestore/{reference_store}/references"),
                "references",
            )
            .await,
        ),
        (
            "ListReferenceImportJobs",
            listed_ids(
                emulator,
                case,
                &format!("/referencestore/{reference_store}/importjobs"),
                "importJobs",
            )
            .await,
        ),
        (
            "ListReadSetExportJobs",
            listed_ids(
                emulator,
                case,
                &format!("/sequencestore/{sequence_store}/exportjobs"),
                "exportJobs",
            )
            .await,
        ),
    ]
}

/// One refused call: the store id it addresses, how it is reported, and what it asks for.
struct Refusal {
    case: String,
    /// The store id the path names — one no registry holds.
    store: String,
    /// How many sources the refused reference import names.
    sources: usize,
    /// Whether the refused calls carry a `clientToken`.
    client_token: bool,
}

/// The refused rows: store ids no registry holds, spanning the published width of the
/// modelled store ids and both ways an id comes to be unheld (never minted, or taken away by
/// a delete), each asking for a different amount of work.
fn refusals(reclaimed: &str) -> Vec<Refusal> {
    let (min, max) = STORE_ID_WIDTH;
    vec![
        Refusal {
            case: "a store id of the narrowest form".to_string(),
            store: "9".repeat(min),
            sources: 1,
            client_token: false,
        },
        Refusal {
            case: "a store id of the widest form".to_string(),
            store: "1".repeat(max),
            sources: 2,
            client_token: true,
        },
        Refusal {
            case: "a store id of leading zeroes".to_string(),
            store: format!("0{}", "7".repeat(min + 5)),
            sources: 3,
            client_token: true,
        },
        Refusal {
            case: "a store a delete took away".to_string(),
            store: reclaimed.to_string(),
            sources: 1,
            client_token: false,
        },
    ]
}

impl Refusal {
    /// The reference-import request this row makes: as many sources as it names, each of
    /// them a genome really staged in the object store, so what refuses the call is the store
    /// its path names and nothing about its sources.
    fn reference_import(&self) -> Value {
        let sources: Vec<Value> = (0..self.sources)
            .map(|n| {
                json!({
                    "sourceFile": format!("s3://{BUCKET}/refused/{n}.fasta"),
                    "name": format!("refused-genome-{n}"),
                })
            })
            .collect();
        let mut body = json!({ "roleArn": ROLE_ARN, "sources": sources });
        if self.client_token {
            body["clientToken"] = json!(format!("refused-import-{}", self.case));
        }
        body
    }

    /// The read-set-export request this row makes.
    fn read_set_export(&self) -> Value {
        let mut body = json!({
            "destination": format!("s3://{BUCKET}/refused-export/"),
            "roleArn": ROLE_ARN,
            "sources": [{ "readSetId": UNHELD_READ_SET_ID }],
        });
        if self.client_token {
            body["clientToken"] = json!(format!("refused-export-{}", self.case));
        }
        body
    }
}

/// Assert one refusal: the modelled 404, the error this service names it with, and the
/// sentence it words it with.
fn assert_refused(case: &str, expected_message: &str, status: u16, body: &Value) {
    assert_eq!(status, 404, "case {case:?}: expected HTTP 404, got {body:?}");
    assert_eq!(
        error_code(body),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {body:?}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(expected_message),
        "case {case:?}: expected the missing-store sentence, got {body:?}"
    );
}

/// RULE: a refused mutation writes nothing, so the listings of the stores this emulator does
/// hold report exactly what it ACCEPTED — and keep reporting it across every refusal.
#[tokio::test]
async fn a_refused_call_leaves_no_job_and_no_reference_behind() {
    let emulator = emulator_with_bucket().await;
    // Every source a refused import names is really staged, so the refusal is the store its
    // path names rather than a source nothing holds.
    for n in 0..3 {
        // The key the refused requests below name for source `n`.
        stage(&emulator, &format!("refused/{n}.fasta"), fasta(n).as_bytes()).await;
    }
    stage(&emulator, "accepted/0.fasta", fasta(7).as_bytes()).await;
    stage(&emulator, "accepted/1.fasta", fasta(8).as_bytes()).await;

    let reference_store = create_reference_store(&emulator, "the store that survives").await;
    let sequence_store = create_sequence_store(&emulator, "the sequence store that survives").await;

    // A reference store created and then deleted while it holds nothing: its id is one the
    // registry no longer holds, which is the second way a store id comes to be unheld.
    let reclaimed = create_reference_store(&emulator, "the store a delete takes away").await;
    let (status, body) = emulator
        .call("DELETE", &format!("/referencestore/{reclaimed}"), None)
        .await;
    assert_eq!(
        status, 200,
        "case \"the store a delete takes away\": expected 200 from DeleteReferenceStore, got \
         {body:?}"
    );

    // ONE accepted import, and one accepted export: what the listings must report.
    let (status, started) = start_reference_import(
        &emulator,
        &reference_store,
        &json!({
            "roleArn": ROLE_ARN,
            "clientToken": "the-accepted-import",
            "sources": [{
                "sourceFile": format!("s3://{BUCKET}/accepted/0.fasta"),
                "name": "the-accepted-genome",
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the accepted import\": expected 200 from StartReferenceImportJob, got {started:?}"
    );
    let accepted_import = started
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the accepted import reported no id, got {started:?}"))
        .to_string();
    // The reference the import produces exists once the job has settled, which the poll waits
    // for: the CONDITION, never a fixed pause.
    settled_job(
        &emulator,
        &reference_store,
        &accepted_import,
        "the accepted import",
    )
    .await;

    let (status, exported) = start_export(
        &emulator,
        &sequence_store,
        &json!({
            "destination": format!("s3://{BUCKET}/accepted-export/"),
            "roleArn": ROLE_ARN,
            "clientToken": "the-accepted-export",
            "sources": [{ "readSetId": UNHELD_READ_SET_ID }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the accepted export\": expected 200 from StartReadSetExportJob, got {exported:?}"
    );
    let accepted_export = exported
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the accepted export reported no id, got {exported:?}"))
        .to_string();

    let before = held_collections(
        &emulator,
        "after the accepted calls",
        &reference_store,
        &sequence_store,
    )
    .await;
    for (listing, ids) in &before {
        assert_eq!(
            ids.len(),
            1,
            "case {listing:?}: the accepted calls produced exactly one item each, got {ids:?}"
        );
    }
    assert_eq!(
        before[1].1,
        vec![accepted_import.clone()],
        "case \"ListReferenceImportJobs\": expected the accepted job, got {:?}",
        before[1].1
    );
    assert_eq!(
        before[2].1,
        vec![accepted_export.clone()],
        "case \"ListReadSetExportJobs\": expected the accepted job, got {:?}",
        before[2].1
    );

    // Each refused call, and the collections read back after it: nothing the refusal asked
    // for reached state, so every listing reports exactly what it did before.
    for row in refusals(&reclaimed) {
        let (status, body) =
            start_reference_import(&emulator, &row.store, &row.reference_import()).await;
        assert_refused(
            &format!("{} (StartReferenceImportJob)", row.case),
            REFERENCE_STORE_ABSENT,
            status,
            &body,
        );
        let (status, body) = start_export(&emulator, &row.store, &row.read_set_export()).await;
        assert_refused(
            &format!("{} (StartReadSetExportJob)", row.case),
            SEQUENCE_STORE_ABSENT,
            status,
            &body,
        );

        let after = held_collections(&emulator, &row.case, &reference_store, &sequence_store).await;
        for ((listing, expected), (_, actual)) in before.iter().zip(&after) {
            assert_eq!(
                actual, expected,
                "case {:?}: a refused call must leave {listing} reporting {expected:?}, got \
                 {actual:?}",
                row.case
            );
        }

        // And the store the refused call addressed holds no collection at all — the refusal
        // minted no store to hold one.
        for (listing, uri) in [
            (
                "ListReferences",
                format!("/referencestore/{}/references", row.store),
            ),
            (
                "ListReferenceImportJobs",
                format!("/referencestore/{}/importjobs", row.store),
            ),
            (
                "ListReadSetExportJobs",
                format!("/sequencestore/{}/exportjobs", row.store),
            ),
        ] {
            let (status, body) = emulator.call("POST", &uri, Some(&json!({}))).await;
            assert_eq!(
                status, 404,
                "case {:?}: expected 404 from {listing} on the unheld store, got {body:?}",
                row.case
            );
        }
    }

    // A listing that reports only accepted calls still GROWS with one: a second accepted
    // import adds exactly its own reference, so the invariant above is not a listing frozen
    // in place.
    let (status, started) = start_reference_import(
        &emulator,
        &reference_store,
        &json!({
            "roleArn": ROLE_ARN,
            "clientToken": "the-second-accepted-import",
            "sources": [{
                "sourceFile": format!("s3://{BUCKET}/accepted/1.fasta"),
                "name": "the-second-accepted-genome",
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the second accepted import\": expected 200, got {started:?}"
    );
    let second_import = started
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the second accepted import reported no id, got {started:?}"))
        .to_string();
    settled_job(
        &emulator,
        &reference_store,
        &second_import,
        "the second accepted import",
    )
    .await;

    let after = held_collections(
        &emulator,
        "after the second accepted import",
        &reference_store,
        &sequence_store,
    )
    .await;
    assert_eq!(
        after[0].1.len(),
        2,
        "case \"ListReferences\": expected the two accepted imports' references, got {:?}",
        after[0].1
    );
    assert_eq!(
        after[1].1,
        vec![accepted_import, second_import],
        "case \"ListReferenceImportJobs\": expected both accepted jobs in creation order, got \
         {:?}",
        after[1].1
    );
    assert_eq!(
        after[2].1,
        vec![accepted_export],
        "case \"ListReadSetExportJobs\": expected the one accepted export job, got {:?}",
        after[2].1
    );
}
