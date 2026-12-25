// SPDX-License-Identifier: CC0-1.0

//! What validates the Amazon SNS topic a configuration names: the notification Image Builder
//! publishes to it.
//!
//! `snsTopicArn` is "the Amazon Resource Name (ARN) of the SNS topic to which Image Builder
//! sends image build event notifications", and the member's own modelled documentation states
//! both when it is validated and what the validation is about: "Image Builder validates the
//! topic when you create or update the configuration. You must have permission to publish to
//! the topic."
//! (`smithy_query(query="doc",shape="CreateInfrastructureConfigurationRequest",\
//! member="snsTopicArn")`). The model says only what such an ARN LOOKS like
//! (`@pattern ^arn:aws[^:]*:sns:[^:]+:[0-9]{12}:[a-zA-Z0-9-_]{1,256}$`), so a well-formed ARN
//! naming a topic nobody created, or one whose policy admits nobody, satisfies the model.
//!
//! The validation is the PUBLISH itself: Image Builder publishes a notification of its own
//! validation event to the topic, and what Amazon SNS answers is what decides the request. So
//! one call establishes both halves — a topic that does not exist and a topic the caller may
//! not publish to each answer for themselves — and anything subscribed to the topic observes
//! the validation event, which is the recorded behaviour of the real service: a queue
//! subscribed to the topic receives this notification when a configuration naming it is
//! created. The emulator really published it rather than reporting a publish nothing performed.
//!
//! ## Where the publish GOES, which is never where the request says
//!
//! Amazon SNS is reached the way any emulated service reaches another: the ONE in-process SNS
//! client this tree builds that hop with ([`service_common::sns_client`]), whose HTTP client is
//! the operation callback's own transport. That transport is what makes this publish
//! IN-PROCESS: no socket is opened, no name is resolved, and nothing outside this process is
//! reachable through it, so this call performs no network egress of any kind. The client's
//! endpoint URL is built from a REGION LABEL alone ([`in_process_destination`]) and from
//! nothing else the request carried — it is addressing for that transport rather than a host
//! anything connects to.
//!
//! So the ARN the request carried is NOT a destination. It travels as the `TopicArn` PARAMETER
//! of that in-process request, where it selects a topic of THIS emulator's own Amazon SNS store
//! or selects nothing at all, and a value that is no topic ARN of a Region label addresses
//! nothing and is never asked about. A caller therefore cannot name an endpoint, a host, a
//! port or a path here, and cannot make this emulator emit anything anywhere but into its own
//! in-process Amazon SNS.
//!
//! ## Whose publish permission is validated
//!
//! The caller's, which the member's documentation says in as many words ("You must have
//! permission to publish to the topic"), so the publish is made ON THE CALLER'S BEHALF: it
//! travels in a forward access session ([`::service_common::forward_access_sessions`]), under
//! a credential this service mints for the one call, with the credential the caller's own
//! request was signed with recorded beside it. Amazon SNS then decides the publish for that
//! caller's principal against the topic's own access policy, exactly as it decides a publish
//! the caller makes itself — which is what makes a topic policy denying the caller
//! `sns:Publish` refuse the create instead of letting it through. Where no session can be
//! opened the call is made with the callback's own credentials and is decided as a direct one.
//!
//! ## What grounds a refusal
//!
//! The ways the publish fails are different claims, and only the ones Amazon SNS DECIDED are
//! about the value the request carried:
//!
//! * Amazon SNS ANSWERED that no topic exists under that ARN (`NotFound`), or that the caller
//!   may not publish to it (`AuthorizationError`) — each a fact about `snsTopicArn`, so the
//!   request is refused as that parameter's value, stating the sentence Amazon SNS refused the
//!   publish with ([`refused_sns_publish_message`]), with nothing written;
//! * nothing answered the publish at all — this emulator was assembled with no Amazon SNS to
//!   ask, or the ARN names no Region to address — so nothing about the topic is established
//!   and the request proceeds rather than refusing a value no answer placed.
//!
//! Nothing is cached: a topic created a moment ago validates at once, and one that was deleted
//! stops validating at once.

/// The member an SNS topic ARN arrives in, as the API addresses it — the parameter a refusal of
/// such a value names.
pub const SNS_TOPIC_ARN_MEMBER: &str = "snsTopicArn";

/// Why a create or an update naming a topic that does not exist is refused.
///
/// This class is recorded in the SENTENCE rendering of a refused parameter value, `The value
/// supplied for parameter '<member>' is not valid. <requirement>`
/// (`::service_common::validation_message::parameter_value_mismatch`). Which of the two
/// renderings a refusal takes follows the CLASS and not the service: the instance profile a
/// configuration names is a resource the account has to already hold too, and THAT class is
/// recorded in the colon rendering instead
/// ([`super::missing_instance_profile_message`]). The
/// member the value arrived in is the only variable part: the ARN the request carried is
/// WITHHELD.
#[must_use]
pub fn missing_sns_topic_message(member: &str) -> String {
    ::service_common::validation_message::parameter_value_mismatch(
        member,
        MISSING_SNS_TOPIC_REQUIREMENT,
    )
}

/// The requirement an ARN no topic exists under failed to satisfy: that such a topic exists.
const MISSING_SNS_TOPIC_REQUIREMENT: &str = "Topic does not exist";

/// Why a create or an update whose validation publish Amazon SNS REFUSED is refused, stating
/// the requirement Amazon SNS's own answer states.
///
/// The same sentence rendering, because it is one class — a fact the service that owns topics
/// answered about the value `snsTopicArn` carried — and what differs per answer is only the
/// requirement that value missed, which is the sentence Amazon SNS refused the publish with.
/// That is why the absent topic reads `… is not valid. Topic does not exist`: that clause is
/// Amazon SNS's own words for the publish it would not take
/// ([`MISSING_SNS_TOPIC_REQUIREMENT`] is the same text, for an answer that carried none).
#[must_use]
pub fn refused_sns_publish_message(member: &str, answered: &str) -> String {
    ::service_common::validation_message::parameter_value_mismatch(member, answered)
}

/// The fixed name the validation notification carries, for the operation `operation`.
///
/// One event class per operation that validates the topic, named for it, and nothing in the
/// name is per-request: no ARN, no id, no timestamp and nothing the caller supplied.
#[must_use]
fn validation_event_name(operation: &str) -> String {
    format!("EC2 Image Builder: {operation} - Validating caller SNS Topic publish permissions.")
}

/// The body of that notification: a JSON object carrying the event's `name` and nothing else.
///
/// Built through the JSON writer rather than by formatting text, so the name is escaped the one
/// way every document this emulator emits is.
#[must_use]
fn validation_notification(operation: &str) -> String {
    ::serde_json::json!({ "name": validation_event_name(operation) }).to_string()
}

/// What validating the topic a request named established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnsTopicValidation {
    /// Amazon SNS took the validation notification: the topic exists and the caller may
    /// publish to it.
    Published,
    /// Amazon SNS refused the validation publish, and this is the refusal of `snsTopicArn`
    /// that answer grounds — stated in the words the request is refused with
    /// ([`refused_sns_publish_message`]).
    Refused(String),
    /// Nothing established whether the topic takes the publish: no Amazon SNS answered, or the
    /// ARN names no Region whose endpoint could be asked.
    Unestablished,
}

/// Validate the topic `topic_arn` for `operation` by publishing that operation's validation
/// notification to it, on the behalf of the caller `ctx` is serving.
pub async fn validate_sns_topic<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    topic_arn: &str,
    operation: &str,
) -> SnsTopicValidation {
    // WHERE this publish goes is decided here and by nothing else: the only thing read out of
    // the caller's value is the Region LABEL of the in-process endpoint it is addressed to, and
    // a value that names none addresses nothing, so no request is made at all (see the module
    // docs, "Where the publish GOES").
    let Some(region) = in_process_destination(topic_arn) else {
        return SnsTopicValidation::Unestablished;
    };
    let session = forward_access_session(engine, ctx, region);
    // The ARN itself rides the in-process request as its `TopicArn` PARAMETER, where Amazon SNS
    // resolves it against its own store: it is not, and cannot become, an address.
    let answer = sns_client(ctx, region, session.as_ref())
        .publish()
        .topic_arn(topic_arn)
        .message(validation_notification(operation))
        .send()
        .await;
    match answer {
        Ok(_) => SnsTopicValidation::Published,
        // Amazon SNS itself decided the publish: that no topic exists under that ARN, or that
        // the documents in force do not let this caller publish to it — the permission the
        // member documents the caller must hold. Either way the refusal is grounded in its
        // answer and states the sentence that answer carried.
        Err(error) if publish_was_refused(&error) => SnsTopicValidation::Refused(
            refused_sns_publish_message(SNS_TOPIC_ARN_MEMBER, &refusal_sentence(&error)),
        ),
        // Any other answer is this emulator failing to reach Amazon SNS rather than Amazon SNS
        // deciding the publish, so it refuses nothing — and it is worth a warning, because a
        // deployment with no Amazon SNS to publish to is one where this validation does not
        // happen. The caller's own value is rendered in its escaped `Debug` form, so an ARN
        // carrying a newline cannot forge a log line.
        Err(error) => {
            ::tracing::warn!(
                sns_topic_arn = ?topic_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "an SNS topic could not be validated against the emulator's Amazon SNS"
            );
            SnsTopicValidation::Unestablished
        }
    }
}

/// The ARN vendor field a topic ARN carries, which the member's own `@pattern` fixes.
const SNS_ARN_VENDOR: &str = "sns";

/// The ONE thing the caller's value decides about where the validation publish goes: the Region
/// LABEL of the in-process Amazon SNS endpoint it is addressed to, and `None` for a value that
/// names none.
///
/// This is the confinement of the destination, held in one place. The label is read through the
/// tree's one reading of that grammar (`service_common::arn::region_of`, which also holds the
/// value to the `sns` vendor), because it is the only part of the caller's value that reaches
/// the endpoint URL's AUTHORITY — so a Region field carrying a host, a port, a path or anything
/// else outside the label grammar names no endpoint, no call is made and nothing is refused.
/// Everything else about that endpoint is this emulator's own: its scheme, its host pattern and
/// its transport, which is the operation callback's (see the module docs).
fn in_process_destination(topic_arn: &str) -> Option<&str> {
    ::service_common::arn::region_of(topic_arn, SNS_ARN_VENDOR)
}

/// This service's own ARN namespace, which is also the name its regional endpoint is built
/// from.
const SERVICE_NAMESPACE: &str = "imagebuilder";

/// The service a forward access session names as the path the call arrived through: this
/// service's regional endpoint name.
fn via_service(region: &str) -> String {
    format!("{SERVICE_NAMESPACE}.{region}.amazonaws.com")
}

/// The provider name the credential the validation publish is signed with carries: it names
/// this service's path to the topic rather than any AWS credential source, and never travels
/// on the wire.
const SESSION_CREDENTIAL_PROVIDER: &str = "aws-emulator-forward-access-session";

/// Open the FORWARD ACCESS SESSION the validation publish arrives in, naming this service's own
/// path to the topic ([`via_service`]).
///
/// `None` where no session could be opened (see that module), in which case the publish is made
/// with the callback's own credentials and Amazon SNS decides it as a direct call — the answer
/// every topic that is not locked against the caller already gives.
fn forward_access_session<'ctx, Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &'ctx ::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::service_common::forward_access_sessions::InFlightSession<'ctx>> {
    ::service_common::forward_access_sessions::open(engine, ctx, &via_service(region))
}

/// The Amazon SNS client the validation publish is made with: the tree's one in-process client
/// ([`::service_common::sns_client`]), signing as `session` where one was opened.
fn sns_client(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    session: Option<&::service_common::forward_access_sessions::InFlightSession<'_>>,
) -> ::aws_sdk_sns::Client {
    match session {
        Some(session) => ::service_common::sns_client::sns_client_signed_as(
            ctx.callback(),
            region,
            ::aws_sdk_sns::config::Credentials::new(
                session.access_key_id().to_string(),
                session.secret_access_key().to_string(),
                None,
                None,
                SESSION_CREDENTIAL_PROVIDER,
            ),
        ),
        None => ::service_common::sns_client::sns_client(ctx.callback(), region),
    }
}

/// The failure of one `Publish`, as the SDK reports it.
type PublishFailure = ::aws_sdk_sns::error::SdkError<
    ::aws_sdk_sns::operation::publish::PublishError,
    ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
>;

/// Whether an Amazon SNS `Publish` failure is Amazon SNS DECIDING the publish about the topic
/// the value named — that no topic exists under that ARN, or that this caller may not publish
/// to it — as opposed to the call not reaching Amazon SNS at all.
fn publish_was_refused(error: &PublishFailure) -> bool {
    error.as_service_error().is_some_and(|refused| {
        ::aws_sdk_sns::operation::publish::PublishError::is_not_found_exception(refused)
            || ::aws_sdk_sns::operation::publish::PublishError::is_authorization_error_exception(
                refused,
            )
    })
}

/// The sentence Amazon SNS refused the publish with, which the refusal of `snsTopicArn` states
/// as the requirement that value missed.
///
/// An answer that carried no sentence at all leaves the requirement the one that is known of
/// every topic this validation cannot publish to: that such a topic exists
/// ([`MISSING_SNS_TOPIC_REQUIREMENT`]).
fn refusal_sentence(error: &PublishFailure) -> String {
    use ::aws_sdk_sns::error::ProvideErrorMetadata;
    error
        .as_service_error()
        .and_then(ProvideErrorMetadata::message)
        .unwrap_or(MISSING_SNS_TOPIC_REQUIREMENT)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal of a value Amazon SNS answered about states the member the value
    /// arrived in QUOTED inside the sentence this service states a refused parameter value in,
    /// then the requirement that value had to satisfy — which is the sentence Amazon SNS
    /// refused the publish with, the member and that sentence being the only variable parts.
    #[test]
    fn the_member_and_the_answered_sentence_are_the_refusal_s_only_variable_parts() {
        // The member a request carries such a value in is read from the request, so the
        // rendering holds for any of them, not only the one this service publishes to.
        let members: &[(&str, &str)] = &[
            ("the member this service validates", SNS_TOPIC_ARN_MEMBER),
            ("a member of a nested shape", "logging.snsTopicArn"),
            ("another member entirely", "topicArn"),
        ];
        // (what the publish was refused for, the sentence Amazon SNS refused it with) — the
        // classes the publish establishes, as that service words each.
        let answers: &[(&str, &str)] = &[
            ("no topic exists under the ARN", MISSING_SNS_TOPIC_REQUIREMENT),
            (
                "the topic's own policy denies the caller the action",
                "User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: \
                 SNS:Publish on resource: arn:aws:sns:us-west-2:000000000000:build-events with \
                 an explicit deny in a resource-based policy",
            ),
            (
                "no policy in force allows the caller the action",
                "User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: \
                 SNS:Publish because no identity-based policy allows the SNS:Publish action",
            ),
        ];
        for (class, answered) in answers {
            for (case, member) in members {
                let stated = refused_sns_publish_message(member, answered);
                let expected =
                    format!("The value supplied for parameter '{member}' is not valid. {answered}");
                assert_eq!(
                    stated, expected,
                    "case {class:?}/{case:?}: expected {expected:?}, got {stated:?}"
                );
                // A client recovers the refused member by splitting the fixed opening off the
                // front and the requirement off the back.
                let named = stated
                    .strip_prefix("The value supplied for parameter '")
                    .and_then(|rest| rest.split_once("' is not valid. "))
                    .map(|(named, _)| named);
                assert_eq!(
                    named,
                    Some(*member),
                    "case {class:?}/{case:?}: expected the refusal to name {member:?}, got \
                     {named:?} from {stated:?}"
                );
            }
        }
        // The absent topic is that same rendering over the sentence Amazon SNS words it with,
        // so the two agree rather than stating one class two ways.
        let relayed = refused_sns_publish_message(SNS_TOPIC_ARN_MEMBER, MISSING_SNS_TOPIC_REQUIREMENT);
        let stated = missing_sns_topic_message(SNS_TOPIC_ARN_MEMBER);
        assert_eq!(
            relayed, stated,
            "expected the absent topic to read {stated:?}, got {relayed:?}"
        );
    }

    /// RULE: the only thing the caller's value decides about where the validation publish goes is
    /// the Region LABEL it is addressed to; a value naming no label addresses nothing, so no
    /// endpoint, host, port or path a caller writes is ever reached.
    #[test]
    fn the_destination_is_a_region_label_and_nothing_a_caller_can_write() {
        // (case, the ARN, the Region its validation publish is addressed to)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a topic of the Region the request names",
                "arn:aws:sns:us-west-2:000000000000:build-events",
                Some("us-west-2"),
            ),
            (
                "a topic of another Region, served by that Region's endpoint",
                "arn:aws:sns:eu-central-1:000000000000:build-events",
                Some("eu-central-1"),
            ),
            (
                "a topic of another partition",
                "arn:aws-us-gov:sns:us-gov-west-1:000000000000:build-events",
                Some("us-gov-west-1"),
            ),
            (
                "an ARN of another vendor entirely",
                "arn:aws:sqs:us-west-2:000000000000:build-events",
                None,
            ),
            (
                "a Region field that would re-point an endpoint authority",
                "arn:aws:sns:us-west-2/evil:000000000000:build-events",
                None,
            ),
            (
                "a Region field naming a host of its own",
                "arn:aws:sns:evil.example.com:000000000000:build-events",
                None,
            ),
            (
                "a Region field naming a host and a port",
                "arn:aws:sns:127.0.0.1:9297:000000000000:build-events",
                None,
            ),
            (
                "a Region field carrying credentials and an authority",
                "arn:aws:sns:user@evil.example.com:000000000000:build-events",
                None,
            ),
            ("a value that is no ARN at all", "build-events", None),
        ];
        for (case, arn, expected) in rows {
            let actual = in_process_destination(arn);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the validation notification carries one member, the event's fixed `name`, which
    /// names the operation that is validating the topic and nothing of the request.
    #[test]
    fn the_notification_names_its_operation_and_nothing_of_the_request() {
        // Both operations whose own documentation says the topic is validated: "Image Builder
        // validates the topic when you create or update the configuration".
        let rows: &[(&str, &str)] = &[
            ("the create", "CreateInfrastructureConfiguration"),
            ("the update", "UpdateInfrastructureConfiguration"),
        ];
        let mut seen: Vec<String> = Vec::new();
        for (case, operation) in rows {
            let body = validation_notification(operation);
            let parsed: ::serde_json::Value = ::serde_json::from_str(&body)
                .unwrap_or_else(|error| panic!("case {case:?}: {body:?} must be JSON: {error}"));
            let object = parsed
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: expected an object, got {parsed}"));
            let keys: Vec<&str> = object.keys().map(String::as_str).collect();
            assert_eq!(
                keys,
                vec!["name"],
                "case {case:?}: expected the single member \"name\", got {keys:?}"
            );
            let name = object["name"].as_str().unwrap_or_default();
            let expected = format!(
                "EC2 Image Builder: {operation} - Validating caller SNS Topic publish \
                 permissions."
            );
            assert_eq!(
                name, expected,
                "case {case:?}: expected {expected:?}, got {name:?}"
            );
            seen.push(name.to_string());
        }
        // One event class per operation: the name is not the same text for both.
        assert_ne!(
            seen.first(),
            seen.last(),
            "each operation's validation event must name itself, got {seen:?}"
        );
    }
}
