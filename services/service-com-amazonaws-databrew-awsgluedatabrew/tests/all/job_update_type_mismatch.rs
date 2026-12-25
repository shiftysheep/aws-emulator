// SPDX-License-Identifier: CC0-1.0

//! Which refusal a TYPE-SPECIFIC job update answers for a name it cannot apply its
//! definition to.
//!
//! THE RULE: a DataBrew job is held under its `Name` alone, whichever type it is — one name
//! space both creates mint into — so an update bound to one job type
//! (`smithy_query(query="operation", operation="UpdateProfileJob,UpdateRecipeJob")`: `PUT
//! /profileJobs/{Name}` and `PUT /recipeJobs/{Name}`, each modelling
//! `ResourceNotFoundException` 404 and `ValidationException` 400) resolves the name WITHOUT
//! regard to type and then judges the type: a job of the other type is refused as the bad
//! input it is, with a `ValidationException` naming the kind of job the update belongs to
//! and the kind the account holds, while the `ResourceNotFoundException` stays reserved for
//! a name under which the account holds no job at all ("one or more resources can't be
//! found"). Either refusal writes nothing.
//!
//! The rows differ along what the rule generalises over: which of the two updates is called,
//! which of the two types the name resolves to, and whether the name resolves at all — so
//! each update is seen refusing a mismatch, refusing an absent name, and applying its own
//! kind.

use serde_json::{json, Value};

use crate::databrew_harness::{label, Emulator, ROLE_ARN};

/// The bucket every location below points into.
const BUCKET: &str = "brew-mismatch";

/// The dataset both jobs act upon.
const DATASET: &str = "mismatch-ds";

/// The role the updates name, a different one from the created jobs', so a 200 row proves
/// the update was applied and a refused row proves it was not.
const UPDATED_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/brew-updated";

/// The two type-specific job updates, as the model binds them: the operation's URI prefix,
/// the `JobType` its definition belongs to, and the definition members it carries.
#[derive(Clone, Copy, Debug)]
enum JobUpdate {
    Profile,
    Recipe,
}

impl JobUpdate {
    /// The collection the operation is bound under (`PUT /profileJobs/{Name}`,
    /// `PUT /recipeJobs/{Name}`).
    fn collection(self) -> &'static str {
        match self {
            Self::Profile => "profileJobs",
            Self::Recipe => "recipeJobs",
        }
    }

    /// A whole definition of this update's own kind, pointing at `key`.
    fn body(self, key: &str) -> Value {
        match self {
            Self::Profile => json!({
                "RoleArn": UPDATED_ROLE_ARN,
                "Timeout": 90,
                "MaxRetries": 2,
                "OutputLocation": {"Bucket": BUCKET, "Key": key},
            }),
            Self::Recipe => json!({
                "RoleArn": UPDATED_ROLE_ARN,
                "Timeout": 90,
                "MaxRetries": 2,
                "Outputs": [{"Location": {"Bucket": BUCKET, "Key": key}, "Format": "CSV"}],
            }),
        }
    }

    /// Call this update on `name`.
    async fn call(self, emulator: &Emulator, name: &str) -> crate::databrew_harness::Reply {
        emulator
            .call(
                "PUT",
                &format!("/{}/{}", self.collection(), label(name)),
                Some(self.body("updated-out/")),
            )
            .await
    }
}

/// `GET /jobs/{Name}` — `DescribeJob`, the read the cases round-trip through.
async fn describe_job(emulator: &Emulator, name: &str) -> crate::databrew_harness::Reply {
    emulator
        .call("GET", &format!("/jobs/{}", label(name)), None)
        .await
}

/// The dataset and the two jobs every case addresses: one RECIPE job and one PROFILE job,
/// each created with its own operation.
async fn given_jobs(emulator: &Emulator) {
    let created = emulator
        .call(
            "POST",
            "/datasets",
            Some(json!({
                "Name": DATASET,
                "Format": "CSV",
                "Input": {"S3InputDefinition": {"Bucket": BUCKET, "Key": "in/data.csv"}},
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the dataset the jobs act upon must be created, got {} {:?}",
        created.status, created.body
    );
    let recipe_job = emulator
        .call(
            "POST",
            "/recipeJobs",
            Some(json!({
                "Name": "held-recipe-job",
                "DatasetName": DATASET,
                "RoleArn": ROLE_ARN,
                "Timeout": 45,
                "MaxRetries": 1,
                "Outputs": [{"Location": {"Bucket": BUCKET, "Key": "clean/"}, "Format": "CSV"}],
            })),
        )
        .await;
    assert_eq!(
        recipe_job.status, 200,
        "the recipe job must be created, got {} {:?}",
        recipe_job.status, recipe_job.body
    );
    let profile_job = emulator
        .call(
            "POST",
            "/profileJobs",
            Some(json!({
                "Name": "held-profile-job",
                "DatasetName": DATASET,
                "RoleArn": ROLE_ARN,
                "Timeout": 45,
                "MaxRetries": 1,
                "OutputLocation": {"Bucket": BUCKET, "Key": "stats/"},
            })),
        )
        .await;
    assert_eq!(
        profile_job.status, 200,
        "the profile job must be created, got {} {:?}",
        profile_job.status, profile_job.body
    );
}

/// What one row expects of the answer: the status, the modelled error code, and the message —
/// or nothing, for a row the update applies.
struct Expected {
    status: u16,
    code: Option<&'static str>,
    message: &'static str,
}

#[tokio::test]
async fn a_type_specific_job_update_tells_a_wrong_type_from_a_name_holding_no_job() {
    // Each row: which update is called, the name it addresses, and the answer it must get.
    // The two mismatch messages are fixed text — they name the kind of job the update
    // belongs to and the kind the account holds, and interpolate nothing from the request;
    // the not-found sentence is the one every lookup of a JOB of this service states.
    let cases = [
        (
            "the profile update on a RECIPE job",
            JobUpdate::Profile,
            "held-recipe-job",
            Expected {
                status: 400,
                code: Some("ValidationException"),
                message: "Updates to a profile job can't be applied to a recipe job.",
            },
        ),
        (
            "the recipe update on a PROFILE job",
            JobUpdate::Recipe,
            "held-profile-job",
            Expected {
                status: 400,
                code: Some("ValidationException"),
                message: "Updates to a recipe job can't be applied to a profile job.",
            },
        ),
        (
            "the profile update on a name no job holds",
            JobUpdate::Profile,
            "no-such-job",
            Expected {
                status: 404,
                code: Some("ResourceNotFoundException"),
                message: "Job no-such-job wasn't found.",
            },
        ),
        (
            "the recipe update on a name no job holds",
            JobUpdate::Recipe,
            "no-such-job",
            Expected {
                status: 404,
                code: Some("ResourceNotFoundException"),
                message: "Job no-such-job wasn't found.",
            },
        ),
        (
            "the profile update on a PROFILE job",
            JobUpdate::Profile,
            "held-profile-job",
            Expected {
                status: 200,
                code: None,
                message: "",
            },
        ),
        (
            "the recipe update on a RECIPE job",
            JobUpdate::Recipe,
            "held-recipe-job",
            Expected {
                status: 200,
                code: None,
                message: "",
            },
        ),
    ];

    for (case, update, name, expected) in cases {
        // One emulator per row, so a row that APPLIES its update cannot change what a later
        // row addresses.
        let emulator = Emulator::new();
        given_jobs(&emulator).await;

        let answered = update.call(&emulator, name).await;
        assert_eq!(
            answered.status, expected.status,
            "case {case:?}: expected HTTP {}, got {} {:?}",
            expected.status, answered.status, answered.body
        );
        assert_eq!(
            answered.error_type.as_deref(),
            expected.code,
            "case {case:?}: expected the error code {:?}, got {:?}",
            expected.code,
            answered.error_type
        );
        if expected.code.is_some() {
            assert_eq!(
                answered.error_message(),
                expected.message,
                "case {case:?}: unexpected message, got {:?}",
                answered.error_message()
            );
        } else {
            assert_eq!(
                answered.text("Name"),
                name,
                "case {case:?}: an applied update echoes the job it modified, got {:?}",
                answered.body
            );
        }
    }
}

#[tokio::test]
async fn an_update_refused_as_the_wrong_type_leaves_the_job_exactly_as_it_was() {
    // Each row: which update is refused, and the job of the OTHER type it addresses — whose
    // whole definition, read back through `DescribeJob`, must be untouched by the refusal.
    let cases = [
        ("the profile update on a RECIPE job", JobUpdate::Profile, "held-recipe-job", "RECIPE"),
        ("the recipe update on a PROFILE job", JobUpdate::Recipe, "held-profile-job", "PROFILE"),
    ];

    for (case, update, name, expected_type) in cases {
        let emulator = Emulator::new();
        given_jobs(&emulator).await;

        let before = describe_job(&emulator, name).await;
        assert_eq!(
            before.status, 200,
            "case {case:?}: the job the refusal is about must be readable, got {} {:?}",
            before.status, before.body
        );
        assert_eq!(
            before.text("Type"),
            expected_type,
            "case {case:?}: the job must be of the other type, got {:?}",
            before.body
        );

        let refused = update.call(&emulator, name).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} {:?}",
            refused.status, refused.body
        );

        let after = describe_job(&emulator, name).await;
        assert_eq!(
            after.body, before.body,
            "case {case:?}: a refused update must leave every member as it was, got {:?}",
            after.body
        );
        assert_eq!(
            after.text("RoleArn"),
            ROLE_ARN,
            "case {case:?}: the refused update must not replace the role, got {:?}",
            after.body["RoleArn"]
        );
        assert!(
            after.is_absent("LastModifiedDate"),
            "case {case:?}: a refused update stamps no modification, got {:?}",
            after.member("LastModifiedDate")
        );
    }
}
