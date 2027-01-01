// SPDX-License-Identifier: CC0-1.0

//! @op ImportTerminology
//!
//! Parses the uploaded custom-terminology file and stores one terminology
//! record, then reports that record. Re-importing a name with the only modelled
//! merge strategy (`OVERWRITE`) replaces the stored terms and moves
//! `LastUpdatedAt` on rather than creating a second resource.
//!
//! An import whose `EncryptionKey` names a customer managed key takes the KMS
//! grant that key's use needs before it stores anything, so a key KMS will not
//! authorize this service on leaves no terminology behind
//! ([`crate::state::customer_key`]).
//!
//! It also puts the file itself where this resource's reported locations name
//! it, in this account's object store, so the presigned location a read hands
//! back serves the bytes this import accepted; the one builder of those
//! addresses is [`crate::state::terminology_files`].
//!
//! Shared types live in `super::types`; the stored shapes and everything the
//! five terminology operations report by live in [`crate::state`].
//!
//! ---
//!
//! # Modeled contract for `ImportTerminology`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/smithy-model/com-amazonaws-translate-awsshinefrontendservice-20170701.json")
//! ```
//!
//! Creates or updates a custom terminology, depending on whether one already exists for the
//! given terminology name. Importing a terminology with the same name as an existing one
//! will merge the terminologies based on the chosen merge strategy. The only supported
//! merge strategy is OVERWRITE, where the imported terminology overwrites the existing
//! terminology of the same name. If you import a terminology that overwrites an existing
//! one, the new terminology takes up to 10 minutes to fully propagate. After that,
//! translations have access to the new terminology.
//!
//! ## Input
//!
//! * `Description` (Description, len 0..256, pattern ^[\P{M}\p{M}]{0,256}$) — The description
//!   of the custom terminology being imported.
//! * `EncryptionKey` (EncryptionKey) — The encryption key for the custom terminology being
//!   imported.
//! * `MergeStrategy` (MergeStrategy, one of: OVERWRITE) **required** — The merge strategy of
//!   the custom terminology being imported. Currently, only the OVERWRITE merge strategy is
//!   supported. In this case, the imported terminology will overwrite an existing terminology
//!   of the same name.
//! * `Name` (ResourceName, len 1..256, pattern ^([A-Za-z0-9-]_?)+$) **required** — The name
//!   of the custom terminology being imported.
//! * `Tags` (TagList, len 0..200) — Tags to be associated with this resource. A tag is a
//!   key-value pair that adds metadata to a resource. Each tag key for the resource must be
//!   unique. For more information, see Tagging your resources.
//! * `TerminologyData` (TerminologyData) **required** — The terminology data for the custom
//!   terminology being imported.
//!
//! ## Output
//!
//! * `AuxiliaryDataLocation` (TerminologyDataLocation) — The Amazon S3 location of a file
//!   that provides any errors or warnings that were produced by your input file. This file
//!   was created when Amazon Translate attempted to create a terminology resource. The
//!   location is returned as a presigned URL to that has a 30 minute expiration.
//! * `TerminologyProperties` (TerminologyProperties) — The properties of the custom
//!   terminology being imported.
//!
//! ## Errors
//!
//! * `ConcurrentModificationException` (HTTP 409) — Another modification is being made. That
//!   modification must complete before you can make your change.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `InvalidParameterValueException` (HTTP 400) — The value of the parameter is not valid.
//!   Review the value of the parameter you are using to correct it, and then retry your
//!   operation.
//! * `LimitExceededException` (HTTP 400) — The specified limit has been exceeded. Review your
//!   request and retry it with a quantity below the stated limit.
//! * `TooManyRequestsException` (HTTP 429) — You have made too many requests within a short
//!   period of time. Wait for a short time and then try your request again.
//! * `TooManyTagsException` (HTTP 400) — You have added too many tags to this resource. The
//!   maximum is 50 tags.

#[allow(unused_imports)]
use super::types::*;

use crate::state::{
    auxiliary_data_location, content_revision, counted, invalid_parameter_value, named_key,
    request_region, retire_key_grant, service_state, store_terminology_files, take_key_grant,
    terminology_arn, terminology_properties, too_many_tags, unable_to_create_grant, Terminology,
    MAX_STORED_TERMINOLOGIES, MAX_TAGS_PER_RESOURCE, MAX_TERMINOLOGY_FILE_BYTES,
    MAX_TERMS_PER_TERMINOLOGY, MAX_TERM_TEXT_CHARS,
};

/// The custom terminology's own input-file quotas, over this service's one
/// reading of such a file.
#[path = "import_terminology/parsing.rs"]
mod parsing;
use parsing::parse_terminology;

/// The member a refusal about the uploaded file names, as the caller addresses it.
const FILE_MEMBER: &str = "TerminologyData.File";

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ImportTerminologyError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-translate-awsshinefrontendservice-20170701.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ImportTerminologyError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.translate#ImportTerminology")]
#[derive(Debug)]
pub enum ImportTerminologyErrorModeled {
    ConcurrentModificationException(ConcurrentModificationException),
    InternalServerException(InternalServerException),
    InvalidParameterValueException(InvalidParameterValueException),
    LimitExceededException(LimitExceededException),
    TooManyRequestsException(TooManyRequestsException),
    TooManyTagsException(TooManyTagsException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::import_terminology::ImportTerminologyError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ImportTerminologyError = crate::scaffolded::Scaffolded<ImportTerminologyErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ImportTerminologyErrorModeled> for ImportTerminologyError {
    fn from(modeled: ImportTerminologyErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ImportTerminology` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ImportTerminology<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ImportTerminology<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ImportTerminology<Eng>
{
    type Input = ImportTerminologyInput;
    type Output = ImportTerminologyOutput;
    type Error = ImportTerminologyError;

    const NAME: &'static str = "ImportTerminology";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::IMPORT_TERMINOLOGY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::IMPORT_TERMINOLOGY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = service_state(&*self.engine).ok_or_else(|| {
            ImportTerminologyErrorModeled::InternalServerException(InternalServerException {
                message: Some("the terminology store is unavailable".to_string()),
            })
        })?;
        let region = request_region(ctx.parts());
        let now = ::std::time::SystemTime::now();

        // `MergeStrategy` is an enum whose only value is `OVERWRITE`, so the
        // boundary walk has already refused anything else: reaching here means
        // the request asked for the imported file to overwrite whatever this
        // name already held.
        let file = input.terminology_data.file;

        // Bound the work this request can ask for BEFORE parsing or storing any
        // of it: the file is caller-sized, and both the parse and the stored
        // record grow with it.
        if file.len() > MAX_TERMINOLOGY_FILE_BYTES {
            return Err(ImportTerminologyErrorModeled::LimitExceededException(
                LimitExceededException {
                    message: Some(format!(
                        "The terminology file is {} bytes, which exceeds the maximum of \
                         {MAX_TERMINOLOGY_FILE_BYTES} bytes. Review your request and retry \
                         it with a quantity below the stated limit.",
                        file.len()
                    )),
                },
            )
            .into());
        }

        let tags = input.tags;
        if let Some(requested) = tags.as_ref() {
            if requested.len() > MAX_TAGS_PER_RESOURCE {
                return Err(ImportTerminologyErrorModeled::TooManyTagsException(
                    too_many_tags(&terminology_arn(
                        &region,
                        &input.name,
                        &content_revision(&file),
                    )),
                )
                .into());
            }
        }

        let format = input.terminology_data.format;
        // The parse below is bounded by the file cap above, but it is still the
        // largest piece of work one request asks for: yield first, so a timeout
        // or a cancellation has a point to land on.
        ::tokio::task::yield_now().await;
        let parsed = parse_terminology(&file, &format).map_err(|reason| {
            ImportTerminologyErrorModeled::InvalidParameterValueException(
                invalid_parameter_value(FILE_MEMBER, &reason),
            )
        })?;

        if parsed.entries.len() > MAX_TERMS_PER_TERMINOLOGY {
            return Err(ImportTerminologyErrorModeled::LimitExceededException(
                LimitExceededException {
                    message: Some(format!(
                        "The terminology file declares more than {MAX_TERMS_PER_TERMINOLOGY} \
                         terms. Review your request and retry it with a quantity below the \
                         stated limit."
                    )),
                },
            )
            .into());
        }

        // The first column is the language a uni-directional resource
        // translates from; the rest are the languages it translates into. A
        // multi-directional resource reports the same split and additionally
        // serves every other pair of them.
        let Some((source_language_code, target_language_codes)) = parsed.languages.split_first()
        else {
            return Err(ImportTerminologyErrorModeled::InvalidParameterValueException(
                invalid_parameter_value(FILE_MEMBER, "the file declares no language columns"),
            )
            .into());
        };

        let revision = content_revision(&file);
        let arn = terminology_arn(&region, &input.name, &revision);

        // The resource's data is sealed under the key the request named, and
        // this service may only encrypt under that key once KMS has authorized
        // it to: the grant is taken BEFORE anything is stored, so a key KMS will
        // not grant on leaves no terminology behind
        // (`crate::state::customer_key`).
        let mut key_grant = None;
        if let Some(key) = named_key(input.encryption_key.as_ref()) {
            match take_key_grant(ctx, &region, key, &input.name, &arn).await {
                Ok(taken) => key_grant = taken,
                Err(cause) => {
                    ::tracing::info!(
                        kms_key = ?key,
                        cause = %cause,
                        "no grant could be taken on the key this import names, so no \
                         terminology was created"
                    );
                    return Err(
                        ImportTerminologyErrorModeled::InvalidParameterValueException(
                            unable_to_create_grant(key),
                        )
                        .into(),
                    );
                }
            }
        }

        // The store's guard lives in THIS block alone: the files behind the
        // resource's announced locations are written below, over the in-process
        // callback into another service, and no lock of this one is held across
        // that await.
        let (stored, replaced_grant) = {
            let mut store = state.lock();
            let existing = store.terminologies.get(&input.name);

            // A new name grows the store, which only a caller's delete ever
            // shrinks, so the account's terminology quota is checked before the
            // insert. An overwrite of a name the store already holds adds no
            // entry and is never refused by it.
            if existing.is_none() && store.terminologies.len() >= MAX_STORED_TERMINOLOGIES {
                return Err(ImportTerminologyErrorModeled::LimitExceededException(
                    LimitExceededException {
                        message: Some(format!(
                            "This account already holds the maximum of \
                             {MAX_STORED_TERMINOLOGIES} custom terminologies. Review your \
                             request and retry it with a quantity below the stated limit."
                        )),
                    },
                )
                .into());
            }

            let record = Terminology {
                name: input.name.clone(),
                description: input.description,
                arn,
                revision,
                source_language_code: (*source_language_code).to_string(),
                target_language_codes: target_language_codes
                    .iter()
                    .map(|language| (*language).to_string())
                    .collect(),
                format,
                directionality: input.terminology_data.directionality,
                encryption_key: input.encryption_key,
                key_grant,
                size_bytes: counted(file.len()),
                term_count: counted(parsed.entries.len()),
                skipped_term_count: counted(parsed.skipped),
                // An overwrite of an existing name keeps the instant the
                // resource was first created and moves only `LastUpdatedAt` on.
                created_at: existing.map_or(now, |previous| previous.created_at),
                last_updated_at: now,
                // Tags the request does not restate are the ones the resource
                // already carries: this operation's input has no way to say
                // "drop my tags", which is what `UntagResource` is for.
                tags: tags.unwrap_or_else(|| {
                    existing
                        .map(|previous| previous.tags.clone())
                        .unwrap_or_default()
                }),
                terms: parsed.entries,
            };
            // An overwrite replaces the authorization the previous import held,
            // which is retired below once the new record is the stored one.
            let replaced_grant = existing.and_then(|previous| previous.key_grant.clone());
            store.terminologies.insert(input.name.clone(), record);

            let stored = store
                .terminologies
                .get(&input.name)
                .cloned()
                .ok_or_else(|| {
                    ImportTerminologyErrorModeled::InternalServerException(
                        InternalServerException {
                            message: Some(
                                "the imported terminology could not be read back".to_string(),
                            ),
                        },
                    )
                })?;
            (stored, replaced_grant)
        };

        // The grant the replaced import held is not the one this resource is
        // sealed under any more, so nothing keeps it on the key.
        if let Some(replaced) = replaced_grant {
            if Some(&replaced) != stored.key_grant.as_ref() {
                retire_key_grant(ctx, &region, &replaced).await;
            }
        }

        // The locations a read of this resource announces name real objects of
        // this account's object store, which the import is what puts there.
        store_terminology_files(ctx, &region, &stored, &file, &parsed.warnings).await;

        Ok(ImportTerminologyOutput {
            terminology_properties: Some(terminology_properties(&stored)),
            auxiliary_data_location: auxiliary_data_location(ctx, &region, &stored),
        })
    }
}
