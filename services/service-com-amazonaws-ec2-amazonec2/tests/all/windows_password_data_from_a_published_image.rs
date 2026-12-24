// SPDX-License-Identifier: CC0-1.0

//! The ADMINISTRATOR PASSWORD of a Windows instance launched the way a bootstrapping client
//! launches one: from the AMI its PUBLISHED SYSTEMS MANAGER PARAMETER resolves to, with a key
//! pair this account created and kept the private half of, into a subnet of its own VPC.
//!
//! RULE under test: an instance whose AMI reports `Image$Platform` `windows` and whose launch
//! named an RSA key pair publishes, once its guest's boot has happened, a non-empty base64
//! `PasswordData` that is the generated Administrator password encrypted to the PUBLIC half of
//! that key pair — so the private half `CreateKeyPair` handed the caller decrypts it back to a
//! password a Windows logon prompt takes, and another key pair's private half decrypts nothing;
//! the blob and its `Timestamp` are then served unchanged on every later read. An instance
//! launched from an AMI of any other platform publishes the empty string for the life of the
//! instance — "returns an empty string if the password is not available"
//! (`GetPasswordDataResult$PasswordData`) — whatever key pair and subnet it shares with a
//! Windows one.
//!
//! WHAT THIS ADDS beside `tests/all/windows_instance_password_data.rs`, which drives the same
//! rule over images the suite writes and over the catalog read by filter: the AMI here is
//! resolved the way a client resolves it, through `ssm:GetParameter` of a public alias, and the
//! blob is DECRYPTED with the private key the Amazon EC2 API itself handed back — so the chain
//! the rule really depends on (the published alias names an AMI Amazon EC2 reports the Windows
//! platform for; the launch of that AMI encrypts to the key pair the request named) is asserted
//! end to end rather than at the state layer. Two crates have to agree for that chain to hold —
//! Systems Manager owns the parameter and Amazon EC2 owns the AMI, the key pair and the instance
//! — so Systems Manager is mounted beside this service on ONE engine, exactly as
//! `tests/all/launch_template_ssm_parameter_image.rs` mounts it, whose router and call helpers
//! this suite reuses rather than writing a second copy of them.
//!
//! The rows differ along what the rule generalises over: the platform of the published build
//! (two Windows Server releases, of both installation options Amazon publishes, and an Amazon
//! Linux build) and the size of the instance launched from it — so the build the issue's client
//! launches is one row of a table rather than the specification.
//!
//! Nothing here waits a fixed time: the boot that generates the password is a stored due
//! instant, so the suite LOOKS AGAIN until the blob is published or a generous deadline passes.
//! Every instance is launched BEFORE any blob is awaited, so by the time the first published
//! blob has been observed the non-Windows row's own boot span has passed too — which is what
//! makes "it publishes nothing" an answer rather than a race.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element as opt_element, member, unescaped};
use super::launch_template_ssm_parameter_image::{build_router, ec2, ssm};

/// How long the suite looks again for a condition another clock owes. Generous on purpose: the
/// boot that generates the password is a stored due instant and nothing sleeps for it, so a
/// case looks again until the condition holds rather than waiting a fixed time.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long one look-again cycle pauses before polling again.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// The word a Windows AMI reports for its own platform member, written out rather than imported:
/// "this value is set to `windows` for Windows AMIs; otherwise, it is blank" (`Image$Platform`,
/// `smithy_query(query="doc", shape="Image", member="Platform")`), so the literal is the
/// requirement.
const REPORTED_WINDOWS: &str = "windows";

/// The key pair a launch names — the one whose private half the caller keeps.
const LAUNCH_KEY: &str = "published-windows-launch-key";

/// A SECOND key pair of the same type, which must decrypt nothing a launch under the first
/// published.
const OTHER_KEY: &str = "published-windows-other-key";

/// The key type a Windows password can be published under at all, and the format the private
/// half is handed back in ("an unencrypted PEM encoded PKCS#1 private key",
/// `CreateKeyPair$KeyFormat`).
const KEY_TYPE_RSA: &str = "rsa";
const KEY_FORMAT_PEM: &str = "pem";

/// The fewest characters a published Administrator password may carry for a client to accept it
/// as the machine's credential.
const SHORTEST_USEFUL_PASSWORD: usize = 12;

/// One launch form of the table.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The public Systems Manager parameter the AMI is resolved through.
    parameter: &'static str,
    /// The instance type the launch names.
    instance_type: &'static str,
    /// Whether the build this parameter publishes is a Windows one, which is both what
    /// `DescribeImages` must report for it and whether a launch from it publishes a password.
    windows: bool,
}

/// The published builds the table launches.
///
/// SOURCE: the `/aws/service/ami-windows-latest/` and `/aws/service/ami-amazon-linux-latest/`
/// alias namespaces Amazon publishes its images under (`Image$PublicSsmParameterName`: "under
/// the `aws/service/` namespace"). Each name is RESOLVED through Systems Manager below rather
/// than mapped to an id here, so a name this emulator publishes no image under fails the row
/// instead of being skipped.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the Windows Server 2022 Full Base build a Windows client bootstraps from",
            parameter: "/aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base",
            instance_type: "t3.large",
            windows: true,
        },
        Row {
            case: "a second Windows build, of another release and the other installation option",
            parameter: "/aws/service/ami-windows-latest/Windows_Server-2019-English-Core-Base",
            instance_type: "t3.micro",
            windows: true,
        },
        Row {
            case: "an Amazon Linux build launched with the same key pair into the same subnet",
            parameter: "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64",
            instance_type: "t3.micro",
            windows: false,
        },
    ]
}

/// The AMI id `parameter` resolves to, read through the service that OWNS the parameter.
async fn resolved_image_id(router: &MultiServiceRouter, case: &str, parameter: &str) -> String {
    let answer = ssm(router, case, "GetParameter", &json!({ "Name": parameter })).await;
    let value = answer
        .get("Parameter")
        .and_then(|held| held.get("Value"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no Parameter.Value in {answer}"))
        .to_string();
    assert!(
        value.starts_with("ami-"),
        "case {case:?}: expected {parameter} to resolve to an AMI id, got {value:?}"
    );
    value
}

/// The `platform` `DescribeImages` reports for one AMI — `None` where the image reports no such
/// member at all, which is every non-Windows build.
async fn image_platform(router: &MultiServiceRouter, case: &str, image_id: &str) -> Option<String> {
    let body = ec2(router, case, "DescribeImages", &[("ImageId.1", image_id)]).await;
    assert_eq!(
        opt_element(&body, "imageId").as_deref(),
        Some(image_id),
        "case {case:?}: DescribeImages must report the AMI the parameter resolved to, got {body}"
    );
    opt_element(&body, "platform")
}

/// Create an RSA key pair named `key_name` and answer the PEM private key the call hands back.
async fn create_key_pair(router: &MultiServiceRouter, key_name: &str) -> String {
    let body = ec2(
        router,
        key_name,
        "CreateKeyPair",
        &[
            ("KeyName", key_name),
            ("KeyType", KEY_TYPE_RSA),
            ("KeyFormat", KEY_FORMAT_PEM),
        ],
    )
    .await;
    unescaped(
        &opt_element(&body, "keyMaterial")
            .unwrap_or_else(|| panic!("CreateKeyPair({key_name}) must hand back a private key: {body}")),
    )
}

/// A subnet of a VPC of the account's own, with no route to the internet — the subnet a client
/// bootstrapping a Windows host launches into.
async fn private_subnet(router: &MultiServiceRouter) -> String {
    let body = ec2(
        router,
        "the private subnet's VPC",
        "CreateVpc",
        &[("CidrBlock", "10.30.0.0/16")],
    )
    .await;
    let vpc_id = opt_element(&body, "vpcId")
        .unwrap_or_else(|| panic!("CreateVpc must report the VPC it minted: {body}"));
    let body = ec2(
        router,
        "the private subnet",
        "CreateSubnet",
        &[("VpcId", vpc_id.as_str()), ("CidrBlock", "10.30.1.0/24")],
    )
    .await;
    opt_element(&body, "subnetId")
        .unwrap_or_else(|| panic!("CreateSubnet must report the subnet it minted: {body}"))
}

/// Launch one instance of `row` from `image_id` into `subnet`, naming [`LAUNCH_KEY`], and answer
/// its id.
async fn launch(router: &MultiServiceRouter, row: &Row, image_id: &str, subnet: &str) -> String {
    let body = ec2(
        router,
        row.case,
        "RunInstances",
        &[
            ("ImageId", image_id),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("InstanceType", row.instance_type),
            ("KeyName", LAUNCH_KEY),
            ("SubnetId", subnet),
        ],
    )
    .await;
    opt_element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {:?}: RunInstances must mint an instance: {body}", row.case))
}

/// What `GetPasswordData` reports for `instance_id`: `(passwordData, timestamp)`, each as the
/// envelope carries it, having pinned that the response names the instance it resolved.
async fn password_data(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> (Option<String>, Option<String>) {
    let body = ec2(
        router,
        case,
        "GetPasswordData",
        &[("InstanceId", instance_id)],
    )
    .await;
    assert_eq!(
        member(&body, "instanceId"),
        Some(instance_id.to_string()),
        "case {case:?}: the response must name the instance the service resolved, got {body}"
    );
    (member(&body, "passwordData"), member(&body, "timestamp"))
}

/// Look again until `instance_id` publishes a non-empty `passwordData`, and answer it with the
/// instant beside it — or fail naming the case when [`DEADLINE`] passes first.
async fn published_password_data(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> (String, String) {
    let until = Instant::now() + DEADLINE;
    loop {
        let (blob, timestamp) = password_data(router, case, instance_id).await;
        if let Some(blob) = blob.filter(|blob| !blob.is_empty()) {
            let timestamp = timestamp.unwrap_or_else(|| {
                panic!("case {case:?}: published password data must carry the instant it was written")
            });
            return (blob, timestamp);
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {instance_id} to publish its encrypted Administrator \
             password, and GetPasswordData kept reporting none"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// `pem`, the PKCS#1 private key `CreateKeyPair` hands a caller, as the PKCS#8 DER an RSA
/// implementation reads a private key from — the conversion a client does for itself when it
/// feeds the key it saved to a decryption tool.
fn pkcs8_of(case: &str, pem: &str) -> Vec<u8> {
    use ::pkcs1::der::Encode as _;

    let (_, pkcs1) = ::pkcs1::der::Document::from_pem(pem)
        .unwrap_or_else(|error| panic!("case {case:?}: the key material must be a PEM private key ({error})"));
    ::pkcs8::PrivateKeyInfo::new(
        ::pkcs8::AlgorithmIdentifierRef {
            oid: ::pkcs1::ALGORITHM_OID,
            parameters: Some(::pkcs1::der::asn1::AnyRef::NULL),
        },
        pkcs1.as_bytes(),
    )
    .to_der()
    .unwrap_or_else(|error| panic!("case {case:?}: that key's PKCS#8 wrapper ({error})"))
}

/// What `blob` decrypts to under the private key `pem` carries, or `None` when that key does not
/// decrypt it — which is what a caller holding ANOTHER key pair's private half gets.
fn decrypted(case: &str, pem: &str, blob: &str) -> Option<String> {
    use ::base64::Engine as _;

    let ciphertext = ::base64::engine::general_purpose::STANDARD
        .decode(blob)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: passwordData must be base64 text, got {blob:?} ({error})")
        });
    let private = ::aws_lc_rs::rsa::Pkcs1PrivateDecryptingKey::new(
        ::aws_lc_rs::rsa::PrivateDecryptingKey::from_pkcs8(&pkcs8_of(case, pem)).ok()?,
    )
    .ok()?;
    let mut plaintext = vec![0u8; private.key_size_bytes()];
    let written = private.decrypt(&ciphertext, &mut plaintext).ok()?.len();
    plaintext.truncate(written);
    String::from_utf8(plaintext).ok()
}

#[tokio::test]
async fn a_published_windows_build_publishes_a_password_only_its_launch_key_pair_decrypts() {
    let router = build_router();
    let launch_key = create_key_pair(&router, LAUNCH_KEY).await;
    let other_key = create_key_pair(&router, OTHER_KEY).await;
    assert_ne!(
        launch_key, other_key,
        "the two key pairs must be different keys, got one key material twice over"
    );
    let subnet = private_subnet(&router).await;

    // Every instance is launched before any blob is awaited, so the rows' boot spans run
    // together and the row that publishes nothing has had its own pass by the time it is read.
    let mut launched = Vec::new();
    for row in rows() {
        let image_id = resolved_image_id(&router, row.case, row.parameter).await;
        let platform = image_platform(&router, row.case, &image_id).await;
        assert_eq!(
            platform.as_deref(),
            row.windows.then_some(REPORTED_WINDOWS),
            "case {:?}: expected {} to report platform {:?}, got {platform:?}",
            row.case,
            row.parameter,
            row.windows.then_some(REPORTED_WINDOWS)
        );
        let instance_id = launch(&router, &row, &image_id, &subnet).await;
        launched.push((row, instance_id));
    }

    let mut published: Vec<(&'static str, String)> = Vec::new();
    for (row, instance_id) in &launched {
        if !row.windows {
            continue;
        }
        let (blob, timestamp) = published_password_data(&router, row.case, instance_id).await;
        let password = decrypted(row.case, &launch_key, &blob).unwrap_or_else(|| {
            panic!(
                "case {:?}: the launch key pair's private half must decrypt the published blob",
                row.case
            )
        });
        assert!(
            password.chars().count() >= SHORTEST_USEFUL_PASSWORD
                && password.chars().all(|character| character.is_ascii_graphic()),
            "case {:?}: expected a printable, whitespace-free password of at least \
             {SHORTEST_USEFUL_PASSWORD} characters, got {password:?}",
            row.case
        );
        let under_the_other_key = decrypted(row.case, &other_key, &blob);
        assert_eq!(
            under_the_other_key, None,
            "case {:?}: another key pair's private half must decrypt nothing, got {:?}",
            row.case, under_the_other_key
        );
        // The blob keeps being served afterwards, byte for byte, with the same instant beside
        // it: it is the password that boot generated, not something a read produces.
        let (again, again_timestamp) = password_data(&router, row.case, instance_id).await;
        assert_eq!(
            (again.as_deref(), again_timestamp.as_deref()),
            (Some(blob.as_str()), Some(timestamp.as_str())),
            "case {:?}: a later read must serve the same blob and instant, got {again:?} at \
             {again_timestamp:?}",
            row.case
        );
        published.push((row.case, blob));
    }

    // The non-Windows row, read while every Windows blob above is already published: the empty
    // string the model documents, and no instant for data that does not exist.
    for (row, instance_id) in &launched {
        if row.windows {
            continue;
        }
        let (blob, timestamp) = password_data(&router, row.case, instance_id).await;
        assert_eq!(
            (blob.as_deref(), timestamp.as_deref()),
            (Some(""), None),
            "case {:?}: expected an empty passwordData and no timestamp, got {blob:?} at \
             {timestamp:?}",
            row.case
        );
    }

    // And no two machines publish one password: the secret is the instance's own.
    assert!(
        published.len() >= 2,
        "the table must publish more than one blob, got {}",
        published.len()
    );
    assert_ne!(
        published[0].1, published[1].1,
        "case {:?} and case {:?} must publish different blobs",
        published[0].0, published[1].0
    );
}
