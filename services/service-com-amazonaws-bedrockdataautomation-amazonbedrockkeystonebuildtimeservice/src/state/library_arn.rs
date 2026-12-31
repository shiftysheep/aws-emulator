// SPDX-License-Identifier: CC0-1.0

//! Which ARN of one of this service's own resources it ADMITS: the check an operation that
//! resolves one takes on its input, before it looks the resource up.
//!
//! RULE. An ARN of this service addresses a resource of the endpoint the request reached, so
//! an ARN that is well formed (the member's modelled `@pattern` admits it) but names a Region
//! OTHER than the one the request was signed for addresses nothing this endpoint can serve.
//! That is a fact about the INPUT rather than about the store, so it is refused with the
//! modelled `ValidationException` (HTTP 400,
//! `smithy_query(query="operation",operation="GetDataAutomationLibrary")` lists it beside
//! `ResourceNotFoundException` at 404), decided BEFORE the lookup — never answered as a
//! resource that happens to be missing, which a client reads as "create it, or treat it as
//! deleted" and retries.
//!
//! The SENTENCE is per resource FAMILY, as this service's recordings word each: the library
//! and the project families state [`WRONG_REGION_MESSAGE`], which names neither member nor
//! family, and the library ingestion job states [`INVALID_INGESTION_JOB_ARN_MESSAGE`], the
//! sentence this service words an ingestion-job ARN it cannot admit with. The BLUEPRINT
//! family takes no check here: no recording of this service words a refusal for one, and its
//! ARNs are not known to address only the endpoint that minted them — this emulator holds no
//! catalogue of the AWS-OWNED blueprints that family's own shape admits
//! (`smithy_query(query="shape",shape="BlueprintArn")` spells `:(aws|[0-9]{12}):blueprint/`,
//! and `super::names_unknown_blueprint` is where this service already declines to judge one),
//! so a Region read off such an ARN says nothing about whether this endpoint serves it.
//!
//! The check is on the REGION alone. The partition and the account field are read where this
//! service already reads them (`super::names_account_owned_resource` tells an ARN of this
//! account's resources from an AWS-owned one), and the resource id is the modelled pattern's
//! business; nothing else about the value is re-judged here.
//!
//! It covers the `libraryArn` of every operation that resolves one — the library's own read,
//! update and delete, the ingestion-job surface underneath it
//! (`/data-automation-libraries/{libraryArn}/…`), and the ones bound in a request BODY: the
//! project listing's `libraryFilter`, and every library a project write would persist a
//! reference to (`dataAutomationLibraryConfiguration.libraries[].libraryArn`, walked by
//! [`super::project_references::library_reference_region_refusal`]) — the `projectArn` of
//! every operation that resolves one (the project's own read, update and delete), and the
//! `jobArn` the ingestion job's own read resolves. So one input member has one admission
//! rule wherever it is bound, whether the model binds it to the URI, to a filter structure or
//! to a list of references. The resource families of this service each word their own refusal
//! for an ARN that RESOLVES TO NOTHING
//! ([`super::BLUEPRINT_ARN_NOT_FOUND_MESSAGE`], [`super::PROJECT_ARN_NOT_FOUND_MESSAGE`],
//! the tagging surface's `<Kind> <resourceARN> does not exist`), each as its own recording
//! words it, so none of them is reworded from here.

use crate::ops::types::ValidationException;

/// What this service answers for a `libraryArn` or a `projectArn` naming another Region.
///
/// RECORDED behaviour, and entirely FIXED text: the sentence names no member, interpolates
/// neither the ARN nor either Region, and reads nothing from state — so it is spelled here
/// once and never formatted.
pub const WRONG_REGION_MESSAGE: &str = "The provided ARN is invalid for the service region";

/// What this service answers for a `jobArn` it cannot admit — one naming another Region.
///
/// RECORDED behaviour, and entirely FIXED text too: the sentence names the resource FAMILY
/// the ARN is of and nothing of the request, so it is spelled here once and never formatted.
/// This family words that refusal its own way, as the module header states.
pub const INVALID_INGESTION_JOB_ARN_MESSAGE: &str =
    "Request has invalid Data Automation Library Ingestion Job Arn";

/// Whether `arn` names a resource of a Region OTHER than the one `ctx`'s request was signed
/// for.
///
/// The Region compared against is the one `super::request_region` reports, which is the
/// request's Region already reduced to the label grammar every ARN this service MINTS
/// carries in that field — so an ARN this service handed out is always admitted by the
/// endpoint it was minted at.
///
/// `false` for a value that is no ARN of this service's namespace at all: such a value is
/// the modelled `@pattern`'s business, and the framework's constraint walk has already
/// refused it before any handler ran.
#[must_use]
pub fn names_another_region(ctx: &::smithy_server_runtime::OperationContext<'_>, arn: &str) -> bool {
    let Some(parsed) = ::service_common::arn::parse_of(arn, super::ARN_SERVICE) else {
        return false;
    };
    parsed.region != super::request_region(ctx)
}

/// The refusal an operation answers for a `libraryArn` this endpoint does not admit, or
/// `None` for one it does.
///
/// Returned as the modelled shape rather than as a response, so each operation lifts it into
/// its OWN error channel — the channel is per operation, the rule and the words are not.
/// The refusal carries no `fieldList`: the sentence names no member, so an entry invented
/// here would report one the service does not.
#[must_use]
pub fn region_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    library_arn: &str,
) -> Option<ValidationException> {
    refusal_worded(ctx, library_arn, WRONG_REGION_MESSAGE)
}

/// The refusal an operation answers for a `projectArn` this endpoint does not admit, or
/// `None` for one it does: the same rule, and the same sentence the library family states.
#[must_use]
pub fn project_region_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    project_arn: &str,
) -> Option<ValidationException> {
    refusal_worded(ctx, project_arn, WRONG_REGION_MESSAGE)
}

/// The refusal an operation answers for a `jobArn` this endpoint does not admit, or `None`
/// for one it does: the same rule, worded as this service words an ingestion-job ARN it
/// cannot admit ([`INVALID_INGESTION_JOB_ARN_MESSAGE`]).
#[must_use]
pub fn ingestion_job_region_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    job_arn: &str,
) -> Option<ValidationException> {
    refusal_worded(ctx, job_arn, INVALID_INGESTION_JOB_ARN_MESSAGE)
}

/// The one body behind the three refusals above: the Region check and the sentence the
/// family states, so no family can take a different check, and none can grow a `fieldList`
/// whose member its sentence does not name.
fn refusal_worded(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    arn: &str,
    message: &str,
) -> Option<ValidationException> {
    names_another_region(ctx, arn).then(|| ValidationException {
        message: Some(message.to_string()),
        field_list: None,
    })
}
