// SPDX-License-Identifier: CC0-1.0

//! The destinations a publish addresses DIRECTLY — the mobile push device endpoint a
//! `TargetArn` names and the phone number a `PhoneNumber` names — end to end over the wire
//! through the router the emulator serves in production, with Amazon SQS mounted on the same
//! engine so a queue named as a target is observed where a client observes it.
//!
//! The RULE asserted here: `Publish` sends "a message to an Amazon SNS topic, a text message
//! (SMS message) directly to a phone number, or a message to a mobile platform endpoint (when
//! you specify the TargetArn)" (`Publish` doc), so the member the publish is addressed by says
//! what KIND of destination it named and the value is resolved as that kind:
//!
//! * a `TargetArn` that IS an endpoint reference of this service is resolved against the
//!   endpoints this account holds: one naming none of them is refused as the parameter that
//!   found no endpoint (HTTP 400 / `InvalidParameter`), one naming an endpoint of another
//!   Region takes this service's bare parameter refusal, and a cleared delivery flag — on the
//!   endpoint, or on the application it belongs to — takes no message either, under the
//!   modelled error SNS declares for each. A value naming another of this service's own
//!   resources — a subscription, a platform application — is no destination of the member at
//!   all and is refused naming the value that is none, while another service's resource
//!   whose name a topic could have takes the bare parameter refusal. Nothing is delivered to
//!   the resource such a value named.
//! * a `PhoneNumber` outside E.164 is a destination no message could be carried to and is
//!   refused naming that value, while one in E.164 form is accepted and answered with the id
//!   of the message.
//!
//! The rows differ along what the rule generalises over: the kind of resource the target ARN
//! names, its Region, whether the endpoint it names is held and whether delivery through it
//! is enabled; and for a number, its form — the `+`, the country code, and the digit count on
//! both published bounds and one past each.

use service_com_amazonaws_sns_amazonsimplenotificationservice::state::{
    platform_endpoint_arn, ENDPOINT_DISABLED_REFUSAL, MAX_E164_DIGITS, MIN_E164_DIGITS,
    PLATFORM_APPLICATION_DISABLED_REFUSAL,
};

use super::sqs_subscription_delivery::{
    drain, element, emulator, given_queue, sns as sns_served, sns_call, Emulator,
};

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The push notification service the applications below target.
const PLATFORM: &str = "GCM";

/// The credential material a `GCM` platform application is registered with: an API key in the
/// form that platform's console issues one, which is the credential type its own clause of the
/// `CreatePlatformApplication` doc names.
const API_KEY: &str = "AIzaSy0123456789_abcdefghijklmnopq-rstu";

/// One `Publish`, with whatever status it answered.
async fn publish(emulator: &Emulator, params: &[(&str, &str)]) -> (u16, String) {
    sns_call(emulator, "Publish", params).await
}

/// A platform application of [`PLATFORM`] registered through the wire, with the delivery flag
/// `enabled` as its initial value: its ARN.
///
/// The flag is written by the REGISTRATION because that is the one call that takes it — an
/// attribute write does not, SNS maintaining it itself — so a disabled application is one
/// created disabled.
async fn given_application(emulator: &Emulator, name: &str, enabled: bool) -> String {
    let flag = if enabled { "true" } else { "false" };
    element(
        &sns_served(
            emulator,
            "CreatePlatformApplication",
            &[
                ("Name", name),
                ("Platform", PLATFORM),
                ("Attributes.entry.1.key", "PlatformCredential"),
                ("Attributes.entry.1.value", API_KEY),
                ("Attributes.entry.2.key", "Enabled"),
                ("Attributes.entry.2.value", flag),
            ],
        )
        .await,
        "PlatformApplicationArn",
    )
}

/// A device registered against `application`: the endpoint's own ARN.
async fn given_endpoint(emulator: &Emulator, application: &str, token: &str) -> String {
    element(
        &sns_served(
            emulator,
            "CreatePlatformEndpoint",
            &[("PlatformApplicationArn", application), ("Token", token)],
        )
        .await,
        "EndpointArn",
    )
}

/// A `TargetArn` that names no device endpoint is refused as a bad parameter, and the
/// resource it named receives nothing.
#[tokio::test]
async fn a_target_arn_naming_no_device_endpoint_is_refused_and_delivers_nothing() {
    let emulator = emulator();
    let topic = element(
        &sns_served(&emulator, "CreateTopic", &[("Name", "targets")]).await,
        "TopicArn",
    );
    // A queue SUBSCRIBED to a topic of this account: naming it as the target must neither
    // deliver to it nor be read as a publish to the topic it is subscribed to.
    let (queue_url, queue_arn) = given_queue(&emulator, "target-queue").await;
    let subscription = element(
        &sns_served(
            &emulator,
            "Subscribe",
            &[
                ("TopicArn", &topic),
                ("Protocol", "sqs"),
                ("Endpoint", &queue_arn),
            ],
        )
        .await,
        "SubscriptionArn",
    );
    let held_endpoint = {
        let application = given_application(&emulator, "held", true).await;
        given_endpoint(&emulator, &application, "device-held").await
    };
    // An endpoint ARN of ANOTHER Region, built the way this service spells one, and one of
    // this Region naming an application and an id nothing was registered under.
    let foreign_endpoint = platform_endpoint_arn("eu-west-1", PLATFORM, "held", "device-held");
    let unheld_endpoint = format!(
        "arn:aws:sns:{REGION}:{ACCOUNT}:endpoint/{PLATFORM}/absent/\
         00000000-0000-4000-8000-000000000000"
    );
    let application_arn = format!("arn:aws:sns:{REGION}:{ACCOUNT}:app/{PLATFORM}/held");

    // The sentence a value naming an ENDPOINT this account holds none of is refused with.
    const NO_ENDPOINT_FOUND: &str =
        "Invalid parameter: TargetArn Reason: No endpoint found for the target arn specified";

    // The sentence a value naming another of this service's own resources — one no publish can
    // be addressed to — is refused with: it names the value that is no destination, as the
    // publish's refusal of a phone number it will not carry to names that number.
    let no_destination = |arn: &str| {
        format!("Invalid parameter: TargetArn Reason: {arn} is not valid to publish to")
    };
    let subscription_refusal = no_destination(&subscription);
    let application_refusal = no_destination(&application_arn);

    // (case, the TargetArn, the status, the error code, the message)
    let rows: &[(&str, &str, u16, &str, &str)] = &[
        (
            "an SQS queue ARN",
            queue_arn.as_str(),
            400,
            "InvalidParameter",
            "Invalid parameter: TargetArn",
        ),
        (
            "a subscription ARN",
            subscription.as_str(),
            400,
            "InvalidParameter",
            subscription_refusal.as_str(),
        ),
        (
            "a platform application ARN",
            application_arn.as_str(),
            400,
            "InvalidParameter",
            application_refusal.as_str(),
        ),
        (
            // The endpoint that IS held takes the publish, so the refusals around it are
            // about the VALUES and not about the target path being inert.
            "a device endpoint this account holds",
            held_endpoint.as_str(),
            200,
            "",
            "",
        ),
        (
            "an endpoint ARN of another Region",
            foreign_endpoint.as_str(),
            400,
            "InvalidParameter",
            "Invalid parameter: TargetArn",
        ),
        (
            "a value that is not an ARN at all",
            "device-held",
            400,
            "InvalidParameter",
            "Invalid parameter: TargetArn Reason: An ARN must have at least 6 elements, not 1",
        ),
        (
            "an endpoint ARN this account holds no endpoint for",
            unheld_endpoint.as_str(),
            400,
            "InvalidParameter",
            NO_ENDPOINT_FOUND,
        ),
    ];

    for (case, target, status, code, message) in rows {
        let (answered, body) = publish(
            &emulator,
            &[("TargetArn", target), ("Message", "to the device")],
        )
        .await;
        assert_eq!(
            answered, *status,
            "case {case:?}: expected {status}, got {answered} / {body}"
        );
        if *status == 200 {
            assert!(
                !element(&body, "MessageId").is_empty(),
                "case {case:?}: an accepted publish reports the id of the message, got {body}"
            );
        } else {
            assert_eq!(
                element(&body, "Code"),
                *code,
                "case {case:?}: expected the {code} code, got {body}"
            );
            assert_eq!(
                element(&body, "Message"),
                *message,
                "case {case:?}: expected the sentence {message:?}, got {body}"
            );
        }
        let delivered = drain(&emulator, &queue_url).await;
        assert!(
            delivered.is_empty(),
            "case {case:?}: a publish to a device endpoint must deliver nothing to the queue, \
             got {delivered:?}"
        );
    }
}

/// A publish to a device endpoint this account holds is accepted and answered with the id of
/// the message — a fresh one per publish — and a cleared delivery flag takes none, on the
/// endpoint or on the application it belongs to.
#[tokio::test]
async fn a_publish_to_a_device_endpoint_follows_the_delivery_flags() {
    let emulator = emulator();
    let application = given_application(&emulator, "deliveries", true).await;
    let endpoint = given_endpoint(&emulator, &application, "device-one").await;

    let mut minted: Vec<String> = Vec::new();
    for attempt in ["the first publish", "a second publish"] {
        let (status, body) = publish(
            &emulator,
            &[("TargetArn", &endpoint), ("Message", "to the device")],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {attempt:?}: expected 200, got {status} / {body}"
        );
        let id = element(&body, "MessageId");
        assert!(
            !id.is_empty(),
            "case {attempt:?}: an accepted publish reports the id of the message, got {body}"
        );
        assert!(
            !minted.contains(&id),
            "case {attempt:?}: every accepted publish gets its own message id, {id:?} repeats \
             {minted:?}"
        );
        minted.push(id);
    }

    // The endpoint's own flag, cleared and then set again: delivery follows the value the
    // record holds rather than the first value it was registered with.
    for (case, flag, status, code, message) in [
        (
            "the endpoint disabled",
            "false",
            400,
            "EndpointDisabled",
            ENDPOINT_DISABLED_REFUSAL,
        ),
        ("the endpoint enabled again", "true", 200, "", ""),
    ] {
        sns_served(
            &emulator,
            "SetEndpointAttributes",
            &[
                ("EndpointArn", &endpoint),
                ("Attributes.entry.1.key", "Enabled"),
                ("Attributes.entry.1.value", flag),
            ],
        )
        .await;
        let (answered, body) = publish(
            &emulator,
            &[("TargetArn", &endpoint), ("Message", "to the device")],
        )
        .await;
        assert_eq!(
            answered, status,
            "case {case:?}: expected {status}, got {answered} / {body}"
        );
        if status != 200 {
            assert_eq!(
                element(&body, "Code"),
                code,
                "case {case:?}: expected the {code} code, got {body}"
            );
            assert_eq!(
                element(&body, "Message"),
                message,
                "case {case:?}: expected the sentence {message:?}, got {body}"
            );
        }
    }

    // An application SNS sends no notifications through takes no publish for any endpoint of
    // its own, whatever that endpoint's own flag says.
    let disabled_application = given_application(&emulator, "switched-off", false).await;
    let endpoint_of_disabled =
        given_endpoint(&emulator, &disabled_application, "device-two").await;
    let (status, body) = publish(
        &emulator,
        &[
            ("TargetArn", &endpoint_of_disabled),
            ("Message", "to the device"),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case an endpoint of a disabled application: expected 400, got {status} / {body}"
    );
    assert_eq!(
        element(&body, "Code"),
        "PlatformApplicationDisabled",
        "case an endpoint of a disabled application: expected the PlatformApplicationDisabled \
         code, got {body}"
    );
    assert_eq!(
        element(&body, "Message"),
        PLATFORM_APPLICATION_DISABLED_REFUSAL,
        "case an endpoint of a disabled application: expected the sentence \
         {PLATFORM_APPLICATION_DISABLED_REFUSAL:?}, got {body}"
    );
}

/// A number of `digits` digits written in E.164 form, opening with an assigned country code.
fn e164_of(digits: usize) -> String {
    let mut number = String::from("+1");
    while number.len() < digits + 1 {
        number.push('5');
    }
    number
}

/// A publish to a `PhoneNumber` is judged on the destination's FORM: a value in E.164 format
/// is accepted and answered with the id of the message, and any other value is refused naming
/// the destination it could not be carried to.
#[tokio::test]
async fn a_publish_to_a_phone_number_is_judged_as_an_e164_destination() {
    let emulator = emulator();
    let shortest = e164_of(MIN_E164_DIGITS);
    let longest = e164_of(MAX_E164_DIGITS);
    let too_short = e164_of(MIN_E164_DIGITS - 1);
    let too_long = e164_of(MAX_E164_DIGITS + 1);
    let national = "5550100".to_string();
    let unassigned_country = format!("+0{}", "5".repeat(MIN_E164_DIGITS));

    // (case, the number published to, whether SNS takes it)
    let rows: &[(&str, &str, bool)] = &[
        ("a number that is no number at all", "not-a-number", false),
        ("a number written with separators", "+1 (555) 010-0100", false),
        ("national digits with no plus", national.as_str(), false),
        ("one digit under the published floor", too_short.as_str(), false),
        ("one digit over the E.164 ceiling", too_long.as_str(), false),
        (
            "an unassigned country code",
            unassigned_country.as_str(),
            false,
        ),
        ("the published floor of digits", shortest.as_str(), true),
        ("a number of the usual length", "+12065550100", true),
        ("the E.164 ceiling of digits", longest.as_str(), true),
    ];

    for (case, number, taken) in rows {
        let (status, body) = publish(
            &emulator,
            &[("PhoneNumber", number), ("Message", "a text message")],
        )
        .await;
        if *taken {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 for {number:?}, got {status} / {body}"
            );
            assert!(
                !element(&body, "MessageId").is_empty(),
                "case {case:?}: an accepted publish reports the id of the message, got {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for {number:?}, got {status} / {body}"
        );
        assert_eq!(
            element(&body, "Code"),
            "InvalidParameter",
            "case {case:?}: expected the InvalidParameter code, got {body}"
        );
        assert_eq!(
            element(&body, "Message"),
            format!("Invalid parameter: PhoneNumber Reason: {number} is not valid to publish to"),
            "case {case:?}: expected the refusal to name the destination, got {body}"
        );
    }
}

/// The message's own rules are applied to a direct destination exactly as they are to a
/// topic: a body the publish could not have meant is refused before any destination record is
/// read, and nothing is minted for it.
#[tokio::test]
async fn a_direct_destination_holds_the_message_to_the_same_rules_a_topic_does() {
    let emulator = emulator();
    let application = given_application(&emulator, "message-rules", true).await;
    let endpoint = given_endpoint(&emulator, &application, "device-rules").await;

    // (case, the destination member, its value, the message, the structure it declares)
    let rows: &[(&str, &str, &str, &str, Option<&str>)] = &[
        ("an empty message to an endpoint", "TargetArn", endpoint.as_str(), "", None),
        (
            "an empty message to a phone number",
            "PhoneNumber",
            "+12065550100",
            "",
            None,
        ),
        (
            "a body that is no JSON document to an endpoint",
            "TargetArn",
            endpoint.as_str(),
            "not a json document",
            Some("json"),
        ),
        (
            "a body that is no JSON document to a phone number",
            "PhoneNumber",
            "+12065550100",
            "not a json document",
            Some("JSON"),
        ),
    ];

    for (case, member, destination, message, structure) in rows {
        let mut params: Vec<(&str, &str)> =
            vec![(member, destination), ("Message", message)];
        if let Some(structure) = structure {
            params.push(("MessageStructure", structure));
        }
        let (status, body) = publish(&emulator, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} / {body}"
        );
        assert_eq!(
            element(&body, "Code"),
            "InvalidParameter",
            "case {case:?}: expected the InvalidParameter code, got {body}"
        );
    }
}
