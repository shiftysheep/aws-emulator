// SPDX-License-Identifier: CC0-1.0

//! Comprehend's dataset family — `CreateDataset`, `DescribeDataset` and
//! `ListDatasets` — over object storage mounted beside Comprehend on the same engine.
//!
//! RULE: a dataset is a resource the create mints an ARN for from the flywheel it is
//! created on and the name the request chose, persists `CREATING`, and INGESTS: the
//! documents its `InputDataConfig` names are read from the Amazon S3 locations that
//! format requires, counted and copied into the flywheel's own data lake, and
//! `DescribeDataset`/`ListDatasets` report back exactly what was persisted plus the
//! status the clock already owed it — `COMPLETED`, with the `NumberOfDocuments` the
//! ingestion really read and the data lake location it really wrote them to, once the
//! creating span is over. A dataset name is unique within an account, a Region AND a
//! flywheel, so a second live creation under it is refused with
//! `ResourceInUseException` while the same name on another flywheel is free; a request
//! that names no data for the format it asks for is refused with
//! `InvalidRequestException`, and one naming a flywheel this Region does not hold with
//! `ResourceNotFoundException`; and a dataset leaves the service with the flywheel
//! whose data it is.
//!
//! Each suite asserts those rules over a SET of inputs: the ingestion rows differ along
//! the data format, the kind of model the data is for, how the documents are spread
//! across objects and lines, how many there are, whether labels accompany them and
//! which optional members the create names.

// `std::thread::sleep`, not `tokio::time::sleep`: the workspace's shared `tokio`
// carries no `time` feature, so there is no timer driver. It is safe here only
// because every call below is awaited sequentially on a current-thread runtime with
// nothing in the background.
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_comprehend_comprehend_20171127::state::MAX_DATASET_SOURCES;

use crate::comprehend_client::{create_bucket_payload, error_code, error_message, Comprehend};

/// The bucket every row's data, and every flywheel's data lake, lives in.
const BUCKET: &str = "comprehend-dataset-bucket";

/// The key prefix a flywheel's data lake is created at, inside [`BUCKET`].
const DATA_LAKE_PREFIX: &str = "data-lake";

/// The IAM role every flywheel below is created with, in the form the modelled
/// `IamRoleArn` pattern requires.
const DATA_ACCESS_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/ComprehendFlywheelRole";

/// The ONE sentence a `ResourceNotFoundException` carries for a resource in general
/// (`crate::state::RESOURCE_NOT_FOUND_MESSAGE`). Written out here rather than imported
/// from the service, so the suite pins the sentence instead of whatever the code
/// currently believes.
const RESOURCE_NOT_FOUND_MESSAGE: &str = "RESOURCE_NOT_FOUND: Could not find specified resource.";

/// The dataset purpose a create that names no `DatasetType` leaves behind, as
/// Comprehend documents the default purpose of data handed to a model ("If you don't
/// specify, the default is train").
const DEFAULT_DATASET_TYPE: &str = "TRAIN";

/// Longest a suite waits for the clock to owe a record its settled status. Every
/// lifecycle span in `crate::state` is one phase span
/// (`crate::state::LIFECYCLE_PHASE_SPAN`); this leaves ample head-room on a loaded
/// machine.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(30);

/// How the data a dataset is created from is laid out, and therefore which members of
/// `DatasetInputDataConfig` the creation names.
#[derive(Debug, Clone, Copy)]
enum Shape {
    /// `COMPREHEND_CSV` for a document classifier: "a two-column CSV file, where the
    /// first column contains labels and the second column contains documents", so one
    /// row is one document.
    ClassifierCsv,
    /// `COMPREHEND_CSV` for an entity recognizer: the documents at their own location,
    /// split by the `InputFormat` the request names (the modelled default is
    /// `ONE_DOC_PER_LINE`), with the annotations that label them beside them.
    EntityRecognizer {
        input_format: Option<&'static str>,
        annotations: bool,
    },
    /// `AUGMENTED_MANIFEST`: a labelled dataset produced by Amazon SageMaker Ground
    /// Truth, one JSON object per line.
    AugmentedManifest,
}

/// One row of the ingestion table: the objects it writes and what the dataset owes for
/// them.
struct Row {
    case: &'static str,
    shape: Shape,
    /// The `DataFormat` the creation names, or `None` to leave the member out (which
    /// takes the documented `COMPREHEND_CSV` default).
    data_format: Option<&'static str>,
    /// The objects written under this row's own prefix: the key relative to it, the
    /// body, and the data lake folder the ingestion is owed to store it in.
    objects: &'static [(&'static str, &'static str, &'static str)],
    /// How many documents those objects hold — what `NumberOfDocuments` is owed.
    documents: i64,
    /// The `DatasetType` the creation names, or `None` to leave the member out.
    dataset_type: Option<&'static str>,
    /// The `Description` the creation names, if any.
    description: Option<&'static str>,
}

/// The ingestion table every suite below drives.
const ROWS: &[Row] = &[
    Row {
        case: "classifier CSV rows, one row one document",
        shape: Shape::ClassifierCsv,
        data_format: Some("COMPREHEND_CSV"),
        objects: &[(
            "documents/train.csv",
            "BILLING,invoice payment overdue\n\
             SUPPORT,laptop screen broken\n\
             BILLING,refund requested today\n\
             SALES,quote for the contract\n",
            "documents",
        )],
        documents: 4,
        dataset_type: Some("TRAIN"),
        description: Some("Training rows for the classifier"),
    },
    Row {
        case: "classifier CSV with a blank row, under the default data format",
        shape: Shape::ClassifierCsv,
        data_format: None,
        objects: &[(
            "documents/train.csv",
            "BILLING,invoice payment overdue\n\n SUPPORT,laptop screen broken\n",
            "documents",
        )],
        documents: 2,
        dataset_type: None,
        description: None,
    },
    Row {
        case: "entity recognizer documents one per line, with annotations beside them",
        shape: Shape::EntityRecognizer {
            input_format: None,
            annotations: true,
        },
        data_format: Some("COMPREHEND_CSV"),
        objects: &[
            (
                "documents/docs.txt",
                "Jane Doe joined Acme\nAcme hired Jane Doe\nBob Smith left Acme\n",
                "documents",
            ),
            (
                "annotations.csv",
                "File,Line,Begin Offset,End Offset,Type\ndocs.txt,0,0,8,PERSON\n",
                "annotations",
            ),
        ],
        documents: 3,
        dataset_type: Some("TEST"),
        description: None,
    },
    Row {
        case: "entity recognizer documents one per file, spread over two objects",
        shape: Shape::EntityRecognizer {
            input_format: Some("ONE_DOC_PER_FILE"),
            annotations: false,
        },
        data_format: Some("COMPREHEND_CSV"),
        objects: &[
            (
                "documents/first.txt",
                "Jane Doe joined Acme\nand stayed for a year\n",
                "documents",
            ),
            ("documents/second.txt", "Bob Smith joined Acme\n", "documents"),
        ],
        documents: 2,
        dataset_type: Some("TRAIN"),
        description: None,
    },
    Row {
        case: "augmented manifest lines",
        shape: Shape::AugmentedManifest,
        data_format: Some("AUGMENTED_MANIFEST"),
        objects: &[(
            "manifest.jsonl",
            "{\"source\":\"invoice payment overdue\",\"label\":\"BILLING\"}\n\
             {\"source\":\"laptop screen broken\",\"label\":\"SUPPORT\"}\n",
            "augmented-manifests",
        )],
        documents: 2,
        dataset_type: Some("TEST"),
        description: Some("Ground Truth output"),
    },
];

/// Create [`BUCKET`], so the ingestion's reads and writes have somewhere to go.
async fn create_bucket(comprehend: &Comprehend) {
    let (status, body) = comprehend
        .s3("PUT", &format!("/{BUCKET}"), create_bucket_payload().as_bytes())
        .await;
    assert_eq!(
        status,
        200,
        "CreateBucket {BUCKET}: expected 200, got {status}: {:?}",
        String::from_utf8_lossy(&body)
    );
}

/// Write one object into [`BUCKET`].
async fn put_object(comprehend: &Comprehend, key: &str, body: &str) {
    let (status, response) = comprehend
        .s3("PUT", &format!("/{BUCKET}/{key}"), body.as_bytes())
        .await;
    assert_eq!(
        status,
        200,
        "PutObject {key}: expected 200, got {status}: {:?}",
        String::from_utf8_lossy(&response)
    );
}

/// Read one object back out of [`BUCKET`], or `None` when nothing is stored at `key`.
async fn get_object(comprehend: &Comprehend, key: &str) -> Option<String> {
    let (status, body) = comprehend
        .s3("GET", &format!("/{BUCKET}/{key}"), b"")
        .await;
    (status == 200).then(|| String::from_utf8_lossy(&body).to_string())
}

/// Create a flywheel named `name` and return its ARN.
async fn create_flywheel(comprehend: &Comprehend, name: &str) -> String {
    let output = comprehend
        .ok(
            "CreateFlywheel",
            &json!({
                "FlywheelName": name,
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": format!("s3://{BUCKET}/{DATA_LAKE_PREFIX}"),
                "ModelType": "DOCUMENT_CLASSIFIER",
                "TaskConfig": {
                    "LanguageCode": "en",
                    "DocumentClassificationConfig": { "Mode": "MULTI_CLASS" },
                },
            }),
        )
        .await;
    output["FlywheelArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateFlywheel {name}: expected an ARN, got {output}"))
        .to_string()
}

/// Poll `DescribeFlywheel` until `arn` is `ACTIVE` — the status a delete needs it in.
async fn flywheel_is_active(comprehend: &Comprehend, case: &str, arn: &str) {
    let deadline = SystemTime::now() + SETTLE_TIMEOUT;
    loop {
        let output = comprehend
            .ok("DescribeFlywheel", &json!({ "FlywheelArn": arn }))
            .await;
        let status = output["FlywheelProperties"]["Status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if status == "ACTIVE" {
            return;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: the flywheel never became ACTIVE within {SETTLE_TIMEOUT:?}, \
             last status {status:?}"
        );
        sleep(Duration::from_millis(40));
    }
}

/// The Amazon S3 URI of `key_prefix` inside [`BUCKET`] — how a request names what
/// [`put_object`] writes at that key.
fn uri_of(key_prefix: &str) -> String {
    format!("s3://{BUCKET}/{key_prefix}")
}

/// The `InputDataConfig` row `row` describes its data at `prefix` with.
fn input_data_config(row: &Row, prefix: &str) -> Value {
    let prefix = uri_of(prefix);
    let mut config = match row.shape {
        Shape::ClassifierCsv => json!({
            "DocumentClassifierInputDataConfig": { "S3Uri": format!("{prefix}/documents") },
        }),
        Shape::EntityRecognizer {
            input_format,
            annotations,
        } => {
            let mut documents = json!({ "S3Uri": format!("{prefix}/documents") });
            if let Some(input_format) = input_format {
                documents["InputFormat"] = json!(input_format);
            }
            let mut recognizer = json!({ "Documents": documents });
            if annotations {
                recognizer["Annotations"] =
                    json!({ "S3Uri": format!("{prefix}/annotations.csv") });
            }
            json!({ "EntityRecognizerInputDataConfig": recognizer })
        }
        Shape::AugmentedManifest => json!({
            "AugmentedManifests": [{
                "S3Uri": format!("{prefix}/manifest.jsonl"),
                "AttributeNames": ["label"],
            }],
        }),
    };
    if let Some(data_format) = row.data_format {
        config["DataFormat"] = json!(data_format);
    }
    config
}

/// Write `row`'s objects under `prefix` and create a dataset named `dataset_name` on
/// `flywheel_arn` from them, returning the `DatasetArn` the create minted.
async fn create_dataset(
    comprehend: &Comprehend,
    row: &Row,
    flywheel_arn: &str,
    dataset_name: &str,
    prefix: &str,
) -> String {
    for (key, body, _) in row.objects {
        put_object(comprehend, &format!("{prefix}/{key}"), body).await;
    }
    let mut body = json!({
        "FlywheelArn": flywheel_arn,
        "DatasetName": dataset_name,
        "InputDataConfig": input_data_config(row, prefix),
    });
    if let Some(dataset_type) = row.dataset_type {
        body["DatasetType"] = json!(dataset_type);
    }
    if let Some(description) = row.description {
        body["Description"] = json!(description);
    }
    let output = comprehend.ok("CreateDataset", &body).await;
    output["DatasetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {:?}: expected a DatasetArn, got {output}", row.case))
        .to_string()
}

/// The `DatasetProperties` `DescribeDataset` reports for `arn`.
async fn describe(comprehend: &Comprehend, arn: &str) -> Value {
    let output = comprehend
        .ok("DescribeDataset", &json!({ "DatasetArn": arn }))
        .await;
    output["DatasetProperties"].clone()
}

/// Poll `DescribeDataset` until the dataset leaves `CREATING`, returning the
/// properties it then reports.
async fn settled(comprehend: &Comprehend, case: &str, arn: &str) -> Value {
    let deadline = SystemTime::now() + SETTLE_TIMEOUT;
    loop {
        let properties = describe(comprehend, arn).await;
        if properties["Status"].as_str() != Some("CREATING") {
            return properties;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: the dataset never left CREATING within {SETTLE_TIMEOUT:?}: \
             {properties}"
        );
        sleep(Duration::from_millis(40));
    }
}

#[tokio::test]
async fn a_created_dataset_is_ingested_into_its_flywheels_data_lake() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let comprehend = Comprehend::with_object_storage();
        create_bucket(&comprehend).await;
        let flywheel_arn = create_flywheel(&comprehend, &format!("fw{index}")).await;
        let dataset_name = format!("ds{index}");
        let prefix = format!("input/{dataset_name}");
        let arn = create_dataset(&comprehend, row, &flywheel_arn, &dataset_name, &prefix).await;

        assert_eq!(
            arn,
            format!("{flywheel_arn}/dataset/{dataset_name}"),
            "case {case:?}: expected the dataset's ARN to be its flywheel's ARN and its own \
             name, got {arn:?}"
        );

        // "While the system creates the dataset, the status is CREATING": the creating
        // span is one lifecycle phase, so a caller reading the dataset straight back
        // still sees the status it was created in.
        let creating = describe(&comprehend, &arn).await;
        assert_eq!(
            creating["Status"].as_str(),
            Some("CREATING"),
            "case {case:?}: expected a freshly created dataset to be CREATING, got {creating}"
        );
        assert_eq!(
            creating["DatasetName"].as_str(),
            Some(dataset_name.as_str()),
            "case {case:?}: expected the name the creation chose, got {creating}"
        );
        assert_eq!(
            creating["DatasetType"].as_str(),
            Some(row.dataset_type.unwrap_or(DEFAULT_DATASET_TYPE)),
            "case {case:?}: expected the dataset's purpose, got {creating}"
        );
        assert_eq!(
            creating["Description"].as_str(),
            row.description,
            "case {case:?}: expected the description the creation named, got {creating}"
        );
        assert!(
            creating["EndTime"].is_null(),
            "case {case:?}: expected no EndTime while the dataset is still CREATING, got \
             {creating}"
        );

        // "When the dataset is ready to use, the status changes to COMPLETED": with the
        // documents the ingestion really read and the data lake location it really
        // wrote them to.
        let properties = settled(&comprehend, case, &arn).await;
        assert_eq!(
            properties["Status"].as_str(),
            Some("COMPLETED"),
            "case {case:?}: expected the dataset to settle into COMPLETED, got {properties}"
        );
        assert_eq!(
            properties["NumberOfDocuments"].as_i64(),
            Some(row.documents),
            "case {case:?}: expected the documents the ingestion read, got {properties}"
        );
        let expected_location =
            format!("s3://{BUCKET}/{DATA_LAKE_PREFIX}/datasets/{dataset_name}/");
        assert_eq!(
            properties["DatasetS3Uri"].as_str(),
            Some(expected_location.as_str()),
            "case {case:?}: expected the dataset's own location in the flywheel's data lake, \
             got {properties}"
        );
        assert!(
            properties["EndTime"].as_f64().is_some(),
            "case {case:?}: expected the instant the data became available in the data lake, \
             got {properties}"
        );

        // The location is where the dataset IS stored: every object it was created
        // from can be read back from it.
        for (key, body, folder) in row.objects {
            let file = key.rsplit('/').next().unwrap_or(key);
            let stored_key =
                format!("{DATA_LAKE_PREFIX}/datasets/{dataset_name}/{folder}/{file}");
            let stored = get_object(&comprehend, &stored_key).await;
            assert_eq!(
                stored.as_deref(),
                Some(*body),
                "case {case:?}: expected {key:?} to be stored in the data lake at \
                 {stored_key:?}, got {stored:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_dataset_name_is_unique_within_its_flywheel() {
    let comprehend = Comprehend::with_object_storage();
    create_bucket(&comprehend).await;
    let first = create_flywheel(&comprehend, "fwfirst").await;
    let second = create_flywheel(&comprehend, "fwsecond").await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let dataset_name = format!("shared{index}");
        let prefix = format!("unique/{dataset_name}");
        let arn = create_dataset(&comprehend, row, &first, &dataset_name, &prefix).await;

        // The same name on the SAME flywheel is taken...
        let mut body = json!({
            "FlywheelArn": first,
            "DatasetName": dataset_name,
            "InputDataConfig": input_data_config(row, &prefix),
        });
        if let Some(dataset_type) = row.dataset_type {
            body["DatasetType"] = json!(dataset_type);
        }
        let (status, response) = comprehend.call("CreateDataset", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the reused name to be refused, got {status}: {response}"
        );
        assert_eq!(
            error_code(&response),
            "ResourceInUseException",
            "case {case:?}: expected ResourceInUseException, got {response}"
        );
        assert_eq!(
            error_message(&response),
            format!(
                "DATASET_IN_USE_MESSAGE: Dataset names must be unique within an AWS account, \
                 region and flywheel. A dataset with this name ({arn}) already exists for \
                 flywheel (fwfirst)."
            ),
            "case {case:?}: expected the collision to name the dataset and its flywheel, got \
             {response}"
        );

        // ...and the same name on ANOTHER flywheel is free, because a dataset's
        // identity is its name within its own flywheel.
        let other = create_dataset(&comprehend, row, &second, &dataset_name, &prefix).await;
        assert_eq!(
            other,
            format!("{second}/dataset/{dataset_name}"),
            "case {case:?}: expected the same name to be free on another flywheel, got {other:?}"
        );
    }
}

#[tokio::test]
async fn a_dataset_goes_with_the_flywheel_whose_data_it_is() {
    let comprehend = Comprehend::with_object_storage();
    create_bucket(&comprehend).await;
    let flywheel_arn = create_flywheel(&comprehend, "fwdeleted").await;
    let row = &ROWS[0];
    let arn = create_dataset(&comprehend, row, &flywheel_arn, "dsdeleted", "delete/ds").await;
    assert_eq!(
        describe(&comprehend, &arn).await["DatasetArn"].as_str(),
        Some(arn.as_str()),
        "expected the dataset to resolve while its flywheel exists"
    );

    flywheel_is_active(&comprehend, "deleted flywheel", &flywheel_arn).await;
    comprehend
        .ok("DeleteFlywheel", &json!({ "FlywheelArn": flywheel_arn }))
        .await;

    // The deletion is asynchronous: once the clock owes the flywheel's removal, the
    // datasets that were its data are gone with it.
    let deadline = SystemTime::now() + SETTLE_TIMEOUT;
    loop {
        let (status, response) = comprehend
            .call("DescribeDataset", &json!({ "DatasetArn": arn }))
            .await;
        if status != 200 {
            assert_eq!(
                error_code(&response),
                "ResourceNotFoundException",
                "expected the dataset of a removed flywheel to resolve to nothing, got \
                 {response}"
            );
            assert_eq!(
                error_message(&response),
                RESOURCE_NOT_FOUND_MESSAGE,
                "expected the service's one not-found sentence, got {response}"
            );
            break;
        }
        assert!(
            SystemTime::now() < deadline,
            "the dataset still resolved {SETTLE_TIMEOUT:?} after its flywheel was deleted: \
             {response}"
        );
        sleep(Duration::from_millis(40));
    }
}

#[tokio::test]
async fn a_listing_pages_and_filters_the_datasets_it_reports() {
    let comprehend = Comprehend::with_object_storage();
    create_bucket(&comprehend).await;
    let flywheel_arn = create_flywheel(&comprehend, "fwlisted").await;
    let other_arn = create_flywheel(&comprehend, "fwunlisted").await;

    // One dataset per row, in creation order, plus one on another flywheel — so the
    // listing has both a selection and an order to get right.
    let mut created: Vec<String> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("listed{index}");
        created.push(
            create_dataset(
                &comprehend,
                row,
                &flywheel_arn,
                &name,
                &format!("listing/{name}"),
            )
            .await,
        );
    }
    let elsewhere = create_dataset(
        &comprehend,
        &ROWS[0],
        &other_arn,
        "listedelsewhere",
        "listing/elsewhere",
    )
    .await;

    let arns_of = |output: &Value| -> Vec<String> {
        output["DatasetPropertiesList"]
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|properties| {
                        properties["DatasetArn"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    // Narrowed to one flywheel: that flywheel's datasets, in creation order.
    let listed = comprehend
        .ok("ListDatasets", &json!({ "FlywheelArn": flywheel_arn }))
        .await;
    assert_eq!(
        arns_of(&listed),
        created,
        "expected the flywheel's own datasets in creation order, got {listed}"
    );

    // Narrowed to nothing: every dataset this Region holds, the other flywheel's
    // included.
    let every = comprehend.ok("ListDatasets", &json!({})).await;
    let mut expected = created.clone();
    expected.push(elsewhere.clone());
    assert_eq!(
        arns_of(&every),
        expected,
        "expected every dataset in creation order, got {every}"
    );

    // Paged: each page carries at most `MaxResults`, and the token resumes exactly
    // after the last dataset on it.
    let mut paged: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({ "FlywheelArn": flywheel_arn, "MaxResults": 2 });
        if let Some(token) = next_token.as_ref() {
            request["NextToken"] = json!(token);
        }
        let page = comprehend.ok("ListDatasets", &request).await;
        let arns = arns_of(&page);
        assert!(
            arns.len() <= 2,
            "expected at most 2 datasets on a page, got {page}"
        );
        paged.extend(arns);
        next_token = page["NextToken"].as_str().map(str::to_string);
        if next_token.is_none() {
            break;
        }
        assert!(
            paged.len() <= created.len(),
            "the paging never ended: {paged:?}"
        );
    }
    assert_eq!(
        paged, created,
        "expected the pages to carry every dataset once, in creation order, got {paged:?}"
    );

    // Filtered: each criterion narrows the list to the datasets that satisfy it.
    for dataset_type in ["TRAIN", "TEST"] {
        let filtered = comprehend
            .ok(
                "ListDatasets",
                &json!({
                    "FlywheelArn": flywheel_arn,
                    "Filter": { "DatasetType": dataset_type },
                }),
            )
            .await;
        let expected: Vec<String> = ROWS
            .iter()
            .enumerate()
            .filter(|(_, row)| row.dataset_type.unwrap_or(DEFAULT_DATASET_TYPE) == dataset_type)
            .map(|(index, _)| created[index].clone())
            .collect();
        assert_eq!(
            arns_of(&filtered),
            expected,
            "case {dataset_type:?}: expected only the datasets of that type, got {filtered}"
        );
    }

    // A dataset whose ingestion has ended is reported as COMPLETED by the listing as
    // well, read from the same record the describe reads.
    for arn in &created {
        settled(&comprehend, "listed", arn).await;
    }
    let listed = comprehend
        .ok(
            "ListDatasets",
            &json!({
                "FlywheelArn": flywheel_arn,
                "Filter": { "Status": "COMPLETED" },
            }),
        )
        .await;
    assert_eq!(
        arns_of(&listed),
        created,
        "expected every settled dataset to be listed as COMPLETED, got {listed}"
    );
}

#[tokio::test]
async fn a_request_that_names_no_data_or_no_flywheel_is_refused() {
    let comprehend = Comprehend::with_object_storage();
    create_bucket(&comprehend).await;
    let flywheel_arn = create_flywheel(&comprehend, "fwrefusals").await;

    /// One refusal row: the request's input configuration, the flywheel it names and
    /// the error code it is owed.
    struct Refusal {
        case: &'static str,
        flywheel: Option<&'static str>,
        config: Value,
        code: &'static str,
    }

    let refusals = vec![
        Refusal {
            case: "no input configuration for the default data format",
            flywheel: None,
            config: json!({}),
            code: "InvalidRequestException",
        },
        Refusal {
            case: "CSV data format naming neither model's input configuration",
            flywheel: None,
            config: json!({ "DataFormat": "COMPREHEND_CSV" }),
            code: "InvalidRequestException",
        },
        Refusal {
            case: "augmented manifest data format naming no manifest",
            flywheel: None,
            config: json!({ "DataFormat": "AUGMENTED_MANIFEST" }),
            code: "InvalidRequestException",
        },
        Refusal {
            case: "a flywheel this Region does not hold",
            flywheel: Some("arn:aws:comprehend:eu-west-1:000000000000:flywheel/nosuchflywheel"),
            config: json!({
                "DocumentClassifierInputDataConfig": { "S3Uri": format!("s3://{BUCKET}/refusals") },
            }),
            code: "ResourceNotFoundException",
        },
    ];

    for refusal in &refusals {
        let case = refusal.case;
        let (status, response) = comprehend
            .call(
                "CreateDataset",
                &json!({
                    "FlywheelArn": refusal.flywheel.unwrap_or(flywheel_arn.as_str()),
                    "DatasetName": "refused",
                    "InputDataConfig": refusal.config,
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status}: {response}"
        );
        assert_eq!(
            error_code(&response),
            refusal.code,
            "case {case:?}: expected {}, got {response}",
            refusal.code
        );
    }

    // Nothing was created by any of them: the name every refusal used is still free.
    let arn = create_dataset(
        &comprehend,
        &ROWS[0],
        &flywheel_arn,
        "refused",
        "refusals/ds",
    )
    .await;
    assert_eq!(
        arn,
        format!("{flywheel_arn}/dataset/refused"),
        "expected a refused creation to have created nothing, got {arn:?}"
    );

    // An ARN that names no dataset resolves to nothing, whichever reporting operation
    // asks.
    let (status, response) = comprehend
        .call(
            "DescribeDataset",
            &json!({ "DatasetArn": format!("{flywheel_arn}/dataset/nosuchdataset") }),
        )
        .await;
    assert_eq!(
        status, 400,
        "expected an unknown dataset ARN to be refused, got {status}: {response}"
    );
    assert_eq!(
        error_code(&response),
        "ResourceNotFoundException",
        "expected ResourceNotFoundException for an unknown dataset, got {response}"
    );
}

#[tokio::test]
async fn a_dataset_whose_documents_cannot_be_read_fails_with_the_reason() {
    let comprehend = Comprehend::with_object_storage();
    create_bucket(&comprehend).await;
    let flywheel_arn = create_flywheel(&comprehend, "fwfailing").await;

    // The location is well-formed and the bucket exists, but nothing is stored under
    // the prefix: there is no document to take in, so the dataset reports the status
    // of an ingestion that could not be carried out rather than a count for documents
    // nothing read.
    let output = comprehend
        .ok(
            "CreateDataset",
            &json!({
                "FlywheelArn": flywheel_arn,
                "DatasetName": "dsempty",
                "InputDataConfig": {
                    "DocumentClassifierInputDataConfig": {
                        "S3Uri": format!("s3://{BUCKET}/nothing-here"),
                    },
                },
            }),
        )
        .await;
    let arn = output["DatasetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a DatasetArn, got {output}"))
        .to_string();

    let properties = settled(&comprehend, "empty input", &arn).await;
    assert_eq!(
        properties["Status"].as_str(),
        Some("FAILED"),
        "expected a dataset whose documents could not be read to be FAILED, got {properties}"
    );
    assert!(
        properties["Message"]
            .as_str()
            .is_some_and(|message| message.contains(&format!("s3://{BUCKET}/nothing-here"))),
        "expected the failure to name the location it could not read, got {properties}"
    );
    assert!(
        properties["NumberOfDocuments"].is_null(),
        "expected no document count for an ingestion that took nothing in, got {properties}"
    );
    assert!(
        properties["DatasetS3Uri"].is_null(),
        "expected no data lake location for a dataset nothing was stored for, got {properties}"
    );
}

#[tokio::test]
async fn an_ingestion_past_the_emulators_fan_out_bound_reports_that_bound() {
    let comprehend = Comprehend::with_object_storage();
    create_bucket(&comprehend).await;
    let flywheel_arn = create_flywheel(&comprehend, "fwbounded").await;

    // One manifest entry per location, past the number of locations this emulator
    // reads into one dataset: the ingestion reports the bound rather than listing a
    // location for each entry the request chose.
    let manifests: Vec<Value> = (0..MAX_DATASET_SOURCES + 1)
        .map(|index| {
            json!({
                "S3Uri": uri_of(&format!("bounded/manifest{index}.jsonl")),
                "AttributeNames": ["label"],
            })
        })
        .collect();
    let output = comprehend
        .ok(
            "CreateDataset",
            &json!({
                "FlywheelArn": flywheel_arn,
                "DatasetName": "dsbounded",
                "InputDataConfig": {
                    "DataFormat": "AUGMENTED_MANIFEST",
                    "AugmentedManifests": manifests,
                },
            }),
        )
        .await;
    let arn = output["DatasetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a DatasetArn, got {output}"))
        .to_string();

    let properties = settled(&comprehend, "past the location bound", &arn).await;
    assert_eq!(
        properties["Status"].as_str(),
        Some("FAILED"),
        "expected an ingestion past the location bound to be FAILED, got {properties}"
    );
    assert!(
        properties["Message"]
            .as_str()
            .is_some_and(|message| message.contains(&MAX_DATASET_SOURCES.to_string())),
        "expected the failure to name the bound it hit, got {properties}"
    );
}

#[tokio::test]
async fn reading_a_dataset_changes_nothing_a_later_caller_sees() {
    let comprehend = Comprehend::with_object_storage();
    create_bucket(&comprehend).await;
    let flywheel_arn = create_flywheel(&comprehend, "fwstable").await;
    let arn = create_dataset(&comprehend, &ROWS[0], &flywheel_arn, "dsstable", "stable/ds").await;

    let settled_properties = settled(&comprehend, "stable", &arn).await;
    for read in 0..3 {
        let again = describe(&comprehend, &arn).await;
        assert_eq!(
            again, settled_properties,
            "read {read}: expected a settled dataset to read the same every time, got {again}"
        );
        let listed = comprehend
            .ok("ListDatasets", &json!({ "FlywheelArn": flywheel_arn }))
            .await;
        assert_eq!(
            listed["DatasetPropertiesList"],
            json!([settled_properties]),
            "read {read}: expected the listing to report the same record, got {listed}"
        );
    }
}
