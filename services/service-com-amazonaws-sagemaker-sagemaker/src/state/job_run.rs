// SPDX-License-Identifier: CC0-1.0

//! The server-side RUN of an accepted model-customization job whose WORKLOAD THIS SERVICE
//! PERFORMS: the evaluation a `JobConfigDocument` declares over the dataset it names, the
//! reports it writes under the declared output location, and what the job reports for them.
//!
//! # The rule this module implements
//!
//! `CreateJob` "creates a model customization job … A job runs a workload based on the job
//! category and configuration you provide", and `DescribeJob` reports that job's progress
//! through `JobStatus` and `SecondaryStatus` to a terminal status with an `EndTime`. So a job
//! whose configuration document declares a workload this emulator can PERFORM really performs
//! it: the records of the dataset the document's `InputDataConfig` names are read, the
//! `EvaluationConfig` operations it declares are computed over them, the reports are written
//! under its `OutputDataConfig.S3OutputPath`, and only then does the clock reveal the terminal
//! status that follows. Nothing is reported for work that did not run — a document whose
//! dataset, output location or operator this emulator cannot resolve ends in the modelled
//! `Failed` with the reason instead — and a job whose work is driven ELSEWHERE (the rollouts
//! a caller's own harness performs against the job runtime data plane) declares no evaluation
//! here and is left exactly as it was: still `InProgress`, because nothing has decided its
//! outcome.
//!
//! # When it happens
//!
//! Inside the create that accepted the job, like every other run this crate performs
//! ([`super::model_card_export`], [`super::processing_run`]): the reports are written before
//! the status that promises them falls due, so a client that polls `DescribeJob` to a terminal
//! status and then reads the declared location finds the objects there. The stages of the work
//! and the terminal status are owed by the CLOCK ([`super::Job::settle_status`]) and stored,
//! never slept on.

use super::*;

/// The configuration document property naming the data a job reads — one of the properties
/// the schema this service publishes for an evaluation category requires
/// (`super::job_config_schema`).
const INPUT_DATA_CONFIG: &str = "InputDataConfig";

/// The property of one `InputDataConfig` entry naming the dataset it reads: the ARN of the
/// hub content holding it.
const DATASET_ARN: &str = "DatasetArn";

/// The configuration document property naming where a job writes what it produced.
const OUTPUT_DATA_CONFIG: &str = "OutputDataConfig";

/// The property of `OutputDataConfig` naming the Amazon S3 PREFIX the job's own output goes
/// under.
const S3_OUTPUT_PATH: &str = "S3OutputPath";

/// The configuration document property declaring the evaluation to run.
const EVALUATION_CONFIG: &str = "EvaluationConfig";

/// The property of `EvaluationConfig` listing the operations the evaluation performs.
const OPERATIONS: &str = "Operations";

/// The property of one operation naming WHAT it computes.
const OPERATOR: &str = "Operator";

/// The property of one operation carrying its own settings.
const CONFIG: &str = "Config";

/// The property of an operation's configuration naming the columns of the dataset the
/// operation runs over, each entry carrying the column's name and the role it plays.
const VIEW: &str = "View";

/// The property of one view entry naming the dataset column.
const COLUMN: &str = "Column";

/// The property a completed job's republished configuration document carries: the Amazon S3
/// URI of the metadata document this run wrote.
const METADATA_S3_URI: &str = "MetadataS3Uri";

/// The metadata document's property naming the job this run belongs to: the ARN this service
/// minted for it.
const JOB_ARN: &str = "JobArn";

/// The metadata document's property naming the reports this run wrote.
const REPORTS: &str = "Reports";

/// The report naming one entry per record of the dataset.
///
/// A report is named as the LIST of objects it was written as — a report sharded over several
/// objects names every one of them — and this run writes each of its reports as one object.
const RECORD_LEVEL: &str = "RecordLevel";

/// The report naming the measurements over the dataset as a whole. See [`RECORD_LEVEL`] for
/// how a report is named.
const AGGREGATE: &str = "Aggregate";

/// The aggregate report's own property counting the records the evaluation read.
const TOTAL_SAMPLES: &str = "total_samples";

/// The property of one aggregate summary carrying the measurement itself, summarised over
/// every record the evaluation read.
const RESULT_SUMMARY_NAME: &str = "result";

/// The property of one aggregate summary naming the metric it summarises — the name the
/// record-level report carries that measurement under.
const METRIC_SUMMARY_NAME: &str = "metric";

/// The property of one aggregate summary naming the dataset column it was measured over.
const COLUMN_SUMMARY_NAME: &str = "column";

/// The properties a DataSet hub content document declares its data's location with: the
/// bucket and the key name prefix the dataset's objects sit under. A bring-your-own-data
/// dataset carries exactly these beside the format and type of its files.
const DATASET_S3_BUCKET: &str = "DatasetS3Bucket";
/// See [`DATASET_S3_BUCKET`].
const DATASET_S3_PREFIX: &str = "DatasetS3Prefix";

/// The hub content document property recording the jobs that have run over the dataset, each
/// entry naming the job and the workload it ran.
const JOB_METADATA: &str = "JobMetadata";
/// The property of one [`JOB_METADATA`] entry naming the job.
const JOB_METADATA_NAME: &str = "JobName";
/// The property of one [`JOB_METADATA`] entry naming the workload that job ran, which is the
/// job's own `JobCategory`.
const JOB_METADATA_TYPE: &str = "JobType";

/// The folder one evaluation job's own output lives in under the declared `S3OutputPath`: the
/// workload's folder, then the job's own.
///
/// The key carries nothing but what the API named the caller — the output path it declared and
/// the job name it chose — so a client holding only those two addresses the very objects this
/// run wrote, and re-running one job rewrites its own objects rather than leaving a second set.
const EVALUATION_FOLDER: &str = "data-quality-evaluation";

/// The metadata document's own file name under [`EVALUATION_FOLDER`].
const METADATA_FILE: &str = "metadata.json";

/// The record-level report's file name: one JSON object per record, one record per line, which
/// is the form a per-record report takes.
const RECORD_LEVEL_FILE: &str = "reports/record-level.jsonl";

/// The aggregate report's file name.
const AGGREGATE_FILE: &str = "reports/aggregate.json";

/// The operator that counts the WORDS of a text column: the whitespace-separated tokens of
/// each record's value.
///
/// The one operator this emulator computes. An operation naming any other declares a
/// measurement nothing here performs, so the job FAILS with that operator named rather than
/// reporting a result for work that did not run.
const WORD_COUNT_OPERATOR: &str = "word_count";

/// The most records one evaluation reads, over every object of its dataset.
///
/// The dataset is a caller's own data and the records are held in this process's memory while
/// the reports are built, so what one job brings into it is bounded here, as every other run of
/// this service bounds its input ([`MAX_OBJECT_BYTES`] per object, [`MAX_CHANNEL_OBJECTS`]
/// objects per location).
const MAX_EVALUATED_RECORDS: usize = 2_000;

/// The most datasets one evaluation reads.
///
/// Each dataset is a listing and up to [`MAX_CHANNEL_OBJECTS`] object reads, performed inside
/// the call that accepted the job, so the number of them a configuration document can ask for
/// is bounded here as the operations and the columns are — a document is a caller value of up
/// to `JobConfigDocument`'s modelled 262144 bytes and can otherwise declare several thousand.
const MAX_EVALUATED_DATASETS: usize = 8;

/// The most operations one evaluation performs, so a document cannot ask for unbounded work.
const MAX_EVALUATION_OPERATIONS: usize = 16;

/// The most columns one operation is measured over.
///
/// A configuration document is a caller's own value of up to `JobConfigDocument`'s modelled
/// 262144 bytes, so the views it can declare are bounded only by its own size: with this and
/// [`MAX_EVALUATION_OPERATIONS`], what one job measures is bounded whatever it declares, and
/// so is the memory the measurements take while the reports are built.
const MAX_EVALUATION_COLUMNS: usize = 16;

/// What one accepted job's run produced: the terminal status the clock reveals for it, why it
/// failed if it did, and the configuration document the job republishes.
///
/// The job's own work, answered rather than returned through an error channel: a run that could
/// not read its dataset or write its reports is a job that FAILED, not a create that was
/// refused — the create has already been accepted by the time this runs.
#[derive(Debug, Clone)]
pub struct JobRunOutcome {
    /// A `JobStatus` member: the terminal status this run reached.
    pub status: String,
    /// A `JobSecondaryStatus` member: the one that goes with [`Self::status`].
    pub secondary_status: String,
    /// The job's `FailureReason`, for a run that failed.
    pub failure_reason: Option<String>,
    /// The `JobConfigDocument` the job republishes once its work is done — the document it was
    /// created with plus the [`METADATA_S3_URI`] of the metadata this run wrote — and `None`
    /// for a run that wrote none.
    pub published_document: Option<String>,
    /// The datasets this run recorded itself on, as the ARNs the document named them by.
    pub evaluated_datasets: Vec<String>,
}

impl JobRunOutcome {
    /// The outcome of a run that FAILED, carrying the job's `FailureReason`.
    #[must_use]
    pub fn failed(reason: String) -> Self {
        Self {
            status: JOB_STATUS_FAILED.to_string(),
            secondary_status: JOB_SECONDARY_STATUS_FAILED.to_string(),
            failure_reason: Some(reason),
            published_document: None,
            evaluated_datasets: Vec::new(),
        }
    }

    /// This outcome as the job RECORDS it: the stages the clock reveals the work over, laid
    /// out from the instant the run reported, and the terminal status that follows the last of
    /// them ([`super::Job::settle_status`]).
    #[must_use]
    pub fn recorded_at(self, reported_at: SystemTime) -> JobRun {
        let mut stages: Vec<JobStage> = JOB_RUN_WORK_STAGES
            .iter()
            .enumerate()
            .map(|(before, status)| JobStage {
                status: (*status).to_string(),
                starts_at: stage_due_after(reported_at, JOB_RUN_STAGE_SPAN, before),
            })
            .collect();
        stages.push(JobStage {
            status: self.secondary_status,
            starts_at: stage_due_after(reported_at, JOB_RUN_STAGE_SPAN, JOB_RUN_WORK_STAGES.len()),
        });
        JobRun {
            stages,
            entered: 0,
            status: self.status,
            failure_reason: self.failure_reason,
            published_document: self.published_document,
        }
    }
}

/// The evaluation one configuration document declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredEvaluation {
    /// The datasets the evaluation reads, as the document's `InputDataConfig` names them.
    pub dataset_arns: Vec<String>,
    /// The `OutputDataConfig.S3OutputPath` the job's output goes under.
    pub s3_output_path: String,
    /// The operations the evaluation performs, in the order the document lists them.
    pub operations: Vec<DeclaredOperation>,
}

/// One operation of a declared evaluation: what it computes, and over which columns of the
/// dataset's records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredOperation {
    /// The `Operator` the operation names.
    pub operator: String,
    /// The columns its `Config.View` names, in the order the document lists them.
    pub columns: Vec<String>,
}

/// The evaluation `document` declares, and `None` where it declares none — which is every
/// configuration document whose workload is performed elsewhere.
///
/// The declaration is read off the document's own properties (see this module's constants); a
/// property that is not of the form the workload's schema gives it declares nothing, so a
/// document carrying it as some other JSON kind is read as declaring no evaluation rather than
/// refused — the create constrains no property's own value.
#[must_use]
pub fn declared_evaluation(document: &str) -> Option<DeclaredEvaluation> {
    let parsed: ::serde_json::Value = ::serde_json::from_str(document).ok()?;
    let operations = declared_operations(parsed.get(EVALUATION_CONFIG)?);
    if operations.is_empty() {
        return None;
    }
    Some(DeclaredEvaluation {
        dataset_arns: declared_dataset_arns(parsed.get(INPUT_DATA_CONFIG)),
        s3_output_path: parsed
            .get(OUTPUT_DATA_CONFIG)
            .and_then(|config| config.get(S3_OUTPUT_PATH))
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        operations,
    })
}

/// The operations an `EvaluationConfig` declares.
fn declared_operations(config: &::serde_json::Value) -> Vec<DeclaredOperation> {
    let declared = config
        .get(OPERATIONS)
        .and_then(::serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    declared
        .iter()
        .take(MAX_EVALUATION_OPERATIONS)
        .filter_map(|operation| {
            let operator = operation
                .get(OPERATOR)
                .and_then(::serde_json::Value::as_str)?
                .to_string();
            let columns = operation
                .get(CONFIG)
                .and_then(|config| config.get(VIEW))
                .and_then(::serde_json::Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter_map(|entry| entry.get(COLUMN).and_then(::serde_json::Value::as_str))
                .take(MAX_EVALUATION_COLUMNS)
                .map(str::to_string)
                .collect();
            Some(DeclaredOperation { operator, columns })
        })
        .collect()
}

/// The datasets an `InputDataConfig` names: one `DatasetArn` per entry of the list, and the
/// one a configuration naming a single input carries.
fn declared_dataset_arns(config: Option<&::serde_json::Value>) -> Vec<String> {
    let Some(config) = config else {
        return Vec::new();
    };
    let entries: Vec<&::serde_json::Value> = match config.as_array() {
        Some(entries) => entries.iter().collect(),
        None => vec![config],
    };
    entries
        .into_iter()
        .filter_map(|entry| entry.get(DATASET_ARN).and_then(::serde_json::Value::as_str))
        .filter(|arn| !arn.is_empty())
        .take(MAX_EVALUATED_DATASETS)
        .map(str::to_string)
        .collect()
}

/// Where the data of each dataset `arns` names sits, resolved against the hub contents this
/// account holds — or why the evaluation cannot read one of them, which is the job's own
/// `FailureReason`.
///
/// A `DatasetArn` names a hub content, in either form a caller holds one in (the content's own
/// ARN and the versioned ARN an import answered alike), and that content's document declares
/// where its files are ([`DATASET_S3_BUCKET`]). An ARN this account holds no content under, or
/// a content whose document declares no location, names no data for the evaluation to read.
///
/// Synchronous, under the store guard: it resolves references only, and every Amazon S3 read is
/// made afterwards with no guard held.
pub fn evaluated_dataset_locations(
    store: &ComAmazonawsSagemakerSagemakerState,
    arns: &[String],
) -> Result<Vec<S3Location>, String> {
    if arns.is_empty() {
        return Err(evaluation_failed(&format!(
            "the job configuration document declares no {INPUT_DATA_CONFIG} {DATASET_ARN}"
        )));
    }
    let mut locations = Vec::new();
    for arn in arns {
        let Some(key) = hub_content_key_of_arn(&store.hub_contents, arn) else {
            return Err(evaluation_failed(&format!("no dataset is held under {arn}")));
        };
        let document = store
            .hub_contents
            .get(&key)
            .map(|content| content.document.clone())
            .unwrap_or_default();
        let Some(location) = dataset_location(&document) else {
            return Err(evaluation_failed(&format!(
                "the dataset {arn} declares no {DATASET_S3_BUCKET}"
            )));
        };
        locations.push(location);
    }
    Ok(locations)
}

/// Where a DataSet hub content's own document says its files are.
fn dataset_location(document: &str) -> Option<S3Location> {
    let parsed: ::serde_json::Value = ::serde_json::from_str(document).ok()?;
    let bucket = parsed
        .get(DATASET_S3_BUCKET)
        .and_then(::serde_json::Value::as_str)
        .filter(|bucket| !bucket.is_empty())?;
    let prefix = parsed
        .get(DATASET_S3_PREFIX)
        .and_then(::serde_json::Value::as_str)
        .unwrap_or_default();
    Some(S3Location {
        bucket: bucket.to_string(),
        key: prefix.to_string(),
    })
}

/// Record on each dataset `arns` names that `job_name` of `category` has run over it: the
/// [`JOB_METADATA`] entry the dataset's own hub content document carries for it.
///
/// One entry per job, so a job recorded twice (a create re-running the same work) still names
/// itself once on the dataset.
pub fn record_dataset_job_metadata(
    store: &mut ComAmazonawsSagemakerSagemakerState,
    arns: &[String],
    job_name: &str,
    category: &str,
) {
    for arn in arns {
        let Some(key) = hub_content_key_of_arn(&store.hub_contents, arn) else {
            continue;
        };
        let Some(content) = store.hub_contents.get_mut(&key) else {
            continue;
        };
        content.document = document_naming_job(&content.document, job_name, category);
    }
}

/// `document` with the [`JOB_METADATA`] entry for one job added to the entries it already
/// carries. A document that is not a JSON object carries no properties at all, so it is left
/// as it is.
fn document_naming_job(document: &str, job_name: &str, category: &str) -> String {
    let Ok(mut parsed) = ::serde_json::from_str::<::serde_json::Value>(document) else {
        return document.to_string();
    };
    let Some(members) = parsed.as_object_mut() else {
        return document.to_string();
    };
    let entry = ::serde_json::json!({
        JOB_METADATA_NAME: job_name,
        JOB_METADATA_TYPE: category,
    });
    let recorded = members
        .entry(JOB_METADATA)
        .or_insert_with(|| ::serde_json::Value::Array(Vec::new()));
    let Some(entries) = recorded.as_array_mut() else {
        *recorded = ::serde_json::Value::Array(vec![entry]);
        return parsed.to_string();
    };
    if !entries.contains(&entry) {
        entries.push(entry);
    }
    parsed.to_string()
}

/// The job one run belongs to, as the run names itself in what it writes.
///
/// One value rather than four arguments, so a run cannot be handed one job's name beside
/// another's configuration.
#[derive(Debug, Clone, Copy)]
pub struct EvaluatedJob<'job> {
    /// `JobName`, which is the folder the job's own output sits in.
    pub name: &'job str,
    /// The `JobArn` this service minted for the job, which the metadata document names it by.
    pub arn: &'job str,
    /// `JobCategory`: the workload the job runs, which is what the dataset records it as.
    pub category: &'job str,
    /// `RoleArn`: the role the job's reads and writes are made as.
    pub role_arn: &'job str,
    /// The `JobConfigDocument` the job was created with, which the run republishes.
    pub document: &'job str,
}

/// Run one accepted evaluation job: read the records of the datasets its document names,
/// compute the operations it declares over them, write the reports and the metadata document
/// under its declared output location, and answer what the job produced.
///
/// Every leg is made UNDER the job's own `RoleArn` ("the IAM role that Amazon SageMaker assumes
/// to perform the job"), authorized the way this service authorizes every Amazon S3 call a
/// job's work makes ([`super::s3_access`]): a leg that was refused is the JOB's own failure,
/// never a silently skipped read or an unwritten report under a `Completed` status.
pub async fn run_evaluation_job<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    job: EvaluatedJob<'_>,
    declared: &DeclaredEvaluation,
    datasets: &[S3Location],
) -> JobRunOutcome {
    let unsupported = declared
        .operations
        .iter()
        .find(|operation| operation.operator != WORD_COUNT_OPERATOR);
    if let Some(operation) = unsupported {
        return JobRunOutcome::failed(evaluation_failed(&format!(
            "the evaluation operator {} is not supported",
            operation.operator
        )));
    }
    run_supported_evaluation(engine, ctx, region, job, declared, datasets).await
}

/// [`run_evaluation_job`] once every operator it declares is one this emulator computes.
async fn run_supported_evaluation<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    job: EvaluatedJob<'_>,
    declared: &DeclaredEvaluation,
    datasets: &[S3Location],
) -> JobRunOutcome {
    let Some(output) = export_output_location(&declared.s3_output_path) else {
        return JobRunOutcome::failed(evaluation_failed(&format!(
            "the {OUTPUT_DATA_CONFIG} {S3_OUTPUT_PATH} {} names no Amazon S3 bucket",
            declared.s3_output_path
        )));
    };
    let partition = arn_partition(job.role_arn);
    let client = s3_client(ctx, region);
    let mut records: Vec<Record> = Vec::new();
    // What the whole run may bring into this process, over every dataset it reads: the budget
    // every other run of this service reads a caller's data under ([`MAX_RUN_INPUT_BYTES`]),
    // beside the per-object and per-record caps.
    let mut remaining_bytes = MAX_RUN_INPUT_BYTES;
    for dataset in datasets {
        // The budgets bound the READS as well as the memory: once either is spent no further
        // dataset is listed or read at all.
        if records.len() >= MAX_EVALUATED_RECORDS || remaining_bytes == 0 {
            break;
        }
        match dataset_records(
            engine,
            ctx,
            &client,
            region,
            job.role_arn,
            &partition,
            dataset,
            &mut remaining_bytes,
        )
        .await
        {
            Ok(read) => records.extend(read),
            Err(reason) => return JobRunOutcome::failed(reason),
        }
        records.truncate(MAX_EVALUATED_RECORDS);
    }

    // The measurements themselves — one per record per declared operation, over the column the
    // operation's own view names — and the reports they are written as: synchronous, CPU-bound
    // work with no await of its own, so it goes to the blocking pool and the worker serving
    // this request is released while it runs. It is bounded in every direction the caller can
    // grow it (the records read, the operations declared and the columns each reads).
    let operations = declared.operations.clone();
    let measuring = ::tokio::task::spawn_blocking(move || {
        let measured = measure_records(&operations, &records);
        (measured.record_level_report(), measured.aggregate_report())
    })
    .await;
    let Ok((record_level_report, aggregate_report)) = measuring else {
        return JobRunOutcome::failed(evaluation_failed(crate::state::INTERNAL_FAILURE_REASON));
    };
    let folder = evaluation_folder(&output, job.name);
    let metadata = object_under(&folder, METADATA_FILE);
    let record_level = object_under(&folder, RECORD_LEVEL_FILE);
    let aggregate = object_under(&folder, AGGREGATE_FILE);
    let published = published_document(job.document, &metadata.uri());
    let metadata_body = metadata_document(job, &published, &record_level, &aggregate);
    // The metadata document names the reports, so the reports are written first: a metadata
    // document naming an object nothing wrote would promise a report that is not there.
    let written = [
        (&record_level, record_level_report),
        (&aggregate, aggregate_report),
        (&metadata, metadata_body),
    ];
    for (object, document) in written {
        if object_write_is_unauthorized(ctx, &client, region, job.role_arn, &partition, object).await
        {
            return JobRunOutcome::failed(evaluation_write_failed(
                &object.uri(),
                &access_denied_detail(),
            ));
        }
        // The output configuration of this workload declares no key of its own, so the
        // destination bucket's default encryption applies.
        if let Err(detail) = write_object(&client, object, document.into_bytes(), None).await {
            return JobRunOutcome::failed(evaluation_write_failed(&object.uri(), &detail));
        }
    }
    JobRunOutcome {
        status: JOB_STATUS_COMPLETED.to_string(),
        secondary_status: JOB_SECONDARY_STATUS_COMPLETED.to_string(),
        failure_reason: None,
        published_document: Some(published),
        evaluated_datasets: declared.dataset_arns.clone(),
    }
}

/// The folder one job's output sits in under the declared output location.
fn evaluation_folder(output: &S3Location, job_name: &str) -> S3Location {
    // The output path is a PREFIX, so a value that already ends in the Amazon S3 delimiter
    // gains no second one and a bucket named with no prefix at all gains no leading one.
    let prefix = match output.key.as_str() {
        "" => String::new(),
        key if key.ends_with('/') => key.to_string(),
        key => format!("{key}/"),
    };
    S3Location {
        bucket: output.bucket.clone(),
        key: format!("{prefix}{EVALUATION_FOLDER}/{job_name}"),
    }
}

/// One object of a job's own output, under the folder [`evaluation_folder`] resolved.
fn object_under(folder: &S3Location, file: &str) -> S3Location {
    S3Location {
        bucket: folder.bucket.clone(),
        key: format!("{}/{file}", folder.key),
    }
}

/// The configuration document a completed job REPUBLISHES: the document it was created with,
/// plus the metadata document this run wrote.
///
/// Only the metadata is added, because the metadata document is where everything else about
/// the run is stated ([`metadata_document`]): a client reads `MetadataS3Uri` off `DescribeJob`
/// and fetches that one document for the reports.
fn published_document(document: &str, metadata_uri: &str) -> String {
    let mut parsed = document_object(document);
    let members = parsed.as_object_mut().expect("a JSON object");
    members.insert(
        METADATA_S3_URI.to_string(),
        ::serde_json::Value::String(metadata_uri.to_string()),
    );
    parsed.to_string()
}

/// The metadata document one run writes at its `MetadataS3Uri`: the configuration the job
/// republishes, the job it belongs to, and the reports this run wrote.
///
/// It names the JOB itself — the ARN this service minted for it, its name and the workload its
/// category runs — so a client holding only the document can tell which job's product it is
/// reading, and the reports it names are the objects this run actually wrote.
fn metadata_document(
    job: EvaluatedJob<'_>,
    published: &str,
    record_level: &S3Location,
    aggregate: &S3Location,
) -> String {
    let mut parsed = document_object(published);
    let members = parsed.as_object_mut().expect("a JSON object");
    members.insert(
        JOB_ARN.to_string(),
        ::serde_json::Value::String(job.arn.to_string()),
    );
    members.insert(
        JOB_METADATA_NAME.to_string(),
        ::serde_json::Value::String(job.name.to_string()),
    );
    members.insert(
        JOB_METADATA_TYPE.to_string(),
        ::serde_json::Value::String(job.category.to_string()),
    );
    members.insert(
        REPORTS.to_string(),
        ::serde_json::json!({
            RECORD_LEVEL: [record_level.uri()],
            AGGREGATE: [aggregate.uri()],
        }),
    );
    parsed.to_string()
}

/// `document` as the JSON OBJECT its properties are read and written on: a document that is
/// not one carries no properties at all, so the one this run writes starts empty.
fn document_object(document: &str) -> ::serde_json::Value {
    match ::serde_json::from_str::<::serde_json::Value>(document) {
        Ok(parsed) if parsed.is_object() => parsed,
        _ => ::serde_json::Value::Object(::serde_json::Map::new()),
    }
}

/// One record of a dataset: the columns it carries, by name.
///
/// A record is one line of a dataset object: a JSON object whose members are its columns, and
/// otherwise the line's own text, which is the value of whichever column an operation reads —
/// a dataset of one text column per line carries its records that way.
#[derive(Debug, Clone)]
struct Record {
    /// The record's own members as the dataset holds them, for a record that names its
    /// columns, and empty for one that names none.
    members: ::serde_json::Map<String, ::serde_json::Value>,
    /// The record's whole text, for one that names no columns of its own.
    text: String,
}

impl Record {
    /// The value this record holds for `column`.
    fn value(&self, column: &str) -> String {
        self.members
            .get(column)
            .map_or_else(|| self.text.clone(), column_text)
    }

    /// The record as its own entry of the record-level report begins: the columns it carries,
    /// so each entry names the record its measurements were taken over.
    ///
    /// A record that names no columns of its own is reported under the columns the evaluation
    /// READ it as, each carrying the value the measurement was taken over.
    fn reported(&self, columns: &[String]) -> ::serde_json::Map<String, ::serde_json::Value> {
        if !self.members.is_empty() {
            return self.members.clone();
        }
        columns
            .iter()
            .map(|column| {
                (
                    column.clone(),
                    ::serde_json::Value::String(self.value(column)),
                )
            })
            .collect()
    }
}

/// The records of one dataset location, in the order Amazon S3 lists its objects and each
/// object holds its lines — or why the evaluation could not read them, which is the job's own
/// `FailureReason`.
///
/// `remaining_bytes` is what the whole run may still bring into this process
/// ([`MAX_RUN_INPUT_BYTES`]): it is spent as each object is read, so the budget bounds the
/// reads across datasets rather than per dataset.
#[allow(clippy::too_many_arguments)]
async fn dataset_records<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    client: &::aws_sdk_s3::Client,
    region: &str,
    role_arn: &str,
    partition: &str,
    dataset: &S3Location,
    remaining_bytes: &mut usize,
) -> Result<Vec<Record>, String> {
    let listed = client
        .list_objects_v2()
        .bucket(&dataset.bucket)
        .prefix(&dataset.key)
        .max_keys(i32::try_from(MAX_CHANNEL_OBJECTS).unwrap_or(i32::MAX))
        .send()
        .await;
    let objects: Vec<S3Location> = match listed {
        Ok(listed) => listed
            .contents()
            .iter()
            .filter_map(|object| object.key().map(str::to_string))
            // A key ending in the delimiter is a folder marker rather than data.
            .filter(|key| !key.ends_with('/'))
            .take(MAX_CHANNEL_OBJECTS)
            .map(|key| S3Location {
                bucket: dataset.bucket.clone(),
                key,
            })
            .collect(),
        // The listing is not a grant the work depends on: a location the role may read object
        // by object is read that way, so a listing that answered nothing leaves the object the
        // dataset named as the one to read.
        Err(_) => vec![dataset.clone()],
    };
    if objects.is_empty() {
        return Err(evaluation_failed(&format!(
            "no object was found at the dataset location {}",
            dataset.uri()
        )));
    }
    let mut records = Vec::new();
    for object in objects {
        // The read is authorized against both halves in force on it, per object — a prefix
        // resolves to concrete keys only when it is read.
        if let Some(detail) =
            object_read_refusal(engine, ctx, client, region, role_arn, partition, &object).await
        {
            return Err(evaluation_read_failed(&object.uri(), &detail));
        }
        let ceiling = MAX_OBJECT_BYTES.min(*remaining_bytes);
        if ceiling == 0 {
            break;
        }
        let bytes = read_object(client, &object, ceiling)
            .await
            .map_err(|detail| evaluation_read_failed(&object.uri(), &detail))?;
        *remaining_bytes = remaining_bytes.saturating_sub(bytes.len());
        records.extend(records_of(&bytes));
        if records.len() >= MAX_EVALUATED_RECORDS {
            break;
        }
    }
    Ok(records)
}

/// The records one dataset object holds: one per non-empty line (see [`Record`]).
fn records_of(bytes: &[u8]) -> Vec<Record> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(MAX_EVALUATED_RECORDS)
        .map(|line| {
            let members = ::serde_json::from_str::<::serde_json::Value>(line)
                .ok()
                .and_then(|parsed| parsed.as_object().cloned())
                .unwrap_or_default();
            Record {
                members,
                text: line.to_string(),
            }
        })
        .collect()
}

/// One column's value as text: a string column as it stands, any other JSON value as it is
/// written.
fn column_text(value: &::serde_json::Value) -> String {
    match value {
        ::serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// What an evaluation MEASURED: the records it read, the metric each operation computes, and
/// that metric's value for every one of those records.
#[derive(Debug, Clone)]
struct Measured {
    /// The records the evaluation read, in the order it read them: each entry of the
    /// record-level report names the record its measurements were taken over.
    records: Vec<Record>,
    /// The columns the evaluation read the records as, in the order the document declared
    /// them and each named once.
    columns: Vec<String>,
    /// One series per (operation, column) pair, in the order the document declared them.
    series: Vec<Series>,
}

/// One measured series: the operator that computed it, the column it ran over, the name the
/// reports carry it under and its value per record.
#[derive(Debug, Clone)]
struct Series {
    operator: String,
    column: String,
    metric: String,
    values: Vec<f64>,
}

/// Compute every declared operation over every record.
fn measure_records(operations: &[DeclaredOperation], records: &[Record]) -> Measured {
    let series: Vec<Series> = operations
        .iter()
        .flat_map(|operation| {
            operation.columns.iter().map(|column| Series {
                operator: operation.operator.clone(),
                column: column.clone(),
                metric: metric_name(&operation.operator, column),
                values: records
                    .iter()
                    .map(|record| measure(&operation.operator, &record.value(column)))
                    .collect(),
            })
        })
        .collect();
    let mut columns: Vec<String> = Vec::new();
    for column in operations.iter().flat_map(|operation| &operation.columns) {
        if !columns.contains(column) {
            columns.push(column.clone());
        }
    }
    Measured {
        records: records.to_vec(),
        columns,
        series,
    }
}

/// What one operator measures over one record's value.
///
/// [`WORD_COUNT_OPERATOR`] counts the whitespace-separated words of the value; no other
/// operator reaches here ([`run_evaluation_job`] fails the job for one).
fn measure(operator: &str, value: &str) -> f64 {
    match operator {
        WORD_COUNT_OPERATOR => value.split_whitespace().count() as f64,
        _ => 0.0,
    }
}

/// The name one operation's measurement is reported under: the data-quality prefix, the
/// operator and the column it ran over.
fn metric_name(operator: &str, column: &str) -> String {
    format!("dq_{operator}__{column}")
}

impl Measured {
    /// The record-level report: one JSON object per record of the dataset — the record's own
    /// columns, then every metric measured for it — one record per line.
    fn record_level_report(&self) -> String {
        let mut report = String::new();
        for (index, record) in self.records.iter().enumerate() {
            let mut line = record.reported(&self.columns);
            for series in &self.series {
                let Some(value) = series.values.get(index) else {
                    continue;
                };
                line.insert(series.metric.clone(), number(*value));
            }
            report.push_str(&::serde_json::Value::Object(line).to_string());
            report.push('\n');
        }
        report
    }

    /// The aggregate report: how many records the evaluation read, then each OPERATOR's own
    /// measurements summarised over them — one entry per column that operator ran over, naming
    /// the column and the metric the record-level report carries it by.
    ///
    /// An operator names the LIST of its summaries, because one operation can read several
    /// columns of the dataset and each of them is measured on its own.
    fn aggregate_report(&self) -> String {
        let mut report = ::serde_json::Map::new();
        report.insert(
            TOTAL_SAMPLES.to_string(),
            ::serde_json::Value::from(self.records.len()),
        );
        for series in &self.series {
            if report.contains_key(&series.operator) {
                continue;
            }
            let summaries: Vec<::serde_json::Value> = self
                .series
                .iter()
                .filter(|other| other.operator == series.operator)
                .map(Series::summary)
                .collect();
            report.insert(
                series.operator.clone(),
                ::serde_json::Value::Array(summaries),
            );
        }
        ::serde_json::Value::Object(report).to_string()
    }
}

impl Series {
    /// This series as the aggregate report carries it: what was measured, over which column,
    /// and the measurement itself summarised over every record.
    fn summary(&self) -> ::serde_json::Value {
        ::serde_json::json!({
            METRIC_SUMMARY_NAME: self.metric,
            COLUMN_SUMMARY_NAME: self.column,
            RESULT_SUMMARY_NAME: summarise(&self.values),
        })
    }
}

/// `values` summarised as a report carries one: the smallest and the largest value they took
/// and the mean of them, and zeroes for a measurement over no record at all.
///
/// The bounds are values the measurement itself took, so a count is reported as the whole
/// number it is; the mean is a RATIO of them and is reported as one.
fn summarise(values: &[f64]) -> ::serde_json::Value {
    if values.is_empty() {
        return ::serde_json::json!({ "min": 0, "max": 0, "mean": 0.0 });
    }
    let minimum = values.iter().copied().fold(f64::INFINITY, f64::min);
    let maximum = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let total: f64 = values.iter().sum();
    ::serde_json::json!({
        "min": number(minimum),
        "max": number(maximum),
        "mean": total / values.len() as f64,
    })
}

/// One measured value as the reports carry it: a whole number as an integer, since the
/// measurements that count things are whole, and anything else as the number it is.
fn number(value: f64) -> ::serde_json::Value {
    if value.fract() == 0.0 && value.is_finite() {
        return ::serde_json::Value::from(value as i64);
    }
    ::serde_json::Value::from(value)
}

/// How a job words a run that could not do its work: the class a failure of the caller's own
/// configuration carries, then what could not be done.
///
/// The same `ClientError:` class every other run of this service reports such a failure under
/// ([`super::processing_run`]), so one client parses them all.
#[must_use]
pub fn evaluation_failed(detail: &str) -> String {
    format!("ClientError: the evaluation could not run: {detail}")
}

/// How a job words a dataset object it could not read: the same class, the object and what
/// Amazon S3 answered about it.
#[must_use]
pub fn evaluation_read_failed(uri: &str, detail: &str) -> String {
    format!("ClientError: Data download failed:{detail} for the dataset object at {uri}")
}

/// How a job words a report it could not write.
#[must_use]
pub fn evaluation_write_failed(uri: &str, detail: &str) -> String {
    format!("ClientError: Data upload failed:{detail} for the report at {uri}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A configuration document declaring one `word_count` operation over a text column.
    fn document() -> String {
        ::serde_json::json!({
            "InputDataConfig": [{ "DatasetArn": "arn:aws:sagemaker:us-east-1:000000000000:hub-content/catalog/DataSet/rows" }],
            "OutputDataConfig": { "S3OutputPath": "s3://scorer-bucket/out/" },
            "EvaluationConfig": {
                "Operations": [{
                    "Operator": "word_count",
                    "Config": { "View": [{ "Role": "Text", "Column": "text" }] },
                }],
            },
        })
        .to_string()
    }

    /// RULE: the evaluation a document declares is read off its own properties, and a document
    /// that declares no operation at all declares no evaluation.
    #[test]
    fn the_declaration_is_read_out_of_the_configuration_document() {
        let declared = declared_evaluation(&document()).expect("the document declares one");
        assert_eq!(
            (
                declared.dataset_arns.len(),
                declared.s3_output_path.as_str(),
                declared.operations.len(),
            ),
            (1, "s3://scorer-bucket/out/", 1),
            "case a declared evaluation: got {declared:?}"
        );
        assert_eq!(
            (
                declared.operations[0].operator.as_str(),
                declared.operations[0].columns.as_slice(),
            ),
            ("word_count", ["text".to_string()].as_slice()),
            "case a declared operation: got {declared:?}"
        );

        // Rows differ along WHY a document declares no evaluation this service performs: the
        // fine-tuning workload a caller's own harness drives, a property that is not of the
        // form the schema gives it, an empty operation list and a document that is no JSON.
        let rows = [
            (
                "a fine-tuning document",
                ::serde_json::json!({
                    "AgentConfig": {}, "InputDataConfig": {}, "ModelPackageConfig": {},
                    "OutputDataConfig": {}, "TrainingConfig": {},
                })
                .to_string(),
            ),
            (
                "the schema's properties as empty objects",
                ::serde_json::json!({
                    "EvaluationConfig": {}, "InputDataConfig": {}, "OutputDataConfig": {},
                })
                .to_string(),
            ),
            (
                "a scalar where the configuration goes",
                ::serde_json::json!({ "EvaluationConfig": 4 }).to_string(),
            ),
            (
                "an empty operation list",
                ::serde_json::json!({ "EvaluationConfig": { "Operations": [] } }).to_string(),
            ),
            ("text that is no JSON", "not a document".to_string()),
        ];
        for (case, document) in rows {
            let declared = declared_evaluation(&document);
            assert!(
                declared.is_none(),
                "case {case:?}: expected no declared evaluation, got {declared:?}"
            );
        }
    }

    /// RULE: a record of a dataset is one line of its objects — a JSON object whose members are
    /// its columns, and otherwise the line's own text — and the measurement of a record is
    /// taken over the column the operation's view names.
    #[test]
    fn the_measurement_counts_the_words_of_the_named_column() {
        // Rows differ along the form the dataset's lines take and along the words a record
        // holds: several words, one word, and a line of another column beside the named one.
        let rows: [(&str, &str, &[f64]); 4] = [
            (
                "json lines",
                "{\"text\":\"the quick brown fox\"}\n{\"text\":\"two words\"}\n{\"text\":\"one\"}\n",
                &[4.0, 2.0, 1.0],
            ),
            (
                "plain text lines",
                "the quick brown fox\njumps over the lazy dog\n",
                &[4.0, 5.0],
            ),
            (
                "a second column beside the named one",
                "{\"id\":1,\"text\":\"seven words make up this short sentence\"}\n",
                &[7.0],
            ),
            ("blank lines only", "\n   \n", &[]),
        ];
        let operations = [DeclaredOperation {
            operator: WORD_COUNT_OPERATOR.to_string(),
            columns: vec!["text".to_string()],
        }];
        for (case, body, expected) in rows {
            let records = records_of(body.as_bytes());
            let measured = measure_records(&operations, &records);
            let values = measured
                .series
                .first()
                .map(|series| series.values.clone())
                .unwrap_or_default();
            assert_eq!(
                values.as_slice(),
                expected,
                "case {case:?}: expected the word counts of each record, got {values:?}"
            );
            assert_eq!(
                measured.records.len(),
                expected.len(),
                "case {case:?}: expected one record per line, got {}",
                measured.records.len()
            );
        }
    }

    /// RULE: the reports state what was measured — one record-level line per record carrying
    /// the metric named for the operator and the column, and an aggregate counting the records
    /// and summarising each operator over them.
    #[test]
    fn the_reports_state_what_was_measured() {
        let records = records_of(
            b"{\"text\":\"the quick brown fox\"}\n{\"text\":\"two words\"}\n{\"text\":\"one\"}\n",
        );
        let operations = [DeclaredOperation {
            operator: WORD_COUNT_OPERATOR.to_string(),
            columns: vec!["text".to_string()],
        }];
        let measured = measure_records(&operations, &records);

        let lines: Vec<::serde_json::Value> = measured
            .record_level_report()
            .lines()
            .map(|line| ::serde_json::from_str(line).expect("each line is a JSON object"))
            .collect();
        assert_eq!(
            lines,
            vec![
                ::serde_json::json!({ "text": "the quick brown fox", "dq_word_count__text": 4 }),
                ::serde_json::json!({ "text": "two words", "dq_word_count__text": 2 }),
                ::serde_json::json!({ "text": "one", "dq_word_count__text": 1 }),
            ],
            "case the record-level report: expected one line per record, naming the record and \
             what was measured over it"
        );

        let aggregate: ::serde_json::Value =
            ::serde_json::from_str(&measured.aggregate_report()).expect("the aggregate is JSON");
        assert_eq!(
            aggregate[TOTAL_SAMPLES],
            ::serde_json::json!(3),
            "case the aggregate report: total_samples, got {aggregate}"
        );
        assert_eq!(
            aggregate[WORD_COUNT_OPERATOR],
            ::serde_json::json!([{
                "metric": "dq_word_count__text",
                "column": "text",
                "result": { "min": 1, "max": 4, "mean": 2.3333333333333335 },
            }]),
            "case the aggregate report: the operator's summary, got {aggregate}"
        );
    }

    /// RULE: a completed job republishes its own configuration document with the metadata this
    /// run wrote, and that metadata names the job and both reports — under the declared output
    /// path, in the job's own folder.
    #[test]
    fn the_republished_document_names_the_metadata_and_the_reports() {
        // Rows differ along the shape of the declared output path: a prefix with a trailing
        // delimiter, one without, and a bucket root.
        let rows = [
            ("a trailing delimiter", "s3://scorer-bucket/out/", "out/"),
            ("no trailing delimiter", "s3://scorer-bucket/out", "out/"),
            ("the bucket root", "s3://scorer-bucket", ""),
        ];
        let job = EvaluatedJob {
            name: "quality-1",
            arn: "arn:aws:sagemaker:us-east-1:000000000000:job/DataQualityEvaluation/quality-1",
            category: "DataQualityEvaluation",
            role_arn: "arn:aws:iam::000000000000:role/execution",
            document: "",
        };
        for (case, declared_path, prefix) in rows {
            let output = export_output_location(declared_path).expect("an Amazon S3 location");
            let folder = evaluation_folder(&output, job.name);
            let metadata = object_under(&folder, METADATA_FILE);
            let record_level = object_under(&folder, RECORD_LEVEL_FILE);
            let aggregate = object_under(&folder, AGGREGATE_FILE);
            let expected = format!("s3://scorer-bucket/{prefix}{EVALUATION_FOLDER}/quality-1");
            assert_eq!(
                metadata.uri(),
                format!("{expected}/{METADATA_FILE}"),
                "case {case:?}: the metadata object's key"
            );

            let declared = document();
            let published = published_document(&declared, &metadata.uri());
            let parsed: ::serde_json::Value =
                ::serde_json::from_str(&published).expect("the republished document is JSON");
            assert_eq!(
                parsed[METADATA_S3_URI],
                ::serde_json::json!(metadata.uri()),
                "case {case:?}: the republished MetadataS3Uri, got {published}"
            );
            // Everything the create declared is still there: the document is republished, not
            // replaced.
            assert_eq!(
                parsed[EVALUATION_CONFIG],
                ::serde_json::from_str::<::serde_json::Value>(&declared).expect("JSON")
                    [EVALUATION_CONFIG],
                "case {case:?}: the declared evaluation must survive, got {published}"
            );

            let written = metadata_document(
                EvaluatedJob {
                    document: &declared,
                    ..job
                },
                &published,
                &record_level,
                &aggregate,
            );
            let metadata_body: ::serde_json::Value =
                ::serde_json::from_str(&written).expect("the metadata document is JSON");
            assert_eq!(
                (
                    metadata_body[JOB_ARN].as_str(),
                    metadata_body[JOB_METADATA_NAME].as_str(),
                    metadata_body[JOB_METADATA_TYPE].as_str(),
                    metadata_body[METADATA_S3_URI].as_str(),
                ),
                (
                    Some(job.arn),
                    Some(job.name),
                    Some(job.category),
                    Some(metadata.uri().as_str()),
                ),
                "case {case:?}: the metadata must name the job it belongs to, got {written}"
            );
            assert_eq!(
                metadata_body[REPORTS],
                ::serde_json::json!({
                    RECORD_LEVEL: [format!("{expected}/{RECORD_LEVEL_FILE}")],
                    AGGREGATE: [format!("{expected}/{AGGREGATE_FILE}")],
                }),
                "case {case:?}: the reports the metadata names, got {written}"
            );
        }
    }

    /// RULE: the job records itself on the dataset it evaluated — one `JobMetadata` entry
    /// naming the job and the workload it ran — beside whatever that document already carried,
    /// and once however often the same job is recorded.
    #[test]
    fn the_dataset_document_records_the_job_that_ran_over_it() {
        let dataset = ::serde_json::json!({
            "DatasetFileFormat": "Custom",
            "DatasetType": "BYOD",
            "DatasetS3Bucket": "corpus-bucket",
            "DatasetS3Prefix": "corpus/input",
        })
        .to_string();
        let named = document_naming_job(&dataset, "quality-1", "DataQualityEvaluation");
        let twice = document_naming_job(&named, "quality-1", "DataQualityEvaluation");
        let parsed: ::serde_json::Value = ::serde_json::from_str(&twice).expect("JSON");
        assert_eq!(
            parsed[JOB_METADATA],
            ::serde_json::json!([{ "JobName": "quality-1", "JobType": "DataQualityEvaluation" }]),
            "case a job recorded twice: expected one entry, got {twice}"
        );
        assert_eq!(
            parsed[DATASET_S3_BUCKET],
            ::serde_json::json!("corpus-bucket"),
            "case a recorded job: the dataset's own properties must survive, got {twice}"
        );
        // A second job over the same dataset is a second entry.
        let both = document_naming_job(&twice, "quality-2", "DataQualityEvaluation");
        assert_eq!(
            ::serde_json::from_str::<::serde_json::Value>(&both).expect("JSON")[JOB_METADATA]
                .as_array()
                .map(Vec::len),
            Some(2),
            "case two jobs: expected an entry each, got {both}"
        );
        // Where the dataset's own location is declared is where the evaluation reads it.
        let location = dataset_location(&dataset).expect("the dataset declares a location");
        assert_eq!(
            (location.bucket.as_str(), location.key.as_str()),
            ("corpus-bucket", "corpus/input"),
            "case the dataset's location: got {location:?}"
        );
    }
}
