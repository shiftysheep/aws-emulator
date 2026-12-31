// SPDX-License-Identifier: CC0-1.0

//! The references a DataAutomationProject's configuration carries, and what a WRITE that
//! would persist one answers when it resolves to nothing.
//!
//! RULE. A configuration member that names another resource of this service by ARN is a
//! REFERENCE to that resource, and a call handed one resolves it against what this store
//! holds as of the call before it keeps it: a reference this store can tell names no
//! resource is refused with the service's fixed sentence for that resource kind
//! ([`super::BLUEPRINT_ARN_NOT_FOUND_MESSAGE`], [`super::LIBRARY_ARN_NOT_FOUND_MESSAGE`])
//! and nothing is stored. It holds on the WRITE paths exactly as it already does on the
//! read ones — the blueprint a submission names, and either filter of a listing — so no
//! project is ever persisted naming a blueprint or a library that no read of this service
//! can resolve, which is what lets a listing's filter narrow on those references and the
//! library delete-guard protect something.
//!
//! The refusal is the modelled `ValidationException` (HTTP 400) on both write paths:
//! `CreateDataAutomationProject` and `UpdateDataAutomationProject` carry the SAME
//! configuration members, so one unresolvable reference cannot be two different answers,
//! and the create models no `ResourceNotFoundException` at all
//! (`smithy_query(query="operation",operation="CreateDataAutomationProject")` ->
//! `AccessDeniedException`, `ConflictException`, `InternalServerException`,
//! `ServiceQuotaExceededException`, `ThrottlingException`, `ValidationException`). The
//! update's own 404 stays what it already is: the answer for the `projectArn` the call
//! ADDRESSES, resolved before this one.
//!
//! A reference is RESOLVED only once the input carrying it is admitted: a `libraryArn` of a
//! configuration states the same modelled `DataAutomationLibraryArn` as every other
//! occurrence of that member, so it takes [`super::library_arn`]'s admission check first
//! ([`library_reference_region_refusal`]), and an ARN naming another Region earns that
//! module's sentence rather than this module's missing-resource one — which the rule there
//! says must never answer that condition.
//!
//! What each reference is resolved against is the ONE question this crate already owns for
//! it — [`super::ComAmazonawsBedrockdataautomationAmazonbedrockkeystonebuildtimeserviceState::names_unknown_blueprint`]
//! for a blueprint and
//! [`super::ComAmazonawsBedrockdataautomationAmazonbedrockkeystonebuildtimeserviceState::live_library`]
//! for a library — so a write and a read cannot drift into two answers about one ARN. A
//! reference's `blueprintVersion` is NOT resolved here: the crate's blueprint question is
//! ARN-and-stage, and a listing's blueprint filter narrows on the stated version rather
//! than resolving it.

use std::time::SystemTime;

use super::ComAmazonawsBedrockdataautomationAmazonbedrockkeystonebuildtimeserviceState as ServiceState;
use crate::ops::types::{
    BlueprintItem, CustomOutputConfiguration, DataAutomationLibraryConfiguration,
    DataAutomationLibraryItem, ValidationException,
};

/// Every blueprint reference a `customOutputConfiguration` carries: its blueprint list and
/// the document fallbacks it names (`smithy_query(shape="CustomOutputConfiguration")` ->
/// `blueprints`, `document`).
///
/// Single-homed here so the write that resolves these references and the listing filter
/// that narrows on them read the same two places:
/// [`super::DataAutomationProjectRecord::blueprint_references`] is this over the stored
/// configuration.
pub fn blueprint_references(
    custom_output_configuration: Option<&CustomOutputConfiguration>,
) -> impl Iterator<Item = &BlueprintItem> {
    let direct = custom_output_configuration.and_then(|custom| custom.blueprints.as_ref());
    let fallback = custom_output_configuration
        .and_then(|custom| custom.document.as_ref())
        .and_then(|document| document.fallback_blueprints.as_ref());
    direct
        .into_iter()
        .flatten()
        .chain(fallback.into_iter().flatten())
}

/// Every Data Automation library reference a `dataAutomationLibraryConfiguration` carries.
///
/// [`super::DataAutomationProjectRecord::library_references`] is this over the stored
/// configuration.
pub fn library_references(
    library_configuration: Option<&DataAutomationLibraryConfiguration>,
) -> impl Iterator<Item = &DataAutomationLibraryItem> {
    library_configuration
        .and_then(|configuration| configuration.libraries.as_ref())
        .into_iter()
        .flatten()
}

/// The refusal a call whose `dataAutomationLibraryConfiguration` names a library of another
/// Region answers, or `None` when this endpoint admits every `libraryArn` it carries.
///
/// The admission rule and its sentence are [`super::library_arn`]'s; this walks the member's
/// occurrences in the one place the configuration's library references are already read, and
/// answers for the FIRST occurrence the endpoint does not admit, because one inadmissible
/// ARN is already the answer (the modelled `libraries` list carries at most one,
/// `smithy_query(query="shape",shape="DataAutomationLibraryConfiguration")`). Decided on the
/// INPUT, so a caller takes it before anything is looked up or written.
#[must_use]
pub fn library_reference_region_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    library_configuration: Option<&DataAutomationLibraryConfiguration>,
) -> Option<ValidationException> {
    library_references(library_configuration)
        .find_map(|item| super::library_arn::region_refusal(ctx, &item.library_arn))
}

impl ServiceState {
    /// The refusal a write that would persist these two configuration members answers, or
    /// `None` when every reference they carry resolves as of `now`.
    ///
    /// Handed back as the modelled shape rather than as a response, so each operation lifts
    /// it into its OWN error channel — the channel is per operation, the rule and the words
    /// are not. It carries no `fieldList`: the sentences name no input member, so an entry
    /// invented here would report one the service does not.
    ///
    /// The references are resolved in the order the configuration states them — the
    /// blueprints a custom output configuration names, then the libraries — and the walk
    /// stops at the first one that is not there, because one unresolved reference is
    /// already the answer.
    #[must_use]
    pub fn unresolved_reference_refusal(
        &mut self,
        custom_output_configuration: Option<&CustomOutputConfiguration>,
        library_configuration: Option<&DataAutomationLibraryConfiguration>,
        now: SystemTime,
    ) -> Option<ValidationException> {
        let unknown_blueprint = blueprint_references(custom_output_configuration).any(|item| {
            self.names_unknown_blueprint(&item.blueprint_arn, item.blueprint_stage.as_deref())
        });
        if unknown_blueprint {
            return Some(ValidationException {
                message: Some(super::BLUEPRINT_ARN_NOT_FOUND_MESSAGE.to_string()),
                field_list: None,
            });
        }
        let unknown_library = library_references(library_configuration)
            .any(|item| self.live_library(&item.library_arn, now).is_none());
        if unknown_library {
            return Some(ValidationException {
                message: Some(super::LIBRARY_ARN_NOT_FOUND_MESSAGE.to_string()),
                field_list: None,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::ops::types::{BlueprintItem, DocumentCustomOutputConfiguration};
    use crate::state::{
        BlueprintRecord, DataAutomationLibraryRecord, BLUEPRINT_ARN_NOT_FOUND_MESSAGE,
        DEFAULT_BLUEPRINT_STAGE, LIBRARY_ARN_NOT_FOUND_MESSAGE,
    };

    /// A blueprint ARN of THIS account, whose absence from this store is evidence.
    const ACCOUNT_BLUEPRINT: &str = "arn:aws:bedrock:us-east-1:000000000000:blueprint/abcdefabcdef";
    /// A blueprint ARN of AWS's OWN catalog, whose absence is no evidence at all.
    const SERVICE_BLUEPRINT: &str =
        "arn:aws:bedrock:us-east-1:aws:blueprint/bedrock-data-automation-public-invoice";
    /// A library ARN no create of this store ever minted.
    const UNMINTED_LIBRARY: &str =
        "arn:aws:bedrock:us-east-1:000000000000:data-automation-library/abcdefabcdef";

    /// The instant every case resolves its references at.
    fn at() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000)
    }

    /// A store holding one blueprint and one library, each under the ARN handed in.
    fn store_holding(blueprint_arn: &str, library_arn: &str) -> ServiceState {
        let mut store = ServiceState::default();
        store.blueprints.insert(
            blueprint_arn.to_string(),
            BlueprintRecord {
                blueprint_arn: blueprint_arn.to_string(),
                blueprint_name: "a_blueprint".to_string(),
                r#type: "DOCUMENT".to_string(),
                schema: r#"{"class":"invoice"}"#.to_string(),
                blueprint_stage: DEFAULT_BLUEPRINT_STAGE.to_string(),
                creation_time: ::aws_smithy_types::DateTime::from_secs(0),
                last_modified_time: ::aws_smithy_types::DateTime::from_secs(0),
                kms_key_id: None,
                kms_encryption_context: None,
                stage_copies: ::std::collections::BTreeMap::new(),
                versions: ::std::collections::BTreeMap::new(),
                next_version: 1,
                tags: Vec::new(),
            },
        );
        store.libraries.insert(
            library_arn.to_string(),
            DataAutomationLibraryRecord {
                library_arn: library_arn.to_string(),
                library_name: "a_library".to_string(),
                library_description: None,
                creation_time: ::aws_smithy_types::DateTime::from_secs(0),
                entity_types: Vec::new(),
                deletion_due: None,
                kms_key_id: None,
                kms_encryption_context: None,
                tags: Vec::new(),
            },
        );
        store
    }

    /// A `customOutputConfiguration` naming `direct` in `blueprints` and `fallback` in
    /// `document.fallbackBlueprints`, with a stage on each reference that states one.
    fn custom_output(
        direct: Option<(&str, Option<&str>)>,
        fallback: Option<(&str, Option<&str>)>,
    ) -> CustomOutputConfiguration {
        let item = |(arn, stage): (&str, Option<&str>)| BlueprintItem {
            blueprint_arn: arn.to_string(),
            blueprint_version: None,
            blueprint_stage: stage.map(str::to_string),
        };
        CustomOutputConfiguration {
            blueprints: direct.map(|reference| vec![item(reference)]),
            document: fallback.map(|reference| DocumentCustomOutputConfiguration {
                fallback_blueprints: Some(vec![item(reference)]),
            }),
        }
    }

    /// A `dataAutomationLibraryConfiguration` naming one library.
    fn library_configuration(arn: &str) -> DataAutomationLibraryConfiguration {
        DataAutomationLibraryConfiguration {
            libraries: Some(vec![DataAutomationLibraryItem {
                library_arn: arn.to_string(),
            }]),
        }
    }

    /// RULE: a reference this store can tell names nothing earns the service's fixed
    /// sentence for that resource kind, and one that resolves earns none — whichever of the
    /// configuration's reference-bearing members carried it.
    #[test]
    fn a_reference_that_resolves_to_nothing_is_refused() {
        let held_blueprint = ACCOUNT_BLUEPRINT;
        let held_library =
            "arn:aws:bedrock:us-east-1:000000000000:data-automation-library/0123456789ab";
        let other_blueprint = "arn:aws:bedrock:us-east-1:000000000000:blueprint/0123456789ab";

        /// One row: the case, the custom output configuration, the library configuration,
        /// and the sentence the write is refused with (`None` when it is not refused).
        type Row = (
            &'static str,
            Option<CustomOutputConfiguration>,
            Option<DataAutomationLibraryConfiguration>,
            Option<&'static str>,
        );

        let rows: [Row; 9] = [
            ("no configuration at all", None, None, None),
            (
                "a blueprints[] reference the store holds",
                Some(custom_output(Some((held_blueprint, None)), None)),
                None,
                None,
            ),
            (
                "a blueprints[] reference at the stage the blueprint is at",
                Some(custom_output(
                    Some((held_blueprint, Some(DEFAULT_BLUEPRINT_STAGE))),
                    None,
                )),
                None,
                None,
            ),
            (
                "a blueprints[] reference at a stage the blueprint is not at",
                Some(custom_output(
                    Some((held_blueprint, Some("DEVELOPMENT"))),
                    None,
                )),
                None,
                Some(BLUEPRINT_ARN_NOT_FOUND_MESSAGE),
            ),
            (
                "a blueprints[] reference the store holds nothing under",
                Some(custom_output(Some((other_blueprint, None)), None)),
                None,
                Some(BLUEPRINT_ARN_NOT_FOUND_MESSAGE),
            ),
            (
                "a document.fallbackBlueprints[] reference the store holds nothing under",
                Some(custom_output(
                    Some((held_blueprint, None)),
                    Some((other_blueprint, None)),
                )),
                None,
                Some(BLUEPRINT_ARN_NOT_FOUND_MESSAGE),
            ),
            (
                "a reference to AWS's own catalog, which this store holds none of",
                Some(custom_output(Some((SERVICE_BLUEPRINT, None)), None)),
                None,
                None,
            ),
            (
                "a libraries[] reference the store holds",
                None,
                Some(library_configuration(held_library)),
                None,
            ),
            (
                "a libraries[] reference no create minted",
                Some(custom_output(Some((held_blueprint, None)), None)),
                Some(library_configuration(UNMINTED_LIBRARY)),
                Some(LIBRARY_ARN_NOT_FOUND_MESSAGE),
            ),
        ];

        for (case, custom, libraries, expected) in rows {
            let mut store = store_holding(held_blueprint, held_library);
            let actual = store
                .unresolved_reference_refusal(custom.as_ref(), libraries.as_ref(), at())
                .and_then(|refusal| refusal.message);
            let expected = expected.map(str::to_string);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the library half is resolved AS OF the instant handed in, through the crate's
    /// one "does this library exist now" question — so a library whose accepted delete has
    /// settled is refused and one whose delete is still in flight is not.
    #[test]
    fn a_library_reference_follows_the_librarys_lifecycle() {
        let held_blueprint = ACCOUNT_BLUEPRINT;
        let library = "arn:aws:bedrock:us-east-1:000000000000:data-automation-library/0123456789ab";
        let span = crate::state::library_deletion::LIBRARY_DELETION_SPAN;

        // (case, how long after the accepted delete the write arrives, the sentence)
        let rows: [(&str, Duration, Option<&str>); 3] = [
            ("the delete has just been accepted", Duration::ZERO, None),
            ("inside the deletion span", span / 2, None),
            (
                "past the instant the removal fell due",
                span * 2,
                Some(LIBRARY_ARN_NOT_FOUND_MESSAGE),
            ),
        ];

        for (case, elapsed, expected) in rows {
            let mut store = store_holding(held_blueprint, library);
            store.accept_library_deletion(library, at());
            let actual = store
                .unresolved_reference_refusal(
                    None,
                    Some(&library_configuration(library)),
                    at() + elapsed,
                )
                .and_then(|refusal| refusal.message);
            let expected = expected.map(str::to_string);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
