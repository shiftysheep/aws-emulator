// SPDX-License-Identifier: CC0-1.0

//! @op CreateParallelData
//!
//! Reads the parallel data input file the declared `ParallelDataConfig` names
//! out of this account's object store, parses it, and stores one parallel data
//! record — which `GetParallelData`, `ListParallelData` and `DeleteParallelData`
//! then read back.
//!
//! The import is ASYNCHRONOUS: the call answers the resource
//! [`STATUS_CREATING`](crate::state::parallel_data::STATUS_CREATING) and the
//! clock owes it `ACTIVE` one phase later, so a caller that reads straight
//! afterwards sees that transient status. A file the service cannot read as
//! parallel data leaves the resource `FAILED` with its own account of why; an
//! `S3Uri` the object store serves nothing at is refused by this call itself,
//! before any resource exists.
//!
//! The stored shapes, the quotas and everything a read reports by live in
//! [`crate::state::parallel_data`].
//!
//! ---
//!
//! # Modeled contract for `CreateParallelData`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/smithy-model/com-amazonaws-translate-awsshinefrontendservice-20170701.json")
//! ```
//!
//! Creates a parallel data resource in Amazon Translate by importing an input file from
//! Amazon S3. Parallel data files contain examples that show how you want segments of text
//! to be translated. By adding parallel data, you can influence the style, tone, and word
//! choice in your translation output.
//!
//! ## Input
//!
//! * `ClientToken` (ClientTokenString, len 1..64, pattern ^[a-zA-Z0-9-]+$, @idempotencyToken)
//!   **required** — A unique identifier for the request. This token is automatically
//!   generated when you use Amazon Translate through an AWS SDK.
//! * `Description` (Description, len 0..256, pattern ^[\P{M}\p{M}]{0,256}$) — A custom
//!   description for the parallel data resource in Amazon Translate.
//! * `EncryptionKey` (EncryptionKey) — The encryption key used to encrypt this object.
//! * `Name` (ResourceName, len 1..256, pattern ^([A-Za-z0-9-]_?)+$) **required** — A custom
//!   name for the parallel data resource in Amazon Translate. You must assign a name that is
//!   unique in the account and region.
//! * `ParallelDataConfig` (ParallelDataConfig) **required** — Specifies the format and S3
//!   location of the parallel data input file.
//! * `Tags` (TagList, len 0..200) — Tags to be associated with this resource. A tag is a
//!   key-value pair that adds metadata to a resource. Each tag key for the resource must be
//!   unique. For more information, see Tagging your resources.
//!
//! ## Output
//!
//! * `Name` (ResourceName, len 1..256, pattern ^([A-Za-z0-9-]_?)+$) — The custom name that
//!   you assigned to the parallel data resource.
//! * `Status` (ParallelDataStatus, one of: ACTIVE | CREATING | DELETING | FAILED | UPDATING)
//!   — The status of the parallel data resource. When the resource is ready for you to use,
//!   the status is ACTIVE.
//!
//! ## Errors
//!
//! * `ConcurrentModificationException` (HTTP 409) — Another modification is being made. That
//!   modification must complete before you can make your change.
//! * `ConflictException` (HTTP 409) — There was a conflict processing the request. Try your
//!   request again.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `InvalidParameterValueException` (HTTP 400) — The value of the parameter is not valid.
//!   Review the value of the parameter you are using to correct it, and then retry your
//!   operation.
//! * `InvalidRequestException` (HTTP 400) — The request that you made is not valid. Check
//!   your request to determine why it's not valid and then retry the request.
//! * `LimitExceededException` (HTTP 400) — The specified limit has been exceeded. Review your
//!   request and retry it with a quantity below the stated limit.
//! * `TooManyRequestsException` (HTTP 429) — You have made too many requests within a short
//!   period of time. Wait for a short time and then try your request again.
//! * `TooManyTagsException` (HTTP 400) — You have added too many tags to this resource. The
//!   maximum is 50 tags.

#[allow(unused_imports)]
use super::types::*;

use crate::state::input_files::parse_rows;
use crate::state::parallel_data::{
    imported_record, input_bucket_not_found, input_file_too_large, limits,
    materialise_due_statuses, parallel_data_arn, read_input_file, store_auxiliary_report,
    too_many_records, MAX_RECORDS, MAX_STORED_PARALLEL_DATA,
};
use crate::state::{
    named_key, request_region, service_state, take_key_grant, too_many_tags,
    unable_to_create_grant, MAX_TAGS_PER_RESOURCE,
};

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateParallelDataError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-translate-awsshinefrontendservice-20170701.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateParallelDataError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.translate#CreateParallelData")]
#[derive(Debug)]
pub enum CreateParallelDataErrorModeled {
    ConcurrentModificationException(ConcurrentModificationException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    InvalidParameterValueException(InvalidParameterValueException),
    InvalidRequestException(InvalidRequestException),
    LimitExceededException(LimitExceededException),
    TooManyRequestsException(TooManyRequestsException),
    TooManyTagsException(TooManyTagsException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_parallel_data::CreateParallelDataError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateParallelDataError = crate::scaffolded::Scaffolded<CreateParallelDataErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateParallelDataErrorModeled> for CreateParallelDataError {
    fn from(modeled: CreateParallelDataErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateParallelData` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateParallelData<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateParallelData<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateParallelData<Eng>
{
    type Input = CreateParallelDataInput;
    type Output = CreateParallelDataOutput;
    type Error = CreateParallelDataError;

    const NAME: &'static str = "CreateParallelData";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_PARALLEL_DATA_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_PARALLEL_DATA_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = service_state(&*self.engine).ok_or_else(|| {
            CreateParallelDataErrorModeled::InternalServerException(InternalServerException {
                message: Some("the parallel data store is unavailable".to_string()),
            })
        })?;
        let region = request_region(ctx.parts());
        let now = ::std::time::SystemTime::now();

        if input
            .tags
            .as_ref()
            .is_some_and(|requested| requested.len() > MAX_TAGS_PER_RESOURCE)
        {
            return Err(CreateParallelDataErrorModeled::TooManyTagsException(
                too_many_tags(&parallel_data_arn(&region, &input.name)),
            )
            .into());
        }

        // A repeated submission of one `ClientToken` ("a unique identifier for
        // the request") names the resource that submission already created
        // rather than creating a second one, and a name this account already
        // holds under another token is this create's modelled conflict.
        {
            let mut store = state.lock();
            materialise_due_statuses(&mut store, now);
            if let Some(record) = store.parallel_data.get(&input.name) {
                if record.client_token == input.client_token {
                    return Ok(CreateParallelDataOutput {
                        name: Some(record.name.clone()),
                        status: Some(record.status.clone()),
                    });
                }
                return Err(CreateParallelDataErrorModeled::ConflictException(
                    ConflictException {
                        message: Some(
                            "There was a conflict processing the request. Try your request again."
                                .to_string(),
                        ),
                    },
                )
                .into());
            }
            // A new name grows the store, which only a caller's delete ever
            // shrinks, so the account's quota is checked before the object is
            // even read.
            if store.parallel_data.len() >= MAX_STORED_PARALLEL_DATA {
                return Err(CreateParallelDataErrorModeled::LimitExceededException(
                    LimitExceededException {
                        message: Some(format!(
                            "This account already holds the maximum of \
                             {MAX_STORED_PARALLEL_DATA} parallel data resources. Review your \
                             request and retry it with a quantity below the stated limit."
                        )),
                    },
                )
                .into());
            }
        }

        // The resource's data is sealed under the key the request named, and
        // this service may only encrypt under that key once KMS has authorized
        // it to: the grant is taken BEFORE anything is stored, so a key KMS will
        // not grant on leaves no resource behind
        // (`crate::state::customer_key`).
        let mut key_grant = None;
        if let Some(key) = named_key(input.encryption_key.as_ref()) {
            let arn = parallel_data_arn(&region, &input.name);
            match take_key_grant(ctx, &region, key, &input.name, &arn).await {
                Ok(taken) => key_grant = taken,
                Err(cause) => {
                    ::tracing::info!(
                        kms_key = ?key,
                        cause = %cause,
                        "no grant could be taken on the key this create names, so no parallel \
                         data resource was created"
                    );
                    return Err(
                        CreateParallelDataErrorModeled::InvalidParameterValueException(
                            unable_to_create_grant(key),
                        )
                        .into(),
                    );
                }
            }
        }

        // The object the declaration names is read BEFORE anything is stored:
        // an `S3Uri` this account's object store serves nothing at is this
        // call's own refusal, so no resource is created for a file that is not
        // there.
        let s3_uri = input
            .parallel_data_config
            .s3_uri
            .clone()
            .unwrap_or_default();
        let file = match read_input_file(ctx, &region, &s3_uri).await {
            Ok(file) => file,
            Err(Some(bytes)) => {
                return Err(CreateParallelDataErrorModeled::LimitExceededException(
                    input_file_too_large(bytes),
                )
                .into())
            }
            Err(None) => {
                return Err(CreateParallelDataErrorModeled::InvalidRequestException(
                    input_bucket_not_found(),
                )
                .into())
            }
        };

        // The parse is bounded by the size check the read already made, but it
        // is still the largest piece of work one request asks for: yield first,
        // so a timeout or a cancellation has a point to land on.
        ::tokio::task::yield_now().await;
        let format = input
            .parallel_data_config
            .format
            .clone()
            .unwrap_or_default();
        let parsed = parse_rows(&file, &format, limits());
        if parsed
            .as_ref()
            .is_ok_and(|parsed| parsed.entries.len() > MAX_RECORDS)
        {
            return Err(
                CreateParallelDataErrorModeled::LimitExceededException(too_many_records()).into(),
            );
        }

        let warnings = parsed
            .as_ref()
            .map(|parsed| parsed.warnings.clone())
            .unwrap_or_default();
        let sealing_key =
            named_key(input.encryption_key.as_ref()).map(ToString::to_string);
        let record = imported_record(
            &region,
            &input.name,
            input.description,
            &input.parallel_data_config,
            input.encryption_key,
            key_grant,
            &input.client_token,
            input.tags.unwrap_or_default(),
            now,
            parsed.as_ref().map_err(String::as_str),
        );
        let reported = (record.name.clone(), record.status.clone());
        state
            .lock()
            .parallel_data
            .insert(record.name.clone(), record);

        // The file the resource's auxiliary location names is a real object of
        // this account's object store, which the import is what puts there —
        // sealed under the key the request named for this resource.
        store_auxiliary_report(
            ctx,
            &region,
            &reported.0,
            &warnings,
            sealing_key.as_deref(),
        )
        .await;

        Ok(CreateParallelDataOutput {
            name: Some(reported.0),
            status: Some(reported.1),
        })
    }
}
