// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the refusals that report a resource the account does not hold.
//!
//! One sentence template per resource kind, each built from the request's own identifiers and
//! the single account a generated emulator presents ([`not_found_message`]) — so a refusal
//! carries nothing of any one call beyond what that call asked for, and every operation that
//! reports the same miss reports it in the same words.

use super::*;

/// How AppConfig words a `ResourceNotFoundException`, as the recorded refusals show it:
///
/// ```text
/// <Resource kind>[ with <Label> <value>[, <Label> <value>]… and <Label> <value>] \
///     could not be found[ for account <account id>]
/// ```
///
/// The sentence is DERIVED from the request — the kind of resource that was looked up,
/// every identifier the request used to scope that lookup under AppConfig's own label
/// for it, and the account the lookup was scoped to — so each builder below takes the
/// request's values and nothing is stored. The account is always
/// [`::engine::emulator_account_id`], the single account a generated emulator presents.
///
/// The two optional clauses are NOT uniform across resource kinds, and each builder
/// below states which its own recorded refusal carries: the deployment strategy's
/// message ends at `could not be found` with no account clause, and the extension's
/// echoes no identifier at all. So `identifiers` is empty for a kind whose template
/// names none, and `account` says whether that kind's template reports the account.
///
/// `terminator` is the sentence's final punctuation: the recorded messages end with a
/// full stop for every resource except the hosted configuration version, whose recorded
/// message ends without one, so it is passed in per resource rather than appended here.
pub(super) fn not_found_message(
    kind: &str,
    identifiers: &[(&str, &str)],
    account: AccountClause,
    terminator: &str,
) -> String {
    let subject = if identifiers.is_empty() {
        kind.to_string()
    } else {
        format!("{kind} with {}", identifier_phrase(identifiers))
    };
    match account {
        AccountClause::Reported => format!(
            "{subject} could not be found for account {}{terminator}",
            ::engine::emulator_account_id()
        ),
        AccountClause::Omitted => format!("{subject} could not be found{terminator}"),
    }
}

/// Whether a resource kind's refusal names the account the lookup was scoped to, as
/// that kind's recorded message shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AccountClause {
    /// `… could not be found for account <account id>`.
    Reported,
    /// `… could not be found` — the form the deployment strategy's refusal uses.
    Omitted,
}

/// The identifier clause of a [`not_found_message`]: each `<Label> <value>` pair in the
/// order the resource's path nests them, comma-separated with `and` before the last and
/// the Oxford comma kept from three identifiers on — the form the recorded hosted
/// configuration version message uses.
pub(super) fn identifier_phrase(identifiers: &[(&str, &str)]) -> String {
    let parts: Vec<String> = identifiers
        .iter()
        .map(|(label, value)| format!("{label} {value}"))
        .collect();
    match parts.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        [leading @ .., last] => format!("{}, and {last}", leading.join(", ")),
    }
}

/// AppConfig ends a not-found message with a full stop …
pub(super) const NOT_FOUND_FULL_STOP: &str = ".";
/// … except the hosted configuration version's, which the recorded refusal ends without
/// one.
pub(super) const NOT_FOUND_NO_FULL_STOP: &str = "";

/// The token a [`not_found_message`] names a resource kind by, as that kind's recorded
/// refusals spell it — two words where the recorded sentence carries two
/// ([`KIND_CONFIGURATION_PROFILE`]). A kind that is the subject of more than one refusal is
/// spelled here ONCE, so every refusal naming it names it the same way.
pub(super) const KIND_APPLICATION: &str = "Application";
/// See [`KIND_APPLICATION`].
pub(super) const KIND_ENVIRONMENT: &str = "Environment";
/// See [`KIND_APPLICATION`].
pub(super) const KIND_CONFIGURATION_PROFILE: &str = "Configuration Profile";
/// The generic subject a refusal falls back to when the identifier it was handed addresses
/// no resource kind the operation that refused it looks up — the subject the tagging
/// operations' shared sentence always carries ([`resource_arn_not_found`]).
pub(super) const KIND_RESOURCE: &str = "Resource";

/// The label a [`not_found_message`] echoes an ARN-shaped identifier under: the initialism
/// in upper case, as the recorded refusals of the operations addressing a resource by its
/// ARN carry it. A label is the token that message uses and is not derived from the member
/// name by re-casing it.
pub(super) const ARN_LABEL: &str = "ARN";

/// `Message` for an application the account does not hold.
pub fn application_not_found(application_id: &str) -> String {
    not_found_message(
        KIND_APPLICATION,
        &[("Id", application_id)],
        AccountClause::Reported,
        NOT_FOUND_FULL_STOP,
    )
}

/// `Message` for an environment the named application does not hold.
pub fn environment_not_found(application_id: &str, environment_id: &str) -> String {
    not_found_message(
        KIND_ENVIRONMENT,
        &[
            ("Application Id", application_id),
            ("Environment Id", environment_id),
        ],
        AccountClause::Reported,
        NOT_FOUND_FULL_STOP,
    )
}

/// `Message` for a configuration profile the named application does not hold.
pub fn configuration_profile_not_found(
    application_id: &str,
    configuration_profile_id: &str,
) -> String {
    not_found_message(
        KIND_CONFIGURATION_PROFILE,
        &[
            ("Application Id", application_id),
            ("Configuration Profile Id", configuration_profile_id),
        ],
        AccountClause::Reported,
        NOT_FOUND_FULL_STOP,
    )
}

/// The whole `ResourceNotFoundException` an operation that ADDRESSES a configuration
/// profile answers when the path it was addressed by resolves no profile.
///
/// One refusal for the whole path: the resource such an operation acts on is the profile,
/// so the profile is the subject whichever of the two identifiers is the unresolvable one —
/// a caller learns that the profile it addressed is not there, and not which identifier
/// failed to resolve. Built here rather than in each handler so every operation addressing
/// a profile answers the same refusal, `ResourceName` included.
pub fn configuration_profile_not_found_exception(
    application_id: &str,
    configuration_profile_id: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(configuration_profile_not_found(
            application_id,
            configuration_profile_id,
        )),
        resource_name: Some(configuration_profile_id.to_string()),
    }
}

/// The `ResourceName` the profile listing names when the resource it could not resolve is
/// the type INDEX the request asked to be filtered by rather than a stored resource: the
/// member's target shape, not an id of anything the account holds.
pub const CONFIGURATION_PROFILE_TYPE_RESOURCE: &str = "ConfigurationProfileType";

/// `Message` for a profile listing asked to filter on a kind it cannot filter on.
///
/// The fixed clause names what went wrong with the filter, and the only variable part is
/// the kind the request named, echoed as sent; see
/// [`FILTERABLE_CONFIGURATION_PROFILE_TYPES`]. The kind is echoed through [`echoed`],
/// because the member it comes from carries a pattern but no length bound, so the sentence
/// stays bounded whatever a caller sends.
pub fn configuration_profile_type_not_filterable(profile_type: &str) -> String {
    format!(
        "Invalid type, cannot filter on type: {}",
        echoed(profile_type)
    )
}

/// The whole `ResourceNotFoundException` the profile listing answers for a filter it
/// cannot apply: the subject is the type index, so `ResourceName` is
/// [`CONFIGURATION_PROFILE_TYPE_RESOURCE`] rather than any application or profile id.
pub fn configuration_profile_type_not_filterable_exception(
    profile_type: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(configuration_profile_type_not_filterable(profile_type)),
        resource_name: Some(CONFIGURATION_PROFILE_TYPE_RESOURCE.to_string()),
    }
}

/// `Message` for an experiment definition the named application does not hold.
///
/// The experiment operations address both resources by an `Identifier` member — the
/// resource's "ID or name" — so this refusal labels each value by the member it came
/// from and echoes it as the caller wrote it, rather than as an `Id` like the refusals
/// of the operations whose members are ids.
pub fn experiment_definition_not_found(
    application_identifier: &str,
    experiment_definition_identifier: &str,
) -> String {
    not_found_message(
        "Experiment Definition",
        &[
            ("Application Identifier", application_identifier),
            (
                "Experiment Definition Identifier",
                experiment_definition_identifier,
            ),
        ],
        AccountClause::Reported,
        NOT_FOUND_FULL_STOP,
    )
}

/// `Message` for a run number the named experiment definition never issued, or no longer
/// holds a record for.
///
/// The experiment run's OWN template: the kind is written `Experiment run`, the
/// identifiers are labelled `Experiment Definition Id`, `Application Id` and
/// `Experiment Run` and appear in THAT order — the definition before the application that
/// holds it, which is not the order the path nests them in — and each value is echoed as
/// the request carried it.
///
/// This is the wording of the operations that READ a run or move its exposure
/// (`GetExperimentRun`, `UpdateExperimentRun`, `ListExperimentRunEvents`). The STOP words
/// the same lookup differently ([`experiment_run_not_found_on_stop`]), so the two are
/// spelled separately rather than through one template: a not-found sentence is the
/// OPERATION's, and only a recorded one says which operations share it.
pub fn experiment_run_not_found(
    application_identifier: &str,
    experiment_definition_identifier: &str,
    run: i32,
) -> String {
    not_found_message(
        "Experiment run",
        &[
            (
                "Experiment Definition Id",
                experiment_definition_identifier,
            ),
            ("Application Id", application_identifier),
            ("Experiment Run", &run.to_string()),
        ],
        AccountClause::Reported,
        NOT_FOUND_FULL_STOP,
    )
}

/// `Message` for a STOP addressed at a run number the named experiment definition never
/// issued, or no longer holds a record for.
///
/// `StopExperimentRun` words that lookup in its own template, and not in the one its
/// sibling run operations use ([`experiment_run_not_found`]): the run number comes first,
/// the definition and the application follow it as prepositional phrases rather than as
/// labelled identifiers, and the sentence says `not found` rather than `could not be
/// found`. Derived from the request — the run number and both identifiers as the caller
/// wrote them — plus the account the lookup was scoped to, which is
/// [`::engine::emulator_account_id`] exactly as every other not-found reports it.
pub fn experiment_run_not_found_on_stop(
    application_identifier: &str,
    experiment_definition_identifier: &str,
    run: i32,
) -> String {
    format!(
        "Experiment run {run} not found for experiment definition \
         {experiment_definition_identifier} in application {application_identifier} for \
         account {}.",
        ::engine::emulator_account_id()
    )
}

/// `Message` for a start refused because the definition already has a run in flight.
///
/// Derived from the request alone — the definition the start addressed, echoed as the
/// caller wrote it — followed by the fixed sentence naming what must finish first. The run
/// holding the definition is NOT disclosed: neither its number nor its status is part of
/// this refusal, so a caller learns that the definition is busy and nothing about the run
/// it lost to.
pub fn experiment_run_already_active(experiment_definition_identifier: &str) -> String {
    format!(
        "Experiment definition {experiment_definition_identifier} already has a running \
         experiment. The current experiment run must be stopped before a run can be started."
    )
}

/// `Message` for a delete of an experiment definition refused because an experiment of
/// that definition is still running.
///
/// Derived from the request alone — the definition the delete addressed, echoed as the
/// caller wrote it — wrapped in the fixed sentence naming the live experiment that is in
/// the way. The run itself is NOT disclosed: neither its number nor its status is part of
/// this refusal, so a caller learns that an experiment is running and nothing about it.
pub fn experiment_definition_not_deletable(experiment_definition_identifier: &str) -> String {
    format!(
        "Experiment definition {experiment_definition_identifier} cannot be deleted while an \
         experiment is running."
    )
}

/// `Message` for an update of an experiment definition refused because the lifecycle the
/// definition is in does not take one.
///
/// Built from the request's definition identifier and the status the stored definition
/// holds — the status is what blocked the call, so the refusal names it — followed by the
/// fixed sentence saying what must finish before an update is accepted.
pub fn experiment_definition_not_updatable(
    experiment_definition_identifier: &str,
    status: &str,
) -> String {
    format!(
        "Cannot update experiment definition {experiment_definition_identifier} with status \
         {status}. Stop the current experiment run before updating the experiment definition."
    )
}

/// `Message` for an update refused because the run it addressed has already reached the
/// terminal status an experiment run ends in.
///
/// AWS's template for this refusal, rendered from the request: the run number it addressed
/// and the experiment definition it addressed that run under — an `Identifier`, documented
/// as the definition's "ID or name", so the sentence names the definition exactly as the
/// request did — around the fixed text stating that the run is already terminal.
pub fn experiment_run_already_terminal(
    run: i32,
    experiment_definition_identifier: &str,
) -> String {
    format!(
        "Cannot update experiment run {run} for experiment definition \
         {experiment_definition_identifier} because it is already terminal."
    )
}

/// `Message` for a call refused because the experiment run it addressed is not running.
///
/// AWS's template for this refusal, rendered from the request: the run number it addressed
/// and the experiment definition it addressed that run under — an `Identifier`, documented
/// as the definition's "ID or name", so the sentence names the definition exactly as the
/// request did — around the fixed text stating that the run is not running. The status the
/// run DOES hold is not disclosed: the caller learns that the experiment it asked to act on
/// is not delivering treatments, which is what refused the call.
pub fn experiment_run_not_running(run: i32, experiment_definition_identifier: &str) -> String {
    format!(
        "Experiment run {run} for experiment definition {experiment_definition_identifier} is \
         not running."
    )
}

/// `Message` for an update refused because it would lower the audience the run exposes.
///
/// Derived from the state that refused it — the exposure the run is already delivering —
/// beside the exposure the request asked for.
pub fn experiment_run_exposure_decrease(
    experiment_definition_id: &str,
    run: i32,
    current: f32,
    requested: f32,
) -> String {
    format!(
        "Run {run} of experiment definition {experiment_definition_id} is already exposing \
         {current} percent of its audience, so ExposurePercentage cannot be decreased to \
         {requested}: audience exposure can only be increased."
    )
}

/// The member of an experiment-run update that carries the run's METADATA: the description it
/// is reported under, which says nothing about what the run delivers.
pub const EXPERIMENT_RUN_METADATA_MEMBER: &str = "description";

/// `Message` for an update of an experiment run refused because one request changes the run's
/// metadata and its deployment attributes together.
///
/// Stated in the same `N validation error detected: …` envelope every cross-field rule of this
/// service is ([`retrieval_role_required_message`]), attributed to the metadata member the
/// request carried — the description — with the value it submitted as the only variable part,
/// and the fixed constraint sentence after it.
pub fn experiment_run_metadata_with_deployment_attributes(description: &str) -> String {
    format!(
        "1 validation error detected: Value {description} at \
         '{EXPERIMENT_RUN_METADATA_MEMBER}' failed to satisfy constraint: Cannot update \
         metadata and deployment attributes in the same request"
    )
}

/// `Message` for a hosted configuration version the path a call was addressed by does not
/// resolve.
///
/// One refusal for the whole path, as [`configuration_profile_not_found_exception`] is: the
/// resource such a call acts on is the VERSION, so the version is the subject whichever level
/// of the path is the unresolvable one — a caller learns that the version it addressed is not
/// there, and not which of the three values failed to resolve. Each level is named as every
/// refusal of this service names one: a resolved level by its id, an unresolved one as the
/// request spelled it ([`ComAmazonawsAppconfigAmazonappconfigState::application_label`] and its
/// sibling).
pub fn hosted_configuration_version_not_found(
    application_id: &str,
    configuration_profile_id: &str,
    version_number: i32,
) -> String {
    not_found_message(
        "Hosted Configuration Version",
        &[
            ("Application Id", application_id),
            ("Configuration Profile Id", configuration_profile_id),
            ("Version", &version_number.to_string()),
        ],
        AccountClause::Reported,
        NOT_FOUND_NO_FULL_STOP,
    )
}

/// The whole `ResourceNotFoundException` an operation that ADDRESSES a hosted configuration
/// version answers when the path it was addressed by resolves none
/// ([`hosted_configuration_version_not_found`]).
///
/// Built here rather than in each handler so every operation addressing a version answers the
/// same refusal, `ResourceName` included.
pub fn hosted_configuration_version_not_found_exception(
    application_id: &str,
    configuration_profile_id: &str,
    version_number: i32,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(hosted_configuration_version_not_found(
            application_id,
            configuration_profile_id,
            version_number,
        )),
        resource_name: Some(version_number.to_string()),
    }
}

/// `Message` for a triple whose three levels all resolve but which has no configuration
/// deployed into it — nothing was ever deployed for that configuration profile into that
/// environment, or every deployment of it has since been rolled back or reverted.
///
/// Derived from the request: each level is echoed as the caller addressed it, by name or
/// by id. Shared by every reader of a deployed configuration — this service's
/// `GetConfiguration` and the `appconfigdata` poll — so one missing deployment is
/// reported one way.
pub fn no_deployed_configuration(
    application_identifier: &str,
    environment_identifier: &str,
    configuration_profile_identifier: &str,
) -> String {
    format!(
        "No deployed configuration found for application '{application_identifier}', \
         environment '{environment_identifier}' and configuration profile \
         '{configuration_profile_identifier}'."
    )
}

/// `Message` for a configuration version a deployment names and AppConfig's hosted
/// configuration store does not hold, which is every configuration profile whose
/// `LocationUri` is some other store: the control plane holds the deployment, and the
/// bytes it deployed live somewhere this emulator cannot read.
///
/// Derived from the request and the deployment that was read, and shared with the
/// `appconfigdata` poll for the same reason [`no_deployed_configuration`] is.
pub fn configuration_version_not_hosted(
    configuration_profile_identifier: &str,
    configuration_version: &str,
) -> String {
    format!(
        "Configuration version '{configuration_version}' of configuration profile \
         '{configuration_profile_identifier}' is not held in the AppConfig hosted \
         configuration store."
    )
}

/// `Message` for a configuration version a deployment names and the hosted configuration
/// store of the profile it names never issued.
///
/// Its template is its own, not [`not_found_message`]'s: the subject is the CONFIGURATION
/// rather than a resource kind with labelled identifiers, so it names the profile by the
/// name it is stored under and the version as the request spelled it, and ends without
/// punctuation. WHICH of the two handles the request named the version by is part of the
/// clause ([`names_a_version_number`]).
pub fn configuration_version_not_found(
    configuration_name: &str,
    configuration_version: &str,
) -> String {
    // WHICH handle the caller used is what the clause names: `ConfigurationVersion` accepts
    // "either the version number or version label" of a hosted version, and a lookup that
    // resolved neither reports the one the request was written in.
    let handle = if names_a_version_number(configuration_version) {
        "number"
    } else {
        "label"
    };
    format!(
        "Could not find configuration {configuration_name} with version {handle} \
         {configuration_version}"
    )
}

/// `Message` for a deployment number the named environment never issued.
///
/// The deployment's template labels its two resource ids as the other refusals of this
/// service do — title-cased, one word per word — and its deployment number by the
/// lowerCamelCase WIRE spelling of the member it came from, `deploymentNumber`: a label is
/// the token that kind's own message carries, so this one keeps the casing asymmetry the
/// recorded refusal has rather than re-casing every label one way.
pub fn deployment_not_found(
    application_id: &str,
    environment_id: &str,
    deployment_number: i32,
) -> String {
    not_found_message(
        "Deployment",
        &[
            ("Application Id", application_id),
            ("Environment Id", environment_id),
            ("deploymentNumber", &deployment_number.to_string()),
        ],
        AccountClause::Reported,
        NOT_FOUND_FULL_STOP,
    )
}

/// `Message` for a deployment strategy that is neither created nor predefined.
///
/// The strategy's recorded refusal is the one form that reports NO account, and spells
/// the kind as one word (`DeploymentStrategy`) rather than two: `DeploymentStrategy with
/// Id <id> could not be found.`
pub fn deployment_strategy_not_found(deployment_strategy_id: &str) -> String {
    not_found_message(
        "DeploymentStrategy",
        &[("Id", deployment_strategy_id)],
        AccountClause::Omitted,
        NOT_FOUND_FULL_STOP,
    )
}

/// `Message` for an extension no `ExtensionIdentifier` resolves to, or whose version the
/// request named does not exist.
///
/// The extension's recorded refusal echoes NO identifier — `Extension could not be found
/// for account <account id>.` — so neither the caller-supplied `ExtensionIdentifier` nor
/// the version number is reflected back into it. It is AppConfig's SINGLE
/// extension-not-found message: the identical wording is recorded for a `VersionNumber`
/// that never existed and for an extension that was deleted, so a caller learns that the
/// extension version it addressed is not there and not which half of the address resolved.
pub fn extension_not_found() -> String {
    not_found_message("Extension", &[], AccountClause::Reported, NOT_FOUND_FULL_STOP)
}

/// `Message` for a `ResourceArn` that addresses no resource this service holds — the
/// identifier the tagging operations scope their lookup with.
///
/// The label this kind's template spells its identifier with is the initialism `ARN`, in
/// upper case, as the recorded refusals of the tagging operations carry it — a label is
/// the token that kind's own message uses and is not derived from the member name
/// (`ResourceArn`) by re-casing it.
pub fn resource_arn_not_found(resource_arn: &str) -> String {
    not_found_message(
        KIND_RESOURCE,
        &[(ARN_LABEL, resource_arn)],
        AccountClause::Reported,
        NOT_FOUND_FULL_STOP,
    )
}

/// `Message` for an extension association no `ExtensionAssociationId` resolves to.
///
/// Built on the same template as every other not-found refusal of this service, and like
/// the extension's it echoes no identifier: the id travels in the URI, so the refusal
/// states the kind and the account it was looked up in.
///
/// The kind is the single word `ExtensionAssociation`, as this resource's recorded refusal
/// spells it — the same one-word form the deployment strategy's uses. A kind's token is
/// the one its own recorded message carries and is NOT derived from the shape name by
/// splitting it into words, which is why the kinds recorded as two words
/// (`Configuration Profile`, `Hosted Configuration Version`) keep theirs.
pub fn extension_association_not_found() -> String {
    not_found_message(
        "ExtensionAssociation",
        &[],
        AccountClause::Reported,
        NOT_FOUND_FULL_STOP,
    )
}

// =============================================================================
// `BadRequestException` messages
// =============================================================================

/// `Message` for a write refused because the name it asks for already addresses another
/// application in the account.
///
/// Derived from the request's `Name`, the id of the application that holds that name and
/// the one account this emulator presents ([`::engine::emulator_account_id`]), in the
/// form AppConfig's recorded refusal uses: it names the colliding name and the id of the
/// application already answering to it, so a caller can resolve the estate it already
/// has instead of forking it.
pub fn application_name_taken(name: &str, existing_application_id: &str) -> String {
    format!(
        "Application with name {name} already exists with id {existing_application_id} in \
         account {}",
        ::engine::emulator_account_id()
    )
}

/// `Message` for a delete refused because the addressed configuration profile still
/// holds hosted configuration versions.
///
/// AppConfig will not take a container resource out of the tree while the children it
/// owns are still there, so the caller is told WHICH profile is blocked and WHY, and the
/// sentence is derived from the request's own profile id rather than stored.
pub fn configuration_profile_still_has_hosted_versions(configuration_profile_id: &str) -> String {
    format!(
        "Cannot delete configuration profile {configuration_profile_id} because there are still \
         hosted configuration versions existing under it."
    )
}

/// The child resources an application OWNS, in the order a delete of the application
/// checks for them, each written as the refusal of that delete names the kind.
///
/// An environment is checked before a configuration profile, as the recorded refusal of an
/// application holding one of each shows: it names the environments.
pub const ENVIRONMENTS: &str = "environments";
/// See [`ENVIRONMENTS`].
pub const CONFIGURATION_PROFILES: &str = "configuration profiles";
/// See [`ENVIRONMENTS`]. An experiment definition is a child of the application exactly as
/// the other two kinds are — [`Application::experiment_definitions`] holds it — so it gates
/// the application's delete in the same way, and an archived definition is still a stored
/// record and still gates it.
pub const EXPERIMENT_DEFINITIONS: &str = "experiment definitions";

/// `Message` for a delete refused because the addressed application still holds child
/// resources of the kind `children` names.
///
/// The same rule as [`configuration_profile_still_has_hosted_versions`], one level up the
/// resource tree: AppConfig will not take a container resource out of the tree while the
/// children it owns are still there, so the caller is told WHICH application is blocked and
/// by which kind of child, and the sentence is derived from the request's own application id
/// rather than stored.
pub fn application_still_has_children(application_id: &str, children: &str) -> String {
    format!(
        "Cannot delete application {application_id}, because there are still {children} \
         existing under it."
    )
}

/// `Message` for a `NextToken` the listing being called did not mint, when that listing
/// states it as a template filled in from the request.
///
/// The template is the fixed sentence `Invalid nextToken parameter ` — the member spelled
/// as the paginated trait names it, in lowerCamel — followed by the token the call
/// submitted, echoed as sent, and a full stop.
///
/// The token is echoed through [`echoed`], so the sentence stays bounded whatever a
/// listing's own `NextToken` member declares: every one of them is `length 1..2048` today,
/// which the schema walk enforces before any handler runs, but the bound on the sentence
/// does not depend on that staying true.
pub(super) fn next_token_not_issued(submitted: &str) -> String {
    format!("Invalid nextToken parameter {}.", echoed(submitted))
}

/// `Message` for a `NextToken` the listing being called did not mint, when that listing
/// states a FIXED sentence instead: no part of it comes from the request, and in
/// particular the refused token is not reflected back to the caller.
pub const BAD_NEXT_TOKEN: &str = "Bad 'NextToken'.";

/// The listings that word an unresumable cursor as [`BAD_NEXT_TOKEN`].
///
/// AppConfig does not word this refusal the same way across its listings: the sentence
/// belongs to the OPERATION that refuses the cursor, not to the service. The recorded
/// refusals of the configuration profile listing carry the fixed sentence with the token
/// left out; the recorded refusals of the account-level extension and deployment strategy
/// listings carry the [`next_token_not_issued`] template with the token echoed, which is
/// what every listing not named here states.
pub(super) const FIXED_NEXT_TOKEN_REFUSAL_LISTINGS: &[&str] = &[LISTING_CONFIGURATION_PROFILES];

/// The `Message` the listing `kind` refuses a cursor it will not resume with.
///
/// [`paginate`] owns the cursor rule for every listing this service serves, so the choice
/// of sentence lives here beside it rather than once per `List*` handler, and only
/// [`paginate`] renders it — a caller is handed the message already stated for the listing
/// it called.
pub(super) fn next_token_refusal(kind: &str, submitted: &str) -> String {
    if FIXED_NEXT_TOKEN_REFUSAL_LISTINGS.contains(&kind) {
        BAD_NEXT_TOKEN.to_string()
    } else {
        next_token_not_issued(submitted)
    }
}

// =============================================================================
// `ConflictException` messages
// =============================================================================

/// `Message` for a deployment refused because the environment it targets is not in a
/// state that accepts one.
///
/// AppConfig attributes this conflict to the ENVIRONMENT, and the state it reports is the
/// ENVIRONMENT's own: the sentence's subject is the environment, and the state it names is
/// one of `EnvironmentState`'s members (`READY_FOR_DEPLOYMENT`, `DEPLOYING`,
/// `ROLLING_BACK`, …, `smithy_query(query="shape",shape="EnvironmentState")`) rather than
/// one of the `DeploymentState` values of the deployment holding it — so an environment
/// whose deployment is rolling out and one whose deployment is baking are both reported
/// `DEPLOYING`, which is the only state `EnvironmentState` has for a deployment in flight.
/// The member NAME is what the sentence carries, not `Environment$State`'s CamelCase wire
/// value, so a retry loop keyed on the environment reads the subject AppConfig names.
pub fn environment_not_ready_for_deployment(environment_id: &str, environment_state: &str) -> String {
    let state = state_member_name(environment_state);
    format!(
        "Environment {environment_id} currently has a state of {state}. The current deployment \
         must finish before a new deployment can be started."
    )
}

/// The enum MEMBER NAME for a state value this service stores on a record.
///
/// `Environment$State` is stored in the CamelCase form that member goes on the wire as
/// (see [`ENVIRONMENT_READY_FOR_DEPLOYMENT`]); a refusal that spells a state into a
/// sentence spells the enum's member name instead, which is the form the model declares
/// and the recorded refusals carry. One rule for both state enums: a member name is the
/// served value broken at every boundary where a lower-case character is followed by an
/// upper-case one, upper-cased. A value that carries no such boundary — a member name
/// already, which is every `DeploymentState` value this service stores
/// ([`DEPLOYMENT_DEPLOYING`]), or a member this service never puts a record in — is
/// reported as given, so nothing is silently renamed.
pub(super) fn state_member_name(state: &str) -> String {
    let mut name = String::with_capacity(state.len() + 2);
    let mut previous: Option<char> = None;
    for character in state.chars() {
        if character.is_uppercase() && previous.is_some_and(|earlier| earlier.is_lowercase()) {
            name.push('_');
        }
        name.extend(character.to_uppercase());
        previous = Some(character);
    }
    name
}
