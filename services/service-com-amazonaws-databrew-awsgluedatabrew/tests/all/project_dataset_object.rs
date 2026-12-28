// SPDX-License-Identifier: CC0-1.0

//! The READ of the dataset's object `CreateProject` performs over it.
//!
//! THE RULE UNDER TEST: creating a DataBrew project opens an interactive session over the
//! dataset it names, so DataBrew fetches that dataset's Amazon S3 object AS THE PROJECT'S ROLE
//! at create time — and a key the object store ANSWERS that it holds nothing at makes the fetch
//! fail, which is the HTTP 400 `ValidationException` the create is refused with, worded as the
//! role that was fetching, the call it made, the `s3://` address it addressed and what the store
//! answered about it. A dataset whose rows come from somewhere other than an object (a Glue Data
//! Catalog table, a JDBC database) has no such fetch, and a key that DOES hold an object is
//! created and round-trips through `DescribeProject`.
//!
//! The variable parts of that sentence are the role ARN the request carried and the bucket and
//! key the DATASET's own `S3InputDefinition` states — nothing is read from the project's own
//! request but the role — so the table below varies each of them.
//!
//! The rows span what the rule generalises over: whether the key holds an object, whether the
//! bucket exists at all, which bucket and key the dataset addresses, how deeply the key is
//! nested, and which member of the dataset's `Input` union its rows come from.
//!
//! Nothing here asserts on elapsed time: every call is a single request/response.

use serde_json::json;

use crate::databrew_harness::{describe_project, label, Emulator, ROLE_ARN};

/// The Amazon S3 call the project's session makes, which the refusal names.
const PROJECT_SESSION_CALL: &str = "s3:GetObject";

/// The error code DataBrew refuses a create whose input it cannot act on with (the modelled
/// `ValidationException`, HTTP 400, of `CreateProject`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The sentence `CreateProject` refuses with when the dataset's object cannot be fetched, as a
/// template over the role and the address — the fixed text, with every variable part taken from
/// the request and from the dataset's own definition.
fn object_read_message(role_arn: &str, bucket: &str, key: &str) -> String {
    format!(
        "{role_arn} received an error when calling {PROJECT_SESSION_CALL} for location \
         s3://{bucket}/{key}. Error: Not Found"
    )
}

/// Create the recipe a project develops. Every row needs one of its own, since a recipe is
/// developed in exactly one project.
async fn given_recipe(emulator: &Emulator, name: &str) {
    let created = emulator
        .call(
            "POST",
            "/recipes",
            Some(json!({
                "Name": name,
                "Steps": [{
                    "Action": {
                        "Operation": "UPPER_CASE",
                        "Parameters": { "sourceColumn": "turbine" },
                    },
                }],
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the recipe {name:?} a project develops must be created, got {} {:?}",
        created.status, created.body
    );
}

/// Create the dataset a project acts upon, over the `Input` the row states.
async fn given_dataset(emulator: &Emulator, name: &str, input: serde_json::Value) {
    let created = emulator
        .call(
            "POST",
            "/datasets",
            Some(json!({ "Name": name, "Input": input, "Format": "CSV" })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the dataset {name:?} a project acts upon must be created, got {} {:?}",
        created.status, created.body
    );
}

/// Where a row's dataset gets its rows from, and what the row expects of the create.
struct Row {
    case: &'static str,
    /// The bucket the dataset's object lives in, and the bucket the row creates — `None` where
    /// the row creates no bucket at all, so the store answers about a bucket it does not hold.
    bucket: &'static str,
    created_bucket: Option<&'static str>,
    /// The key the dataset addresses, and whether the row stages an object at it.
    key: &'static str,
    staged: bool,
    /// The role the project is created with, which the refusal names.
    role_arn: &'static str,
    /// `true` where the create must be served, `false` where it must be refused with the
    /// object-read sentence.
    served: bool,
}

/// RULE: the create is refused exactly when the object store ANSWERS that it holds nothing at
/// the address the dataset is defined over, with the sentence naming the project's role and that
/// address; otherwise the project is created and reads back.
#[tokio::test]
async fn a_project_is_refused_when_its_datasets_object_is_not_there() {
    let rows: &[Row] = &[
        Row {
            case: "the key holds an object",
            bucket: "brew-drops",
            created_bucket: Some("brew-drops"),
            key: "drops/turbines.csv",
            staged: true,
            role_arn: ROLE_ARN,
            served: true,
        },
        Row {
            case: "another bucket and key, also staged",
            bucket: "sim2real-dbp-bucket",
            created_bucket: Some("sim2real-dbp-bucket"),
            key: "inbound/readings.csv",
            staged: true,
            role_arn: "arn:aws:iam::000000000000:role/sim2real-dbp-role",
            served: true,
        },
        Row {
            case: "the key holds no object",
            bucket: "brew-drops",
            created_bucket: Some("brew-drops"),
            key: "drops/turbines.csv",
            staged: false,
            role_arn: ROLE_ARN,
            served: false,
        },
        Row {
            case: "a deeply nested key that holds no object",
            bucket: "brew-drops",
            created_bucket: Some("brew-drops"),
            key: "a/b/c/d/turbines.json",
            staged: false,
            role_arn: "arn:aws:iam::000000000000:role/another-brew-role",
            served: false,
        },
        Row {
            case: "a bucket the store holds nothing under at all",
            bucket: "no-such-brew-bucket",
            created_bucket: None,
            key: "drops/turbines.csv",
            staged: false,
            role_arn: ROLE_ARN,
            served: false,
        },
    ];
    for (index, row) in rows.iter().enumerate() {
        let emulator = Emulator::with_object_store_and_iam();
        if let Some(bucket) = row.created_bucket {
            emulator.given_bucket(bucket).await;
        }
        if row.staged {
            emulator
                .given_object(row.bucket, row.key, "turbine,output\nt-1,42\n")
                .await;
        }
        let dataset = format!("ds-{index}");
        let recipe = format!("rc-{index}");
        let project = format!("pr-{index}");
        given_dataset(
            &emulator,
            &dataset,
            json!({ "S3InputDefinition": { "Bucket": row.bucket, "Key": row.key } }),
        )
        .await;
        given_recipe(&emulator, &recipe).await;
        let created = emulator
            .call(
                "POST",
                "/projects",
                Some(json!({
                    "Name": project,
                    "DatasetName": dataset,
                    "RecipeName": recipe,
                    "RoleArn": row.role_arn,
                })),
            )
            .await;
        if row.served {
            assert_eq!(
                created.status, 200,
                "case {:?}: expected the project to be created, got {} {:?}",
                row.case, created.status, created.body
            );
            let described = describe_project(&emulator, &project).await;
            assert_eq!(
                described.status, 200,
                "case {:?}: expected the created project to read back, got {} {:?}",
                row.case, described.status, described.body
            );
            assert_eq!(
                described.text("DatasetName"),
                dataset,
                "case {:?}: expected the project to report the dataset it was created over, \
                 got {:?}",
                row.case,
                described.body
            );
            continue;
        }
        assert_eq!(
            created.status, 400,
            "case {:?}: expected the create to be refused 400, got {} {:?}",
            row.case, created.status, created.body
        );
        assert_eq!(
            created.error_type.as_deref(),
            Some(VALIDATION_EXCEPTION),
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
            row.case,
            created.error_type
        );
        assert_eq!(
            created.error_message(),
            object_read_message(row.role_arn, row.bucket, row.key),
            "case {:?}: expected the object-read sentence, got {:?}",
            row.case,
            created.error_message()
        );
        // ...and nothing is stored for a project whose session could not be opened.
        let described = describe_project(&emulator, &project).await;
        assert_eq!(
            described.status, 404,
            "case {:?}: expected the refused project to resolve to nothing, got {} {:?}",
            row.case, described.status, described.body
        );
    }
}

/// RULE: a dataset whose rows do NOT come from an Amazon S3 object has no object for the
/// session to fetch, so a project over one is created whatever the object store holds.
///
/// The rows are the other two members of the dataset's `Input` union, plus an S3 definition
/// carrying no key at all — none of which addresses an object.
#[tokio::test]
async fn a_dataset_that_addresses_no_object_has_nothing_to_fetch() {
    // (the case, the dataset's `Input`)
    let rows: &[(&str, serde_json::Value)] = &[
        (
            "a Glue Data Catalog table",
            json!({
                "DataCatalogInputDefinition": {
                    "DatabaseName": "wind",
                    "TableName": "turbines",
                },
            }),
        ),
        (
            "a JDBC database table",
            json!({
                "DatabaseInputDefinition": {
                    "GlueConnectionName": "wind",
                    "DatabaseTableName": "turbines",
                },
            }),
        ),
        (
            "an S3 definition with no key, which addresses no object",
            json!({ "S3InputDefinition": { "Bucket": "brew-drops" } }),
        ),
    ];
    for (index, (case, input)) in rows.iter().enumerate() {
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket("brew-drops").await;
        let dataset = format!("ds-nofetch-{index}");
        let recipe = format!("rc-nofetch-{index}");
        let project = format!("pr-nofetch-{index}");
        given_dataset(&emulator, &dataset, input.clone()).await;
        given_recipe(&emulator, &recipe).await;
        let created = emulator
            .call(
                "POST",
                "/projects",
                Some(json!({
                    "Name": project,
                    "DatasetName": dataset,
                    "RecipeName": recipe,
                    "RoleArn": ROLE_ARN,
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the project to be created, got {} {:?}",
            created.status, created.body
        );
        let described = emulator
            .call("GET", &format!("/projects/{}", label(&project)), None)
            .await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected the created project to read back, got {} {:?}",
            described.status, described.body
        );
    }
}

/// RULE: the fetch is settled against what the object store ANSWERED, so the SAME create that
/// was refused while the key held nothing is served once the object is staged at it — the
/// refusal is about the object, not about the template.
#[tokio::test]
async fn the_identical_create_is_served_once_the_object_is_staged() {
    let emulator = Emulator::with_object_store_and_iam();
    emulator.given_bucket("brew-drops").await;
    given_dataset(
        &emulator,
        "turbines",
        json!({ "S3InputDefinition": { "Bucket": "brew-drops", "Key": "drops/turbines.csv" } }),
    )
    .await;
    given_recipe(&emulator, "lower").await;
    let request = json!({
        "Name": "wind",
        "DatasetName": "turbines",
        "RecipeName": "lower",
        "RoleArn": ROLE_ARN,
    });
    let refused = emulator
        .call("POST", "/projects", Some(request.clone()))
        .await;
    assert_eq!(
        refused.status, 400,
        "expected the create over a missing object to be refused 400, got {} {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_message(),
        object_read_message(ROLE_ARN, "brew-drops", "drops/turbines.csv"),
        "expected the object-read sentence, got {:?}",
        refused.error_message()
    );
    emulator
        .given_object("brew-drops", "drops/turbines.csv", "turbine,output\nt-1,42\n")
        .await;
    let served = emulator.call("POST", "/projects", Some(request)).await;
    assert_eq!(
        served.status, 200,
        "expected the identical create to be served once the object is staged, got {} {:?}",
        served.status, served.body
    );
    let described = describe_project(&emulator, "wind").await;
    assert_eq!(
        described.status, 200,
        "expected the project to read back, got {} {:?}",
        described.status, described.body
    );
    assert_eq!(
        described.text("RecipeName"),
        "lower",
        "expected the project to report the recipe it develops, got {:?}",
        described.body
    );
}
