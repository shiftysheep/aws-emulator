// SPDX-License-Identifier: CC0-1.0

//! WHERE an action's produced artifact is written in the pipeline's artifact store, as
//! every reader of that run reports it — over the wire the service speaks (`awsJson1_1`,
//! `POST /` with `X-Amz-Target: CodePipeline_20150709.ListActionExecutions`).
//!
//! The rule under test: an artifact an action produces is written in the pipeline's
//! `artifactStore` under the layout the CodePipeline artifact store uses —
//! `<pipeline name>/<output artifact name>/<unique id>`, the unique id being
//! [`UNIQUE_LENGTH`] characters of letters and digits — so the object one execution
//! produced never overwrites another's, and that key fits `S3Location$key`'s modelled
//! length whatever the two names are: `PipelineName` and `ArtifactName` are each modelled
//! up to 100 characters of their own, so a key carrying both whole would not fit the member
//! reporting it, and each name is then held to its share of the key while the unique id is
//! kept whole. The key one run published is a FACT about that run: every read reports the
//! same one, while another execution of the same pipeline and the same artifact name
//! publishes a different one.
//!
//! The rows differ along what the rule generalises over: the artifact name (a plain word,
//! one carrying the other characters an artifact name may hold, and one at `ArtifactName`'s
//! own modelled maximum of 100 characters, which the key cannot carry whole and stay inside
//! `S3Location$key`'s 100) and the pipeline the artifact belongs to; each row is read twice
//! and run twice, which is where the stability and the uniqueness halves of the rule are
//! asserted.
//!
//! The harness is `tests/all/execution_engine.rs`'s, because an artifact is only written
//! when the action's real work runs against the emulated Amazon S3 service, and every
//! assertion goes through the router.

use serde_json::{json, Value};

use crate::execution_engine::{
    action_detail, artifact_bucket, creation_run, declaration, deploy_stage, source_stage,
    wait_for_terminal, Emulator,
};

/// The bucket each row's source object lives in.
const SOURCE_BUCKET: &str = "artifact-key-source";

/// The key of that object.
const SOURCE_KEY: &str = "source.zip";

/// The bucket the deploy stage of each row delivers to.
const DELIVERY_BUCKET: &str = "artifact-key-delivery";

/// The name the harness's source stage gives its action.
const SOURCE_ACTION: &str = "Src";

/// `S3Location$key`'s modelled `@length(min: 1, max: 100)`
/// (`smithy_query query="shape" shape="S3Location"`), the bound the key an artifact detail
/// reports has to fit.
const KEY_LENGTH: (usize, usize) = (1, 100);

/// How many characters the unique part of an artifact-store key carries: the short,
/// fixed-width name the CodePipeline artifact store writes one produced artifact object
/// under, written out here rather than read off the implementation.
const UNIQUE_LENGTH: usize = 7;

/// The alphabet that part is drawn from, as [`UNIQUE_LENGTH`] records it.
fn in_unique_alphabet(character: char) -> bool {
    character.is_ascii_alphanumeric()
}

/// One row of the table below: a pipeline and the artifact its source action produces.
struct Row {
    case: &'static str,
    pipeline: &'static str,
    artifact: &'static str,
    /// Whether the two names together are longer than the key may carry, so that each is
    /// held to its share of [`KEY_LENGTH`] rather than reported whole.
    names_trimmed: bool,
}

/// The rows: two pipelines, so the pipeline part of the key is not one constant, and three
/// artifact names — a plain word, one carrying the hyphen and underscore an artifact name
/// may hold beside letters and digits, and one at `ArtifactName`'s modelled maximum of 100
/// characters, which no key can carry whole beside a pipeline name and a unique id.
const ROWS: &[Row] = &[
    Row {
        case: "a one-word artifact name",
        pipeline: "artifact-keys-plain",
        artifact: "Bundle",
        names_trimmed: false,
    },
    Row {
        case: "an artifact name carrying a hyphen and an underscore",
        pipeline: "artifact-keys-punctuated",
        artifact: "Site_Content-2",
        names_trimmed: false,
    },
    Row {
        case: "an artifact name at ArtifactName's modelled maximum of 100 characters",
        pipeline: "artifact-keys-bounded",
        artifact: "Bundle_Of_An_Artifact_Name_At_The_Modelled_Maximum_Of_Hundred_Characters_Which_An_Artifact_Name_Hold",
        names_trimmed: true,
    },
];

/// The pipeline of one row, with its artifact store in place — answering the id of the
/// execution its creation started.
async fn create(emulator: &Emulator, row: &Row) -> String {
    emulator.bucket(&artifact_bucket(row.pipeline)).await;
    emulator
        .ok(
            "CreatePipeline",
            &declaration(
                row.pipeline,
                json!([
                    source_stage(SOURCE_BUCKET, SOURCE_KEY, row.artifact),
                    deploy_stage(
                        "Deploy",
                        row.artifact,
                        DELIVERY_BUCKET,
                        &format!("{}.zip", row.pipeline),
                        false,
                    ),
                ]),
                None,
            ),
        )
        .await;
    creation_run(emulator, row.pipeline).await
}

/// The `s3location` the source action of `execution` published for its output artifact.
async fn produced_location(emulator: &Emulator, row: &Row, execution: &str) -> Value {
    let detail = action_detail(emulator, row.pipeline, execution, SOURCE_ACTION).await;
    detail["output"]["outputArtifacts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|artifact| artifact["name"] == json!(row.artifact))
        .map(|artifact| artifact["s3location"].clone())
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the run of {SOURCE_ACTION} publishes the artifact it produced, \
                 got {detail}",
                row.case
            )
        })
}

/// Everything the rule says about ONE published key, answered for `location`.
fn assert_key_form(row: &Row, location: &Value) -> String {
    assert_eq!(
        location["bucket"],
        json!(artifact_bucket(row.pipeline)),
        "case {:?}: the artifact is written in the pipeline's artifact store, got \
         {location}",
        row.case
    );
    let key = location["key"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the location names a key, got {location}",
                row.case
            )
        })
        .to_string();
    assert!(
        (KEY_LENGTH.0..=KEY_LENGTH.1).contains(&key.len()),
        "case {:?}: the key fits the modelled length {KEY_LENGTH:?}, got {key:?} of {} \
         characters",
        row.case,
        key.len()
    );
    let (reported_pipeline, rest) = key.split_once('/').unwrap_or_else(|| {
        panic!(
            "case {:?}: the key names the pipeline's own folder, got {key:?}",
            row.case
        )
    });
    let (reported_artifact, unique) = rest.split_once('/').unwrap_or_else(|| {
        panic!(
            "case {:?}: the key names the artifact's own folder, got {key:?}",
            row.case
        )
    });
    match row.names_trimmed {
        // Both names fit beside the unique id, so the key carries each of them WHOLE.
        false => assert_eq!(
            (reported_pipeline, reported_artifact),
            (row.pipeline, row.artifact),
            "case {:?}: expected a key under {:?}, got {key:?}",
            row.case,
            format!("{}/{}/", row.pipeline, row.artifact)
        ),
        // They do not, so each name is held to what the key may carry of it — still the
        // pipeline's folder and still the artifact's, and still nothing else.
        true => {
            assert_eq!(
                key.chars().count(),
                KEY_LENGTH.1,
                "case {:?}: a key the names overflow uses every character it may, got \
                 {key:?}",
                row.case
            );
            assert!(
                !reported_pipeline.is_empty() && row.pipeline.starts_with(reported_pipeline),
                "case {:?}: the first part is the pipeline's name, got {key:?}",
                row.case
            );
            assert!(
                !reported_artifact.is_empty() && row.artifact.starts_with(reported_artifact),
                "case {:?}: the second part is the artifact's name, got {key:?}",
                row.case
            );
        }
    }
    assert_eq!(
        unique.chars().count(),
        UNIQUE_LENGTH,
        "case {:?}: the unique part of the key is {UNIQUE_LENGTH} characters, got \
         {unique:?} in {key:?}",
        row.case
    );
    assert!(
        unique.chars().all(in_unique_alphabet),
        "case {:?}: the unique part is letters and digits, got {unique:?} in {key:?}",
        row.case
    );
    key
}

/// RULE: every produced artifact is published under the artifact store's own layout, the
/// same key on every read, and no two runs of one artifact share a key.
#[tokio::test]
async fn a_produced_artifact_is_published_under_the_artifact_stores_layout() {
    let emulator = Emulator::new();
    emulator.bucket(SOURCE_BUCKET).await;
    emulator.bucket(DELIVERY_BUCKET).await;
    emulator
        .put_object(SOURCE_BUCKET, SOURCE_KEY, b"the artifact bytes")
        .await;

    let mut published: Vec<String> = Vec::new();
    for row in ROWS {
        let created = create(&emulator, row).await;
        wait_for_terminal(&emulator, row.pipeline, &created).await;
        let key = assert_key_form(row, &produced_location(&emulator, row, &created).await);

        // The key one run published is a fact about that run, so a second read of the same
        // run reports the same key rather than minting another one.
        let again = assert_key_form(row, &produced_location(&emulator, row, &created).await);
        assert_eq!(
            again, key,
            "case {:?}: every read of one run reports the key it published",
            row.case
        );

        // ... and the NEXT execution of the same pipeline writes the same artifact name
        // somewhere else, which is what the unique part is for.
        let started = emulator
            .ok("StartPipelineExecution", &json!({"name": row.pipeline}))
            .await;
        let second = started["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {:?}: the start reports an id, got {started}", row.case)
            })
            .to_string();
        wait_for_terminal(&emulator, row.pipeline, &second).await;
        let later = assert_key_form(row, &produced_location(&emulator, row, &second).await);
        assert_ne!(
            later, key,
            "case {:?}: a later execution's artifact is written at a key of its own",
            row.case
        );
        published.extend([key, later]);
    }

    let mut distinct = published.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        published.len(),
        "no two produced artifacts share a key, got {published:?}"
    );
}
