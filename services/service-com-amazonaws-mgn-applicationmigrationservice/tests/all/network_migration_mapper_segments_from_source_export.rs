// SPDX-License-Identifier: CC0-1.0

//! What a network-migration mapping run MAPS, end to end over HTTP and through the
//! emulator's own Amazon S3: the source network export the definition points it at.
//!
//! THE RULES UNDER TEST.
//!
//! 1. A mapper segment is reported by the network construct the mapping run translated it
//!    from, and those constructs are READ out of the source network export the definition
//!    points the run at: one per virtual switch the export's network tab names, named by the
//!    inventory path that switch is addressed by, covering the smallest block that covers the
//!    addresses the export attaches to it. The segment's `name` is that construct's name
//!    joined to that block and its `description` is the fixed text followed by that
//!    construct's name. A source whose export no object store served, or which is no such
//!    export, leaves the segment named after the export OBJECT the definition points at.
//! 2. The artifact of every segment is written to — and reported at — the S3 location the
//!    DEFINITION names for the migration's output (`targetS3Configuration`), never a bucket
//!    composed out of the account and the Region, and the object the listing points at is
//!    served out of that bucket.
//! 3. A mapping run's `progress` reports the steps it DID: the stage's own opening and
//!    closing steps always, and the steps that work on its segments only when it had segments
//!    to work on, with `totalStepCount` the number of steps reported and the per-segment
//!    counters on the segment-counting step alone.
//!
//! The rows of each table differ along what its rule generalises over: how many switches the
//! export names, how many adapters each carries and whether their addresses share a block,
//! the form of the export (the archive the report is, and a bare tab), an export that
//! describes no construct at all, and — for the progress rule — whether the run had anything
//! to translate.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize \u2192 handle \u2192 serialize path a client drives, with the object store MOUNTED beside
//! this service on one engine, so what the run read is what Amazon S3 served it and what it
//! wrote is read back out of Amazon S3 itself. The store is reached directly only to carry a
//! stored instant into the past, because waiting for one would make the outcome depend on how
//! fast the host runs.
//!
//! The harness is the one `inventory_import.rs` defines (`Imports`); the sibling
//! `network_migration_mapper_segment_artifacts.rs` reads the same artifacts for a definition
//! whose sources no export was staged for.

use std::io::Write as _;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::application_lifecycle::EMULATOR_ACCOUNT;
use crate::inventory_import::{Imports, BUCKET};

/// The modelled `http.uri` of each operation this suite drives
/// (`smithy_query(query="operation",operation="…")`), without the leading slash the harness
/// adds.
const CREATE_DEFINITION: &str = "network-migration/CreateNetworkMigrationDefinition";
const LIST_EXECUTIONS: &str = "network-migration/ListNetworkMigrationExecutions";
const START_MAPPING: &str = "network-migration/StartNetworkMigrationMapping";
const LIST_SEGMENTS: &str = "network-migration/ListNetworkMigrationMapperSegments";
const LIST_MAPPINGS: &str = "network-migration/ListNetworkMigrationMappings";
const DELETE_DEFINITION: &str = "network-migration/DeleteNetworkMigrationDefinition";

/// The status `DeleteNetworkMigrationDefinition` answers its success with
/// (`smithy_query(query="operation",operation="DeleteNetworkMigrationDefinition")`).
const DELETE_DEFINITION_SUCCESS: u16 = 204;

/// The status `StartNetworkMigrationMapping` answers its success with.
const START_MAPPING_SUCCESS: u16 = 201;

/// The source network's own inbound block the definitions below name: the block a construct
/// covers while nothing else names one for it.
const INBOUND_CIDR: &str = "10.0.0.0/16";

/// The fixed text a segment's description opens with.
const GENERATED_USING: &str = "Generated using: ";

/// The steps a mapping run that translated nothing reports, and the ones a run that
/// translated segments reports, in order — the stage's own, from the wire side.
const STEPS_OF_A_RUN_THAT_TRANSLATED_NOTHING: [&str; 2] = ["Preparing", "Saving"];
const STEPS_OF_A_RUN_THAT_TRANSLATED_SEGMENTS: [&str; 5] = [
    "Preparing",
    "Translating",
    "Linking Segments",
    "Validating",
    "Saving",
];

/// The one step of the mapping stage the per-segment counters belong to.
const SEGMENT_COUNTING_STEP: &str = "Translating";

/// One row of the network tab of a source export: the machine, the virtual switch its
/// adapter is on, and the address that adapter holds.
type Adapter = (&'static str, &'static str, &'static str);

/// The network tab of a source network export, as the inventory report writes it: the
/// heading row the report publishes, then one row per adapter.
fn network_tab(adapters: &[Adapter]) -> String {
    let mut tab = String::from(
        "\"VM\",\"Powerstate\",\"Template\",\"NIC label\",\"Adapter\",\"Network\",\"Switch\",\
         \"Connected\",\"Starts Connected\",\"Mac Address\",\"Type\",\"IPv4 Address\",\
         \"IPv6 Address\",\"Datacenter\",\"Cluster\"\n",
    );
    for (machine, switch, address) in adapters {
        tab.push_str(&format!(
            "\"{machine}\",\"poweredOn\",\"False\",\"Network adapter 1\",\"VMXNET3\",\"pg\",\
             \"{switch}\",\"True\",\"True\",\"00:50:56:00:00:01\",\"Assigned\",\"{address}\",\
             \"\",\"dc\",\"cl\"\n"
        ));
    }
    tab
}

/// The source network export a caller stages: the archive the inventory report is, holding
/// that report's network tab beside another of its tabs.
fn export_archive(adapters: &[Adapter]) -> Vec<u8> {
    let mut archive = ::zip::ZipWriter::new(::std::io::Cursor::new(Vec::new()));
    for (entry, body) in [
        (
            "RVTools_tabvInfo.csv",
            "\"VM\",\"OS according to the VMware Tools\"\n\"api-1\",\"Ubuntu Linux\"\n".to_string(),
        ),
        ("RVTools_tabvNetwork.csv", network_tab(adapters)),
    ] {
        archive
            .start_file(entry, ::zip::write::SimpleFileOptions::default())
            .expect("the archive takes an entry");
        archive
            .write_all(body.as_bytes())
            .expect("the entry takes its bytes");
    }
    archive
        .finish()
        .expect("the archive is written")
        .into_inner()
}

/// A `CreateNetworkMigrationDefinition` body naming one source configuration, pointed at the
/// export object `key`, whose migration output goes to the bucket the harness holds.
fn definition_request(name: &str, key: &str) -> Value {
    json!({
        "name": name,
        "targetS3Configuration": {
            "s3Bucket": BUCKET,
            "s3BucketOwner": EMULATOR_ACCOUNT,
        },
        "targetNetwork": {
            "topology": "HUB_AND_SPOKE",
            "inboundCidr": INBOUND_CIDR,
        },
        "sourceConfigurations": [{
            // One of the `SourceEnvironment` values the model declares
            // (`smithy_query(query="shape",shape="SourceEnvironment")`), and the one whose
            // export is the vSphere inventory report.
            "sourceEnvironment": "VSPHERE",
            "sourceS3Configuration": {
                "s3Bucket": BUCKET,
                "s3BucketOwner": EMULATOR_ACCOUNT,
                "s3Key": key,
            },
        }],
    })
}

fn member<'a>(case: &str, value: &'a Value, name: &str) -> &'a str {
    value[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no {name} in {value:?}"))
}

/// The definition `request` creates, its staged execution and that execution's mapping run,
/// carried to the instant the clock owes the run's completion at: the definition's and the
/// execution's ids.
async fn mapped_run(emulator: &Imports, case: &str, request: &Value) -> (String, String) {
    let (status, created) = emulator.call(CREATE_DEFINITION, request).await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateNetworkMigrationDefinition expected 201, got {status} with \
         {created:?}"
    );
    let definition_id = member(case, &created, "networkMigrationDefinitionID").to_string();

    let (status, listed) = emulator
        .call(
            LIST_EXECUTIONS,
            &json!({"networkMigrationDefinitionID": definition_id}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationExecutions expected 200, got {status} with \
         {listed:?}"
    );
    let executions = listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {listed:?}"));
    let execution_id = member(case, &executions[0], "networkMigrationExecutionID").to_string();

    let (status, started) = emulator
        .call(
            START_MAPPING,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
            }),
        )
        .await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: StartNetworkMigrationMapping expected {START_MAPPING_SUCCESS}, got \
         {status} with {started:?}"
    );
    let job_id = member(case, &started, "jobID").to_string();

    // Carry the run's stored instants into the past, so what the clock owes at them is
    // already due and the run has translated what it translated.
    let store = emulator.store();
    let mut guard = store.lock();
    let instant = SystemTime::now() - Duration::from_secs(1);
    guard
        .network_migration_mapping_jobs
        .get_mut(&job_id)
        .unwrap_or_else(|| panic!("case {case:?}: the started mapping run is in the store"))
        .completes_at = instant;
    if let Some(execution) = guard.network_migration_executions.get_mut(&execution_id) {
        execution.work_due_at = Some(instant);
    }
    drop(guard);

    (definition_id, execution_id)
}

/// The segments `ListNetworkMigrationMapperSegments` reports for one execution.
async fn segments(
    emulator: &Imports,
    case: &str,
    definition_id: &str,
    execution_id: &str,
) -> Vec<Value> {
    let (status, body) = emulator
        .call(
            LIST_SEGMENTS,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationMapperSegments expected 200, got {status} with \
         {body:?}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
        .clone()
}

/// RULE: the constructs a mapping run translates are the switches the source network export
/// describes, and each segment carries that construct's name, the block it covers and the
/// artifact the run wrote into the definition's own output location.
#[tokio::test]
async fn a_mapped_segment_is_the_construct_the_source_export_describes() {
    /// One row: the case, the export staged for the definition's one source configuration,
    /// the key it is staged under, and the segment names the run must answer.
    type Row = (
        &'static str,
        Vec<u8>,
        &'static str,
        Vec<(&'static str, &'static str)>,
    );

    let rows: Vec<Row> = vec![
        (
            "one switch, two adapters whose addresses share a block",
            export_archive(&[
                ("api-1", "dvs-edge", "10.52.30.11"),
                ("api-2", "dvs-edge", "10.52.40.12"),
            ]),
            "inventory/vsphere-export.zip",
            vec![("/dvs-edge", "10.52.0.0/18")],
        ),
        (
            "one switch, one adapter",
            export_archive(&[("db-1", "vSwitch0", "10.10.5.7")]),
            "inventory/one-adapter.zip",
            vec![("/vSwitch0", "10.10.5.0/28")],
        ),
        (
            "two switches, in the order the export names them",
            export_archive(&[
                ("api-1", "dvs-edge", "10.52.30.11"),
                ("db-1", "vSwitch0", "192.168.5.7"),
                ("api-2", "dvs-edge", "10.52.40.12"),
            ]),
            "inventory/two-switches.zip",
            vec![
                ("/dvs-edge", "10.52.0.0/18"),
                ("/vSwitch0", "192.168.5.0/28"),
            ],
        ),
        (
            "the network tab staged on its own, outside an archive",
            network_tab(&[("api-1", "dvs-core", "172.16.8.3")])
                .into_bytes(),
            "inventory/RVTools_tabvNetwork.csv",
            vec![("/dvs-core", "172.16.8.0/28")],
        ),
        (
            // Nothing in it describes a switch, so the run has only what the DEFINITION
            // says about that source network: the export object's own name, and the block
            // the plan names for it.
            "an export that describes no construct",
            b"not an inventory report".to_vec(),
            "inventory/empty-export.bin",
            vec![("empty-export", INBOUND_CIDR)],
        ),
    ];

    for (case, export, key, expected) in rows {
        let emulator = Imports::new().await;
        emulator.stage_bytes(key, &export).await;
        let (definition_id, execution_id) =
            mapped_run(&emulator, case, &definition_request("source-export-plan", key)).await;

        let listed = segments(&emulator, case, &definition_id, &execution_id).await;
        let reported: Vec<(String, String)> = listed
            .iter()
            .map(|item| {
                (
                    member(case, item, "name").to_string(),
                    member(case, item, "description").to_string(),
                )
            })
            .collect();
        let owed: Vec<(String, String)> = expected
            .iter()
            .map(|(construct, cidr)| {
                (
                    format!("{construct}-{cidr}"),
                    format!("{GENERATED_USING}{construct}"),
                )
            })
            .collect();
        assert_eq!(
            reported, owed,
            "case {case:?}: every segment must report the construct the export describes and \
             the block it covers, got {listed:?}"
        );

        for item in &listed {
            // RULE 2: the artifact is in the S3 location the definition named for the
            // migration's output, and the object is read back out of Amazon S3 itself.
            let location = &item["outputS3Configuration"];
            assert_eq!(
                (
                    location["s3Bucket"].as_str(),
                    location["s3BucketOwner"].as_str()
                ),
                (Some(BUCKET), Some(EMULATOR_ACCOUNT)),
                "case {case:?}: the artifact location must be the definition's own output \
                 location, got {item:?}"
            );
            let artifact_key = member(case, location, "s3Key").to_string();
            let (status, served) = emulator.object(&artifact_key).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetObject s3://{BUCKET}/{artifact_key} expected 200, got \
                 {status} with {served:?}"
            );
            let artifact: Value = serde_json::from_str(&served).unwrap_or_else(|error| {
                panic!("case {case:?}: the artifact is no JSON document ({error}): {served:?}")
            });
            assert_eq!(
                (artifact["name"].as_str(), artifact["description"].as_str()),
                (item["name"].as_str(), item["description"].as_str()),
                "case {case:?}: the stored artifact must be the segment the listing reports, \
                 got {artifact:?}"
            );
        }

        // Reading changes nothing a later caller sees.
        let again = segments(&emulator, case, &definition_id, &execution_id).await;
        assert_eq!(
            again, listed,
            "case {case:?}: two reads of one run must answer the same segments"
        );
    }
}

/// RULE: the artifacts a definition's mapping runs wrote are that definition's product, so
/// removing the definition removes them from the object store too — the location a segment
/// reported resolves to an object exactly while the definition it belongs to is held, and the
/// bucket the caller configured is left as the caller's own to empty and remove.
#[tokio::test]
async fn deleting_the_definition_removes_the_artifacts_its_runs_wrote() {
    // The rows span what the rule generalises over: how many segments the run translated, and
    // so how many artifacts the removal has to take with it.
    for (case, adapters) in [
        (
            "one segment",
            vec![("api-1", "dvs-edge", "10.52.30.11")],
        ),
        (
            "two segments",
            vec![
                ("api-1", "dvs-edge", "10.52.30.11"),
                ("db-1", "vSwitch0", "192.168.5.7"),
            ],
        ),
    ] {
        let emulator = Imports::new().await;
        let key = "inventory/deleted-definition.zip";
        emulator.stage_bytes(key, &export_archive(&adapters)).await;
        let (definition_id, execution_id) =
            mapped_run(&emulator, case, &definition_request("deleted-plan", key)).await;

        let listed = segments(&emulator, case, &definition_id, &execution_id).await;
        let artifact_keys: Vec<String> = listed
            .iter()
            .map(|item| member(case, &item["outputS3Configuration"], "s3Key").to_string())
            .collect();
        assert_eq!(
            artifact_keys.len(),
            adapters.len(),
            "case {case:?}: the run must have written one artifact per segment, got {listed:?}"
        );
        for artifact_key in &artifact_keys {
            let (status, served) = emulator.object(artifact_key).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetObject s3://{BUCKET}/{artifact_key} expected 200 while the \
                 definition is held, got {status} with {served:?}"
            );
        }

        let (status, body) = emulator
            .call(
                DELETE_DEFINITION,
                &json!({"networkMigrationDefinitionID": definition_id}),
            )
            .await;
        assert_eq!(
            status, DELETE_DEFINITION_SUCCESS,
            "case {case:?}: DeleteNetworkMigrationDefinition expected \
             {DELETE_DEFINITION_SUCCESS}, got {status} with {body:?}"
        );

        for artifact_key in &artifact_keys {
            let (status, served) = emulator.object(artifact_key).await;
            assert_eq!(
                status, 404,
                "case {case:?}: GetObject s3://{BUCKET}/{artifact_key} must answer 404 once \
                 the definition is gone, got {status} with {served:?}"
            );
        }

        // What the caller staged is still the caller's, and with it removed the bucket it
        // configured can be removed too: nothing of this service's is left in it.
        let removed = emulator.remove_object(key).await;
        assert_eq!(
            removed, 204,
            "case {case:?}: DeleteObject of the caller's own export expected 204, got {removed}"
        );
        let removed = emulator.remove_bucket().await;
        assert_eq!(
            removed, 204,
            "case {case:?}: DeleteBucket of the bucket the definition named expected 204, got \
             {removed}"
        );
    }
}

/// RULE: a mapping run's progress reports the steps it DID — the segment steps only for a
/// run that had segments to work on — with `totalStepCount` the number of steps it reports
/// and the per-segment counters on the segment-counting step alone.
#[tokio::test]
async fn a_mapping_runs_progress_reports_the_steps_it_ran() {
    /// One row: the case, the export staged for the definition (none for a definition naming
    /// no source configuration at all), the key it is staged under, the steps the run must
    /// report and how many segments it translated.
    type ProgressRow = (
        &'static str,
        Option<Vec<u8>>,
        &'static str,
        &'static [&'static str],
        i64,
    );

    // The rows span what the rule generalises over: whether the run had anything to
    // translate, and how much.
    let rows: Vec<ProgressRow> = vec![
        (
            "a run of a definition naming no source configuration",
            None,
            "inventory/unused.zip",
            &STEPS_OF_A_RUN_THAT_TRANSLATED_NOTHING,
            0,
        ),
        (
            "a run that translated one segment",
            Some(export_archive(&[("api-1", "dvs-edge", "10.52.30.11")])),
            "inventory/progress-one.zip",
            &STEPS_OF_A_RUN_THAT_TRANSLATED_SEGMENTS,
            1,
        ),
        (
            "a run that translated two segments",
            Some(export_archive(&[
                ("api-1", "dvs-edge", "10.52.30.11"),
                ("db-1", "vSwitch0", "192.168.5.7"),
            ])),
            "inventory/progress-two.zip",
            &STEPS_OF_A_RUN_THAT_TRANSLATED_SEGMENTS,
            2,
        ),
    ];

    for (case, export, key, expected_steps, expected_segments) in rows {
        let emulator = Imports::new().await;
        let request = match &export {
            Some(export) => {
                emulator.stage_bytes(key, export).await;
                definition_request("progress-plan", key)
            }
            // A definition naming no source configuration at all: the modelled
            // `SourceConfigurationList` admits none (@length 0..3), so the run has nothing
            // to translate.
            None => {
                let mut request = definition_request("progress-plan", key);
                request["sourceConfigurations"] = json!([]);
                request
            }
        };
        let (definition_id, execution_id) = mapped_run(&emulator, case, &request).await;

        let (status, body) = emulator
            .call(
                LIST_MAPPINGS,
                &json!({
                    "networkMigrationDefinitionID": definition_id,
                    "networkMigrationExecutionID": execution_id,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListNetworkMigrationMappings expected 200, got {status} with \
             {body:?}"
        );
        let items = body["items"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"));
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: the execution ran exactly one mapping job, got {items:?}"
        );
        let progress = &items[0]["progress"];
        let steps = progress["steps"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no steps array in {progress:?}"));
        let names: Vec<&str> = steps
            .iter()
            .map(|step| step["name"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            names, expected_steps,
            "case {case:?}: the run must report the steps it ran, got {progress:?}"
        );
        assert_eq!(
            progress["totalStepCount"].as_i64(),
            Some(names.len() as i64),
            "case {case:?}: totalStepCount must be the number of steps reported, got \
             {progress:?}"
        );
        for step in steps {
            let counts = step["name"].as_str() == Some(SEGMENT_COUNTING_STEP);
            assert_eq!(
                step["totalSegmentCount"].as_i64(),
                counts.then_some(expected_segments),
                "case {case:?}: the segment counters belong to the segment-counting step \
                 alone, got {step:?}"
            );
            for counter in ["runningSegmentCount", "succeededSegmentCount", "failedSegmentCount"] {
                assert_eq!(
                    step[counter].is_null(),
                    !counts,
                    "case {case:?}: {counter} belongs to the segment-counting step alone, got \
                     {step:?}"
                );
            }
        }
    }
}
