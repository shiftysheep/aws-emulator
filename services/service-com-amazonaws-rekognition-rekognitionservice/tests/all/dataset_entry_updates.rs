// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of `UpdateDatasetEntries` over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: RekognitionService.<Operation>`), dispatched through the same
//! [`MultiServiceRouter`] the production emulator mounts.
//!
//! Every assertion goes over HTTP and reads only the status, the wire error code and the JSON
//! body: nothing reaches into the service's state struct, so a response that is not computed
//! from persisted state cannot pass.
//!
//! THE RULE UNDER TEST: a dataset holds one entry per image, identified by the `source-ref`
//! that entry names — "a single update or addition is an entry (JSON Line) that provides
//! information about a single image. To update an existing entry, you match the `source-ref`
//! field of the update entry with the `source-ref` field of the entry that you want to update.
//! If the `source-ref` field doesn't match an existing entry, the entry is added to dataset as
//! a new entry" (`smithy_query(query="shape",shape="DatasetChanges")`) — so every `DatasetStats`
//! member `DescribeDataset` reports is recounted off the entries the dataset then holds, and
//! the dataset reports the operation the clock is still completing ("UpdateDatasetEntries
//! returns immediatly, but the dataset update might take a while to complete. Use
//! DescribeDataset to check the current status. The dataset updated successfully if the value
//! of Status is UPDATE_COMPLETE").
//!
//! Each test asserts that rule over a TABLE whose rows differ along what it generalises over:
//! how many entries one change carries, the FORM of each entry (an image-level `class-name`
//! label, a localization `class-map`, an entry declaring no label at all, an entry naming no
//! image, a line that is not an entry), whether the `source-ref` it names is one the dataset
//! already holds, and what the dataset held before the change (nothing, entries an earlier
//! change added, entries a Ground Truth manifest declared).
//!
//! Every wait here is a poll for the CONDITION under a generous deadline: the move from
//! `UPDATE_IN_PROGRESS` to `UPDATE_COMPLETE` is a transition the clock owes, and nothing here
//! asserts how long one took.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_rekognition_rekognitionservice::state::dataset_entries::{
    MAX_ENTRIES_PER_DATASET, MAX_ENTRY_BYTES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::datasets::{described, number_of, project, text_of};
use crate::face_collections::{call, harness, Reply};
use crate::face_detection::{harness_with_object_store, s3};

/// The Region every call of this suite is signed in.
const REGION: &str = "us-east-1";

/// The `DatasetType` the datasets of this suite are created as (modelled `DatasetType`:
/// `[TRAIN, TEST]`).
const TRAIN: &str = "TRAIN";

/// The `DatasetStatus` values an updated dataset reports (modelled `DatasetStatus`).
const UPDATE_IN_PROGRESS: &str = "UPDATE_IN_PROGRESS";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_IN_PROGRESS: &str = "DELETE_IN_PROGRESS";

/// How long one poll waits before looking again, and how long the whole wait may take.
///
/// The deadline is a ceiling on the WAIT and nothing else: the update span is this service's
/// own, so the loop looks again until the status holds, and the deadline is generous enough
/// that a loaded host running the whole workspace's tests at once still gets there.
const POLL: Duration = Duration::from_millis(25);
const DEADLINE: Duration = Duration::from_secs(60);

/// The four counts a dataset reports about what it holds (modelled `DatasetStats`:
/// `TotalEntries`, `LabeledEntries`, `TotalLabels`, `ErrorEntries`).
#[derive(Debug, PartialEq, Eq)]
struct Stats {
    total_entries: i64,
    labeled_entries: i64,
    total_labels: i64,
    error_entries: i64,
}

/// One row of the update table: what the dataset is given, in order, and the counts it reports
/// after each change.
struct UpdateRow {
    case: &'static str,
    /// The owning project's name, which is also where the dataset's ARN comes from.
    project: &'static str,
    /// The JSON Lines of each `UpdateDatasetEntries`, with the counts the dataset must report
    /// once that change is recorded.
    changes: Vec<(&'static str, Stats)>,
}

/// Create a project and an empty dataset in it, and answer the `DatasetArn` this service
/// minted: "if you don't specify datasetSource, an empty dataset is created. To add labeled
/// images to the dataset, You can use the console or call UpdateDatasetEntries"
/// (`smithy_query(query="operation",operation="CreateDataset")`).
async fn empty_dataset(router: &MultiServiceRouter, project_name: &str) -> String {
    let project_arn = project(router, REGION, project_name).await;
    let reply = call(
        router,
        "CreateDataset",
        json!({ "ProjectArn": project_arn, "DatasetType": TRAIN }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataset for {project_name:?} must answer 200, got {:?}",
        reply.body
    );
    reply
        .string("DatasetArn")
        .unwrap_or_else(|| panic!("CreateDataset answered no DatasetArn: {:?}", reply.body))
}

/// One `UpdateDatasetEntries` carrying `lines` as its `Changes`.
///
/// `GroundTruth` is a blob, which a JSON protocol carries base64-encoded — "if you are using an
/// AWS SDK to call `UpdateDatasetEntries`, you don't need to encode `Changes` as the SDK encodes
/// the data for you" (`smithy_query(query="shape",shape="DatasetChanges")`).
async fn update(router: &MultiServiceRouter, dataset_arn: &str, lines: &str) -> Reply {
    call(
        router,
        "UpdateDatasetEntries",
        json!({
            "DatasetArn": dataset_arn,
            "Changes": { "GroundTruth": aws_smithy_types::base64::encode(lines) }
        }),
    )
    .await
}

/// The counts `DescribeDataset` reports for one dataset.
async fn stats(router: &MultiServiceRouter, case: &str, dataset_arn: &str) -> Stats {
    let description = described(router, REGION, case, dataset_arn).await;
    let reported = description
        .get("DatasetStats")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no DatasetStats in {description}"));
    let count = |member: &str| {
        number_of(&reported, member)
            .unwrap_or_else(|| panic!("case {case:?}: no {member} in {reported}"))
    };
    Stats {
        total_entries: count("TotalEntries"),
        labeled_entries: count("LabeledEntries"),
        total_labels: count("TotalLabels"),
        error_entries: count("ErrorEntries"),
    }
}

/// Poll `DescribeDataset` until the dataset reports `status`, and answer the description it
/// reported then; the last description read is answered when the deadline passes, so a dataset
/// that never gets there fails on the status it was stuck at.
async fn settled(
    router: &MultiServiceRouter,
    case: &str,
    dataset_arn: &str,
    status: &str,
) -> Value {
    let until = Instant::now() + DEADLINE;
    loop {
        let description = described(router, REGION, case, dataset_arn).await;
        if text_of(&description, "Status") == status || Instant::now() >= until {
            return description;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// The instant one reported timestamp member carries, in seconds since the epoch: the
/// `awsJson1_1` form of a `DateTime`.
fn instant_of(reported: &Value, member: &str) -> f64 {
    reported
        .get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("no {member} in {reported}"))
}

/// The update rows, each stating the entries one change carries and the counts the dataset
/// reports once it is recorded.
///
/// The entry forms are the ones the Ground Truth JSON Line admits
/// (`smithy_query(query="shape",shape="DatasetChanges")` and the entry documentation it points
/// at): an image-level label under `<attribute>-metadata`/`class-name`, a localization
/// attribute whose metadata declares its classes as `class-map`, an entry that declares no
/// label attribute at all, an entry naming no image, and a line that is not an entry.
fn update_rows() -> Vec<UpdateRow> {
    vec![
        UpdateRow {
            case: "one labeled entry, then a second image",
            project: "update-two-images",
            changes: vec![
                (
                    "{\"source-ref\":\"s3://pics/one.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"cat\"}}\n",
                    Stats { total_entries: 1, labeled_entries: 1, total_labels: 1, error_entries: 0 },
                ),
                (
                    "{\"source-ref\":\"s3://pics/two.png\",\"kind\":1,\"kind-metadata\":{\"class-name\":\"dog\"}}\n",
                    Stats { total_entries: 2, labeled_entries: 2, total_labels: 2, error_entries: 0 },
                ),
            ],
        },
        UpdateRow {
            case: "the same source-ref replaces the label it declared",
            project: "update-replaces-label",
            changes: vec![
                (
                    "{\"source-ref\":\"s3://pics/one.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"cat\"}}\n\
                     {\"source-ref\":\"s3://pics/two.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"cat\"}}\n",
                    Stats { total_entries: 2, labeled_entries: 2, total_labels: 1, error_entries: 0 },
                ),
                // One of the two images is restated: the dataset still holds two images, and
                // it now declares both label names.
                (
                    "{\"source-ref\":\"s3://pics/one.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"dog\"}}\n",
                    Stats { total_entries: 2, labeled_entries: 2, total_labels: 2, error_entries: 0 },
                ),
                // The other one too: the label the dataset started from is declared by no entry
                // it holds any more, so it is no longer one of its labels.
                (
                    "{\"source-ref\":\"s3://pics/two.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"dog\"}}\n",
                    Stats { total_entries: 2, labeled_entries: 2, total_labels: 1, error_entries: 0 },
                ),
            ],
        },
        UpdateRow {
            case: "an entry declaring no label becomes a labeled one",
            project: "update-labels-an-entry",
            changes: vec![
                (
                    "{\"source-ref\":\"s3://pics/three.png\"}\n",
                    Stats { total_entries: 1, labeled_entries: 0, total_labels: 0, error_entries: 0 },
                ),
                (
                    "{\"source-ref\":\"s3://pics/three.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"bus\"}}\n",
                    Stats { total_entries: 1, labeled_entries: 1, total_labels: 1, error_entries: 0 },
                ),
            ],
        },
        UpdateRow {
            case: "a localization class map, then an image-level label for the same image",
            project: "update-localization",
            changes: vec![
                (
                    "{\"source-ref\":\"s3://pics/four.png\",\"boxes\":{\"annotations\":[{\"class_id\":0}]},\"boxes-metadata\":{\"class-map\":{\"0\":\"car\",\"1\":\"van\"}}}\n",
                    Stats { total_entries: 1, labeled_entries: 1, total_labels: 2, error_entries: 0 },
                ),
                (
                    "{\"source-ref\":\"s3://pics/four.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"truck\"}}\n",
                    Stats { total_entries: 1, labeled_entries: 1, total_labels: 1, error_entries: 0 },
                ),
            ],
        },
        UpdateRow {
            case: "entries that carry an error are counted and never matched",
            project: "update-error-entries",
            changes: vec![
                (
                    "{\"source-ref\":\"s3://pics/five.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"bus\"}}\n\
                     not json at all\n\
                     {\"kind\":0}\n",
                    Stats { total_entries: 3, labeled_entries: 1, total_labels: 1, error_entries: 2 },
                ),
                // An entry that states nothing about an image names no image to be matched by,
                // so the same two lines again are two more entries rather than replacements of
                // the ones the dataset holds.
                (
                    "not json at all\n{\"kind\":0}\n",
                    Stats { total_entries: 5, labeled_entries: 1, total_labels: 1, error_entries: 4 },
                ),
            ],
        },
        UpdateRow {
            case: "a change carrying no entry at all leaves the dataset as it was",
            project: "update-no-entries",
            changes: vec![
                (
                    "{\"source-ref\":\"s3://pics/six.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"cat\"}}\n",
                    Stats { total_entries: 1, labeled_entries: 1, total_labels: 1, error_entries: 0 },
                ),
                (
                    "\n   \n",
                    Stats { total_entries: 1, labeled_entries: 1, total_labels: 1, error_entries: 0 },
                ),
            ],
        },
    ]
}

#[tokio::test]
async fn an_update_adds_or_replaces_the_entry_about_each_image() {
    let router = harness();
    for row in update_rows() {
        let case = row.case;
        let dataset_arn = empty_dataset(&router, row.project).await;
        // A dataset created with no source holds nothing at all, which is where each row
        // starts from.
        assert_eq!(
            stats(&router, case, &dataset_arn).await,
            Stats { total_entries: 0, labeled_entries: 0, total_labels: 0, error_entries: 0 },
            "case {case:?}: a dataset created with no source must hold nothing"
        );
        for (step, (lines, expected)) in row.changes.iter().enumerate() {
            let reply = update(&router, &dataset_arn, lines).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?} change {step}: UpdateDatasetEntries must answer 200, got {:?}",
                reply.body
            );
            let reported = stats(&router, case, &dataset_arn).await;
            assert_eq!(
                &reported, expected,
                "case {case:?} change {step}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_update_restates_the_entries_a_manifest_declared() {
    let router = harness_with_object_store();
    assert_eq!(
        s3(&router, "/manifests", &[]).await,
        200,
        "the manifest bucket must be created"
    );
    // The dataset starts from a manifest of two labeled images, so the entries an update
    // matches against are ones the dataset was CREATED holding rather than ones an earlier
    // update added.
    let manifest = "\
{\"source-ref\":\"s3://pics/seven.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"cat\"}}
{\"source-ref\":\"s3://pics/eight.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"dog\"}}
";
    assert_eq!(
        s3(&router, "/manifests/seeded.manifest", manifest.as_bytes()).await,
        200,
        "the manifest object must be staged"
    );
    let project_arn = project(&router, REGION, "update-after-manifest").await;
    let reply = call(
        &router,
        "CreateDataset",
        json!({
            "ProjectArn": project_arn,
            "DatasetType": TRAIN,
            "DatasetSource": {
                "GroundTruthManifest": { "S3Object": {"Bucket": "manifests", "Name": "seeded.manifest"} }
            }
        }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataset from the staged manifest must answer 200, got {:?}",
        reply.body
    );
    let dataset_arn = reply
        .string("DatasetArn")
        .unwrap_or_else(|| panic!("no DatasetArn in {:?}", reply.body));
    let case = "a manifest's own entries";
    assert_eq!(
        stats(&router, case, &dataset_arn).await,
        Stats { total_entries: 2, labeled_entries: 2, total_labels: 2, error_entries: 0 },
        "the dataset must start from the entries the manifest declared"
    );

    // One of the manifest's images is restated and one image it did not carry is added.
    let reply = update(
        &router,
        &dataset_arn,
        "{\"source-ref\":\"s3://pics/seven.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"dog\"}}\n\
         {\"source-ref\":\"s3://pics/nine.png\"}\n",
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "UpdateDatasetEntries must answer 200, got {:?}",
        reply.body
    );
    assert_eq!(
        stats(&router, case, &dataset_arn).await,
        Stats { total_entries: 3, labeled_entries: 2, total_labels: 1, error_entries: 0 },
        "the restated image must replace the manifest's entry about it, and the new image must \
         be added beside it"
    );
}

#[tokio::test]
async fn an_updated_dataset_reports_the_update_the_clock_completes() {
    let router = harness();
    let dataset_arn = empty_dataset(&router, "update-status").await;
    let case = "the dataset's own status";

    // Until something changes it, "the status fields reflect the last operation on the
    // dataset", which is the create: the dataset reports its creation and nothing has updated
    // it, so the two timestamps are the same instant.
    let created = described(&router, REGION, case, &dataset_arn).await;
    let create_status = text_of(&created, "Status");
    assert!(
        create_status == CREATE_IN_PROGRESS || create_status == CREATE_COMPLETE,
        "expected a dataset nothing has changed to report its creation, got {create_status:?}"
    );
    assert_eq!(
        instant_of(&created, "LastUpdatedTimestamp"),
        instant_of(&created, "CreationTimestamp"),
        "expected a dataset nothing has changed to report its creation instant as its last \
         update, got {created}"
    );

    let reply = update(
        &router,
        &dataset_arn,
        "{\"source-ref\":\"s3://pics/ten.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"cat\"}}\n",
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "UpdateDatasetEntries must answer 200, got {:?}",
        reply.body
    );

    // The update "returns immediatly, but the dataset update might take a while to complete":
    // which of the two statuses the first read sees depends on the clock alone, so the
    // assertion is that every read reports one of them and that the last one completes —
    // never on how long the move took.
    let seen = text_of(
        &described(&router, REGION, case, &dataset_arn).await,
        "Status",
    );
    assert!(
        seen == UPDATE_IN_PROGRESS || seen == UPDATE_COMPLETE,
        "expected an updated dataset to be reported updating or updated, got {seen:?}"
    );
    let updated = settled(&router, case, &dataset_arn, UPDATE_COMPLETE).await;
    assert_eq!(
        text_of(&updated, "Status"),
        UPDATE_COMPLETE,
        "expected the dataset's update to complete, got {updated}"
    );
    assert!(
        instant_of(&updated, "LastUpdatedTimestamp") >= instant_of(&updated, "CreationTimestamp"),
        "expected the update to be reported as the dataset's last change, got {updated}"
    );
}

#[tokio::test]
async fn an_update_this_service_refuses_persists_nothing() {
    let router = harness();
    let dataset_arn = empty_dataset(&router, "update-refusals").await;
    let case = "a dataset a refused change left alone";
    let held = "{\"source-ref\":\"s3://pics/eleven.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"cat\"}}\n";
    assert_eq!(
        update(&router, &dataset_arn, held).await.status,
        200,
        "the dataset must be given the one entry the refusals are judged against"
    );
    let before = stats(&router, case, &dataset_arn).await;

    // A `DatasetArn` naming no dataset of this account: the ARN is one the modelled pattern
    // admits (`project/<name>/dataset/(train|test)/<version>`) and names nothing, so the
    // change has no dataset to work on.
    let absent = format!(
        "arn:aws:rekognition:{REGION}:{}:project/update-refusals-absent/dataset/train/1700000000000",
        engine::emulator_account_id()
    );
    let reply = update(&router, &absent, held).await;
    assert_eq!(
        (reply.status, reply.error_code()),
        (400, "ResourceNotFoundException".to_string()),
        "expected a change to a dataset ARN naming nothing to be refused, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("Message"),
        Some(format!(
            "The dataset {absent} doesn't exist. Check that the dataset exists."
        )),
        "expected the refusal to name the dataset that does not exist, got {:?}",
        reply.body
    );

    // That refusal changed nothing: the dataset still holds the one entry it was given.
    let after = stats(&router, case, &dataset_arn).await;
    assert_eq!(
        after, before,
        "expected a refused change to leave the dataset exactly as it was, got {after:?}"
    );

    // A dataset whose deletion is under way is one an operation of its own is using, and it is
    // about to be one this account no longer has. The delete itself waits for the change the
    // dataset is still completing: "you can't delete a dataset … if the dataset is updating".
    settled(&router, case, &dataset_arn, UPDATE_COMPLETE).await;
    assert_eq!(
        call(
            &router,
            "DeleteDataset",
            json!({ "DatasetArn": dataset_arn })
        )
        .await
        .status,
        200,
        "the dataset must be deletable once the change it was given has completed"
    );
    let reply = update(&router, &dataset_arn, held).await;
    assert_eq!(
        (reply.status, reply.error_code()),
        (400, "ResourceInUseException".to_string()),
        "expected a change to a dataset being deleted to be refused, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("Message"),
        Some(format!(
            "The dataset cannot be updated while its status is {DELETE_IN_PROGRESS}. Please try \
             again once the dataset operation has completed."
        )),
        "expected the refusal to name the status the dataset holds, got {:?}",
        reply.body
    );
}

#[tokio::test]
async fn a_change_past_what_a_dataset_can_hold_is_refused() {
    let router = harness();
    let dataset_arn = empty_dataset(&router, "update-ceilings").await;
    let case = "a dataset filled to what it can hold";

    // Filled to the store's capacity, one entry per image.
    let filling: String = (0..MAX_ENTRIES_PER_DATASET)
        .map(|index| format!("{{\"source-ref\":\"s3://pics/{index}.png\"}}\n"))
        .collect();
    assert_eq!(
        update(&router, &dataset_arn, &filling).await.status,
        200,
        "a change filling the dataset to its capacity must answer 200"
    );
    let full = stats(&router, case, &dataset_arn).await;
    assert_eq!(
        full.total_entries,
        MAX_ENTRIES_PER_DATASET as i64,
        "expected the dataset to hold one entry per image it was given, got {full:?}"
    );

    // One more IMAGE is past that capacity, so the change is refused and nothing of it is
    // recorded.
    let reply = update(
        &router,
        &dataset_arn,
        "{\"source-ref\":\"s3://pics/one-too-many.png\"}\n",
    )
    .await;
    assert_eq!(
        (reply.status, reply.error_code()),
        (400, "LimitExceededException".to_string()),
        "expected a change past the dataset's capacity to be refused, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("Message"),
        Some(format!(
            "The maximum number of entries ({MAX_ENTRIES_PER_DATASET}) for a dataset has been \
             reached"
        )),
        "expected the refusal to name the capacity that was reached, got {:?}",
        reply.body
    );

    // A change that RESTATES an image the dataset already holds adds none, so the same capacity
    // does not refuse it: the bound is on what the dataset would hold, not on what the change
    // carries.
    assert_eq!(
        update(
            &router,
            &dataset_arn,
            "{\"source-ref\":\"s3://pics/0.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"cat\"}}\n"
        )
        .await
        .status,
        200,
        "a change that replaces an entry the dataset holds must not be refused for its capacity"
    );

    // An entry longer than the modelled `DatasetEntry` admits (`length 1..100000`) is not one a
    // dataset can hold at all.
    let overlong = format!(
        "{{\"source-ref\":\"s3://pics/{}.png\"}}\n",
        "l".repeat(MAX_ENTRY_BYTES)
    );
    let reply = update(&router, &dataset_arn, &overlong).await;
    assert_eq!(
        (reply.status, reply.error_code()),
        (400, "InvalidParameterException".to_string()),
        "expected an entry longer than one a dataset can hold to be refused, got {:?}",
        reply.body
    );

    // Neither refusal changed how many images the dataset holds.
    let after = stats(&router, case, &dataset_arn).await;
    assert_eq!(
        after.total_entries, full.total_entries,
        "expected a refused change to leave the dataset's entries alone, got {after:?}"
    );
    assert_eq!(
        after.labeled_entries, 1,
        "expected the one restated image to be the dataset's only labeled entry, got {after:?}"
    );
}
