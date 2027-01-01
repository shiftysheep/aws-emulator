// SPDX-License-Identifier: CC0-1.0

//! The PARALLEL DATA resources this service holds: what `CreateParallelData`
//! imports, what `GetParallelData` and `ListParallelData` report, and what
//! `DeleteParallelData` takes away.
//!
//! "Creates a parallel data resource in Amazon Translate by importing an input
//! file from Amazon S3. Parallel data files contain examples that show how you
//! want segments of text to be translated"
//! (`smithy_query operation=CreateParallelData`), so the resource is built from
//! an object of the CALLER's own bucket rather than from bytes the request
//! carries: the import reads that object over the in-process callback into this
//! same emulator, exactly as a batch translation job reads its documents, and
//! everything the resource reports — the languages, the record and character
//! counts, the status, the location its input file is announced at — is derived
//! from what was read.
//!
//! The file has the same shape a custom terminology's has — a first row naming
//! the language of each column, every later row one translation example — so it
//! is read by this service's one reading of such a file
//! ([`super::input_files`]), under this resource's own quotas.
//!
//! ## What the status is
//!
//! "The status of the parallel data resource. When the parallel data is ready
//! for you to use, the status is `ACTIVE`" (`ParallelDataProperties$Status`),
//! and a create answers [`STATUS_CREATING`]. So the resource is CREATING for
//! [`IMPORT_SPAN`] after the call that created it and ACTIVE from then on: the
//! instant it becomes active is stored on the record and every read
//! materialises the transition the clock has already made due
//! ([`materialise_due_statuses`]) rather than a read moving it on.
//!
//! A file this service could not read as parallel data leaves the resource
//! [`STATUS_FAILED`] with that service's own account of why in its `Message`,
//! which is terminal: nothing is going to make it active.

use std::time::{Duration, SystemTime};

use super::terminology_files::{
    ensure_bucket, presigned_object_location, store_object, withdraw_object,
};
use super::{
    batch_translation::parse_s3_uri, timestamp,
    ComAmazonawsTranslateAwsshinefrontendservice20170701State,
};
use crate::ops::types::{
    EncryptionKey, InvalidRequestException, LimitExceededException, ParallelDataConfig,
    ParallelDataDataLocation, ParallelDataProperties, ResourceNotFoundException, Tag,
};

/// `ParallelDataStatus`'s five values (`smithy_query shape=ParallelDataStatus`).
pub const STATUS_CREATING: &str = "CREATING";
pub const STATUS_UPDATING: &str = "UPDATING";
pub const STATUS_ACTIVE: &str = "ACTIVE";
pub const STATUS_DELETING: &str = "DELETING";
pub const STATUS_FAILED: &str = "FAILED";

/// How long a created parallel data resource reports [`STATUS_CREATING`] before
/// the clock owes it [`STATUS_ACTIVE`].
///
/// The import is asynchronous — the create answers the resource CREATING — so a
/// caller that acts straight after the call sees that transient status and the
/// state errors that go with it; the span is this emulator's own phase rather
/// than a duration Amazon Translate documents.
pub const IMPORT_SPAN: Duration = Duration::from_secs(3);

/// The `<type>` segment of a parallel data resource's ARN, as that service
/// names one (`arn:aws:translate:<region>:<account>:parallel-data/<name>`).
const PARALLEL_DATA_ARN_PATH: &str = "parallel-data";

/// The marker this listing's opaque `NextToken` carries, so a cursor one
/// listing issued does not resume another ([`super::TERMINOLOGY_PAGE_TOKEN`] is
/// the custom terminologies').
pub const PARALLEL_DATA_PAGE_TOKEN: &str = "parallel-data:";

/// How many parallel data resources this store holds, which is the documented
/// quota for parallel data resources per account per Region (1,000).
///
/// The store only ever shrinks on a caller's `DeleteParallelData`, so without
/// this bound a caller looping on create grows it until the host runs out of
/// memory; with it, that caller meets the modelled quota instead.
pub const MAX_STORED_PARALLEL_DATA: usize = 1_000;

/// The largest input file this emulator reads out of object storage and parses
/// for one parallel data resource.
///
/// This is the emulator's OWN bound on the work one request asks for, not a
/// quota Amazon Translate publishes: the object is caller-sized and both the
/// read and the parse grow with it. It is applied to the size object storage
/// REPORTS for the object, before a byte of it is fetched.
pub const MAX_INPUT_FILE_BYTES: usize = 10 * 1024 * 1024;

/// How many translation examples one resource may declare, on the same footing
/// as [`MAX_INPUT_FILE_BYTES`]: the emulator's own bound on one parse.
pub const MAX_RECORDS: usize = 10_000;

/// The longest text one translation example's cell may carry, on the same
/// footing: a row holding a longer one is counted as skipped rather than read.
pub const MAX_RECORD_TEXT_CHARS: usize = 10_000;

/// The repository a parallel data resource's input file lives in, as
/// `ParallelDataDataLocation$RepositoryType` names it: the caller's own object
/// store, which this emulator serves.
const REPOSITORY_TYPE_S3: &str = "S3";

/// One stored parallel data resource.
///
/// The translation examples themselves are NOT held: no operation of this
/// service reports one back — what a read answers is the languages the file
/// declared, the counts the import computed and the location the file is at —
/// so the record holds what is reported and nothing else.
#[derive(Debug, Clone)]
pub struct ParallelData {
    pub name: String,
    pub description: Option<String>,
    pub arn: String,
    /// The status the resource reports, once the clock has been applied to it
    /// ([`materialise_due_statuses`]).
    pub status: String,
    /// Amazon Translate's own account of the resource, which a FAILED import is
    /// what fills in.
    pub message: Option<String>,
    pub source_language_code: String,
    pub target_language_codes: Vec<String>,
    pub s3_uri: String,
    pub format: String,
    pub encryption_key: Option<EncryptionKey>,
    /// The grant this service holds on [`ParallelData::encryption_key`]'s key,
    /// for a resource whose create took one — the authorization that lets this
    /// service seal the resource's files under that key, retired again when the
    /// resource is deleted.
    pub key_grant: Option<super::customer_key::KeyGrant>,
    pub imported_data_size: i64,
    pub imported_record_count: i64,
    pub failed_record_count: i64,
    pub skipped_record_count: i64,
    pub created_at: SystemTime,
    pub last_updated_at: SystemTime,
    /// When the clock owes this resource [`STATUS_ACTIVE`]; `None` for one that
    /// will never reach it (a failed import).
    pub active_at: Option<SystemTime>,
    /// The `ClientToken` the create carried, so a repeated submission of one
    /// token names the resource it already created rather than a second one.
    pub client_token: String,
    pub tags: Vec<Tag>,
}

/// `arn:aws:translate:{region}:{account}:parallel-data/{name}`.
pub fn parallel_data_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_SERVICE,
        region,
        &format!("{PARALLEL_DATA_ARN_PATH}/{name}"),
    )
}

/// The stored resource as the `ParallelDataProperties` every read reports it by.
pub fn parallel_data_properties(record: &ParallelData) -> ParallelDataProperties {
    ParallelDataProperties {
        name: Some(record.name.clone()),
        arn: Some(record.arn.clone()),
        description: record.description.clone(),
        status: Some(record.status.clone()),
        source_language_code: Some(record.source_language_code.clone()),
        target_language_codes: Some(record.target_language_codes.clone()),
        parallel_data_config: Some(ParallelDataConfig {
            s3_uri: Some(record.s3_uri.clone()),
            format: Some(record.format.clone()),
        }),
        message: record.message.clone(),
        imported_data_size: Some(record.imported_data_size),
        imported_record_count: Some(record.imported_record_count),
        failed_record_count: Some(record.failed_record_count),
        skipped_record_count: Some(record.skipped_record_count),
        encryption_key: record.encryption_key.clone(),
        created_at: Some(timestamp(record.created_at)),
        last_updated_at: Some(timestamp(record.last_updated_at)),
        latest_update_attempt_status: None,
        latest_update_attempt_at: None,
    }
}

/// Move every stored resource the CLOCK already owes a status change on to the
/// status it is due, as of `now`.
///
/// This is what a read calls before it reports: the transition from
/// [`STATUS_CREATING`] to [`STATUS_ACTIVE`] was owed at the instant
/// [`ParallelData::active_at`] names whether or not anybody asked, so
/// materialising it is not a read changing what a later caller sees — it is the
/// read reporting what the clock had already settled.
pub fn materialise_due_statuses(
    store: &mut ComAmazonawsTranslateAwsshinefrontendservice20170701State,
    now: SystemTime,
) {
    for record in store.parallel_data.values_mut() {
        if record.status != STATUS_CREATING && record.status != STATUS_UPDATING {
            continue;
        }
        if record.active_at.is_some_and(|due| now >= due) {
            record.status = STATUS_ACTIVE.to_string();
        }
    }
}

/// The `ResourceNotFoundException` a parallel data operation answers for a name
/// this account holds no resource under.
///
/// Fixed text, naming no value of the request: the name the caller asked for is
/// already in its own request.
pub fn parallel_data_not_found() -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some("INVALID_REQUEST: Parallel Data does not exist.".to_string()),
    }
}

/// The `InvalidRequestException` a create whose declared `S3Uri` names an
/// object this account's object store does not serve is refused with.
///
/// One wording for the one condition, whichever of the two reasons the object
/// could not be read — the bucket is not there, or it holds no such key.
pub fn input_bucket_not_found() -> InvalidRequestException {
    InvalidRequestException {
        message: Some(
            "INPUT_BUCKET_NOT_FOUND: The provided input S3 bucket does not exist.".to_string(),
        ),
    }
}

/// The `LimitExceededException` a request whose input file is larger than
/// [`MAX_INPUT_FILE_BYTES`] is refused with.
pub fn input_file_too_large(bytes: usize) -> LimitExceededException {
    LimitExceededException {
        message: Some(format!(
            "The parallel data input file is {bytes} bytes, which exceeds the maximum of \
             {MAX_INPUT_FILE_BYTES} bytes. Review your request and retry it with a quantity \
             below the stated limit."
        )),
    }
}

/// The `LimitExceededException` a request whose input file declares more
/// examples than [`MAX_RECORDS`] is refused with.
pub fn too_many_records() -> LimitExceededException {
    LimitExceededException {
        message: Some(format!(
            "The parallel data input file declares more than {MAX_RECORDS} records. Review your \
             request and retry it with a quantity below the stated limit."
        )),
    }
}

/// Where the resource's input file is reported from: the caller's OWN object,
/// presigned against the endpoint this emulator was reached on.
///
/// "The Amazon S3 location of the parallel data input file. The location is
/// returned as a presigned URL to that has a 30-minute expiration"
/// (`smithy_query shape=ParallelDataDataLocation member=Location`) — and the
/// object the import read is exactly the one the declaration named, so the
/// announced address names that object rather than a copy of it.
pub fn data_location(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    record: &ParallelData,
) -> Option<ParallelDataDataLocation> {
    let location = parse_s3_uri(&record.s3_uri)?;
    Some(ParallelDataDataLocation {
        repository_type: REPOSITORY_TYPE_S3.to_string(),
        location: presigned_object_location(ctx, &location.bucket, &location.prefix),
    })
}

/// The bucket this service keeps one Region's parallel data AUXILIARY reports
/// in — the file "that provides any errors or warnings that were produced by
/// your input file".
///
/// Per-account and per-region, because a parallel data resource is a regional
/// resource of one account, exactly as the custom terminologies' bucket is.
#[must_use]
pub fn auxiliary_bucket(region: &str) -> String {
    format!(
        "translate-parallel-data-{}-{region}",
        ::engine::emulator_account_id()
    )
}

/// The key the auxiliary report of the parallel data resource `name` is held
/// under.
#[must_use]
pub fn auxiliary_object_key(name: &str) -> String {
    format!("{name}/{name}-auxiliary.csv")
}

/// The auxiliary location, which exists only for an import that had something
/// to report — one whose file held rows the service skipped, which is exactly
/// when [`store_auxiliary_report`] wrote that file.
pub fn auxiliary_data_location(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    record: &ParallelData,
) -> Option<ParallelDataDataLocation> {
    if record.skipped_record_count <= 0 {
        return None;
    }
    Some(ParallelDataDataLocation {
        repository_type: REPOSITORY_TYPE_S3.to_string(),
        location: presigned_object_location(
            ctx,
            &auxiliary_bucket(region),
            &auxiliary_object_key(&record.name),
        ),
    })
}

/// Read the input file the declared `S3Uri` names, out of this account's object
/// store.
///
/// `Err(None)` is "the object store serves nothing there" — the bucket is not
/// there or it holds no such key — which is the one condition
/// [`input_bucket_not_found`] words; `Err(Some(bytes))` is an object larger
/// than this emulator reads, carrying the size it reported.
///
/// The SIZE is read first and the bytes only afterwards, so an object past the
/// bound costs no buffering at all.
///
/// Call it with NO state guard held — it awaits.
pub async fn read_input_file(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    s3_uri: &str,
) -> Result<Vec<u8>, Option<usize>> {
    let location = parse_s3_uri(s3_uri).ok_or(None)?;
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    let reported = client
        .head_object()
        .bucket(&location.bucket)
        .key(&location.prefix)
        .send()
        .await
        .map_err(|error| {
            ::tracing::debug!(
                bucket = %location.bucket,
                key = %location.prefix,
                detail = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the parallel data input file could not be read"
            );
            None
        })?;
    let size = usize::try_from(reported.content_length().unwrap_or_default().max(0))
        .unwrap_or(usize::MAX);
    if size > MAX_INPUT_FILE_BYTES {
        return Err(Some(size));
    }
    let object = client
        .get_object()
        .bucket(&location.bucket)
        .key(&location.prefix)
        .send()
        .await
        .map_err(|_| None)?;
    let body = object.body.collect().await.map_err(|_| None)?.into_bytes();
    Ok(body.to_vec())
}

/// Store the auxiliary report the resource's own location names — one row per
/// warning the import produced, under a header row naming the columns — or take
/// a stale one back when this import had nothing to report.
///
/// Amazon Translate publishes no layout for this file, so it is reported the way
/// the input file itself is laid out: a delimited file whose first row names the
/// columns.
///
/// Object storage answering nothing says nothing about this service's record, so
/// a failed write is logged and the create still answers.
///
/// Call it with NO state guard held — it awaits.
pub async fn store_auxiliary_report(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    warnings: &[String],
    sealing_key: Option<&str>,
) {
    let bucket = auxiliary_bucket(region);
    let key = auxiliary_object_key(name);
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    if warnings.is_empty() {
        withdraw_object(&client, &bucket, &key).await;
        return;
    }
    ensure_bucket(&client, &bucket, region).await;
    store_object(
        &client,
        &bucket,
        &key,
        auxiliary_report(warnings),
        "text/csv",
        sealing_key,
    )
    .await;
}

/// Take the auxiliary report of a deleted resource back: the resource is gone,
/// so nothing is served where its location pointed.
///
/// Call it with NO state guard held — it awaits.
pub async fn withdraw_auxiliary_report(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) {
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    withdraw_object(
        &client,
        &auxiliary_bucket(region),
        &auxiliary_object_key(name),
    )
    .await;
}

/// The auxiliary file itself: one row per warning, under a header row.
fn auxiliary_report(warnings: &[String]) -> Vec<u8> {
    let mut writer = ::csv::Writer::from_writer(Vec::new());
    let mut rows: Vec<Vec<String>> = vec![vec!["Number".to_string(), "Warning".to_string()]];
    for (index, warning) in warnings.iter().enumerate() {
        rows.push(vec![(index + 1).to_string(), warning.clone()]);
    }
    for row in rows {
        if let Err(error) = writer.write_record(&row) {
            ::tracing::warn!(%error, "an auxiliary warning could not be rendered");
        }
    }
    writer.into_inner().unwrap_or_default()
}

/// The record one accepted import stores, built from what the file declared.
///
/// `imported` is `Ok` with the parse of a file this service could read, and
/// `Err` with its own account of a file it could not: the first reaches
/// [`STATUS_CREATING`] with the clock owing it [`STATUS_ACTIVE`], the second is
/// [`STATUS_FAILED`] and stays there.
#[allow(clippy::too_many_arguments)]
pub fn imported_record(
    region: &str,
    name: &str,
    description: Option<String>,
    config: &ParallelDataConfig,
    encryption_key: Option<EncryptionKey>,
    key_grant: Option<super::customer_key::KeyGrant>,
    client_token: &str,
    tags: Vec<Tag>,
    now: SystemTime,
    imported: Result<&super::input_files::ParsedRows, &str>,
) -> ParallelData {
    let (source_language_code, target_language_codes) = match imported {
        Ok(parsed) => match parsed.languages.split_first() {
            Some((source, targets)) => (
                (*source).to_string(),
                targets.iter().map(|code| (*code).to_string()).collect(),
            ),
            None => (String::new(), Vec::new()),
        },
        Err(_) => (String::new(), Vec::new()),
    };
    ParallelData {
        name: name.to_string(),
        description,
        arn: parallel_data_arn(region, name),
        status: match imported {
            Ok(_) => STATUS_CREATING.to_string(),
            Err(_) => STATUS_FAILED.to_string(),
        },
        message: imported.err().map(ToString::to_string),
        source_language_code,
        target_language_codes,
        s3_uri: config.s3_uri.clone().unwrap_or_default(),
        format: config.format.clone().unwrap_or_default(),
        encryption_key,
        key_grant,
        imported_data_size: imported.map_or(0, |parsed| counted_long(parsed.imported_characters())),
        imported_record_count: imported.map_or(0, |parsed| counted_long(parsed.entries.len())),
        failed_record_count: 0,
        skipped_record_count: imported.map_or(0, |parsed| counted_long(parsed.skipped)),
        created_at: now,
        last_updated_at: now,
        active_at: imported.is_ok().then(|| now + IMPORT_SPAN),
        client_token: client_token.to_string(),
        tags,
    }
}

/// A count as the `Long` members report it. Saturating rather than wrapping:
/// the parse is bounded by [`MAX_RECORDS`] and [`MAX_INPUT_FILE_BYTES`] first,
/// so the saturation is unreachable and only keeps the conversion total.
fn counted_long(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Everything a page of [`ParallelData`] records reports, keyed by name — the
/// shape `ListParallelData` answers.
pub type Page = (Vec<ParallelDataProperties>, Option<String>);

/// One page of the store's parallel data resources, resuming strictly after
/// `resume_after` and holding at most `page_size` entries.
///
/// Here rather than in the listing's own handler so the cursor the page hands
/// back and the order the records are walked in are stated once.
pub fn page(
    store: &ComAmazonawsTranslateAwsshinefrontendservice20170701State,
    resume_after: Option<&str>,
    page_size: usize,
) -> Page {
    let mut listed = Vec::new();
    let mut next_token = None;
    let mut last_included: Option<&str> = None;
    for (name, record) in &store.parallel_data {
        if resume_after.is_some_and(|last| name.as_str() <= last) {
            continue;
        }
        if listed.len() >= page_size {
            next_token = last_included
                .map(|name| super::encode_page_token(PARALLEL_DATA_PAGE_TOKEN, name));
            break;
        }
        listed.push(parallel_data_properties(record));
        last_included = Some(name.as_str());
    }
    (listed, next_token)
}

/// The parsing bounds one parallel data input file is read under.
pub fn limits() -> super::input_files::Limits {
    super::input_files::Limits {
        max_rows: MAX_RECORDS,
        max_cell_chars: MAX_RECORD_TEXT_CHARS,
    }
}

#[cfg(test)]
mod tests;
