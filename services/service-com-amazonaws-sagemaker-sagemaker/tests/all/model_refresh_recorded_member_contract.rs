// SPDX-License-Identifier: CC0-1.0

//! The contract an UPSTREAM MODEL REFRESH has to keep for this service's hand-authored read
//! members (`src/ops/types/recorded_read_members.rs`).
//!
//! That module exists because `#[smithy_macros::smithy(shape = ...)]` admits exactly the
//! member list the on-disk model declares, so a member the service really reports but the
//! model omits cannot be declared through the derive: each structure there WRAPS a derived
//! one, delegates the modelled members to it, and writes the extra ones from its own member
//! schemas. Two things therefore have to hold against whatever model is on disk, and neither
//! is a compile error when it stops holding:
//!
//! 1. a member the module APPENDS must not be one the model declares for that structure —
//!    once the model declares it, the derive writes it too and the member lands on the wire
//!    twice, so the wrapper has to be dropped instead;
//! 2. a member the module writes ITSELF rather than delegating (the ones it moves out of the
//!    derived structure, and every member of the one structure it serialises by hand) must
//!    still be a member the model declares — and where the module enumerates a structure's
//!    whole member list, that list must be the model's, or a member the refresh ADDED is
//!    silently dropped from the wire.
//!
//! Both rules are read off the on-disk model itself (`smithy-model/`), the same file
//! `src/ops/types/shared_types.rs` is rendered from, so this suite follows a refresh rather
//! than restating one model's contents. The third test then drives the reads end to end over
//! the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`) through the same
//! `MultiServiceRouter` the production router uses, on the harness
//! `tests/all/inference_deployment_lifecycle.rs` owns, and checks that what a client gets
//! back carries no member beyond the model's and the module's own.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::hyperparameter_tuning_job::valid_body;
use crate::inference_deployment_lifecycle::{str_field, Emulator};
// The ONE reader of the shipped model this crate has: the suite that pins the model's
// authentication owns it, so neither suite carries a second copy of the file or of the parse.
use crate::model_auth_schemes::model;
use crate::recorded_read_members::{domain_body, feature_group_body};
use crate::training_job_admission::{image_specification, training_body};

/// The output location the training job below is created with.
const OUTPUT: &str = "s3://demo/refresh/";

/// This service's own namespace in the on-disk model.
const NAMESPACE: &str = "com.amazonaws.sagemaker";

/// One structure `src/ops/types/recorded_read_members.rs` serves a read with.
struct Wrapped {
    /// The structure's name in this service's namespace.
    structure: &'static str,
    /// Whether the on-disk model declares a shape under that name at all. `false` for a
    /// structure the recorded service answers with that the model carries nowhere, so every
    /// one of its members is the module's own.
    modelled: bool,
    /// The member names the module writes that the on-disk model does not declare.
    recorded: &'static [&'static str],
}

/// Every structure that module serves, with the members it writes beyond the modelled ones —
/// its whole `pub struct` set, read off `src/ops/types/recorded_read_members.rs`.
fn wrapped_structures() -> Vec<Wrapped> {
    vec![
        Wrapped {
            structure: "DescribeDomainResponse",
            modelled: true,
            recorded: &["AppNetworkAccess"],
        },
        Wrapped {
            structure: "DescribeFeatureGroupResponse",
            modelled: true,
            recorded: &[
                "OnlineStoreReadWriteType",
                "OnlineStoreReplicas",
                "OnlineStoreTotalItemCount",
            ],
        },
        Wrapped {
            structure: "DescribeImageVersionResponse",
            modelled: true,
            recorded: &["OverrideAliasImageVersion", "SociImage"],
        },
        Wrapped {
            structure: "DescribeMlflowAppResponse",
            modelled: true,
            recorded: &["Url"],
        },
        Wrapped {
            structure: "DescribeTrainingJobResponse",
            modelled: true,
            recorded: &["DisableEFA", "TrainingJobOutput", "ImageMetadata"],
        },
        Wrapped {
            structure: "DescribeHyperParameterTuningJobResponse",
            modelled: true,
            recorded: &["TuningJobCompletionReason"],
        },
        Wrapped {
            structure: "HyperParameterTrainingJobDefinition",
            modelled: true,
            recorded: &[],
        },
        Wrapped {
            structure: "HyperParameterTuningJobConsumedResources",
            modelled: true,
            recorded: &["BillableTimeInSeconds"],
        },
        Wrapped {
            structure: "Channel",
            modelled: true,
            recorded: &["EnableFFM"],
        },
        Wrapped {
            structure: "OutputDataConfig",
            modelled: true,
            recorded: &["DisableModelUpload", "RemoveJobNameFromS3OutputPath"],
        },
        Wrapped {
            structure: "ResourceConfig",
            modelled: true,
            recorded: &["UseReservedCapacity"],
        },
        Wrapped {
            structure: "TrainingJobOutput",
            modelled: false,
            recorded: &["S3TrainingJobOutput"],
        },
        Wrapped {
            structure: "ImageMetadata",
            modelled: false,
            recorded: &["SpecifiedImage", "ImageType"],
        },
    ]
}

/// The members `RecordedHyperParameterTrainingJobDefinition` serialises BY HAND, in the order
/// its `M_*` member schemas give them: it cannot delegate to the derive, because a required
/// member would then be written twice. The whole list is therefore its own, and a member the
/// model declares and this list omits never reaches the wire.
const DEFINITION_MEMBERS_WRITTEN_BY_HAND: &[&str] = &[
    "DefinitionName",
    "TuningObjective",
    "HyperParameterRanges",
    "StaticHyperParameters",
    "AlgorithmSpecification",
    "RoleArn",
    "InputDataConfig",
    "VpcConfig",
    "OutputDataConfig",
    "ResourceConfig",
    "HyperParameterTuningResourceConfig",
    "StoppingCondition",
    "EnableNetworkIsolation",
    "EnableInterContainerTrafficEncryption",
    "EnableManagedSpotTraining",
    "CheckpointConfig",
    "RetryStrategy",
    "Environment",
];

/// The shape the on-disk model declares under `structure` in this service's namespace, if any.
fn declared_shape<'a>(model: &'a Value, structure: &str) -> Option<&'a Value> {
    model
        .get("shapes")
        .and_then(|shapes| shapes.get(format!("{NAMESPACE}#{structure}")))
}

/// The member names the on-disk model declares for `structure`.
fn modelled_members(model: &Value, structure: &str) -> BTreeSet<String> {
    let shape = declared_shape(model, structure).unwrap_or_else(|| {
        panic!("case {structure}: the on-disk model declares a shape under this name")
    });
    shape
        .get("members")
        .and_then(Value::as_object)
        .map(|members| members.keys().cloned().collect())
        .unwrap_or_default()
}

/// Every member name the structure may serve: the ones the model declares for it, plus the
/// ones the hand-authored module appends.
fn admissible_members(model: &Value, wrapped: &Wrapped) -> BTreeSet<String> {
    let mut admissible = if wrapped.modelled {
        modelled_members(model, wrapped.structure)
    } else {
        BTreeSet::new()
    };
    admissible.extend(wrapped.recorded.iter().map(|member| (*member).to_string()));
    admissible
}

/// The member keys `value` carries on the wire.
fn served_members(value: &Value, case: &str) -> BTreeSet<String> {
    value
        .as_object()
        .unwrap_or_else(|| panic!("case {case}: expected a JSON object, got {value}"))
        .keys()
        .cloned()
        .collect()
}

/// RULE: a member the hand-authored module appends is one the on-disk model does NOT declare
/// for that structure — once the model declares it, the derive writes it and the appended copy
/// would land on the wire beside it, so the wrapper has to go. The rows span every structure
/// the module serves and every member each of them appends.
#[test]
fn no_appended_member_is_one_the_model_declares() {
    let model = model();

    for wrapped in wrapped_structures() {
        let structure = wrapped.structure;
        if !wrapped.modelled {
            // A structure the model carries nowhere: every member of it is the module's own,
            // and the module may not shadow a shape the model later declares under that name.
            assert!(
                declared_shape(&model, structure).is_none(),
                "case {structure}: the on-disk model now declares this shape, so the \
                 hand-authored structure shadows it and must be dropped, got {:?}",
                declared_shape(&model, structure)
            );
            continue;
        }

        let declared = modelled_members(&model, structure);
        for member in wrapped.recorded {
            assert!(
                !declared.contains(*member),
                "case {structure}${member}: the on-disk model now declares this member, so \
                 the derive writes it and the appended copy would be a second one on the \
                 wire; add the field to the derived structure and drop the wrapper. The \
                 model declares {declared:?}"
            );
        }
    }
}

/// RULE: a member the hand-authored module writes ITSELF rather than delegating to the derive
/// is still a member the on-disk model declares; and where it enumerates a structure's WHOLE
/// member list, that list is the model's, so a member a refresh added cannot be dropped from
/// the wire.
#[test]
fn every_member_written_by_hand_is_one_the_model_declares() {
    let model = model();

    // One row per structure whose wrapper takes modelled members OUT of the derived structure
    // and writes them itself, with the members it moves.
    let moved: Vec<(&str, &[&str])> = vec![
        (
            "DescribeTrainingJobResponse",
            &["InputDataConfig", "OutputDataConfig", "ResourceConfig"],
        ),
        (
            "DescribeHyperParameterTuningJobResponse",
            &[
                "TrainingJobDefinition",
                "TrainingJobDefinitions",
                "ConsumedResources",
            ],
        ),
        (
            "HyperParameterTrainingJobDefinition",
            DEFINITION_MEMBERS_WRITTEN_BY_HAND,
        ),
    ];

    for (structure, written) in moved {
        let declared = modelled_members(&model, structure);
        for member in written {
            assert!(
                declared.contains(*member),
                "case {structure}${member}: the wrapper writes this member itself, but the \
                 on-disk model no longer declares it, so it reaches the wire as a member of \
                 nothing. The model declares {declared:?}"
            );
        }
    }

    // The one wrapper that serialises a structure's every member by hand: its list has to be
    // the model's exactly, in both directions.
    let declared = modelled_members(&model, "HyperParameterTrainingJobDefinition");
    let written: BTreeSet<String> = DEFINITION_MEMBERS_WRITTEN_BY_HAND
        .iter()
        .map(|member| (*member).to_string())
        .collect();
    assert_eq!(
        declared, written,
        "case HyperParameterTrainingJobDefinition: the wrapper writes every member of this \
         structure itself, so its member list must be the model's; the model declares \
         {declared:?} and the wrapper writes {written:?}"
    );
}

/// RULE: a read the hand-authored module serves carries no member beyond the ones the on-disk
/// model declares for the structure and the ones the module appends to it — so a client reads
/// the same member set from the emulator that the model and the recorded service describe.
///
/// The rows are the wrapped structures the four reads below reach, each at the nesting it
/// lands on — including the three that are reached twice, once directly under a training job
/// and once nested inside a tuning job's definition, because the module serves them through a
/// different wrapper on each path. The structures no row reaches
/// (`DescribeImageVersionResponse`, `DescribeMlflowAppResponse`,
/// `HyperParameterTuningJobConsumedResources`) are covered against the model by the two tests
/// above, which take every structure the module serves.
#[tokio::test]
async fn a_wrapped_read_serves_no_member_beyond_the_model_and_its_appended_ones() {
    let emulator = Emulator::new();
    let model = model();

    let created = emulator
        .ok("CreateDomain", &domain_body("model-refresh", json!({})))
        .await;
    let domain_id = str_field(&created, "DomainId");
    let described_domain = emulator
        .ok("DescribeDomain", &json!({ "DomainId": domain_id }))
        .await;

    emulator
        .ok(
            "CreateFeatureGroup",
            &feature_group_body("model-refresh", json!({})),
        )
        .await;
    let described_group = emulator
        .ok(
            "DescribeFeatureGroup",
            &json!({ "FeatureGroupName": "model-refresh" }),
        )
        .await;

    let job = "model-refresh";
    emulator
        .ok(
            "CreateTrainingJob",
            &training_body(job, image_specification(), OUTPUT),
        )
        .await;
    let described_job = emulator
        .ok("DescribeTrainingJob", &json!({ "TrainingJobName": job }))
        .await;

    let tuning = "model-refresh-tuning";
    emulator
        .ok("CreateHyperParameterTuningJob", &valid_body(tuning))
        .await;
    let described_tuning = emulator
        .ok(
            "DescribeHyperParameterTuningJob",
            &json!({ "HyperParameterTuningJobName": tuning }),
        )
        .await;

    // One row per wrapped structure a read reaches: the structure, the read that answers with
    // it, and the JSON pointer it lands on ("" for the response itself).
    let rows: Vec<(&str, &Value, &str)> = vec![
        ("DescribeDomainResponse", &described_domain, ""),
        ("DescribeFeatureGroupResponse", &described_group, ""),
        ("DescribeTrainingJobResponse", &described_job, ""),
        ("OutputDataConfig", &described_job, "/OutputDataConfig"),
        ("ResourceConfig", &described_job, "/ResourceConfig"),
        ("Channel", &described_job, "/InputDataConfig/0"),
        ("TrainingJobOutput", &described_job, "/TrainingJobOutput"),
        ("ImageMetadata", &described_job, "/ImageMetadata"),
        (
            "DescribeHyperParameterTuningJobResponse",
            &described_tuning,
            "",
        ),
        (
            "HyperParameterTrainingJobDefinition",
            &described_tuning,
            "/TrainingJobDefinition",
        ),
        (
            "OutputDataConfig",
            &described_tuning,
            "/TrainingJobDefinition/OutputDataConfig",
        ),
        (
            "ResourceConfig",
            &described_tuning,
            "/TrainingJobDefinition/ResourceConfig",
        ),
        (
            "Channel",
            &described_tuning,
            "/TrainingJobDefinition/InputDataConfig/0",
        ),
    ];

    let structures = wrapped_structures();
    for (structure, described, pointer) in rows {
        let case = format!("{structure} at {pointer:?}");
        let wrapped = structures
            .iter()
            .find(|candidate| candidate.structure == structure)
            .unwrap_or_else(|| panic!("case {case}: the structure is one the module serves"));
        let admissible = admissible_members(&model, wrapped);

        let served = if pointer.is_empty() {
            described
        } else {
            described.pointer(pointer).unwrap_or_else(|| {
                panic!("case {case}: the read must answer with this structure, got {described}")
            })
        };

        for member in served_members(served, &case) {
            assert!(
                admissible.contains(&member),
                "case {case}: served member {member} is neither one the on-disk model declares \
                 nor one the hand-authored module appends; the admissible set is \
                 {admissible:?}, and the answer is {served}"
            );
        }
    }
}
