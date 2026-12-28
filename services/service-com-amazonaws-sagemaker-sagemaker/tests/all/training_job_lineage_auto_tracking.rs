// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the lineage SageMaker AUTO-TRACKS when it runs a TRAINING JOB,
//! driven over the real wire path (SageMaker, Amazon S3 and IAM mounted on ONE shared engine,
//! the way the router mounts every service), so what is asserted is what a client sees.
//!
//! THE RULE UNDER TEST: running a job records that run's lineage by itself — without any
//! `CreateArtifact` or `AddAssociation` call of the caller's — so, for every training job:
//!
//! * `ListArtifacts` reports one artifact per DISTINCT thing the run was GIVEN — each Amazon S3
//!   location its channels read, of the data-set type, and the container image it runs, of the
//!   image type — and one for what it WRITES, the model artifact, of the model type, each
//!   artifact carrying that thing's URI as its `Source`;
//! * `ListAssociations(DestinationArn=<the run's trial component>)` reports exactly the edges
//!   from the things the run was given to the run, each `ContributedTo`; and
//! * `ListAssociations(SourceArn=<the run's trial component>)` reports exactly the one edge from
//!   the run to the model it produced, `Produced`.
//!
//! The rows span what the rule generalises over: how many distinct locations a run reads (one
//! channel, two channels, two channels reading ONE location — which is one artifact, not two —
//! and a job that declares no channel at all), which is what decides how many edges the run has.
//!
//! Nothing here sleeps for a transition outside a poll loop and nothing asserts on elapsed wall
//! clock: the graph exists from the call that accepted the job, so every assertion is made on a
//! read taken straight after it.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::training_job_execution::{
    channel, csv_records, job_trial_component_arn, read_and_write, str_field, training_body,
    Emulator, BUCKET,
};

/// The suffix SageMaker gives the trial component of a TRAINING job, spelled out here rather
/// than imported so a wrong constant in the implementation fails the suite.
const COMPONENT_SUFFIX: &str = "-aws-training-job";

/// The `ArtifactType` of an auto-tracked input data set, of a container image and of a model, as
/// the lineage records them (`state::DATA_SET_ARTIFACT_TYPE`, `state::IMAGE_ARTIFACT_TYPE`,
/// `state::MODEL_ARTIFACT_TYPE`).
const DATA_SET_TYPE: &str = "DataSet";
/// See [`DATA_SET_TYPE`].
const IMAGE_TYPE: &str = "Image";
/// See [`DATA_SET_TYPE`].
const MODEL_TYPE: &str = "Model";

/// The two members of the modelled `AssociationEdgeType` this graph uses
/// (`smithy_query(query="shape",shape="AssociationEdgeType")`).
const CONTRIBUTED_TO: &str = "ContributedTo";
/// See [`CONTRIBUTED_TO`].
const PRODUCED: &str = "Produced";

/// A page wide enough to hold every entity a row creates, so no assertion depends on a
/// listing's documented default page size.
const WHOLE_PAGE: i64 = 100;

/// How many records and features each staged channel object carries; nothing asserts on them.
const RECORDS: usize = 6;
/// See [`RECORDS`].
const FEATURES: usize = 2;

/// One run the rule is asserted over: the job's name and the channels it declares, each as
/// `(channel name, the key under the suite's bucket its data is staged at)`. Two channels naming
/// ONE key is two channels reading one location.
struct Row {
    case: &'static str,
    job: &'static str,
    channels: &'static [(&'static str, &'static str)],
}

/// The table: one row per shape of what a run reads.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one channel",
            job: "lineagetrainone",
            channels: &[("train", "one/train")],
        },
        Row {
            case: "two channels reading two locations",
            job: "lineagetraintwo",
            channels: &[("train", "two/train"), ("validation", "two/validation")],
        },
        Row {
            case: "two channels reading ONE location",
            job: "lineagetrainshared",
            channels: &[("train", "shared/data"), ("validation", "shared/data")],
        },
        Row {
            case: "no channel at all",
            job: "lineagetrainnone",
            channels: &[],
        },
    ]
}

/// The Amazon S3 location a staged channel key is addressed by.
fn channel_uri(key: &str) -> String {
    format!("s3://{BUCKET}/{key}")
}

/// Every summary one listing reports for `body`, read off a page wide enough to hold the lot.
async fn listed(
    emulator: &Emulator,
    case: &str,
    target: &str,
    member: &str,
    body: &Value,
) -> Vec<Value> {
    let mut request = body.clone();
    request["MaxResults"] = json!(WHOLE_PAGE);
    let answered = emulator.sagemaker_ok(target, &request).await;
    answered
        .get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: {target} must report {member}, got {answered}"))
        .clone()
}

/// The `Source.SourceUri` a summary reports.
fn source_uri(summary: &Value) -> String {
    summary
        .get("Source")
        .map(|source| str_field(source, "SourceUri"))
        .unwrap_or_default()
}

/// The one artifact the account holds for `uri`, as `ListArtifacts` narrowed to that source
/// reports it. Fails the case when the listing reports anything other than exactly one.
async fn artifact_for(emulator: &Emulator, case: &str, uri: &str) -> Value {
    let reported = listed(
        emulator,
        case,
        "ListArtifacts",
        "ArtifactSummaries",
        &json!({ "SourceUri": uri }),
    )
    .await;
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: exactly one artifact must stand for {uri:?}, got {reported:?}"
    );
    reported[0].clone()
}

/// Whether `arn` is an `artifact/<id>` ARN whose id is the opaque 32-digit lowercase hex form
/// such an ARN carries (`ArtifactArn`'s modelled pattern is
/// `^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:artifact/`).
fn is_artifact_arn(arn: &str) -> bool {
    arn.rsplit_once(":artifact/").is_some_and(|(_, id)| {
        id.len() == 32
            && id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

/// Stage `row`'s channel objects in Amazon S3 and answer the `InputDataConfig` naming them.
async fn given_channels(emulator: &Emulator, row: &Row) -> Vec<Value> {
    let mut channels = Vec::new();
    for (name, key) in row.channels {
        emulator
            .given_object(BUCKET, key, &csv_records(RECORDS, FEATURES))
            .await;
        channels.push(channel(name, &channel_uri(key), "S3Prefix"));
    }
    channels
}

/// RULE: a training job auto-tracks one artifact per distinct thing its run was given and one
/// for the model it writes, joined to the run's own trial component — the given things to it,
/// the model from it — and a reader of that graph does not change it.
#[tokio::test(flavor = "multi_thread")]
async fn a_training_job_auto_tracks_its_inputs_image_and_model() {
    for row in rows() {
        let case = row.case;
        let emulator = Emulator::new();
        emulator.given_bucket(BUCKET).await;
        let role = emulator
            .given_role("sagemaker-training-lineage", Some(&read_and_write()))
            .await;

        // Nothing is tracked before the job: the graph these assertions describe is the run's
        // own doing.
        let before = listed(
            &emulator,
            case,
            "ListArtifacts",
            "ArtifactSummaries",
            &json!({}),
        )
        .await;
        assert!(
            before.is_empty(),
            "case {case:?}: ListArtifacts must report nothing before any job, got {before:?}"
        );

        let channels = given_channels(&emulator, &row).await;
        let output = format!("s3://{BUCKET}/{}/out/", row.job);
        let mut body = training_body(row.job, &role, Value::Array(channels), &output);
        // `CreateTrainingJobRequest$InputDataConfig` is a list with a minimum length, so a job
        // that reads nothing omits the member rather than sending an empty one.
        if row.channels.is_empty() {
            body.as_object_mut()
                .expect("the request body is an object")
                .remove("InputDataConfig");
        }
        let created = emulator.sagemaker_ok("CreateTrainingJob", &body).await;
        let job_arn = str_field(&created, "TrainingJobArn");
        assert!(
            !job_arn.is_empty(),
            "case {case:?}: the create must answer the job's ARN, got {created}"
        );
        let described = emulator
            .sagemaker_ok(
                "DescribeTrainingJob",
                &json!({ "TrainingJobName": row.job }),
            )
            .await;
        let image = described
            .pointer("/AlgorithmSpecification/TrainingImage")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let model_artifact = described
            .pointer("/ModelArtifacts/S3ModelArtifacts")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            !image.is_empty() && !model_artifact.is_empty(),
            "case {case:?}: the job must report the image it runs and the model it writes, got \
             {described}"
        );

        // The things the run was GIVEN: each distinct channel location, of the data-set type,
        // and the image, of the image type.
        let locations: BTreeSet<String> = row
            .channels
            .iter()
            .map(|(_, key)| channel_uri(key))
            .collect();
        let mut contributors: BTreeSet<String> = BTreeSet::new();
        for (uri, artifact_type) in locations
            .iter()
            .map(|uri| (uri.clone(), DATA_SET_TYPE))
            .chain(std::iter::once((image.clone(), IMAGE_TYPE)))
        {
            let artifact = artifact_for(&emulator, case, &uri).await;
            let arn = str_field(&artifact, "ArtifactArn");
            assert_eq!(
                (
                    str_field(&artifact, "ArtifactType"),
                    source_uri(&artifact),
                    is_artifact_arn(&arn)
                ),
                (artifact_type.to_string(), uri.clone(), true),
                "case {case:?}: the artifact for {uri:?} must carry its kind, its URI and an \
                 opaque artifact ARN, got {artifact}"
            );
            // It reads back through its own describe exactly as the listing reports it.
            let read = emulator
                .sagemaker_ok("DescribeArtifact", &json!({ "ArtifactArn": arn.clone() }))
                .await;
            assert_eq!(
                (str_field(&read, "ArtifactType"), source_uri(&read)),
                (artifact_type.to_string(), uri.clone()),
                "case {case:?}: the artifact must read back as the listing reports it, got {read}"
            );
            contributors.insert(arn);
        }
        let model = artifact_for(&emulator, case, &model_artifact).await;
        assert_eq!(
            str_field(&model, "ArtifactType"),
            MODEL_TYPE,
            "case {case:?}: the model the run writes must stand as a model artifact, got {model}"
        );

        // The edges: everything the run was given contributed TO the run's component, and the
        // component produced the model.
        let component = job_trial_component_arn(&job_arn, row.job, COMPONENT_SUFFIX);
        let into_component = listed(
            &emulator,
            case,
            "ListAssociations",
            "AssociationSummaries",
            &json!({ "DestinationArn": component.clone() }),
        )
        .await;
        let reported: BTreeSet<(String, String)> = into_component
            .iter()
            .map(|summary| {
                (
                    str_field(summary, "SourceArn"),
                    str_field(summary, "AssociationType"),
                )
            })
            .collect();
        let expected: BTreeSet<(String, String)> = contributors
            .iter()
            .map(|arn| (arn.clone(), CONTRIBUTED_TO.to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: every thing the run was given must be joined to it as having \
             contributed, got {into_component:?}"
        );

        let out_of_component = listed(
            &emulator,
            case,
            "ListAssociations",
            "AssociationSummaries",
            &json!({ "SourceArn": component.clone() }),
        )
        .await;
        assert_eq!(
            out_of_component
                .iter()
                .map(|summary| (
                    str_field(summary, "DestinationArn"),
                    str_field(summary, "AssociationType")
                ))
                .collect::<Vec<_>>(),
            vec![(
                str_field(&model, "ArtifactArn"),
                PRODUCED.to_string()
            )],
            "case {case:?}: the run must be joined to the model it produced and to nothing \
             else, got {out_of_component:?}"
        );

        // A listing is a READ: looking again reports the same graph rather than growing it.
        let again = listed(
            &emulator,
            case,
            "ListAssociations",
            "AssociationSummaries",
            &json!({ "DestinationArn": component }),
        )
        .await;
        assert_eq!(
            again, into_component,
            "case {case:?}: reading the graph must not change it"
        );
    }
}
