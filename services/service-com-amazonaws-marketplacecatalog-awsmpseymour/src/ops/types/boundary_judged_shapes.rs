// SPDX-License-Identifier: CC0-1.0

//! The `Entity` and `Sort` of this service, declared by hand rather than rendered from
//! the model snapshot, and the crate's census of the members a HANDLER judges.
//!
//! THE DIVISION. A member of an input shape is judged either at the dispatch boundary,
//! which refuses a value failing one of the member's modelled constraints before any
//! handler runs and takes the protocol's own 400, or by the HANDLER, which answers the
//! modelled `ValidationException` with its 422
//! (`crate::service::EmulatedService::override_refusal` states the division). A member
//! this service judges against a rule of its OWN — a syntax, a set or a range it states in
//! words — is `skip_validation` on the shape that declares it, so the handler judges it;
//! every other member carries its modelled constraints onto the boundary walk.
//!
//! THE WHOLE CENSUS — 19 shapes, 37 members. Only the first group below is declared in
//! THIS module; every other entry is declared beside the operation whose input shape
//! carries it, in `src/ops/types/<operation>_types.rs`, where its own comment states why
//! that member is judged by a handler. `tests/all/handler_judged_member_census.rs` pins
//! this list against the `skip_validation` entries this crate's `src/` actually carries,
//! pins every member named here AS handler-judged as being off the boundary walk, and pins
//! the one named here to say the OPPOSITE as still refused by that walk — so neither half
//! can drift from the other, and no claim this census makes about a member it names is
//! left for a reader to check by hand:
//!
//! * declared HERE: `Entity$Type` addresses an entity type at a SCHEMA VERSION
//!   (`AmiProduct@1.0`), the form the service accepts and publishes, where the modelled
//!   `EntityType` `@pattern` (`^[a-zA-Z]+$`) admits no separator at all
//!   (`crate::state::check_entity_type_reference`,
//!   `crate::state::ENTITY_TYPE_REFERENCE_PATTERN`); `Entity$Identifier` is an entity id
//!   optionally at a revision, or the `$<ChangeName>.Entity.Identifier` reference by which
//!   one change of a change set names the entity another change creates — both outside the
//!   modelled `Identifier` `@pattern` (`^[\w\-@]+$`) in the characters they admit
//!   (`crate::state::is_entity_identifier`, `crate::state::ENTITY_IDENTIFIER_PATTERN`);
//!   `Sort$SortBy` is one of the attributes the list being called orders by, a set the
//!   modelled `@pattern` cannot state (`crate::state::invalid_sort_by`). `Sort$SortOrder`
//!   is NOT such a member: it keeps its modelled enum, which the boundary enforces.
//! * the catalog of every operation that takes one, judged against the syntax this service
//!   publishes for a catalog name and then against the one catalog it serves
//!   (`crate::state::check_catalog`): `CancelChangeSetRequest$Catalog`,
//!   `DescribeChangeSetRequest$Catalog`, `DescribeEntityRequest$Catalog`,
//!   `EntityRequest$Catalog`, `StartChangeSetRequest$Catalog`,
//!   `StartAssessmentRequest$Catalog`, `ListChangeSetsRequest$Catalog`,
//!   `ListEntitiesRequest$Catalog`, `ListAssessmentsRequest$Catalog`,
//!   `DescribeAssessmentRequest$Catalog`;
//! * the page size and page token of every paginated operation, judged by the one
//!   page-size and one page-token rule they share (`crate::state::page_size`,
//!   `crate::state::page_offset`): `ListChangeSetsRequest$MaxResults`,
//!   `ListEntitiesRequest$MaxResults`, `ListAssessmentsRequest$MaxResults`,
//!   `DescribeAssessmentRequest$MaxResults`, `ListChangeSetsRequest$NextToken`,
//!   `ListEntitiesRequest$NextToken`, `ListAssessmentsRequest$NextToken`,
//!   `DescribeAssessmentRequest$NextToken`;
//! * the resource ARN of every operation addressed by one, judged before it decides
//!   whether the ARN names a resource of this catalog (`crate::state::is_resource_arn`):
//!   `GetResourcePolicyRequest$ResourceArn`, `PutResourcePolicyRequest$ResourceArn`,
//!   `DeleteResourcePolicyRequest$ResourceArn`, `TagResourceRequest$ResourceArn`,
//!   `UntagResourceRequest$ResourceArn`, `ListTagsForResourceRequest$ResourceArn`;
//! * the entity an operation names, judged against the one form this service publishes for
//!   an entity id (`crate::state::is_entity_id`): `DescribeEntityRequest$EntityId`,
//!   `EntityRequest$EntityId` — reported per ENTRY there, in the batch read's own error
//!   channel — and `StartAssessmentRequest$EntityId`;
//! * the sets and syntaxes the remaining members state in words:
//!   `ListEntitiesRequest$EntityType` (the types this catalog has,
//!   `crate::state::ENTITY_TYPES`), `DescribeAssessmentRequest$AssessmentIdentifier` (the
//!   two published forms of an assessment identifier, `crate::state::assessment_id_of`),
//!   `StartChangeSetRequest$ChangeSetName`, `StartChangeSetRequest$ClientRequestToken`,
//!   `StartAssessmentRequest$ClientToken` (`crate::state::is_change_set_name`,
//!   `crate::state::is_client_request_token`), `Change$ChangeType` (the changes this
//!   catalog performs, `crate::state::CHANGE_TYPES`) and `Change$ChangeName` (up to 72
//!   letters, where the modelled `@pattern` admits a single one).
//!
//! WHAT A MODEL REFRESH DOES TO THE CENSUS. Every file under `src/ops/types/` except this
//! one carries `@generated`: a refresh renders it afresh from the snapshot, which carries
//! no record of which members a handler judges, so a `skip_validation` entry sitting in
//! one is dropped — and with it the 422 those members are refused with, since the boundary
//! would then refuse the value first, in wording this service never uses and under the
//! protocol's status rather than the modelled one. That hazard is the same for all 19
//! shapes and only the two declared here are structurally guarded: `Entity` and `Sort` are
//! reached by more than one operation, so the generator renders them into
//! `shared_types.rs`, and that file re-exports the two declared below instead — which
//! makes a refresh that renders its own `Entity` or `Sort` there a duplicate definition the
//! compiler points at (drop the rendered declaration and leave the re-export of the local
//! one in its place), while the 17 that stay beside their own operation have no such
//! compiler tripwire. A dropped entry CHANGES NO SIGNATURE, so for all 19 the tripwire is
//! the suite named above: it reads the `skip_validation` entries out of this crate's source
//! and fails when one of them, or one line of this census, goes missing.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`], for the reason that module states — `types/mod.rs`
//! carries `@generated` too, so a refresh would drop a hand-authored module's `mod` line
//! from it.
#![allow(unused_imports)]

// Reached by its absolute path rather than through `super`, because this module is
// declared from `crate::service::types_local`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-marketplacecatalog-awsmpseymour.json");

#[smithy_macros::smithy(
    shape = "com.amazonaws.marketplacecatalog#Entity",
    skip_validation = ["Type", "Identifier"]
)]
#[derive(Debug, Clone, Default)]
pub struct Entity {
    pub r#type: String,
    pub identifier: Option<String>,
}

#[smithy_macros::smithy(
    shape = "com.amazonaws.marketplacecatalog#Sort",
    skip_validation = ["SortBy"]
)]
#[derive(Debug, Clone, Default)]
pub struct Sort {
    pub sort_by: Option<String>,
    pub sort_order: Option<String>,
}
