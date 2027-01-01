// SPDX-License-Identifier: CC0-1.0

//! What an EC2 call can READ as a resource id, told apart from what the account HOLDS — driven
//! over the wire the service actually speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! The rule under test: a request naming a resource id is answered about the VALUE when the
//! operation cannot read it as an id of that kind, and about the RESOURCE when it can — and
//! what an operation can read is the id's own ALPHABET and the widths EC2 prints, never a
//! property of the particular digits a value carries. A value in the alphabet at a width EC2
//! never printed carries no obfuscated identifier for the service to decode, so it is simply
//! looked up; so is every value at a width EC2 does print. Which of those readings a call takes,
//! and which class and sentence each half carries, is a fact of the OPERATION, read off its own
//! recorded refusal, so each table here is one operation's.
//!
//! Why it matters: a client branches on the two. A value it cannot read is a caller defect no
//! retry or wait fixes, where a resource that is absent is a state condition clients poll on.
//!
//! Each row is a distinct input along what the rule generalises over — the way a value falls
//! outside the reading (another kind's prefix, a character outside the alphabet, upper case,
//! the prefix alone, the all-zero placeholder, a long form led by a digit above zero) and, for
//! the half that is looked up, both printed widths, the widths EC2 never printed, the
//! documentation-shaped identifier hand-written probes reach for and the id of a resource this
//! account really held — so no row is the specification. Each table ends with a resource the
//! account DOES hold, so neither reading is a screen that refuses everything.

use smithy_server_runtime::MultiServiceRouter;

use ec2::state::MAX_ECHOED_RESOURCE_ID_CHARS;
use service_com_amazonaws_ec2_amazonec2 as ec2;

use super::ec2_query::{
    call, element, emulator, error_code, error_message, poll_until_instance_state,
    primary_network_interface,
};
use super::volume_lifecycle::{REGION, p, until_the_volume_is_available, zone_name};

/// The AMI a launch here names: the launch path stores the id it was given, so an id of the
/// printed long form is all a launch needs.
const AMI: &str = "ami-0123456789abcdef0";

/// The state an attach needs the instance in: "attaches an Amazon EBS volume to a running or
/// stopped instance".
const RUNNING: &str = "running";

/// The HTTP status EC2 answers every refusal below with.
const REFUSAL_STATUS: u16 = 400;

/// One `action` call signed for the Region this suite works in.
async fn op(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One call that must be served, as its body.
async fn served(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Assert that `action` refuses `params` with exactly `code` and `message`.
async fn refused(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
    code: &str,
    message: &str,
) {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS} from {action}, got {status} with body \
         {body}"
    );
    assert_eq!(
        error_code(&body),
        code,
        "case {case:?}: expected the code {code}, got {}",
        error_code(&body)
    );
    assert_eq!(
        error_message(&body),
        message,
        "case {case:?}: expected the sentence {message:?}, got {:?}",
        error_message(&body)
    );
}

/// One running instance of the account, launched and polled to that state.
async fn running_instance(router: &MultiServiceRouter, case: &str) -> String {
    let body = served(
        router,
        case,
        "RunInstances",
        &[p("ImageId", AMI), p("MinCount", "1"), p("MaxCount", "1")],
    )
    .await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {body}"));
    poll_until_instance_state(case, router, REGION, &instance_id, RUNNING).await;
    instance_id
}

/// One volume of the account in the zone a launch that names none places its instance in.
async fn volume(router: &MultiServiceRouter, case: &str) -> String {
    let body = served(
        router,
        case,
        "CreateVolume",
        &[p("AvailabilityZone", zone_name(0)), p("Size", "1")],
    )
    .await;
    element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must mint a volume: {body}"))
}

/// RULE for `AttachVolume`: a value outside the form EC2 issues volume ids in is refused for the
/// VALUE — `InvalidParameterValue`, `The volume ID '<the value sent>' is malformed` — before any
/// volume of the account is resolved, while EVERY value inside that form is looked up and
/// answered about the VOLUME, whatever digits it carries.
#[tokio::test]
async fn an_attach_tells_a_value_that_is_no_volume_id_from_a_volume_the_account_does_not_hold() {
    let (router, _engine) = emulator();
    let instance_id = running_instance(&router, "the instance every attach names").await;

    // A volume this account HELD and deleted: the looked-up half for an id the caller did not
    // invent, so that half is not reachable only through values nothing ever issued.
    let case = "a volume of the account, deleted";
    let withdrawn = volume(&router, case).await;
    until_the_volume_is_available(&router, case, &withdrawn).await;
    served(&router, case, "DeleteVolume", &[p("VolumeId", &withdrawn)]).await;

    let attach = |volume_id: &str| {
        vec![
            p("VolumeId", volume_id),
            p("InstanceId", instance_id.as_str()),
            p("Device", "/dev/sdf"),
        ]
    };

    // The half answered about the VALUE: outside the form EC2 issues volume ids in. The echo is
    // bounded like every caller-chosen value this crate quotes back, so a value longer than the
    // sentence repeats is named by its leading characters alone.
    let overlong = format!("vol-{}", "z".repeat(MAX_ECHOED_RESOURCE_ID_CHARS * 2));
    for (case, value) in [
        ("a suffix outside the id alphabet", "vol-nothexdigits"),
        ("an upper-case suffix", "vol-0A1B2C3D"),
        ("a suffix of neither printed width", "vol-0a1b2c3d4e"),
        ("the all-zero placeholder", "vol-00000000000000000"),
        ("another resource kind's id", "snap-0a1b2c3d4e5f60718"),
        (
            "a long form led by a digit above zero",
            "vol-1a1b2c3d4e5f60718",
        ),
        (
            "a value longer than the sentence repeats back",
            overlong.as_str(),
        ),
    ] {
        let echoed: String = value.chars().take(MAX_ECHOED_RESOURCE_ID_CHARS).collect();
        refused(
            &router,
            case,
            "AttachVolume",
            &attach(value),
            "InvalidParameterValue",
            &format!("The volume ID '{echoed}' is malformed"),
        )
        .await;
    }

    // The half it looks up: both printed widths, the documentation-shaped identifier a
    // hand-written probe reaches for, and the id of a volume this account really held. The
    // digits a long-form value carries decide nothing here — an id EC2 could have issued is one
    // the account may once have held, so the only honest answer about it is the volume's.
    for (case, value) in [
        ("a short-form id naming no volume", "vol-0a1b2c3d"),
        ("a short-form id led by a digit above zero", "vol-1a2b3c4d"),
        (
            "a long-form id naming no volume",
            "vol-0a1b2c3d4e5f60718",
        ),
        (
            "the documentation-shaped long-form identifier",
            "vol-0123456789abcdef0",
        ),
        ("a volume this account held and deleted", withdrawn.as_str()),
    ] {
        refused(
            &router,
            case,
            "AttachVolume",
            &attach(value),
            "InvalidVolume.NotFound",
            &format!("The volume '{value}' does not exist."),
        )
        .await;
    }

    // ... and the contrast: a volume this service MINTED is attached, so the reading above is
    // about the value the request named and not a screen that refuses everything.
    let case = "a volume of the account";
    let held = volume(&router, case).await;
    until_the_volume_is_available(&router, case, &held).await;
    let body = served(&router, case, "AttachVolume", &attach(&held)).await;
    assert_eq!(
        element(&body, "volumeId").as_deref(),
        Some(held.as_str()),
        "case {case:?}: the attach must answer the volume it was given, got {body}"
    );
}

/// RULE for `DescribeNetworkInterfaces`: a value in the interface id's own alphabet is LOOKED UP
/// whatever its width — a clipped id carries no obfuscated identifier to decode — and reported
/// `InvalidNetworkInterfaceID.NotFound`, `The networkInterface ID '<id>' does not exist`, while a
/// value outside that alphabet is refused for the VALUE before anything is resolved.
#[tokio::test]
async fn the_interface_describe_tells_a_value_it_cannot_read_from_an_interface_it_does_not_hold() {
    let (router, _engine) = emulator();

    // The half answered about the VALUE: a value outside the id's alphabet, however well it
    // carries the prefix.
    for (case, value) in [
        ("an address behind the interface prefix", "eni-10.80.4.37"),
        ("a suffix outside the id alphabet", "eni-zzzzzzzz"),
        ("an upper-case suffix", "eni-0A1B2C3D"),
        ("the prefix alone", "eni-"),
        ("another resource kind's id", "subnet-0a1b2c3d4e5f60718"),
    ] {
        refused(
            &router,
            case,
            "DescribeNetworkInterfaces",
            &[p("NetworkInterfaceId.1", value)],
            "InvalidNetworkInterfaceId.Malformed",
            &format!("Invalid id: \"{value}\""),
        )
        .await;
    }

    // The half it looks up: both printed widths, the all-zero placeholder, and the widths EC2
    // never printed — a clipped id, one digit too many, and a value longer than the sentence
    // repeats back, whose echo is bounded like every caller-chosen value this crate quotes.
    let overlong = format!("eni-{}", "a".repeat(MAX_ECHOED_RESOURCE_ID_CHARS * 2));
    for (case, value) in [
        ("a long id naming no interface", "eni-0a1b2c3d4e5f60718"),
        ("a short id naming no interface", "eni-0a1b2c3d"),
        ("the all-zero placeholder", "eni-00000000000000000"),
        ("an id clipped to five digits", "eni-12345"),
        ("an id clipped to seven digits", "eni-0a1b2c3"),
        (
            "an id one digit longer than the printed long form",
            "eni-0a1b2c3d4e5f607180",
        ),
        (
            "a value in the alphabet longer than the message repeats back",
            overlong.as_str(),
        ),
    ] {
        let echoed: String = value.chars().take(MAX_ECHOED_RESOURCE_ID_CHARS).collect();
        refused(
            &router,
            case,
            "DescribeNetworkInterfaces",
            &[p("NetworkInterfaceId.1", value)],
            "InvalidNetworkInterfaceID.NotFound",
            &format!("The networkInterface ID '{echoed}' does not exist"),
        )
        .await;
    }

    // ... and the contrast: an interface this account really holds is reported.
    let case = "an interface of the account";
    let instance_id = running_instance(&router, case).await;
    let interface_id = primary_network_interface(&router, REGION, case, &instance_id).await;
    let body = served(
        &router,
        case,
        "DescribeNetworkInterfaces",
        &[p("NetworkInterfaceId.1", &interface_id)],
    )
    .await;
    assert_eq!(
        element(&body, "networkInterfaceId").as_deref(),
        Some(interface_id.as_str()),
        "case {case:?}: the describe must report the interface it was asked for, got {body}"
    );
}
