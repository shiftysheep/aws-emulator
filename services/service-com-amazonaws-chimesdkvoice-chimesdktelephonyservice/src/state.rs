// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-chimesdkvoice-chimesdktelephonyservice service.
//!
//! The Voice Connector is this service's primary resource: `CreateVoiceConnector`,
//! `GetVoiceConnector`, `ListVoiceConnectors`, `UpdateVoiceConnector` and
//! `DeleteVoiceConnector` all read and write the one [`VoiceConnectorRecord`] map held
//! here, so every one of them answers from persisted state rather than from its own
//! request. The helpers beside the map (id minting, the announced outbound host name and
//! the derived ARN, the record -> wire-shape projection and the opaque pagination token)
//! live here for the same reason: five operation files share them, and a second copy of any
//! of them would let two operations disagree about one resource.
//!
//! The Voice Connector GROUP is the second resource, and it REFERENCES the first: a group
//! routes inbound calls to the Voice Connectors its items name. Its records live in a map
//! beside the connectors ([`VoiceConnectorGroupRecord`]), and the question a group's write
//! asks of the connector store — does every connector this group routes to exist — is
//! answered in one place ([`ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState::first_absent_voice_connector`]).
//! The REVERSE question — is this connector still referenced by a group, which is what makes
//! a connector undeletable — is answered in one place beside it
//! ([`ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState::referenced_by_voice_connector_group`]),
//! so neither direction of the reference is judged twice.
//!
//! The VOICE TONE ANALYSIS TASK is the third resource, and it too references the first: a
//! task analyses a call of the Voice Connector it is started under. Its records, its clock
//! and its refusals live in one module beside this one ([`voice_tone_analysis`]), reached
//! through the maps that module's own methods read and write.
//!
//! One thing this service reads is NOT in the struct below, because the other Chime
//! services read and write it too and the engine keys state by type: the family's
//! ARN-keyed TAG directory ([`chime_tags`]), which holds the tags of every Voice
//! Connector — including the ones a create was given. The ACCOUNT-level phone number
//! settings — the default outbound calling name the routes under `/settings/phone-number`
//! write and report — are outside it for the same reason: the legacy Amazon Chime endpoint
//! binds those two routes over the SAME account setting, so the record lives in the
//! family's shared store ([`phone_number_settings`]).

use std::collections::{BTreeSet, HashMap};

use ::aws_smithy_types::DateTime;

use crate::ops::types::{
    BadRequestException, ForbiddenException, NotFoundException, ResourceLimitExceededException,
    ServiceFailureException, VoiceConnector, VoiceConnectorGroup, VoiceConnectorItem,
};

/// WHERE a Voice Connector's SIP traffic is announced — the host
/// `VoiceConnector$OutboundHostName` carries, which is an address THIS emulator is reached
/// at rather than a name of the real service's.
mod outbound_host;

pub use outbound_host::{announced_outbound_host, is_outbound_host};

/// A Voice Connector's LOGGING configuration — the switch pair the logging-configuration
/// routes under a connector's own path write and report.
mod logging;

pub use logging::{
    LoggingConfigurationRecord, DEFAULT_ENABLE_MEDIA_METRIC_LOGS, DEFAULT_ENABLE_SIP_LOGS,
};

/// A Voice Connector's TERMINATION settings — the sub-resource configuration the
/// termination routes under a connector's own path write and report.
mod termination;

pub use termination::{
    first_malformed_cidr_block, invalid_cidr_address, termination_not_found,
    voice_connector_termination_not_found, TerminationRecord,
};

/// A Voice Connector's TERMINATION CREDENTIALS — the SIP credential set the routes under a
/// connector's own termination path write, report and remove entries from.
mod termination_credentials;

pub use termination_credentials::{
    delete_voice_connector_termination_credentials_empty_list,
    delete_voice_connector_termination_credentials_not_found,
    list_voice_connector_termination_credentials_not_found, names_an_incomplete_credential,
    put_voice_connector_termination_credentials_incomplete_credential,
    put_voice_connector_termination_credentials_not_found,
    put_voice_connector_termination_credentials_without_termination,
    termination_credentials_limit_rejected, TerminationCredentialRecord, TerminationCredentialSet,
    MAX_TERMINATION_CREDENTIALS_PER_CONNECTOR,
};

/// The VOICE TONE ANALYSIS TASK — the asynchronous request started under a connector's own
/// path, and the clock that moves it out of the queue.
mod voice_tone_analysis;

pub use voice_tone_analysis::{
    voice_tone_analysis_task_limit_reached, voice_tone_analysis_task_not_found,
    VoiceToneAnalysisTaskRecord, MAX_VOICE_TONE_ANALYSIS_TASKS, QUEUED_TO_IN_PROGRESS,
    TASK_STATUS_IN_PROGRESS, TASK_STATUS_IN_QUEUE,
};

/// The ACCOUNT-level phone number settings — the default outbound calling name the routes
/// under `/settings/phone-number` write and report.
mod phone_number_settings;

pub use phone_number_settings::phone_number_settings;

/// WHY a Voice Connector GROUP id resolves to no stored group — the two misses a group
/// lookup can report, and the bounded record of removed ids that tells them apart.
mod voice_connector_group_absence;

pub use voice_connector_group_absence::{
    VoiceConnectorGroupAbsence, MAX_DELETED_VOICE_CONNECTOR_GROUP_IDS,
};

/// Every AWS Region a Voice Connector may be created in — the catalog
/// `ListAvailableVoiceConnectorRegions` reports.
///
/// The value set of the enum `VoiceConnectorAwsRegion`, taken from the constant the crate
/// already carries for it, generated from the model
/// ([`crate::ops::types::VOICE_CONNECTOR_AWS_REGION_VALUES`]), rather than written out a
/// second time here: a hand-kept copy could drift from the model when the model is
/// refreshed. That enum is what `CreateVoiceConnectorRequest$AwsRegion` targets, so it is
/// exactly the set of Regions a create admits — which is why the Region of every stored
/// connector is one of these, and the one a create that named none is given
/// ([`DEFAULT_AWS_REGION`]) is too.
pub const VOICE_CONNECTOR_AWS_REGIONS: &[&str] =
    crate::ops::types::VOICE_CONNECTOR_AWS_REGION_VALUES;

/// The Region a Voice Connector is created in when the request names none.
///
/// From the model: `VoiceConnector$AwsRegion` documents "Default: us-east-1", and
/// `VoiceConnectorAwsRegion` enumerates the ten Regions the member accepts
/// ([`VOICE_CONNECTOR_AWS_REGIONS`]).
pub const DEFAULT_AWS_REGION: &str = "us-east-1";

/// The network type a Voice Connector carries when its create named none.
///
/// From the model: `VoiceConnector$NetworkType` is "The type of network for the Voice
/// Connector" and targets the enum `NetworkType`, whose values are `IPV4_ONLY | DUAL_STACK`
/// (`smithy_query(query="shape", shape="VoiceConnector,NetworkType")`). The input member is
/// optional and the model states no default for it, so the value a connector created without
/// one reports is the one the service's own recordings show — the IPv4-only network every
/// such connector is given.
pub const DEFAULT_NETWORK_TYPE: &str = "IPV4_ONLY";

/// The ARN a resource of this service carries — the one place the Region field of an ARN is
/// decided, for both resource types.
mod resource_arn;

pub use resource_arn::{
    voice_connector_arn_for, voice_connector_group_arn_for, ARN_NAMESPACE, REGIONLESS,
    VOICE_CONNECTOR_GROUP_RESOURCE_TYPE, VOICE_CONNECTOR_RESOURCE_TYPE,
};

/// How many tags one resource of THIS service carries at once: the bound its own model
/// declares on `TagList` (`@length(min: 1, max: 50)`,
/// `smithy_query(query="operation",operation="TagResource")`), which is the family's
/// usual one — so the shared directory's default bound is this service's bound too.
pub const MAX_TAGS_PER_RESOURCE: usize = ::service_common::chime_tags::MAX_TAGS_PER_RESOURCE;

/// Page size `ListVoiceConnectors` uses when the request names no `MaxResults`: the
/// maximum the model allows that member (`ResultMax`, range 1..100).
pub const MAX_LIST_PAGE_SIZE: i32 = 100;

/// The most Voice Connectors this emulator holds at once.
///
/// `voice_connectors` grows by one record per `CreateVoiceConnector` request and shrinks
/// only on an explicit delete, so without a ceiling its entry COUNT — and with it the
/// per-request ordering `ListVoiceConnectors` computes — is set by how many requests a
/// caller makes. AWS bounds the same thing with a per-account Voice Connector service
/// quota and refuses a create past it; the quota's value is adjustable and is not in the
/// model, so this number is the EMULATOR's own bound rather than a claim about AWS's,
/// while the refusal it produces is the error the model declares for exactly this case:
/// `ResourceLimitExceededException` (HTTP 400, "The request exceeds the resource limit.").
pub const MAX_VOICE_CONNECTORS: usize = 500;

/// The most Voice Connector groups this emulator holds at once.
///
/// The same bound, for the same reason, as [`MAX_VOICE_CONNECTORS`]: `voice_connector_groups`
/// grows by one record per `CreateVoiceConnectorGroup` request and shrinks only on an
/// explicit delete, so without a ceiling its entry count is set by how many requests a caller
/// makes. AWS bounds the same thing with an adjustable per-account quota that is not in the
/// model, so this number is the EMULATOR's own bound, while the refusal it produces is the
/// error the model declares for exactly this case: `ResourceLimitExceededException`
/// (HTTP 400, "The request exceeds the resource limit.").
pub const MAX_VOICE_CONNECTOR_GROUPS: usize = 500;

/// The most Voice Connectors ONE group routes to.
///
/// From the model: `VoiceConnectorItem`'s own documentation states "Limit: 3
/// VoiceConnectorItems per Voice Connector group" (`smithy_query(query="shape",
/// shape="VoiceConnectorItem")`), which the list shape itself does not declare as a
/// `@length`, so it is enforced by the handler.
pub const MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP: usize = 3;

// The failures the Voice Connector operations share.
//
// Each of the five handlers raises these through its OWN operation's error enum (the
// variants a model declares differ per operation), but the payload inside is the same
// refusal, and a payload built inline in five places drifts in wording. These
// constructors are the one place each payload's `Code` — a value of the model's
// `ErrorCode` enum — and its message are chosen.

/// The `Code` every `BadRequestException` of this service carries: the `BadRequest` value of
/// the model's `ErrorCode` enum (`smithy_query(query="shape", shape="ErrorCode")`).
pub const BAD_REQUEST_CODE: &str = "BadRequest";

/// `BadRequestException`'s payload: the request broke a rule the service enforces.
pub fn bad_request(message: impl Into<String>) -> BadRequestException {
    bad_request_with_code(BAD_REQUEST_CODE, message)
}

/// `BadRequestException`'s payload carrying a `Code` this service did not pick: the one the
/// member owning a WITHDRAWN resource published for a tagging call naming its ARN
/// (`::service_common::chime_tags::Withdrawal`).
///
/// Only the SHAPE is this model's. The `Code` and the sentence are the owner's, because they
/// state a fact about the owner's resource and the `Code` is what a client branches on, so a
/// code picked here instead would be one the owner never serves for that ARN.
pub fn bad_request_with_code(
    code: impl Into<String>,
    message: impl Into<String>,
) -> BadRequestException {
    BadRequestException {
        code: Some(code.into()),
        message: Some(message.into()),
    }
}

/// `ForbiddenException`'s payload: the request is one this caller may permanently not make.
///
/// The `message` is the SENTENCE the refusal carries, which for a tagging call naming a
/// resource another family member deleted is that member's own wording, read from the shared
/// directory: the class belongs to the owner of the resource, the shape to this model.
/// The `Code` every `ForbiddenException` of this service carries: the `Forbidden` value of
/// the model's `ErrorCode` enum.
pub const FORBIDDEN_CODE: &str = "Forbidden";

pub fn forbidden(message: impl Into<String>) -> ForbiddenException {
    forbidden_with_code(FORBIDDEN_CODE, message)
}

/// `ForbiddenException`'s payload carrying a `Code` this service did not pick, for the same
/// reason as [`bad_request_with_code`]: a withdrawn resource's refusal is its OWNER's, and
/// only the shape is this model's.
pub fn forbidden_with_code(
    code: impl Into<String>,
    message: impl Into<String>,
) -> ForbiddenException {
    ForbiddenException {
        code: Some(code.into()),
        message: Some(message.into()),
    }
}

/// The `Code` every not-found payload of this service carries: the `NotFound` value of the
/// model's `ErrorCode` enum (`smithy_query(query="shape", shape="ErrorCode")`).
pub const NOT_FOUND_CODE: &str = "NotFound";

/// `NotFoundException`'s payload for `message`: the `NotFound` code and that sentence.
///
/// The ONE place the code of a not-found refusal is chosen, so the sentences below — which
/// differ per resource, because the wire words them per resource — cannot disagree about the
/// code a client branches on.
pub fn not_found(message: String) -> NotFoundException {
    NotFoundException {
        code: Some(NOT_FOUND_CODE.to_string()),
        message: Some(message),
    }
}

/// `NotFoundException`'s payload carrying a `Code` this service did not pick, for the same
/// reason as [`bad_request_with_code`]: the refusal an ARN of ANOTHER family member's resource
/// earns is that member's — its `Code` and its sentence — and only the shape is this model's.
pub fn not_found_with_code(
    code: impl Into<String>,
    message: impl Into<String>,
) -> NotFoundException {
    NotFoundException {
        code: Some(code.into()),
        message: Some(message.into()),
    }
}

/// `NotFoundException`'s payload for a well-formed id that names no stored connector: the
/// resource class that could not be resolved, and the id the request gave, quoted.
///
/// The fixed half is the sentence the wire answers a read, an update or a delete of an id no
/// connector holds with, recorded in the
/// `chime-sdk-voice-voice-connector-not-found-and-list` and
/// `chime-sdk-voice-voice-connector-not-found-errors` traces of the `simparity-wire-aws-v1`
/// corpus; the id is the request's.
pub fn voice_connector_not_found(voice_connector_id: &str) -> NotFoundException {
    not_found(format!(
        "Could not find VoiceConnector with Id '{voice_connector_id}'"
    ))
}

// The sentences a Voice Connector GROUP's not-found refusal is worded with.
//
// A group id that resolves to nothing is refused by the three operations that take one in
// their URI label — the read, the update and the delete — and each of them words the
// sentence ITSELF on the wire: they agree on the status (404), the class
// (`NotFoundException`) and the `Code` ([`NOT_FOUND_CODE`]), and differ in the phrase that
// names the id, in its capitalisation and in whether the id is quoted. So the sentence
// belongs to the OPERATION rather than to the resource: one helper per operation below,
// each the one place that operation's wording is written, all of them built through
// [`not_found`] so the code they carry still cannot drift apart.
//
// One operation can also word the two MISSES differently, which is what
// [`VoiceConnectorGroupAbsence`] carries: an id this account held a group under until a
// delete removed it is not reported with the sentence an id it never held one under is. The
// read and the update each state both; the delete states the one sentence recorded for it.
//
// The fixed halves are the ones the wire answered each of these operations with, recorded in
// the `chime-sdk-voice-voice-connector-group-not-found-and-list`,
// `chime-sdk-voice-voice-connector-group-validation-and-not-found`,
// `chime-sdk-voice-voice-connector-group-member-lifecycle` and
// `chime-sdk-voice-voice-connector-group-update-membership-then-delete` traces of the
// `simparity-wire-aws-v1` corpus; the only variable part of each is the id the request's
// URI label carried.

/// `NotFoundException`'s payload for a READ of a group id that names no stored group:
/// `GetVoiceConnectorGroup`'s own sentence, which quotes the id and introduces it by the
/// label the condition in [`VoiceConnectorGroupAbsence`] carries.
///
/// This is the ONE place the read's sentence is written. The read words the two conditions
/// differently: a group the account HELD and a delete removed is reported with the id
/// labelled `Id` and a colon, while an id no group of this account was ever minted under is
/// reported with the id named by the input member's prose words
/// (`GetVoiceConnectorGroupRequest$VoiceConnectorGroupId`, "The Voice Connector group ID")
/// lower-cased and with no colon. Both halves are recorded answers of THIS operation to THIS
/// status and class: the `simparity-wire-aws-v1` traces that read a group their own earlier
/// step deleted (`chime-sdk-voice-voice-connector-group-member-lifecycle`,
/// `chime-sdk-voice-voice-connector-group-update-membership-then-delete`) and the
/// `simparity-behavioral-aws-v1` check that reads a group back after deleting it carry the
/// labelled form, and the traces that read an id no step of theirs ever created
/// (`chime-sdk-voice-voice-connector-group-not-found-and-list`,
/// `chime-sdk-voice-voice-connector-group-validation-and-not-found`) carry the prose form.
/// The id is the request's in both, and the status (404) and the `Code` are the same either
/// way, so the sentence is the only part that reports which of the two misses it was. The
/// store's record of the id is what the service can observe of that difference: the id's own
/// FORM is not, because a caller may name any `\S` string and the ids this store mints are
/// nothing a caller chooses.
pub fn get_voice_connector_group_not_found(
    voice_connector_group_id: &str,
    absence: VoiceConnectorGroupAbsence,
) -> NotFoundException {
    not_found(match absence {
        VoiceConnectorGroupAbsence::Deleted => {
            format!("Could not find VoiceConnectorGroup for Id: '{voice_connector_group_id}'")
        }
        VoiceConnectorGroupAbsence::NeverHeld => format!(
            "Could not find VoiceConnectorGroup for voice connector group id \
             '{voice_connector_group_id}'"
        ),
    })
}

/// `NotFoundException`'s payload for an UPDATE of a group id that names no stored group:
/// `UpdateVoiceConnectorGroup`'s own sentence, worded for the miss the store reports.
///
/// This is the ONE place the update's sentence is written, and like the read's it words the
/// two misses apart: an id a group was HELD under until a delete removed it carries the label
/// `Id` — mixed case, no colon — before the id in single quotes, while an id no group of this
/// account was ever minted under carries the id BARE, with no label, no colon and no quotes,
/// after the resource spelled as one word. Both halves are recorded answers of THIS operation
/// to THIS status and class: the update of a group a step of its own fixture had deleted
/// carries the labelled form (`chime-sdk-voice-voice-connector-group-update-membership-then-delete`
/// of the `simparity-wire-aws-v1` corpus, and the behavioral check that updates a group it
/// deleted), and the update of an id no step of its fixture ever created carries the bare form
/// (`chime-sdk-voice-voice-connector-group-not-found-and-list` and
/// `chime-sdk-voice-voice-connector-group-validation-and-not-found` of the same corpus) — the
/// bare form this service's termination-credential refusals use as well
/// ([`list_voice_connector_termination_credentials_not_found`]). The id the request's URI
/// label carried is the only variable part of either.
pub fn update_voice_connector_group_not_found(
    voice_connector_group_id: &str,
    absence: VoiceConnectorGroupAbsence,
) -> NotFoundException {
    not_found(match absence {
        VoiceConnectorGroupAbsence::Deleted => {
            format!("Could not find VoiceConnectorGroup for Id '{voice_connector_group_id}'")
        }
        VoiceConnectorGroupAbsence::NeverHeld => {
            format!("Could not find VoiceConnectorGroup for {voice_connector_group_id}")
        }
    })
}

/// `NotFoundException`'s payload for a DELETE of a group id that names no stored group:
/// `DeleteVoiceConnectorGroup`'s own sentence, which labels the id `ID` in upper case, with
/// no colon, and quotes it.
pub fn delete_voice_connector_group_not_found(voice_connector_group_id: &str) -> NotFoundException {
    not_found(format!(
        "Could not find VoiceConnectorGroup for ID '{voice_connector_group_id}'"
    ))
}

/// `BadRequestException`'s payload for a delete of a Voice Connector a stored group still
/// routes to: a resource another resource of this service references cannot be destroyed
/// while the reference stands, so the delete is refused and nothing is written.
///
/// The fixed halves of the sentence are the wire's for exactly that refusal, recorded in the
/// `chime-sdk-voice.voice-connector-in-group-delete-rejected` trace of the
/// `simparity-behavioral-aws-v1` corpus; the only variable part is the id the request named.
///
/// The `Code` is the generic [`BAD_REQUEST_CODE`]: what the recording pins for this refusal is
/// the status, the error shape and that sentence, and it shows no `Code` of its own, so the
/// code is the one every other `BadRequestException` of this service carries rather than a
/// value of the model's `ErrorCode` enum picked here. A recording that shows a `Code` for it
/// replaces this choice.
pub fn voice_connector_still_grouped(voice_connector_id: &str) -> BadRequestException {
    bad_request(format!(
        "Could not delete VoiceConnector '{voice_connector_id}' with associated \
         VoiceConnectorGroups"
    ))
}

/// `ServiceFailureException`'s payload for a state store that could not be reached —
/// the one case a handler cannot serve from state at all.
pub fn store_unavailable() -> ServiceFailureException {
    ServiceFailureException {
        code: Some("ServiceFailure".to_string()),
        message: Some("the Voice Connector store is unavailable".to_string()),
    }
}

/// `ResourceLimitExceededException`'s payload for a store already holding
/// [`MAX_VOICE_CONNECTORS`] connectors.
pub fn voice_connector_limit_reached() -> ResourceLimitExceededException {
    ResourceLimitExceededException {
        code: Some("ResourceLimitExceeded".to_string()),
        message: Some(format!(
            "this account already holds the maximum of {MAX_VOICE_CONNECTORS} Voice Connectors"
        )),
    }
}

/// `ResourceLimitExceededException`'s payload for a store already holding
/// [`MAX_VOICE_CONNECTOR_GROUPS`] connector groups.
///
/// The CLASS and the status are the model's for exactly this case; the SENTENCE is this
/// emulator's own, worded like the connector ceiling's above, because no recording of this
/// service shows AWS's sentence for a quota refusal and neither the model nor the API
/// reference states one. A recording that shows it replaces this text.
pub fn voice_connector_group_limit_reached() -> ResourceLimitExceededException {
    ResourceLimitExceededException {
        code: Some("ResourceLimitExceeded".to_string()),
        message: Some(format!(
            "this account already holds the maximum of {MAX_VOICE_CONNECTOR_GROUPS} Voice \
             Connector groups"
        )),
    }
}

/// `ResourceLimitExceededException`'s payload for a group asked to route to more than
/// [`MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP`] Voice Connectors; `requested` is how many the
/// request named.
///
/// The LIMIT is the model's own documentation (see
/// [`MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP`]) and the class is the one the model declares for
/// a limit; the SENTENCE is this emulator's own, for the reason
/// [`voice_connector_group_limit_reached`] gives — no recording of this service shows AWS's
/// wording for a quota refusal.
pub fn voice_connector_items_limit_reached(requested: usize) -> ResourceLimitExceededException {
    ResourceLimitExceededException {
        code: Some("ResourceLimitExceeded".to_string()),
        message: Some(voice_connector_items_limit_message(requested)),
    }
}

/// `BadRequestException`'s payload for the SAME ceiling, for an operation whose model
/// declares no limit error: a group's routing is written by two operations and only one of
/// them lists `ResourceLimitExceededException` (`smithy_query(query="operation",
/// operation="UpdateVoiceConnectorGroup")` lists `BadRequestException` and no limit error),
/// so the two state the one fact under the class each declares.
pub fn voice_connector_items_limit_rejected(requested: usize) -> BadRequestException {
    bad_request(voice_connector_items_limit_message(requested))
}

/// The sentence both refusals of the per-group item ceiling state; `requested` is how many
/// Voice Connectors the request named. Stated once so the two classes cannot word it
/// differently.
fn voice_connector_items_limit_message(requested: usize) -> String {
    format!(
        "{requested} Voice Connectors were requested for this group, which is more than \
         the maximum of {MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP} per Voice Connector group"
    )
}

/// The HIGHEST routing priority one of a group's items may carry: the per-group item ceiling
/// ([`MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP`]).
///
/// A group's priorities ORDER the connectors it routes to — "Calls are routed to hosts in
/// priority order, with 1 as the highest priority"
/// (`smithy_query(query="shape", shape="VoiceConnectorItem")`) — so the range a priority may
/// take is the number of positions a group HAS, which is that ceiling. The member's own
/// `@range(min: 1, max: 99)` is wider than the group it orders, and the list shape declares no
/// `@length`, so the service enforces the tighter bound itself
/// ([`voice_connector_item_priority_rejected`]).
pub const MAX_VOICE_CONNECTOR_ITEM_PRIORITY: i32 = MAX_VOICE_CONNECTOR_ITEMS_PER_GROUP as i32;

/// The LOWEST routing priority one of a group's items may carry: the highest priority there
/// is, which is the floor the member's own `@range` starts at too.
pub const MIN_VOICE_CONNECTOR_ITEM_PRIORITY: i32 = 1;

/// Whether `priority` lies outside the range a group's routing admits
/// ([`MIN_VOICE_CONNECTOR_ITEM_PRIORITY`]..=[`MAX_VOICE_CONNECTOR_ITEM_PRIORITY`]).
///
/// The ONE place that question is answered, so the two operations that write a group's routing
/// — its create and its update — cannot admit different priorities into one store.
#[must_use]
pub fn voice_connector_item_priority_out_of_range(priority: i32) -> bool {
    !(MIN_VOICE_CONNECTOR_ITEM_PRIORITY..=MAX_VOICE_CONNECTOR_ITEM_PRIORITY).contains(&priority)
}

/// `BadRequestException`'s payload for a group write naming a routing priority outside that
/// range: the refusal states the range it enforces and nothing of the request, so a group's
/// stored routing is left as it was.
///
/// The fixed text is the sentence the wire states for exactly this refusal, recorded in the
/// `chime-sdk-voice.group-update-member-priority-above-three-rejected` unit of the
/// `simparity-behavioral-aws-v1` corpus; the two numbers in it are the bounds this service
/// enforces, read from the constants above rather than written out, so the sentence cannot
/// state a range the check does not apply. The `Code` is the generic [`BAD_REQUEST_CODE`],
/// like every other `BadRequestException` of this service whose recording shows no `Code` of
/// its own.
pub fn voice_connector_item_priority_rejected() -> BadRequestException {
    bad_request(format!(
        "VoiceConnectorItems priorities should be between \
         {MIN_VOICE_CONNECTOR_ITEM_PRIORITY} and {MAX_VOICE_CONNECTOR_ITEM_PRIORITY}"
    ))
}

/// The `CallDistributionType` whose group spreads inbound calls EVENLY over the Voice
/// Connectors it routes to: the `LoadBalancedDistribution` value of the model's enum
/// (`smithy_query(query="shape", shape="CallDistributionType")`, whose other value is
/// `PriorityWeightedDistribution`).
///
/// Named here because it is the one value that leaves an item's routing PRIORITY nothing to
/// say: a group whose calls are spread evenly has no order for a priority to state
/// ([`names_priorities_for_load_balanced_distribution`]).
pub const LOAD_BALANCED_DISTRIBUTION: &str = "LoadBalancedDistribution";

/// Whether a group write pairs that distribution type with per-item routing priorities:
/// `call_distribution_type` is the type the REQUEST names (`None` when it names none) and
/// `items` are the `VoiceConnectorItems` it carries, read before the modelled default fills
/// a priority in, so a STATED priority is told apart from an absent one.
///
/// The ONE place that question is answered, so the two operations that write a group's
/// routing — its create and its update — cannot let into one store a configuration the other
/// refuses.
#[must_use]
pub fn names_priorities_for_load_balanced_distribution(
    call_distribution_type: Option<&str>,
    items: &[VoiceConnectorItem],
) -> bool {
    call_distribution_type == Some(LOAD_BALANCED_DISTRIBUTION)
        && items.iter().any(|item| item.priority.is_some())
}

/// `BadRequestException`'s payload for that pairing: the write is refused and the group's
/// stored name, routing and distribution type are left exactly as they were.
///
/// The sentence is the one the wire states for exactly this refusal, recorded in the
/// `chime-sdk-voice-voice-connector-group-member-lifecycle` trace of the
/// `simparity-wire-aws-v1` corpus, and it has NO variable part: it names neither the items
/// nor the priorities the request carried. The `Code` is the generic [`BAD_REQUEST_CODE`],
/// like every other `BadRequestException` of this service whose recording shows no `Code` of
/// its own.
pub fn voice_connector_item_priorities_rejected() -> BadRequestException {
    bad_request(
        "VoiceConnectorItems can not include priorities for a Load Balanced Call \
         Distribution Type",
    )
}

/// `BadRequestException`'s payload for a delete of a Voice Connector group that something
/// is still attached to: the group names the resources it routes to, and those have to be
/// removed before the group is.
///
/// The RULE is `DeleteVoiceConnectorGroup`'s own documentation — "Any VoiceConnectorItems
/// and phone numbers associated with the group must be removed before it can be deleted"
/// (`smithy_query(query="doc", shape="DeleteVoiceConnectorGroup")`) — and the fixed half of
/// the sentence below is the one the wire states for it, recorded in the
/// `chime-sdk-voice.voice-connector-group-with-members-delete-rejected` unit of the
/// `simparity-behavioral-aws-v1` corpus; the quoted id is the request's. The `Code` is the
/// generic [`BAD_REQUEST_CODE`], because the model's `ErrorCode` enum publishes no value
/// naming a group's connector associations (`smithy_query(query="shape",
/// shape="ErrorCode")` lists `PhoneNumberAssociationsExist` and
/// `VoiceConnectorGroupAssociationsExist`, each of which states a different fact).
pub fn voice_connector_group_still_associated(
    voice_connector_group_id: &str,
) -> BadRequestException {
    bad_request(format!(
        "Cannot delete VoiceConnectorGroup '{voice_connector_group_id}' with associated voice \
         connectors."
    ))
}

/// `BadRequestException`'s payload for a tagging call whose `ResourceARN` addresses no
/// taggable resource of this family — the ONE refusal the generic tagging routes answer such
/// a call with ([`ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState::taggable`]).
///
/// The sentence is the family's fixed one
/// ([`::service_common::chime_tags::INVALID_TAGGED_RESOURCE`]) and names no value of the
/// request; the `Code` is this model's generic [`BAD_REQUEST_CODE`], because the request is
/// outside what the API can address rather than a lookup that missed. Read by all three
/// generic tagging operations, so the three cannot word one refusal three ways, and published
/// for a sibling to answer with ([`absent_voice_connector_refusal`]).
pub fn invalid_tagged_resource() -> BadRequestException {
    bad_request(::service_common::chime_tags::INVALID_TAGGED_RESOURCE)
}

/// `BadRequestException`'s payload for a tagging call that would take a resource past
/// [`MAX_TAGS_PER_RESOURCE`] tags.
///
/// The family's one answer for that refusal: the modelled `BadRequestException` (HTTP 400)
/// carrying the family's one sentence
/// (`::service_common::chime_tags::resultant_tag_set_message`), read with THIS model's tag
/// ceiling. The generic tagging routes are served by whichever family member a request
/// reached, so the refusal a resource earns has to be the same whichever one answered it — and
/// a shape only this model declares would be a code the addressed member's own model never
/// names.
pub fn tag_set_over_ceiling() -> BadRequestException {
    bad_request(::service_common::chime_tags::resultant_tag_set_message(
        MAX_TAGS_PER_RESOURCE,
    ))
}

/// One persisted Voice Connector.
///
/// Mirrors the model's `VoiceConnector` structure, but with the members the service
/// always knows held as non-optional: a stored connector always has an id, a name, a
/// Region, an outbound host name, an encryption flag, an ARN, a NETWORK TYPE and both
/// timestamps. The network type is non-optional because every connector has one — the
/// create's value, or [`DEFAULT_NETWORK_TYPE`] when the request named none — so no
/// projection of a stored connector can leave the member out. `IntegrationType` stays
/// optional because a connector only has one when the create asked for one. The
/// connector's TAGS are not here: they live in the family's shared ARN-keyed directory
/// ([`chime_tags`]), which is what the generic tagging routes read and write.
#[derive(Debug, Clone)]
pub struct VoiceConnectorRecord {
    pub voice_connector_id: String,
    pub name: String,
    pub aws_region: String,
    pub outbound_host_name: String,
    pub require_encryption: bool,
    pub voice_connector_arn: String,
    pub integration_type: Option<String>,
    pub network_type: String,
    pub created_timestamp: DateTime,
    pub updated_timestamp: DateTime,
    /// The connector's TERMINATION settings, or `None` while none have been written: the
    /// sub-resource `PutVoiceConnectorTermination` writes and `GetVoiceConnectorTermination`
    /// reports. Held on the connector rather than in a map beside it, for the reason
    /// [`termination`] gives, so a connector's delete takes its termination settings with it.
    pub termination: Option<TerminationRecord>,
    /// The connector's TERMINATION CREDENTIALS: the SIP credential set
    /// `PutVoiceConnectorTerminationCredentials` writes,
    /// `ListVoiceConnectorTerminationCredentials` reports the user names of and
    /// `DeleteVoiceConnectorTerminationCredentials` removes entries from. Empty until a write
    /// of its own stores credentials, and held on the connector rather than in a map beside
    /// it, for the reason [`termination_credentials`] gives, so a connector's delete takes its
    /// credentials with it.
    pub termination_credentials: TerminationCredentialSet,
    /// The connector's LOGGING configuration: the switch pair
    /// `PutVoiceConnectorLoggingConfiguration` writes and
    /// `GetVoiceConnectorLoggingConfiguration` reports. Non-optional because the model binds
    /// no delete for it, so a connector always HAS one — both switches off until a write of
    /// its own replaces it, for the reason [`logging`] gives.
    pub logging_configuration: LoggingConfigurationRecord,
}

impl VoiceConnectorRecord {
    /// Build the record a `CreateVoiceConnector` request asks for. `voice_connector_arn`
    /// is DERIVED from the minted id and the Region rather than taken from the request, and
    /// `outbound_host_name` is the address this emulator announces the connector's SIP
    /// traffic at ([`announced_outbound_host`]), resolved once here and stored — so every
    /// operation that returns this resource reports the same two values.
    ///
    /// `network_type` is the create's own member, defaulted to [`DEFAULT_NETWORK_TYPE`]
    /// when the request named none: the stored connector holds a network type either way,
    /// which is what lets every later read report one.
    pub fn new(
        voice_connector_id: String,
        name: String,
        aws_region: String,
        require_encryption: bool,
        network_type: Option<String>,
        outbound_host_name: String,
        created: DateTime,
    ) -> Self {
        let voice_connector_arn = voice_connector_arn_for(&aws_region, &voice_connector_id);
        Self {
            voice_connector_id,
            name,
            aws_region,
            outbound_host_name,
            require_encryption,
            voice_connector_arn,
            integration_type: None,
            network_type: network_type
                .unwrap_or_else(|| DEFAULT_NETWORK_TYPE.to_string()),
            created_timestamp: created,
            updated_timestamp: created,
            // A created connector carries no termination settings: they exist once a write
            // of its own puts them, which is what lets a read report whether it has any.
            termination: None,
            // Nor any SIP credentials: a created connector's credential set is empty until a
            // write of its own stores credentials in it.
            termination_credentials: TerminationCredentialSet::default(),
            // A created connector's logging IS configured, with both reports switched off:
            // the configuration cannot be removed, only replaced, so the one a connector
            // starts with is this service's defaults.
            logging_configuration: LoggingConfigurationRecord::default(),
        }
    }

    /// Project the stored record onto the model's `VoiceConnector` shape — the one
    /// conversion every operation that returns a connector goes through, so a create,
    /// a get, a list and an update cannot report the same resource differently.
    pub fn to_shape(&self) -> VoiceConnector {
        VoiceConnector {
            voice_connector_id: Some(self.voice_connector_id.clone()),
            aws_region: Some(self.aws_region.clone()),
            name: Some(self.name.clone()),
            outbound_host_name: Some(self.outbound_host_name.clone()),
            require_encryption: Some(self.require_encryption),
            created_timestamp: Some(self.created_timestamp),
            updated_timestamp: Some(self.updated_timestamp),
            voice_connector_arn: Some(self.voice_connector_arn.clone()),
            integration_type: self.integration_type.clone(),
            network_type: Some(self.network_type.clone()),
        }
    }
}

/// One persisted Voice Connector GROUP.
///
/// Mirrors the model's `VoiceConnectorGroup` structure with the members the service always
/// knows held as non-optional: a stored group always has an id, a name, an ARN and both
/// timestamps. `call_distribution_type` stays optional because the create request may omit
/// it, and the ITEMS are held as the `(VoiceConnectorId, Priority)` pairs the request named,
/// so the group reports the connectors it routes to in the order it was given them.
#[derive(Debug, Clone)]
pub struct VoiceConnectorGroupRecord {
    pub voice_connector_group_id: String,
    pub name: String,
    pub voice_connector_group_arn: String,
    pub call_distribution_type: Option<String>,
    pub voice_connector_items: Vec<(String, i32)>,
    pub created_timestamp: DateTime,
    pub updated_timestamp: DateTime,
}

impl VoiceConnectorGroupRecord {
    /// Build the record a `CreateVoiceConnectorGroup` request asks for. The ARN is DERIVED
    /// from the minted id rather than taken from the request, so every operation that
    /// returns this resource reports the same value.
    ///
    /// The group carries no Region member of its own (`smithy_query(query="shape",
    /// shape="VoiceConnectorGroup")`) and spans Regions, so the ARN names NO Region: it comes
    /// from [`voice_connector_group_arn_for`], where that decision is made for both of this
    /// service's resource types at once.
    pub fn new(
        voice_connector_group_id: String,
        name: String,
        call_distribution_type: Option<String>,
        voice_connector_items: Vec<(String, i32)>,
        created: DateTime,
    ) -> Self {
        let voice_connector_group_arn = voice_connector_group_arn_for(&voice_connector_group_id);
        Self {
            voice_connector_group_id,
            name,
            voice_connector_group_arn,
            call_distribution_type,
            voice_connector_items,
            created_timestamp: created,
            updated_timestamp: created,
        }
    }

    /// Project the stored record onto the model's `VoiceConnectorGroup` shape — the one
    /// conversion every operation that returns a group goes through, so a create and a get
    /// cannot report the same resource differently.
    pub fn to_shape(&self) -> VoiceConnectorGroup {
        VoiceConnectorGroup {
            voice_connector_group_id: Some(self.voice_connector_group_id.clone()),
            name: Some(self.name.clone()),
            voice_connector_items: Some(
                self.voice_connector_items
                    .iter()
                    .map(|(voice_connector_id, priority)| VoiceConnectorItem {
                        voice_connector_id: voice_connector_id.clone(),
                        priority: Some(*priority),
                    })
                    .collect(),
            ),
            created_timestamp: Some(self.created_timestamp),
            updated_timestamp: Some(self.updated_timestamp),
            voice_connector_group_arn: Some(self.voice_connector_group_arn.clone()),
            call_distribution_type: self.call_distribution_type.clone(),
        }
    }
}

/// Per-service state for com-amazonaws-chimesdkvoice-chimesdktelephonyservice. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState {
    /// Every Voice Connector that currently exists, keyed by its `VoiceConnectorId`.
    pub voice_connectors: HashMap<String, VoiceConnectorRecord>,
    /// Counter the minted ids are derived from. Only ever used by
    /// [`Self::mint_voice_connector_id`]; it is NOT an id itself.
    pub next_connector_seq: u64,
    /// Every Voice Connector group that currently exists, keyed by its
    /// `VoiceConnectorGroupId`. Beside the connectors rather than inside them: a group
    /// REFERENCES connectors, and the same connector may be routed to by several groups.
    pub voice_connector_groups: HashMap<String, VoiceConnectorGroupRecord>,
    /// Counter the minted group ids are derived from, the counterpart of
    /// [`Self::next_connector_seq`] for [`Self::mint_voice_connector_group_id`].
    pub next_group_seq: u64,
    /// Every `VoiceConnectorGroupId` this account HELD a group under and an accepted
    /// `DeleteVoiceConnectorGroup` has since removed.
    ///
    /// Beside `voice_connector_groups` rather than inside it, because that map holds the
    /// groups that EXIST: an entry here is the record that one once did, which is what tells
    /// a later lookup's miss apart from a miss on an id no create of this account ever
    /// minted ([`Self::voice_connector_group_absence`]). Written ONLY by
    /// [`Self::remove_voice_connector_group`], which bounds it
    /// ([`MAX_DELETED_VOICE_CONNECTOR_GROUP_IDS`]) — hence private to this module, so no
    /// handler can record an id past that ceiling. Kept in id order, which is the order an
    /// entry gives way in; nothing else reads it, so a removed group is still absent from
    /// every read, listing and reference check.
    deleted_voice_connector_group_ids: BTreeSet<String>,
    /// Every started voice tone analysis task, keyed by its minted
    /// `VoiceToneAnalysisTaskId`. Beside the connectors rather than inside them, for the
    /// reason [`voice_tone_analysis`] gives: a task is a resource of its own, addressed by
    /// its own id under the connector it runs on.
    pub voice_tone_analysis_tasks: HashMap<String, VoiceToneAnalysisTaskRecord>,
    /// `ClientRequestToken` -> `VoiceToneAnalysisTaskId`, keyed by the connector the start
    /// addressed beside the token, so a replayed start answers with the task the first one
    /// minted instead of starting a second. Bounded by `voice_tone_analysis_tasks`, and so by
    /// [`MAX_VOICE_TONE_ANALYSIS_TASKS`]: an entry is written only beside the task it minted.
    pub voice_tone_analysis_task_tokens: HashMap<String, String>,
    /// Counter the minted task ids are derived from, the counterpart of
    /// [`Self::next_connector_seq`] for [`Self::mint_voice_tone_analysis_task_id`].
    pub next_voice_tone_analysis_task_seq: u64,
}

impl ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState {
    /// Mint a fresh `VoiceConnectorId` that no stored connector holds.
    ///
    /// The model constrains the id to `^([a-z0-9]{21,22}|<uuid>)$`, so the id is the
    /// first 21 lowercase-hex characters of a digest of the counter: inside the
    /// character class, the modelled length, and distinct for every counter value. The
    /// caller must insert the record under the returned id while still holding the same
    /// state lock, or the id it returned names nothing.
    pub fn mint_voice_connector_id(&mut self) -> String {
        loop {
            self.next_connector_seq += 1;
            let candidate = voice_connector_id_for(self.next_connector_seq);
            if !self.voice_connectors.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Mint a fresh `VoiceConnectorGroupId` that no stored group holds.
    ///
    /// The model constrains the id only to `\S` (`NonEmptyString`), so it is minted the
    /// same way a connector's is — 21 lowercase hex characters of a digest of the group
    /// counter — which satisfies that constraint and is distinct for every counter value.
    /// The caller must insert the record under the returned id while still holding the same
    /// state lock, or the id it returned names nothing.
    pub fn mint_voice_connector_group_id(&mut self) -> String {
        loop {
            self.next_group_seq += 1;
            let candidate = voice_connector_group_id_for(self.next_group_seq);
            if !self.voice_connector_groups.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// The FIRST id of `referenced` that no stored Voice Connector holds, in the order the
    /// request named them, or `None` when the store holds every one of them.
    ///
    /// One place answers "does this group's routing reference a connector that exists",
    /// so a create and any later write of the same references cannot disagree.
    pub fn first_absent_voice_connector<'a>(
        &self,
        referenced: impl IntoIterator<Item = &'a str>,
    ) -> Option<String> {
        referenced
            .into_iter()
            .find(|id| !self.voice_connectors.contains_key(*id))
            .map(str::to_string)
    }

    /// Whether a stored group's routing still references `voice_connector_id`.
    ///
    /// The other direction of [`Self::first_absent_voice_connector`]: that one answers
    /// "does this group's routing reference a connector that exists", this one answers
    /// "is this connector still referenced by a group" — the question every write that
    /// would destroy a referenced connector has to ask. Answered in one place so a
    /// connector's delete and any later operation that has to honour the same reference
    /// cannot disagree about it. A yes/no, because the refusal it drives names the
    /// connector the request addressed and no group.
    pub fn referenced_by_voice_connector_group(&self, voice_connector_id: &str) -> bool {
        self.voice_connector_groups.values().any(|group| {
            group
                .voice_connector_items
                .iter()
                .any(|(id, _)| id == voice_connector_id)
        })
    }

    /// Every stored id in the one stable order `ListVoiceConnectors` pages over.
    ///
    /// Sorted by id, which is a total order over the keys themselves: it needs no second
    /// structure beside `voice_connectors` to stay in step with it, so a page boundary
    /// cannot drift from the map it indexes.
    pub fn voice_connector_ids_in_page_order(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.voice_connectors.keys().cloned().collect();
        ids.sort();
        ids
    }

    /// Every stored GROUP id in the one stable order `ListVoiceConnectorGroups` pages over.
    ///
    /// The group counterpart of [`Self::voice_connector_ids_in_page_order`], ordered the same
    /// way and for the same reason: sorting the keys themselves is a total order that needs no
    /// second structure beside `voice_connector_groups` to stay in step with it, so a page
    /// boundary cannot drift from the map it indexes and a group a delete removed simply
    /// stops being listed.
    pub fn voice_connector_group_ids_in_page_order(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.voice_connector_groups.keys().cloned().collect();
        ids.sort();
        ids
    }

    /// Whether a tagging call may address `arn` at all.
    ///
    /// The question is in two halves. The FIRST is about the ARN's FORM, and is settled
    /// before any store is read: an ARN addresses something taggable only when it NAMES a
    /// resource of a type the family tags
    /// ([`::service_common::chime_tags::names_taggable_family_resource`]), so a value that is
    /// no ARN, one of another vendor, one naming a Chime resource type no member tags — a
    /// Voice Connector GROUP, whose create declares no `Tags` member at all, or a mis-spelled
    /// type — and one spelling a taggable type with no id under it all address nothing,
    /// whichever member serves the call.
    ///
    /// The SECOND half is a lookup only the member owning the resource type can make. An ARN
    /// of the one type this service mints and tags ([`VOICE_CONNECTOR_RESOURCE_TYPE`]) is
    /// resolved against this store, and against the connector's OWN ARN rather than its id
    /// alone: an ARN is minted from the connector's Region, this account and its id, so a
    /// value carrying a live connector's id under another Region, account or partition names
    /// no connector here. An ARN of a sibling's taggable type is taken at its word, because
    /// the member serving a tagging call cannot read a sibling's store — what tells it the
    /// resource is gone is the record that sibling publishes in the family's shared directory
    /// ([`::service_common::chime_tags::ChimeTagDirectory::withdrawn_refusal`]), which is the
    /// same record THIS service publishes for its own connectors
    /// ([`absent_voice_connector_refusal`]).
    pub fn taggable(&self, arn: &str) -> bool {
        if !::service_common::chime_tags::names_taggable_family_resource(arn) {
            return false;
        }
        match ::service_common::arn::resource_id_of_type(arn, VOICE_CONNECTOR_RESOURCE_TYPE) {
            Some(voice_connector_id) => self
                .voice_connectors
                .get(voice_connector_id)
                .is_some_and(|record| record.voice_connector_arn == arn),
            // Another member's resource type: the form rule above already answered that it
            // is one the family tags.
            None => true,
        }
    }
}

/// The refusal THIS service publishes for an ARN of its own resource type that names none of
/// the Voice Connectors it holds, so a SIBLING serving a tagging call for that ARN answers it
/// too ([`::service_common::chime_tags::ChimeTagDirectory::publish_live_resource`]).
///
/// The same class, `Code` and sentence [`invalid_tagged_resource`] carries — the answer this
/// service gives for exactly that ARN out of its own store — because one ARN earns one
/// refusal whichever member a client's tagging call happens to reach.
///
/// The ARN the refusal is worded for is the parameter the family's directory words every
/// published refusal by
/// ([`::service_common::chime_tags::AbsentResourceRefusal`]); this service's sentence is fixed
/// text naming no value of the request, so it answers the same refusal for every ARN of its
/// type that names no connector.
#[must_use]
pub fn absent_voice_connector_refusal(
    _resource_arn: &str,
) -> ::service_common::chime_tags::Withdrawal {
    ::service_common::chime_tags::Withdrawal::new(
        ::service_common::chime_tags::WithdrawnClass::InvalidRequest,
        BAD_REQUEST_CODE,
        ::service_common::chime_tags::INVALID_TAGGED_RESOURCE,
    )
}

/// How many characters a minted id carries: the modelled `^[a-z0-9]{21,22}$` alternative's
/// lower bound, which also satisfies the `\S` a group id is constrained to.
const MINTED_ID_LENGTH: usize = 21;

/// The id one counter value mints under `label`: [`MINTED_ID_LENGTH`] lowercase hex
/// characters of a digest of the two.
///
/// ONE derivation for both resources, so the two id forms cannot drift; the LABEL is what
/// keeps them apart, so one counter value cannot mint the same id for a connector and for a
/// group.
fn minted_id(label: &str, seq: u64) -> String {
    use sha2::{Digest as _, Sha256};

    let digest = Sha256::digest(format!("{label}/{seq}").as_bytes());
    let mut id = hex::encode(digest);
    id.truncate(MINTED_ID_LENGTH);
    id
}

/// The id derived from one counter value, which satisfies the modelled
/// `^[a-z0-9]{21,22}$` alternative.
fn voice_connector_id_for(seq: u64) -> String {
    minted_id("chime-sdk-voice/voice-connector", seq)
}

/// The group id derived from one counter value, which satisfies the modelled `\S`
/// constraint on `VoiceConnectorGroupId`.
fn voice_connector_group_id_for(seq: u64) -> String {
    minted_id("chime-sdk-voice/voice-connector-group", seq)
}

/// The wall-clock instant to stamp on a record being created or updated.
pub fn current_timestamp() -> DateTime {
    timestamp(::std::time::SystemTime::now())
}

/// One instant as the modelled `Iso8601Timestamp` every record of this service stamps.
///
/// The ONE rendering of an instant this store has: [`current_timestamp`] is this applied to
/// now, and a transition the clock OWED is this applied to the instant it fell due — so a
/// value a caller was told and a value materialised later cannot be rendered differently.
pub fn timestamp(at: ::std::time::SystemTime) -> DateTime {
    let since_epoch = at
        .duration_since(::std::time::UNIX_EPOCH)
        .unwrap_or_default();
    DateTime::from_secs_f64(since_epoch.as_secs_f64())
}

/// Prefix carried inside a CONNECTOR listing's pagination token, so a token from somewhere
/// else is rejected rather than read as an id.
const PAGE_TOKEN_PREFIX: &str = "voice-connector:";

/// Prefix carried inside a GROUP listing's pagination token.
///
/// Distinct from [`PAGE_TOKEN_PREFIX`] because the two listings page over different key
/// spaces: a token one listing issued names an id the other's store may not hold, so each
/// listing accepts only the tokens it issued itself.
const GROUP_PAGE_TOKEN_PREFIX: &str = "voice-connector-group:";

/// Encode the opaque `NextToken` that resumes a CONNECTOR listing after `last_id`.
///
/// Opaque to the caller (hex of a tagged byte string) because the model gives `NextToken`
/// no structure: a client must pass back what it was handed, not construct one.
pub fn encode_page_token(last_id: &str) -> String {
    encode_token(PAGE_TOKEN_PREFIX, last_id)
}

/// The id a CONNECTOR listing's page token resumes after, or `None` when the token was not
/// one that listing issued.
pub fn decode_page_token(token: &str) -> Option<String> {
    decode_token(PAGE_TOKEN_PREFIX, token)
}

/// Encode the opaque `NextToken` that resumes a GROUP listing after `last_id`, the group
/// counterpart of [`encode_page_token`].
pub fn encode_group_page_token(last_id: &str) -> String {
    encode_token(GROUP_PAGE_TOKEN_PREFIX, last_id)
}

/// The group id a GROUP listing's page token resumes after, or `None` when the token was not
/// one that listing issued.
pub fn decode_group_page_token(token: &str) -> Option<String> {
    decode_token(GROUP_PAGE_TOKEN_PREFIX, token)
}

/// The ONE encoding every page token of this service carries, so two listings cannot hand
/// back tokens of different forms.
fn encode_token(prefix: &str, last_id: &str) -> String {
    hex::encode(format!("{prefix}{last_id}"))
}

/// The id `token` resumes after when it carries `prefix`, and `None` otherwise — a token
/// this service never issued, and one another listing issued, are both refused here.
fn decode_token(prefix: &str, token: &str) -> Option<String> {
    let bytes = hex::decode(token).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    text.strip_prefix(prefix).map(str::to_string)
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState>)
}

/// The SHARED Chime TAG directory in the shared engine: call it with a handler's
/// `&*self.engine`.
///
/// A resource's tags are keyed by ARN and live in ONE directory
/// ([`::service_common::chime_tags::ChimeTagDirectory`]) rather than on the
/// [`VoiceConnectorRecord`]s of this state struct, because the family's generic tagging
/// routes are served by one member for every member's resource: a copy inside
/// [`ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState`] would be invisible to the
/// sibling serving a tagging call, which would then report "no tags" for a connector that
/// has them.
///
/// LOCK ORDER: a writer takes [`service_state`] first and this directory second, and no
/// reader holds this one while taking another store, so the order cannot invert.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn chime_tags<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<::service_common::chime_tags::ChimeTagDirectory>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<::service_common::chime_tags::ChimeTagDirectory>)
}
