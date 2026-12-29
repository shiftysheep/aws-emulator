// SPDX-License-Identifier: CC0-1.0

//! @op GetProjectDataRetentionStorage
//! Reports one project's stored retention storage record for a model provider, through the
//! same projection the write that stored it reported
//! ([`crate::state::data_retention_storage_view`]), and changes nothing.
//!
//! The three cases the model gives ONE error class and ONE status — "Returns
//! ResourceNotFoundException when the project does not exist, is not owned by the calling
//! account, or has no configuration" — are not one missing resource: a project
//! this account does not hold is reported absent as the project it is, while a project that
//! resolves and holds no record for the provider asked about reports the CONFIGURATION
//! absent ([`crate::state::RETENTION_STORAGE_CONFIGURATION_NOT_FOUND`]). An ARCHIVED project
//! still reports its record: the delete of the same family documents that "you can read the
//! archived project's stored configuration until Amazon Bedrock purges the project".
//!
//! ---
//!
//! # Modeled contract for `GetProjectDataRetentionStorage`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")
//! ```
//!
//! Returns a project's retention storage configuration for a model provider. Returns
//! ResourceNotFoundException when the project does not exist, is not owned by the calling
//! account, or has no configuration.
//!
//! ## Input
//!
//! * `modelProvider` (DataRetentionStorageModelProvider, one of: anthropic | openai)
//!   **required** — The model provider whose retention storage configuration is addressed by
//!   this request.
//! * `projectIdentifier` (ProjectIdentifier, len 1..2048, pattern
//!   ^([a-zA-Z0-9_-]+|arn:aws(-[^:]+)?:bedrock:[0-9a-z-]{1,20}:[0-9]{12}:project/[a-zA-Z0-9_-]+)$)
//!   **required** — The ID or ARN of a named project owned by the calling account in this AWS
//!   Region. The default project is not supported; use the account-level retention storage
//!   operations instead.
//!
//! ## Output
//!
//! * `kmsKeyStatus` (DataRetentionStorageResourceStatus, one of: access_denied | active |
//!   pending) — Validation state of the KMS key. Present only when storageDestination is
//!   customer_managed.
//! * `modelProvider` (DataRetentionStorageModelProvider, one of: anthropic | openai)
//!   **required** — Model provider this configuration applies to.
//! * `projectArn` (ProjectArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[0-9a-z-]{1,20}:[0-9]{12}:project/[a-zA-Z0-9_-]+$)
//!   **required** — ARN of the configured project.
//! * `s3BucketStatus` (DataRetentionStorageResourceStatus, one of: access_denied | active |
//!   pending) — Validation state of the bucket. Present only when storageDestination is
//!   customer_managed.
//! * `scope` (DataRetentionStorageScope, one of: account | organization | project)
//!   **required** — Scope addressed by the operation that returned this record.
//! * `storageConfiguration` (DataRetentionStorageConfiguration) — The stored destination and
//!   key. Present only when storageDestination is customer_managed.
//! * `storageDestination` (DataRetentionStorageDestination, one of: amazon_managed |
//!   customer_managed) **required** — Where this record delivers retained data.
//! * `updatedAt` (Timestamp) **required** — Time the stored record last changed.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The request is denied because of missing access
//!   permissions.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource Amazon Resource Name
//!   (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again.
//! * `ThrottlingException` (HTTP 429) — The number of requests exceeds the limit. Resubmit
//!   your request later.
//! * `ValidationException` (HTTP 400) — Input validation failed. Check your request
//!   parameters and retry the request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetProjectDataRetentionStorageError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetProjectDataRetentionStorageError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrock#GetProjectDataRetentionStorage")]
#[derive(Debug)]
pub enum GetProjectDataRetentionStorageErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_project_data_retention_storage::GetProjectDataRetentionStorageError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetProjectDataRetentionStorageError = crate::scaffolded::Scaffolded<GetProjectDataRetentionStorageErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetProjectDataRetentionStorageErrorModeled> for GetProjectDataRetentionStorageError {
    fn from(modeled: GetProjectDataRetentionStorageErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetProjectDataRetentionStorage` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetProjectDataRetentionStorage<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetProjectDataRetentionStorage<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetProjectDataRetentionStorage<Eng>
{
    type Input = GetProjectDataRetentionStorageInput;
    type Output = GetProjectDataRetentionStorageOutput;
    type Error = GetProjectDataRetentionStorageError;

    const NAME: &'static str = "GetProjectDataRetentionStorage";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_PROJECT_DATA_RETENTION_STORAGE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_PROJECT_DATA_RETENTION_STORAGE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                GetProjectDataRetentionStorageErrorModeled::InternalServerException(
                    InternalServerException {
                        message: Some(
                            "project retention storage state is not available on this engine"
                                .to_string(),
                        ),
                    },
                )
                .into(),
            );
        };
        let region = crate::state::request_region(ctx.parts());
        let store = state.lock();

        // "The default project is not supported; use the account-level retention storage
        // operations instead", so the project every account holds without having created one
        // is a scope this operation will not report for rather than a project to read — the
        // same refusal the write and the delete of this family answer it with, since the rule
        // belongs to the member all three carry.
        if crate::state::names_the_default_project(&input.project_identifier, &region) {
            return Err(
                GetProjectDataRetentionStorageErrorModeled::ValidationException(
                    ValidationException {
                        message: Some(
                            crate::state::DEFAULT_PROJECT_RETENTION_STORAGE_NOT_SUPPORTED
                                .to_string(),
                        ),
                    },
                )
                .into(),
            );
        }

        // An identifier spelled as a project ARN is READ before the project is looked up: an
        // ARN whose REGION FIELD places the project at an endpoint this service does not serve
        // names no project any request to this endpoint can address, which is a request to fix
        // rather than a resource that may appear or may have gone. RECORDED per operation, the
        // way every one of this service's own ARN sentences is: this read reports such an ARN as
        // one that is not valid for the service region, while the write and the delete of the
        // same record report the family's own sentence for every ARN of another endpoint
        // (`crate::ops::put_project_data_retention_storage`).
        if crate::state::project_arn_names_another_region(&input.project_identifier, &region) {
            return Err(
                GetProjectDataRetentionStorageErrorModeled::ValidationException(
                    ValidationException {
                        message: Some(
                            crate::state::ARN_INVALID_FOR_SERVICE_REGION.to_string(),
                        ),
                    },
                )
                .into(),
            );
        }

        // The rest of that read: an ARN of an account or a partition this endpoint does not
        // serve names no project here either, and is refused with the sentence the family
        // answers for an ARN it could not use.
        if crate::state::project_arn_names_another_endpoint(&input.project_identifier, &region) {
            return Err(
                GetProjectDataRetentionStorageErrorModeled::ValidationException(
                    ValidationException {
                        message: Some(crate::state::PROVIDED_ARN_INVALID.to_string()),
                    },
                )
                .into(),
            );
        }

        // "Returns ResourceNotFoundException when the project does not exist, is not owned by
        // the calling account, or has no configuration": one error class and one status for
        // the three, but not one missing resource — so the project is resolved FIRST, and only
        // a project that does not resolve is the project reported absent. The read reports the
        // record and changes nothing.
        let Some(project_arn) = store.project_arn_of(&input.project_identifier, &region) else {
            return Err(
                GetProjectDataRetentionStorageErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: Some(crate::state::project_not_found_message()),
                    },
                )
                .into(),
            );
        };

        // The project resolved, so what the request asked for and this store does not hold is
        // the CONFIGURATION, and that is the resource reported absent — whatever left the
        // project unconfigured for this provider.
        let Some(record) = store.project_data_retention_storage(&project_arn, &input.model_provider)
        else {
            return Err(
                GetProjectDataRetentionStorageErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: Some(
                            crate::state::RETENTION_STORAGE_CONFIGURATION_NOT_FOUND.to_string(),
                        ),
                    },
                )
                .into(),
            );
        };
        let view = crate::state::data_retention_storage_view(
            crate::state::DATA_RETENTION_STORAGE_SCOPE_PROJECT,
            &input.model_provider,
            record,
        );

        Ok(GetProjectDataRetentionStorageOutput {
            scope: view.scope,
            model_provider: view.model_provider,
            storage_destination: view.storage_destination,
            storage_configuration: view.storage_configuration,
            updated_at: view.updated_at,
            kms_key_status: view.kms_key_status,
            s3_bucket_status: view.s3_bucket_status,
            project_arn,
        })
    }
}
