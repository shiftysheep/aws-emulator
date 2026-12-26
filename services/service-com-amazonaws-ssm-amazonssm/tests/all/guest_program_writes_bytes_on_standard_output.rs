// SPDX-License-Identifier: CC0-1.0

//! What a program of a managed node's guest writes on STANDARD OUTPUT, with Systems Manager,
//! Amazon EC2, IAM, AWS STS and Amazon S3 on one engine ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: a program's standard output is a sequence of BYTES, and the binary buffer under
//! that stream is how a program writes bytes that are no text at all — "to write or read binary data
//! from/to the standard streams, use the underlying binary buffer object … `sys.stdout.buffer.write
//! (b'abc')`" (the `sys` module's documentation of `sys.stdout`). So a program that computes a
//! payload and writes it there has exactly those bytes land where its stream goes: the file a
//! redirection names, and the stage of a pipeline after it — byte for byte, with nothing added to
//! the payload and nothing of it read as a line.
//!
//! Why a client cares: the universal shape of a script that moves DATA through a machine is a
//! program that produces the bytes and a command that carries them — `program > FILE` and then an
//! upload of that file, or `program | digest`. A guest that carries only the text those bytes spell
//! leaves every such script with a different payload than the one its program wrote: the object the
//! upload lands is not what was computed, and the digest the script reports is of something else,
//! so nothing a client checks an end-to-end transfer with can hold.
//!
//! The rows differ along what the rule generalises over: WHERE the stream goes (a file of the
//! machine's own storage, the stage after it in a pipeline) and WHAT the payload is (every byte
//! value a byte can hold, which is no text at all, and a payload that is text).

use serde_json::Value;

use super::ec2_instance_managed_nodes::{
    elements, launched_long_enough_ago, Emulator, AL2023_NAME_PATTERN, REGION,
};
use super::guest_cli_reaches_a_service_the_network_carries::profile_allowing_everything;
use super::guest_instance_profile_identity::{online, settled_invocation};

/// The bucket the carried payload lands in.
const BUCKET: &str = "guest-standard-output-bytes";

/// The key it lands under.
const KEY: &str = "computed/payload";

/// How many times the payload repeats every byte value: the program writes `bytes(range(256))`
/// that many times, so the payload holds every value a byte can hold — NUL and the line
/// terminator among them — and the test knows exactly which bytes it must read back.
const REPEATS: usize = 4;

/// The payload the program computes, as this test knows it: every byte value in order, repeated.
fn payload() -> Vec<u8> {
    (0..=u8::MAX).cycle().take(256 * REPEATS).collect()
}

/// The program the guest runs to produce it, read from the interpreter's standard input the way a
/// script's own here-document hands one over.
fn generator() -> String {
    format!(
        "import sys\nsys.stdout.buffer.write(bytes(range(256)) * {REPEATS})\n"
    )
}

/// Create the bucket the case writes to.
async fn bucket(emulator: &Emulator, case: &str) {
    let location = format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = emulator
        .s3("PUT", &format!("/{BUCKET}"), &location, "application/xml")
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: CreateBucket must be served, got {status}: {body}"
    );
}

/// The `name=[value]` lines the script reported, as a map from the name to the value.
fn reported(written: &str) -> std::collections::BTreeMap<String, String> {
    written
        .lines()
        .filter_map(|line| {
            let (name, rest) = line.split_once("=[")?;
            Some((name.to_string(), rest.strip_suffix(']')?.to_string()))
        })
        .collect()
}

/// RULE: the bytes a program writes on standard output are the bytes that land — in the file its
/// redirection names, in the object an upload of that file carries, and in the stage of a pipeline
/// after it.
#[tokio::test]
async fn the_bytes_a_guests_program_writes_are_the_bytes_that_land() {
    let case = "a program that writes every byte value through its stream's binary buffer";
    let emulator = Emulator::new();
    bucket(&emulator, case).await;
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile =
        profile_allowing_everything(&emulator, case, "guest-standard-output-bytes").await;
    let body = emulator
        .ec2(
            case,
            "RunInstances",
            &[
                ("ImageId", image.as_str()),
                ("InstanceType", "t3.micro"),
                ("MinCount", "1"),
                ("MaxCount", "1"),
                ("IamInstanceProfile.Name", profile.as_str()),
            ],
        )
        .await;
    let instance = elements(&body, "instanceId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must mint an instance: {body}"));
    emulator.launched_ago(&instance, launched_long_enough_ago());
    online(&emulator, case, &instance).await;

    // The script: the program's payload into a FILE by a redirection, the same payload into the
    // stage after it in a PIPELINE, and the file carried into the object store by the CLI the
    // machine's image ships.
    let program = generator();
    let commands = vec![format!(
        "python3 - > /tmp/payload <<'PY'\n{program}PY\n\
         echo \"file=[$(wc -c < /tmp/payload)]\"\n\
         python3 - <<'PY' | wc -c > /tmp/piped\n{program}PY\n\
         echo \"piped=[$(cat /tmp/piped)]\"\n\
         printf 'a line\\n' > /tmp/text\n\
         echo \"text=[$(wc -c < /tmp/text)]\"\n\
         aws s3api put-object --bucket {BUCKET} --key {KEY} --body /tmp/payload >/dev/null\n\
         echo \"put=[$?]\"\n"
    )];
    let invocation: Value = settled_invocation(&emulator, case, &instance, &commands).await;
    let written = invocation["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let said = reported(&written);
    let value = |name: &str| said.get(name).cloned().unwrap_or_default();
    let expected = payload();
    let size = expected.len().to_string();

    // (what the row is, the name the script reported it under, what it must report)
    let rows: [(&str, &str, &str); 4] = [
        (
            "the payload a redirection wrote into a file of the machine's storage",
            "file",
            size.as_str(),
        ),
        (
            "the same payload carried into the stage after it in a pipeline",
            "piped",
            size.as_str(),
        ),
        (
            "a payload that IS text, written by a command that writes lines",
            "text",
            "7",
        ),
        ("the upload of that file", "put", "0"),
    ];
    for (row, name, expected) in rows {
        assert_eq!(
            value(name),
            expected,
            "case {row:?}: expected {name}=[{expected}], got {:?} (whole report {written:?}, \
             diagnostics {:?})",
            value(name),
            invocation["StandardErrorContent"]
        );
    }

    // ... and the object the upload carried holds exactly the bytes the program wrote: every byte
    // value in order, repeated, with nothing added to it.
    let (status, carried) = emulator
        .s3_bytes("GET", &format!("/{BUCKET}/{KEY}"), &[], "")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the object the upload carried to be served, got {status}"
    );
    assert_eq!(
        carried.len(),
        expected.len(),
        "case {case:?}: expected {} bytes in the object, got {}",
        expected.len(),
        carried.len()
    );
    assert!(
        carried == expected,
        "case {case:?}: expected the object to hold the bytes the program wrote, got the first \
         difference at {:?}",
        carried
            .iter()
            .zip(expected.iter())
            .position(|(held, wanted)| held != wanted)
    );
}
