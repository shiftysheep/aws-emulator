// SPDX-License-Identifier: CC0-1.0

//! @op DeleteProjectDataRetentionStorage
//! Takes one project's retention storage record for a model provider out of the store, so the
//! read of that same pair ([`crate::ops::get_project_data_retention_storage`]) reports it
//! absent afterwards. The response carries no members: what it reports is that the project
//! holds no such record any more.
//!
//! # The order the refusals are answered in
//!
//! The write of the same family ([`crate::ops::put_project_data_retention_storage`]) answers
//! the questions about the project a request addresses in one order, and this delete is held
//! to the same ones, because the identifier means the same thing in both: the account's
//! DEFAULT project is a scope the account-level operations serve rather than this one, an ARN
//! of another account, Region or partition names a project no request to this endpoint can
//! address, a project this endpoint does not hold is reported absent, and an ARCHIVED project
//! is one whose stored configuration stays readable and stops being writable — a delete of it
//! included.
//!
//! Past those, "deleting an absent configuration on an active project succeeds", so a pair
//! holding no record is no refusal: the same success is answered for a record this call
//! removed and for one that was never there, which is what makes the operation idempotent as
//! the model declares it.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `DeleteProjectDataRetentionStorage`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")
//! ```
//!
//! Deletes a project's retention storage configuration for a model provider. Deleting an
//! absent configuration on an active project succeeds. If the project does not exist or
//! your account does not own it, the operation returns ResourceNotFoundException. For an
//! archived project, the operation returns ValidationException. You can read the archived
//! project's stored configuration until Amazon Bedrock purges the project. You do not need
//! to participate in the program to delete the configuration.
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
// `DeleteProjectDataRetentionStorageError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DeleteProjectDataRetentionStorageError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrock#DeleteProjectDataRetentionStorage")]
#[derive(Debug)]
pub enum DeleteProjectDataRetentionStorageErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::delete_project_data_retention_storage::DeleteProjectDataRetentionStorageError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DeleteProjectDataRetentionStorageError = crate::scaffolded::Scaffolded<DeleteProjectDataRetentionStorageErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DeleteProjectDataRetentionStorageErrorModeled> for DeleteProjectDataRetentionStorageError {
    fn from(modeled: DeleteProjectDataRetentionStorageErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DeleteProjectDataRetentionStorage` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DeleteProjectDataRetentionStorage<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DeleteProjectDataRetentionStorage<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DeleteProjectDataRetentionStorage<Eng>
{
    type Input = DeleteProjectDataRetentionStorageInput;
    type Output = DeleteProjectDataRetentionStorageOutput;
    type Error = DeleteProjectDataRetentionStorageError;

    const NAME: &'static str = "DeleteProjectDataRetentionStorage";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DELETE_PROJECT_DATA_RETENTION_STORAGE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DELETE_PROJECT_DATA_RETENTION_STORAGE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                DeleteProjectDataRetentionStorageErrorModeled::InternalServerException(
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

        // "The default project is not supported; use the account-level retention storage
        // operations instead", so the project every account holds without having created one
        // is a request this operation will not serve rather than a project to delete for.
        if crate::state::names_the_default_project(&input.project_identifier, &region) {
            return Err(
                DeleteProjectDataRetentionStorageErrorModeled::ValidationException(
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

        // An ARN of another account, Region or partition names a project no request to this
        // endpoint can address — a request to fix, rather than a resource that may appear or
        // may have gone — so it is refused the way every such ARN of this service is.
        if crate::state::project_arn_names_another_endpoint(&input.project_identifier, &region) {
            return Err(
                DeleteProjectDataRetentionStorageErrorModeled::ValidationException(
                    ValidationException {
                        message: Some(crate::state::PROVIDED_ARN_INVALID.to_string()),
                    },
                )
                .into(),
            );
        }

        let mut store = state.lock();

        // "If the project does not exist or your account does not own it, the operation
        // returns ResourceNotFoundException." Both spellings a `ProjectIdentifier` admits
        // resolve to the one stored project, and the record is keyed by that project's own
        // ARN.
        let Some(project_arn) = store.project_arn_of(&input.project_identifier, &region) else {
            return Err(
                DeleteProjectDataRetentionStorageErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: Some(crate::state::project_not_found_message()),
                    },
                )
                .into(),
            );
        };

        // "For an archived project, the operation returns ValidationException. You can read
        // the archived project's stored configuration until Amazon Bedrock purges the
        // project": the record stops being writable — a delete of it included — and stays
        // readable, so this refusal leaves the stored record exactly as the last admitted
        // write left it.
        if store
            .projects
            .get(&project_arn)
            .is_some_and(|project| project.status == crate::state::PROJECT_STATUS_ARCHIVED)
        {
            return Err(
                DeleteProjectDataRetentionStorageErrorModeled::ValidationException(
                    ValidationException {
                        message: Some(
                            crate::state::ARCHIVED_PROJECT_RETENTION_STORAGE_NOT_WRITABLE
                                .to_string(),
                        ),
                    },
                )
                .into(),
            );
        }

        // "Deleting an absent configuration on an active project succeeds", so the record is
        // taken out of the store and the same success is answered whether the pair held one or
        // not — and "you do not need to participate in the program to delete the
        // configuration", so no enrollment of the project is asked about.
        store.remove_project_data_retention_storage(&project_arn, &input.model_provider);

        Ok(DeleteProjectDataRetentionStorageOutput {})
    }
}
