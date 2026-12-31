// SPDX-License-Identifier: CC0-1.0

//! What an operation decides about a value ON ITS OWN FACE, before it resolves anything
//! against the store.
//!
//! An identifier that is not an identifier of the kind the member takes names no resource
//! that could exist, so the operation refuses it where it reads it rather than looking it up
//! and reporting whatever the lookup says: a client told the resource is missing retries or
//! re-creates, where a client told the parameter is wrong fixes its request.
//!
//! The QUESTIONS live here once — is this value an ARN at all, is it the ARN of a log group,
//! is this identifier's name form a name CloudWatch Logs holds — because several surfaces ask
//! the same one. The SENTENCE belongs to the surface that states it, so each sentence is
//! named for the surface whose refusals carry it: a member read as an ARN and handed no ARN
//! states [`INVALID_ARN_MESSAGE`], an ARN outside the form an anomaly detector's ARN is written
//! in is refused with the expression that form is published as
//! ([`anomaly_detector_arn_refusal`]), the key association states
//! [`failed_to_parse_arn_message`], and an identifier read as a log group name is held to the
//! bound the service states for both log names ([`log_group_identifier_length_refusal`]). Where a
//! member's own CONSTRAINTS are judged here too, because the boundary walk no longer sees them,
//! the clause each states is the one that walk would have stated
//! ([`resource_identifier_refusal`]).

use super::*;

/// Whether `value` is an ARN at all: the `arn:<partition>:<service>:<region>:<account>`
/// segments every ARN opens with, whatever resource follows them
/// ([`arn_service_and_resource`]).
///
/// Only whether the value PARSES as one is asked here. A well-formed ARN naming another
/// Region, another account or another kind of resource names a resource that is not there,
/// which is a different answer under a different error class.
pub fn is_arn(value: &str) -> bool {
    arn_service_and_resource(value).is_some()
}

/// The sentence CloudWatch Logs refuses a member it reads as an ARN and was handed something
/// that is not one with.
///
/// FIXED text for the class: it names neither the member nor the value, so the same sentence
/// answers every member read that way.
pub const INVALID_ARN_MESSAGE: &str = "Invalid ARN";

/// [`INVALID_ARN_MESSAGE`] for a `value` that is not an ARN, and `None` for one that is.
pub fn invalid_arn_message(value: &str) -> Option<&'static str> {
    (!is_arn(value)).then_some(INVALID_ARN_MESSAGE)
}

/// The member every operation that addresses an anomaly detector carries that detector's ARN
/// on, as the clause of a refusal about it spells it. Source: the model — `anomalyDetectorArn`
/// of the detector read, delete and update, of the finding-suppression write and of the anomaly
/// enumeration, each targeting `AnomalyDetectorArn`
/// (`smithy_query(query="shape",shape="AnomalyDetectorArn")`).
pub const ANOMALY_DETECTOR_ARN_MEMBER: &str = "anomalyDetectorArn";

/// The expression CloudWatch Logs holds a value read as an ANOMALY DETECTOR's ARN to, and
/// states in the refusal of one outside it: an `anomaly-detector` resource of this service, in
/// a Region, of an account, identified by the detector's own id — the form this service writes
/// one in ([`anomaly_detector_arn`]).
///
/// It is not the expression the model declares on the member's shape: that one is the generic
/// identifier class (`^[\w#+=/:,.@-]*$`), which every ARN satisfies and so does a value that is
/// no ARN at all, while the live service holds the member to the ARN FORM above and states this
/// expression when it refuses one. Stated with the leading anchor the service states and no
/// trailing one, which is the form this service's pattern-rendering rule states for an
/// expression AWS publishes (see `requirement` in `crate::service`).
///
/// The ONE definition the refusal's text and the check itself both read
/// ([`is_anomaly_detector_arn_form`]), so the constraint a request is held to cannot drift from
/// the constraint the refusal states.
pub const ANOMALY_DETECTOR_ARN_PATTERN: &str =
    r"^arn:aws:logs:[a-z0-9-]+:\d{12}:anomaly-detector:[a-zA-Z0-9-]+";

/// [`ANOMALY_DETECTOR_ARN_PATTERN`] compiled once, anchored at BOTH ends: the service holds the
/// WHOLE value to the form — an ARN whose detector-id segment carries a character outside the
/// id's class is refused rather than read as the form with something appended — so the
/// expression is applied as a full match rather than as a search. The published expression is
/// wrapped rather than appended to, so the anchoring holds whether or not that expression is
/// itself stated with the leading anchor.
static ANOMALY_DETECTOR_ARN_FORM: ::std::sync::LazyLock<::regex::Regex> =
    ::std::sync::LazyLock::new(|| {
        ::regex::Regex::new(&format!("^(?:{ANOMALY_DETECTOR_ARN_PATTERN})$"))
            .expect("the published anomaly-detector ARN expression compiles")
    });

/// Whether `value` is written in the form of an anomaly detector's ARN
/// ([`ANOMALY_DETECTOR_ARN_PATTERN`]), over the whole of its text.
pub fn is_anomaly_detector_arn_form(value: &str) -> bool {
    ANOMALY_DETECTOR_ARN_FORM.is_match(value)
}

/// Why CloudWatch Logs refuses an `anomalyDetectorArn` BEFORE it resolves a detector, or `None`
/// for a value it resolves.
///
/// Two readings in the order the service applies them, both answered under the operation's
/// `InvalidParameterException`:
///
/// 1. a value that holds no ARN at all ([`is_arn`]) names no detector that could exist, and is
///    refused as the ARN it is not ([`INVALID_ARN_MESSAGE`]);
/// 2. an ARN outside the form an anomaly detector's ARN is written in
///    ([`ANOMALY_DETECTOR_ARN_PATTERN`]) — another kind of resource, another service's, or a
///    detector id carrying a character the id's class does not admit — is the single-constraint
///    validation failure it is, stating the member and the expression it failed
///    ([`validation_message`]) and nothing of the value submitted there.
///
/// Both precede the lookup, so only a value of the form reaches it and
/// [`anomaly_detector_not_found_message`] is reserved for a detector of that form the account
/// does not hold — the answer that tells a caller the delete already happened, where these two
/// tell it to fix its request. The member carries `skip_validation`, so this stands in for the
/// boundary walk's reading of it as well.
pub fn anomaly_detector_arn_refusal(value: &str) -> Option<String> {
    if let Some(message) = invalid_arn_message(value) {
        return Some(message.to_string());
    }
    (!is_anomaly_detector_arn_form(value)).then(|| {
        validation_message(
            ANOMALY_DETECTOR_ARN_MEMBER,
            &crate::service::pattern_requirement(ANOMALY_DETECTOR_ARN_PATTERN),
        )
    })
}

/// [`INVALID_ARN_MESSAGE`] for a `value` that is not the ARN of a LOG GROUP, and `None` for
/// one that is.
///
/// An ARN names a log group when every field of it is written the way a log group's ARN writes
/// one ([`is_log_group_arn_form`]) — so an ARN of another service, an ARN of another kind of
/// resource of this one, and an ARN whose Region, account or name segment is not one a log
/// group's ARN carries all name no log group, whatever else is well formed about them.
pub fn invalid_log_group_arn_message(value: &str) -> Option<&'static str> {
    (!is_log_group_arn_form(value)).then_some(INVALID_ARN_MESSAGE)
}

/// Whether `value` is written in the form of a log group's ARN,
/// `arn:<partition>:logs:<region>:<account>:log-group:<name>`.
///
/// Every field is held to the form this service WRITES such an ARN in ([`log_group_arn`]): the
/// partition its own ARNs carry, its own vendor, a Region LABEL
/// (`service_common::arn::region_label`), an account id of the twelve digits the model's
/// `AccountId` declares (`service_common::arn::is_account_id`), the `log-group` resource type
/// written with the colon it writes ([`is_log_group_arn`]), and a name CloudWatch Logs can
/// hold (`service_common::cloudwatch_logs::log_group_of_arn`). A value outside that form names
/// no log group of any account in any Region, so there is nothing for an operation to resolve
/// it to — unlike an ARN of the form naming a group this account does not hold, which is a
/// resource that is not there.
pub fn is_log_group_arn_form(value: &str) -> bool {
    let Some(parsed) = ::service_common::arn::parse(value) else {
        return false;
    };
    parsed.partition == emulator_arn_partition()
        && parsed.vendor == LOGS_ARN_VENDOR
        && ::service_common::arn::region_label(parsed.region).is_some()
        && ::service_common::arn::is_account_id(parsed.account)
        && is_log_group_arn(value)
        && ::service_common::cloudwatch_logs::log_group_of_arn(value).is_some()
}

/// The partition this service's own ARNs are written in, read off one it writes
/// ([`log_group_arn`]) rather than spelled again, so an ARN read as this service's is held to
/// the partition the ARNs it mints carry.
fn emulator_arn_partition() -> String {
    ::service_common::arn::parse(&log_group_arn("", "", false))
        .map(|minted| minted.partition.to_string())
        .unwrap_or_default()
}

/// AWS's sentence for an identifier a surface reads as an ARN and cannot parse into one, in
/// the wording the KMS-key association states it: fixed text around the one value it carries,
/// the identifier the request submitted.
///
/// ONE sentence for the whole class, whatever is wrong with the value and however long it is: a
/// value that is no ARN at all, an ARN naming no target this surface resolves, and a value
/// longer than the member admits — which is no ARN of any resource either — are all identifiers
/// this surface could not read, and the refusal quotes what it was handed rather than naming a
/// bound it checked.
pub fn failed_to_parse_arn_message(value: &str) -> String {
    format!("Failed to parse {value} to ARN")
}

/// The member the KMS-key surface carries the identifier of the resource whose data a key
/// encrypts on, as a clause about it spells it.
pub const RESOURCE_IDENTIFIER_MEMBER: &str = "resourceIdentifier";

/// The character class that member's value is held to, as this crate's overlay model declares
/// it (`ResourceIdentifier` `@pattern` in `smithy-model/local-additions.json`, whose class
/// admits the `#` the snapshot's does not — see `smithy-model/LOCAL-ADDITIONS.md`).
pub const RESOURCE_IDENTIFIER_PATTERN: &str = r"^[\w#+=/:,.@\-\*]*$";

/// The fewest characters that member's value may be, as the model declares it:
/// `ResourceIdentifier` is `@length(min: 1, max: 2048)`
/// (`smithy_query(query="operation",operation="AssociateKmsKey")`).
pub const RESOURCE_IDENTIFIER_MIN_CHARS: i64 = 1;

/// The refusal for a `resourceIdentifier` shorter than the `@length` minimum the member declares
/// ([`RESOURCE_IDENTIFIER_MIN_CHARS`]), or `None` for a value that is at least that long.
///
/// The member carries `skip_validation`, which drops the member's constraint traits from the
/// boundary walk — its bounds as well as its character class — so the bound is judged HERE
/// instead, against the length the model declares and stated as the clause that walk would have
/// stated for it (`crate::service::declared_minimum_length_refusal`). A blank identifier is what
/// this answers: it is shorter than the one character the member admits, so it is the member's
/// own constraint failure rather than an identifier the surface tried to read as an ARN — which
/// is what a value the member's bounds ADMIT is read as, however long it is
/// ([`failed_to_parse_arn_message`]).
pub fn resource_identifier_length_refusal(value: &str) -> Option<String> {
    crate::service::declared_minimum_length_refusal(
        RESOURCE_IDENTIFIER_MEMBER,
        value.chars().count(),
        RESOURCE_IDENTIFIER_MIN_CHARS,
    )
}

/// [`RESOURCE_IDENTIFIER_PATTERN`] compiled once, over the WHOLE value the way the boundary
/// walk's own check reads an anchored expression.
static RESOURCE_IDENTIFIER_CLASS: ::std::sync::LazyLock<::regex::Regex> =
    ::std::sync::LazyLock::new(|| {
        ::regex::Regex::new(RESOURCE_IDENTIFIER_PATTERN)
            .expect("the declared resourceIdentifier expression compiles")
    });

/// The refusal for a `resourceIdentifier` outside the character class the member declares, or
/// `None` for a value inside it.
///
/// The member carries `skip_validation` (see `crate::ops::types::AssociateKmsKeyInput`), so the
/// constraint the boundary walk would have reported is judged HERE instead — against the same
/// class, stated as the same one clause in the same envelope
/// (`crate::service::one_violation_message`) and with the submitted value withheld, so a value
/// outside the class reads exactly as it did while the walk judged it. Asked FIRST by both
/// handlers, which is where the walk would have reported it: a value outside the class is the
/// member's own constraint failure rather than an identifier this surface tried to read.
pub fn resource_identifier_class_refusal(value: &str) -> Option<String> {
    (!RESOURCE_IDENTIFIER_CLASS.is_match(value)).then(|| {
        crate::service::one_violation_message(
            RESOURCE_IDENTIFIER_MEMBER,
            &crate::service::published_pattern_requirement(RESOURCE_IDENTIFIER_PATTERN),
        )
    })
}

/// Why CloudWatch Logs refuses a `resourceIdentifier` on the member's OWN CONSTRAINTS, or `None`
/// for a value that satisfies them.
///
/// `skip_validation` drops every constraint trait of the member from the boundary walk, so the
/// ones this service states are judged here instead and in the position that walk would have
/// reported them: before anything is read, resolved or parsed as an ARN. The `@length` floor is
/// read first ([`resource_identifier_length_refusal`]) and the character class after it
/// ([`resource_identifier_class_refusal`]), and one violation is stated, which is what that walk
/// states for one rejected member.
///
/// Asked FIRST by both KMS-key handlers, so a value the member's own constraints reject is that
/// constraint failure — under the operation's modelled parameter error — rather than an
/// identifier the surface tried and failed to read.
pub fn resource_identifier_refusal(value: &str) -> Option<String> {
    resource_identifier_length_refusal(value).or_else(|| resource_identifier_class_refusal(value))
}

/// The resource type a log group's ARN names, and the suffix such an ARN carries when it names
/// the group TOGETHER with everything under it — the form `LogGroup$arn` is reported in.
const LOG_GROUP_ARN_RESOURCE_TYPE: &str = "log-group";
const EVERYTHING_UNDER_THE_GROUP: &str = ":*";

/// The log group NAME an identifier carries, whichever of the two forms "the name or ARN of the
/// log group" it is written in: the value itself for a name, and the name segment for an ARN of
/// a log group.
///
/// Read WITHOUT holding the name to what a log group name may be, because the point of reading
/// it is to judge that ([`log_group_identifier_length_refusal`]):
/// `service_common::cloudwatch_logs::log_group_of_arn` answers `None` for an ARN naming a name
/// outside those bounds, which is exactly the case this has to see. `None` for an ARN that names
/// no log group at all — another service's, or another resource type of this one — whose length
/// says nothing about a log group name.
fn log_group_name_of_identifier(identifier: &str) -> Option<&str> {
    if !identifier.starts_with(crate::service::ARN_PREFIX) {
        return Some(identifier);
    }
    let resource =
        ::service_common::arn::resource_id_of_type(identifier, LOG_GROUP_ARN_RESOURCE_TYPE)?;
    Some(
        resource
            .strip_suffix(EVERYTHING_UNDER_THE_GROUP)
            .unwrap_or(resource),
    )
}

/// The refusal for an identifier that names a log group NAME longer than a log group name may
/// be, or `None` for one this service would read.
///
/// `logGroupIdentifier` is "the name or ARN of the log group", and the operations that address
/// a group by it read the value as whichever of the two it is before they look anything up: a
/// NAME past the 512 characters a log group name may have names no log group — whether the
/// caller wrote that name on its own or inside the ARN of a log group — so it is refused with
/// the sentence the service states that bound with
/// (`crate::service::log_name_length_message`) rather than resolved and reported missing. The
/// member itself is bounded wider (`LogGroupIdentifier` is `@length(1, 2048)`, which an ARN
/// needs), so the modelled walk reports only a value past THAT bound, and an ARN of a group
/// whose name is over the bound is inside it.
pub fn log_group_identifier_length_refusal(identifier: &str) -> Option<String> {
    log_group_name_of_identifier(identifier)
        .is_some_and(|name| {
            name.chars().count() > ::service_common::cloudwatch_logs::MAX_LOG_GROUP_NAME_CHARS
        })
        .then(crate::service::log_name_length_message)
}

/// The separator a saved query definition's name puts it in a FOLDER with: `name` is "A name
/// for the query definition [...] You can use the name to create a folder structure for your
/// queries. To create a folder, use a forward slash (/) to prefix your query name with a
/// folder name" (`smithy_query(query="doc",shape="PutQueryDefinitionRequest",member="name")`).
const QUERY_DEFINITION_FOLDER_SEPARATOR: char = '/';

/// How CloudWatch Logs refuses a query-definition name PREFIX that is not a folder path: a
/// prefix is read as folder names joined by [`QUERY_DEFINITION_FOLDER_SEPARATOR`], so one that
/// opens or closes with the separator, or that runs two of them together, names a folder with
/// no name and selects nothing.
///
/// Fixed text, carrying nothing of the prefix submitted; the service states it under the
/// member's own name in the sentence rather than the member's spelling.
pub const QUERY_DEFINITION_NAME_PREFIX_FOLDER_MESSAGE: &str =
    "QueryNamePrefix parameter can not starts or ends with '/' and must not contains \
     consecutive '/'";

/// Why CloudWatch Logs refuses a `queryDefinitionNamePrefix` before it enumerates anything, or
/// `None` for a prefix it reads as a folder path.
///
/// The refusal carries the AWS SDK's own envelope clause
/// ([`with_sdk_error_envelope`]), because this is one of the sentences the service words that
/// way, and travels under the parameter error the read declares
/// ([`ENVELOPE_INVALID_PARAMETER`]).
pub fn query_definition_name_prefix_refusal(prefix: &str) -> Option<String> {
    let separator = QUERY_DEFINITION_FOLDER_SEPARATOR;
    let consecutive = format!("{separator}{separator}");
    (prefix.starts_with(separator)
        || prefix.ends_with(separator)
        || prefix.contains(&consecutive))
    .then(|| {
        with_sdk_error_envelope(
            QUERY_DEFINITION_NAME_PREFIX_FOLDER_MESSAGE,
            ENVELOPE_INVALID_PARAMETER,
        )
    })
}

/// How CloudWatch Logs refuses a log-group identifier a surface reads as an ARN and was handed
/// something that is not one: the value could not be parsed as an ARN at all, which is what the
/// sentence says. Fixed text, carrying nothing of the value.
pub const LOG_GROUP_ARN_UNPARSABLE_MESSAGE: &str = "Could not parse LogGroup as a valid ARN.";

/// How CloudWatch Logs refuses an ARN of this service that names something other than a log
/// group: the ARN parses, and no log group name can be taken out of it, which is what the
/// sentence says — quoting the ARN it was handed, the one value it carries.
pub fn log_group_arn_without_a_name_message(arn: &str) -> String {
    format!("Failed to extract log group name from arn: {arn}")
}

/// How CloudWatch Logs refuses a log-group ARN of another PARTITION: an ARN is reachable only
/// through its own partition's endpoints, so one of another partition names no log group this
/// endpoint can reach, and the refusal states the partition the request had to name.
///
/// Fixed text whose ONE variable part is the partition this endpoint serves, read off an ARN
/// this service mints rather than spelled here ([`is_log_group_arn_form`]).
pub fn cross_partition_log_group_arn_message(partition: &str) -> String {
    format!("Invalid LogGroup ARN. Expected partition: {partition}")
}

/// Why CloudWatch Logs refuses a log group identifier a surface reads as an ARN ALONE, or
/// `None` for one it resolves to a log group of this endpoint.
///
/// `StartLiveTail$logGroupIdentifiers` is "An array where each item in the array is a log group
/// to include in the Live Tail session" and every recorded refusal of one reads the item as an
/// ARN: a bare NAME is not an ARN at all ([`LOG_GROUP_ARN_UNPARSABLE_MESSAGE`]), and an ARN is
/// then held to the endpoint it was sent to and to the resource it names — another partition
/// ([`cross_partition_log_group_arn_message`]), another Region
/// ([`cross_region_log_group_arn_message`]), or a resource of this service that is not a log
/// group ([`log_group_arn_without_a_name_message`]) each name no log group this session could
/// tail.
///
/// `region` is the Region the request is served in, taken from its own credential scope
/// ([`request_region`]) rather than from the value being judged.
pub fn log_group_arn_identifier_refusal(identifier: &str, region: &str) -> Option<String> {
    let Some(parsed) = ::service_common::arn::parse(identifier) else {
        return Some(LOG_GROUP_ARN_UNPARSABLE_MESSAGE.to_string());
    };
    let partition = emulator_arn_partition();
    if parsed.partition != partition {
        return Some(cross_partition_log_group_arn_message(&partition));
    }
    if parsed.region != region {
        return Some(cross_region_log_group_arn_message(region));
    }
    (!is_log_group_arn_form(identifier))
        .then(|| log_group_arn_without_a_name_message(identifier))
}
