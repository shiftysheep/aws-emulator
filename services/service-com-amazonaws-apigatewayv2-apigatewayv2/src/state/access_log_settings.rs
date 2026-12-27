// SPDX-License-Identifier: CC0-1.0

//! What a stage's `AccessLogSettings` has to say for this service to configure access
//! logging from it: a `Format` that identifies the request each record is about, and a
//! `DestinationArn` that names a destination records can actually be delivered to.
//!
//! A module of its own under [`crate::state`], because every operation that STORES those
//! settings — `CreateStage` and `UpdateStage` — holds them to the same requirements, so the
//! rules cannot differ between them. [`crate::state`] re-exports every public item here, so
//! a handler reaches them the way it reaches the rest of this service's state helpers.
//!
//! Two rules decided from the REQUEST alone, each about one member:
//!
//! * the `Format` has to be a format a stage can be configured from: at most the characters
//!   API Gateway's published quota admits — the one rule of this member the model does not
//!   carry, which lives in [`super::access_log_format`] — with its TEXT a SINGLE line ("A
//!   single line format of the access logs of data"), identifying the request ("the format
//!   must include at least $context.requestId", `AccessLogSettings$Format`, which API Gateway
//!   satisfies with EITHER identifier of the request). The shared statement of those rules
//!   ([`::service_common::api_gateway_access_logs::accepted_format`]) is what both the REST
//!   plane of API Gateway and this one decide them by, so neither can require different things
//!   of one format;
//! * the `DestinationArn` has to be an ARN naming a CloudWatch Logs LOG GROUP: "The ARN of the
//!   CloudWatch Logs log group to receive access logs" (`AccessLogSettings$DestinationArn`),
//!   which is the one kind of destination THIS service's model names. A value that is no ARN —
//!   a bare log group name, say — names no destination at all, and an ARN naming any other
//!   resource names nothing this service's planes deliver a record to: they write every record
//!   into the log group the settings point at, and nowhere else. Both are refused before
//!   anything is stored ([`access_log_destination_refused`] states the second).
//!
//! The OTHER kind of destination API Gateway delivers access logs to, a Kinesis Data Firehose
//! delivery stream, is documented on the REST plane's own member ("the CloudWatch Logs log group
//! or Kinesis Data Firehose delivery stream to receive access logs. If you specify a Kinesis
//! Data Firehose delivery stream, the stream name must begin with `amazon-apigateway-`") and is
//! held to that kind's own rule by the writers of THAT plane
//! ([`::service_common::api_gateway_access_logs::accepted_destination`]); it is no destination
//! of a stage of this one.
//!
//! And one that only the service OWNING log groups can answer: an ARN naming a log group names
//! a group of the ACCOUNT's, so one CloudWatch Logs does not hold is a destination no record
//! could ever reach. This module says WHICH group the settings point at
//! ([`access_log_destination_group`]) and how that refusal is worded
//! ([`absent_access_log_destination_message`], which NAMES the destination it could not
//! enable logging to); the handler asks CloudWatch Logs about the group before it reaches the
//! store, so a refused request has written nothing.

use super::*;

/// The `$context` variable an access log format must select, so an access log entry can
/// be tied to the request that produced it: "The format must include at least
/// $context.requestId" (`AccessLogSettings$Format`).
///
/// The one this sentence names; a format may identify the request by the other identifier
/// instead ([`::service_common::api_gateway_access_logs::REQUEST_IDENTIFIER_VARIABLES`]).
pub const REQUIRED_ACCESS_LOG_CONTEXT_VARIABLE: &str = "$context.requestId";

/// How this service refuses `AccessLogSettings` whose `Format` breaks one of the rules the
/// member publishes.
///
/// The fixed text is `The following errors are found in Access Log Format: ` followed by the
/// one sentence both API Gateway planes word the broken rule in
/// ([`::service_common::api_gateway_access_logs::accepted_format`]) — the published quota on
/// the format's length, the single line its text is, or the identifier of the request it names,
/// whose own only variable part is the REJECTED format between single quotes, written out
/// exactly as the caller wrote it so the caller can see which of its formats was refused.
fn access_log_format_refused(stated: &str) -> String {
    format!("{ACCESS_LOG_FORMAT_ERRORS_PREFIX}{stated}")
}

/// The clause this service states the errors found in an access log format under, which every
/// such refusal opens with — the length refusal in [`super::access_log_format`] included.
pub(super) const ACCESS_LOG_FORMAT_ERRORS_PREFIX: &str = "The following errors are found in \
     Access Log Format: ";

/// Refuse `AccessLogSettings` the service would not configure logging from: see the module
/// docs for the two rules this decides from the request alone.
///
/// A settings block that names no format at all configures no access logging, so there is no
/// format to require anything of; one that names no destination asks for no delivery, so
/// there is no ARN to read.
///
/// `Ok(())` or the message for the operation's `BadRequestException`.
pub fn validate_access_log_settings(settings: &wire::AccessLogSettings) -> Result<(), String> {
    if let Some(format) = settings.format.as_ref() {
        // The length is weighed FIRST: it is a property of the whole value, so a format past
        // it is refused whatever it says ([`super::access_log_format`], which carries this
        // plane's wording of that bound). Every rule the member publishes is then weighed
        // through the tree's one statement of them, under the clause this service reports an
        // error found in a format under.
        super::access_log_format::validate_access_log_format_length(format)?;
        ::service_common::api_gateway_access_logs::accepted_format(format)
            .map_err(|stated| access_log_format_refused(&stated))?;
    }
    if let Some(destination) = carried_destination(settings) {
        // "The ARN of the CloudWatch Logs log group to receive access logs"
        // (`AccessLogSettings$DestinationArn`): the destination is named by an ARN, so a value
        // that is none — a bare log group name, say — names no destination at all. Both planes
        // of API Gateway word that condition in ONE sentence, which is the tree's one
        // statement of this family's ARN refusal
        // ([`::service_common::arn::api_gateway_require_arn`]): its fixed text states the rule
        // the value broke and its one variable part is the value the request carried.
        ::service_common::arn::api_gateway_require_arn(destination)?;
        // And the ARN has to name a LOG GROUP OF CLOUDWATCH LOGS, the one kind of destination
        // this service's member names: an ARN naming any other resource — a delivery stream, a
        // bucket, an ARN of some other service, a log-group ARN whose name is no name
        // CloudWatch Logs holds a group under — names nothing a record of this service's planes
        // could be written into, since both of them deliver a record by resolving the group the
        // destination points at ([`access_log_destination_group`]) and nowhere else.
        if !names_a_log_group(destination) {
            return Err(access_log_destination_refused(destination));
        }
    }
    Ok(())
}

/// The characters API Gateway states an access log destination may be written in, which is how
/// it states that a value it can read no log group out of is no destination
/// ([`validate_access_log_settings`]). AWS's own wording, reproduced as it words it: the set it
/// lists is the one a CloudWatch Logs log group's name is written in bar the `#` that service
/// also admits, so the sentence is the service's statement of the rule rather than a reading of
/// the name grammar.
const ACCESS_LOG_DESTINATION_CHARACTERS: &str = "a-z, A-Z, 0-9, '_', '-', '/', '.'";

/// Whether `destination_arn` names a log group of CloudWatch Logs: the ARN of a resource of the
/// service that OWNS log groups ([`LOGS_ARN_NAMESPACE`]), naming a group by a name that service
/// can hold one under ([`::service_common::api_gateway_access_logs::destination_log_group`],
/// which admits both published forms of such an ARN).
///
/// Both halves are asked: the reading of the group's name is about the ARN's resource field
/// alone, so the vendor is what says WHOSE resource the value names.
///
/// The same reading the delivery itself resolves its group with
/// ([`access_log_destination_group`]), so a destination this admits is one a record can be
/// written into and one it refuses is one no record could ever reach.
fn names_a_log_group(destination_arn: &str) -> bool {
    ::service_common::arn::is_resource_arn_of(destination_arn, LOGS_ARN_NAMESPACE)
        && ::service_common::api_gateway_access_logs::destination_log_group(destination_arn)
            .is_some()
}

/// How this service refuses a `DestinationArn` it can read no log group off.
///
/// API Gateway states that refusal as what a destination may be WRITTEN AS
/// ([`ACCESS_LOG_DESTINATION_CHARACTERS`]), because a value it cannot read a group's name out of
/// is, to it, text that is no such name. Its one variable part is the RESOURCE the
/// rejected ARN names, between single quotes and written exactly as the request spelled it,
/// which is the part the sibling refusal of this family names as well
/// ([`::service_common::api_gateway_access_logs::delivery_stream_outside_the_prefix`]), so a
/// caller can see which of the destinations it configured was refused. A value carrying no
/// resource field at all is named in full, there being nothing narrower to quote.
#[must_use]
pub fn access_log_destination_refused(destination_arn: &str) -> String {
    let named = ::service_common::arn::resource(destination_arn).unwrap_or(destination_arn);
    format!(
        "Access log destination must only contain characters \
         {ACCESS_LOG_DESTINATION_CHARACTERS}: '{named}'"
    )
}

/// The `DestinationArn` these settings carry, or `None` when they name no destination.
///
/// The empty value names nothing either — it is how a caller CLEARS an optional string member
/// of this service ([`cleared_by_empty`]) — so it asks for no delivery and no ARN is read off
/// it.
fn carried_destination(settings: &wire::AccessLogSettings) -> Option<&str> {
    settings
        .destination_arn
        .as_deref()
        .filter(|destination| !destination.is_empty())
}

/// The log group these settings point at, for the caller to resolve where CloudWatch Logs
/// holds it, or `None` when they point at no log group: settings naming no destination, a
/// destination that is not an ARN at all, and a destination of another kind (a Kinesis Data
/// Firehose delivery stream), which names no group.
///
/// The name is read through the tree's one reading of a log group's ARN
/// ([`::service_common::api_gateway_access_logs::destination_log_group`]) — the same one the
/// delivery itself resolves the group with, so a configuration this admits and the delivery it
/// is stored for cannot disagree about which group was named — and the Region is the one that
/// ARN's own field names, because an ARN addresses the group in the Region it was created in.
pub fn access_log_destination_group(
    settings: &wire::AccessLogSettings,
) -> Option<AccessLogDestinationGroup<'_>> {
    let destination = carried_destination(settings)?;
    Some(AccessLogDestinationGroup {
        region: ::service_common::arn::region_of(destination, LOGS_ARN_NAMESPACE)?,
        name: ::service_common::api_gateway_access_logs::destination_log_group(destination)?,
    })
}

/// The CloudWatch Logs log group a stage's access logs are delivered into, as its
/// `DestinationArn` addresses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessLogDestinationGroup<'a> {
    /// The Region the ARN names, which is where that group lives.
    pub region: &'a str,
    /// The group's own name.
    pub name: &'a str,
}

/// The ARN namespace of the service that owns log groups, as its own model states it
/// (`awsService.arnNamespace`).
const LOGS_ARN_NAMESPACE: &str = "logs";

/// How this service refuses a `DestinationArn` whose log group CloudWatch Logs does not hold.
///
/// A destination is a log group of the ACCOUNT's, named by whoever configures the stage, so
/// one that is not there is a RESOURCE the request named and nothing holds — the condition the
/// operations' `NotFoundException` (HTTP 404) is for.
///
/// The sentence is API Gateway's own statement of what it could not do and of WHICH
/// destination it could not do it to: the fixed text
/// [`CANNOT_ENABLE_LOGGING_TO_DESTINATION`] and [`DESTINATION_DOES_NOT_EXIST`] around the one
/// variable part, the log group the request's `DestinationArn` named, as
/// [`access_log_destination_group`] reads it off that ARN. Naming it is what lets a caller
/// tell this refusal from every other `NotFoundException` these operations answer — and tell
/// which of the destinations it configured is the missing one — so the name is taken from the
/// REQUEST rather than written into the sentence.
pub fn absent_access_log_destination_message(log_group: &str) -> String {
    format!("{CANNOT_ENABLE_LOGGING_TO_DESTINATION}{log_group}{DESTINATION_DOES_NOT_EXIST}")
}

/// The clause API Gateway opens that refusal with, naming the facility it could not turn on
/// and the member of the settings the destination came from.
const CANNOT_ENABLE_LOGGING_TO_DESTINATION: &str = "Cannot enable logging. LogDestination: ";

/// How that sentence ends, after the destination it names: the condition the destination is
/// in.
const DESTINATION_DOES_NOT_EXIST: &str = " does not exist";

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings block carrying `destination_arn` and `format`.
    fn settings(destination_arn: Option<&str>, format: Option<&str>) -> wire::AccessLogSettings {
        wire::AccessLogSettings {
            destination_arn: destination_arn.map(str::to_string),
            format: format.map(str::to_string),
        }
    }

    /// RULE: a format identifies the request by EITHER identifier, and one that names neither
    /// is refused with the service's own sentence carrying that format.
    #[test]
    fn a_format_must_identify_the_request_by_either_identifier() {
        // (case, the format the settings carry, whether it is accepted)
        let rows: &[(&str, &str, bool)] = &[
            ("the documented identifier alone", "$context.requestId", true),
            (
                "the other identifier alone",
                "$context.extendedRequestId",
                true,
            ),
            (
                "the identifier among other variables",
                r#"{"rid":"$context.requestId","status":"$context.status"}"#,
                true,
            ),
            (
                "a longer member name that merely starts with it",
                "$context.requestIdentity",
                false,
            ),
            ("other variables only", "$context.status", false),
            ("the empty format", "", false),
        ];
        for (case, format, accepted) in rows {
            let carried = settings(None, Some(format));
            let got = validate_access_log_settings(&carried);
            assert_eq!(
                got.is_ok(),
                *accepted,
                "case {case:?}: expected accepted={accepted}, got {got:?}"
            );
            if !*accepted {
                let expected = format!(
                    "{ACCESS_LOG_FORMAT_ERRORS_PREFIX}Access Log format must include either \
                     $context.requestId or $context.extendedRequestId : '{format}'"
                );
                assert_eq!(
                    got,
                    Err(expected.clone()),
                    "case {case:?}: expected {expected:?}, got {got:?}"
                );
            }
        }
    }

    /// RULE: a `DestinationArn` is the ARN of a CloudWatch Logs log group, the one kind of
    /// destination this service's member names, and the group it points at is the one a
    /// delivery would be made into; an ARN naming anything else is refused in the sentence
    /// stating what a destination may be written as, naming the resource it did name.
    #[test]
    fn a_destination_names_a_log_group_a_record_could_reach() {
        /// One row: the destination the settings carry, the refusal it earns (`None` for one
        /// the service stores), and the `(Region, name)` of the log group it points at.
        struct Row {
            case: &'static str,
            destination: Option<&'static str>,
            refusal: Option<String>,
            group: Option<(&'static str, &'static str)>,
        }
        // The rows differ along what the rule generalises over: the KIND of resource the ARN
        // names (a log group, a delivery stream, a bucket, another resource of the service that
        // owns log groups), the FORM of a log group's ARN, the characters the named resource
        // carries, and whether a destination is named at all.
        let rows: Vec<Row> = vec![
            Row {
                case: "a log group ARN",
                destination: Some("arn:aws:logs:us-east-1:000000000000:log-group:/apigwv2/access"),
                refusal: None,
                group: Some(("us-east-1", "/apigwv2/access")),
            },
            Row {
                case: "a log group ARN naming everything under the group",
                destination: Some(
                    "arn:aws:logs:eu-west-1:000000000000:log-group:/apigwv2/access:*",
                ),
                refusal: None,
                group: Some(("eu-west-1", "/apigwv2/access")),
            },
            Row {
                case: "a delivery stream, the destination kind the REST plane's member names",
                destination: Some(
                    "arn:aws:firehose:us-east-1:000000000000:deliverystream/amazon-apigateway-logs",
                ),
                refusal: Some(access_log_destination_refused(
                    "arn:aws:firehose:us-east-1:000000000000:deliverystream/amazon-apigateway-logs",
                )),
                group: None,
            },
            Row {
                case: "an ARN of a service that holds no log groups at all",
                destination: Some("arn:aws:s3:::apigwv2-access-logs"),
                refusal: Some(access_log_destination_refused("arn:aws:s3:::apigwv2-access-logs")),
                group: None,
            },
            Row {
                case: "another resource of the service that owns log groups",
                destination: Some("arn:aws:logs:us-east-1:000000000000:destination:central"),
                refusal: Some(access_log_destination_refused(
                    "arn:aws:logs:us-east-1:000000000000:destination:central",
                )),
                group: None,
            },
            Row {
                case: "a log group ARN whose name carries a character no group's name carries",
                destination: Some("arn:aws:logs:us-east-1:000000000000:log-group:/apigwv2/a b"),
                refusal: Some(access_log_destination_refused(
                    "arn:aws:logs:us-east-1:000000000000:log-group:/apigwv2/a b",
                )),
                group: None,
            },
            Row {
                // The far side of that boundary: a group's name may carry `#` as well, so a
                // destination naming one is a destination a record reaches, whatever the
                // sentence above lists.
                case: "a log group ARN whose name carries the group grammar's own extra character",
                destination: Some("arn:aws:logs:us-east-1:000000000000:log-group:/apigwv2/a#b"),
                refusal: None,
                group: Some(("us-east-1", "/apigwv2/a#b")),
            },
            Row {
                case: "a bare log group name, which is no ARN",
                destination: Some("/apigwv2/access"),
                refusal: Some(::service_common::arn::api_gateway_invalid_arn_prefix(
                    "/apigwv2/access",
                )),
                group: None,
            },
            Row {
                case: "a value carrying the ARN's fields without its prefix",
                destination: Some("aws:logs:us-east-1:000000000000:log-group:/apigwv2/access"),
                refusal: Some(::service_common::arn::api_gateway_invalid_arn_prefix(
                    "aws:logs:us-east-1:000000000000:log-group:/apigwv2/access",
                )),
                group: None,
            },
            Row {
                case: "no destination at all",
                destination: None,
                refusal: None,
                group: None,
            },
            Row {
                case: "the empty destination, which names nothing",
                destination: Some(""),
                refusal: None,
                group: None,
            },
        ];
        for row in &rows {
            let Row {
                case,
                destination,
                refusal,
                group,
            } = row;
            let carried = settings(*destination, Some(REQUIRED_ACCESS_LOG_CONTEXT_VARIABLE));
            let got = validate_access_log_settings(&carried).err();
            assert_eq!(
                got.as_ref(),
                refusal.as_ref(),
                "case {case:?}: expected the refusal {refusal:?}, got {got:?}"
            );
            let pointed =
                access_log_destination_group(&carried).map(|group| (group.region, group.name));
            assert_eq!(
                pointed, *group,
                "case {case:?}: expected the destination group {group:?}, got {pointed:?}"
            );
        }
    }

    /// RULE: the refusal of a destination that names no log group quotes the RESOURCE the
    /// rejected ARN names, which is what tells a caller which destination was refused.
    #[test]
    fn the_refusal_of_a_destination_names_the_resource_its_arn_named() {
        // (case, the destination, the resource the sentence quotes)
        let rows: &[(&str, &str, &str)] = &[
            (
                "a delivery stream",
                "arn:aws:firehose:us-west-2:000000000000:deliverystream/amazon-apigateway-probe",
                "deliverystream/amazon-apigateway-probe",
            ),
            (
                "a bucket, whose resource is a bare name",
                "arn:aws:s3:::apigwv2-access-logs",
                "apigwv2-access-logs",
            ),
            (
                "a resource addressed with colons",
                "arn:aws:logs:us-west-2:000000000000:destination:central",
                "destination:central",
            ),
            (
                "an ARN carrying no resource field at all, which is named in full",
                "arn:aws:firehose",
                "arn:aws:firehose",
            ),
        ];
        for (case, destination, named) in rows {
            let got = access_log_destination_refused(destination);
            let expected = format!(
                "Access log destination must only contain characters \
                 a-z, A-Z, 0-9, '_', '-', '/', '.': '{named}'"
            );
            assert_eq!(
                got, expected,
                "case {case:?}: expected {expected:?}, got {got:?}"
            );
        }
    }

    /// RULE: the refusal of a destination whose log group is not there names THAT group,
    /// whichever form of the ARN named it and whatever the group is called.
    #[test]
    fn the_absent_destination_refusal_names_the_group_the_request_pointed_at() {
        // The rows differ along the form of the ARN (the group alone, the group with
        // everything under it), the Region it names and the shape of the group's own name.
        let rows: &[(&str, &str)] = &[
            (
                "the group alone",
                "arn:aws:logs:us-east-1:000000000000:log-group:/apigwv2/absent",
            ),
            (
                "the group with everything under it",
                "arn:aws:logs:eu-west-1:000000000000:log-group:/apigwv2/absent:*",
            ),
            (
                "a group named without a leading separator",
                "arn:aws:logs:us-west-2:000000000000:log-group:apigwv2-absent",
            ),
        ];
        for (case, destination) in rows {
            let carried = settings(Some(destination), Some(REQUIRED_ACCESS_LOG_CONTEXT_VARIABLE));
            let group = access_log_destination_group(&carried)
                .unwrap_or_else(|| panic!("case {case:?}: {destination:?} names a log group"));
            let got = absent_access_log_destination_message(group.name);
            let expected = format!(
                "Cannot enable logging. LogDestination: {} does not exist",
                group.name
            );
            assert_eq!(
                got, expected,
                "case {case:?}: expected {expected:?}, got {got:?}"
            );
        }
    }

    /// RULE: the rules a format is held to are the ones both planes share, so a format past
    /// the published quota, or one whose text is broken over more than one line, is refused
    /// here too, under this service's own clause.
    #[test]
    fn a_format_is_held_to_the_quota_and_to_being_a_single_line() {
        use ::service_common::api_gateway_access_logs::{
            format_must_be_a_single_line, format_too_long, MAX_FORMAT_CHARACTERS,
        };

        /// A format of exactly `characters` characters that identifies the request. The
        /// identifier is followed by a space, because a reference ends where its member name
        /// does: padding run straight onto it would spell a longer name.
        fn padded(characters: usize) -> String {
            let mut format = format!("{REQUIRED_ACCESS_LOG_CONTEXT_VARIABLE} ");
            while format.chars().count() < characters {
                format.push('x');
            }
            format
        }
        let broken = format!("{REQUIRED_ACCESS_LOG_CONTEXT_VARIABLE}\n$context.status");
        // (case, the format, the message it earns, if any)
        let rows: Vec<(&str, String, Option<String>)> = vec![
            ("a format at the quota", padded(MAX_FORMAT_CHARACTERS), None),
            (
                "a format one past the quota",
                padded(MAX_FORMAT_CHARACTERS + 1),
                Some(access_log_format_refused(&format_too_long())),
            ),
            (
                "a format broken over two lines",
                broken.clone(),
                Some(access_log_format_refused(&format_must_be_a_single_line(
                    &broken,
                ))),
            ),
        ];
        for (case, format, expected) in rows {
            let got = validate_access_log_settings(&settings(None, Some(&format))).err();
            assert_eq!(
                got, expected,
                "case {case:?}: expected {expected:?}, got {got:?}"
            );
        }
    }
}
