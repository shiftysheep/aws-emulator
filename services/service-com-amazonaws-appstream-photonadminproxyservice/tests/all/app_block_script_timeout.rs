// SPDX-License-Identifier: CC0-1.0

//! The run timeout a script of an app block may ask for.
//!
//! RULE: `ScriptDetails.TimeoutInSeconds` is "the run timeout, in seconds, for the script",
//! and AppStream admits one between 1 and 60 seconds inclusive — a create naming anything
//! outside that window is refused with HTTP 400 and the sentence `The value for
//! TimeoutInSeconds (<value>) must be between 1 and 60.`, whose only variable part is the
//! value the request asked for. The window belongs to the `ScriptDetails` STRUCTURE rather
//! than to one member of the request, so it holds for the setup script and the post setup
//! script alike, and a create it refuses writes no app block.
//!
//! The rows differ along what the rule generalises over: the value itself (each published
//! bound, one inside the window, one past each bound, and values far outside it on either
//! side) and which member the script travels in — which decides the packaging the app block
//! carries, since `SetupScriptDetails` "must be provided for the CUSTOM PackagingType" and
//! `PostSetupScriptDetails` "can only be provided for the APPSTREAM2 PackagingType".
//!
//! The window is recorded behaviour: the model declares `TimeoutInSeconds` a required Integer
//! with no `@range` (`smithy_query(query="shape", shape="ScriptDetails")`), so the boundary
//! walk admits every integer and this service is what holds the value to the window.

use serde_json::{json, Value};

use crate::refusal_messages::refusal;
use crate::stack_fleet_lifecycle::Emulator;

/// The `PackagingType` values the model admits (`smithy_query(query="shape",
/// shape="PackagingType")`: CUSTOM | APPSTREAM2).
const CUSTOM: &str = "CUSTOM";
const APPSTREAM2: &str = "APPSTREAM2";

/// The window AppStream admits, written out here independently of the service so the
/// assertion pins the sentence a client reads.
const MINIMUM: i64 = 1;
const MAXIMUM: i64 = 60;

/// AWS's sentence for a run timeout outside the window. Everything but the value is fixed
/// text.
fn out_of_range_sentence(timeout: i64) -> String {
    format!("The value for TimeoutInSeconds ({timeout}) must be between {MINIMUM} and {MAXIMUM}.")
}

/// A `ScriptDetails` asking for `timeout`, with the members the model declares required
/// (`smithy_query(query="shape", shape="ScriptDetails")`).
fn script(timeout: i64) -> Value {
    json!({
        "ScriptS3Location": { "S3Bucket": "app-packages", "S3Key": "scripts/setup.ps1" },
        "ExecutablePath": "C:\\scripts\\setup.ps1",
        "TimeoutInSeconds": timeout,
    })
}

/// A `CreateAppBlock` request carrying the script in `member`, for the packaging that member
/// belongs to.
fn create(name: &str, member: &str, timeout: i64) -> Value {
    let packaging = if member == "SetupScriptDetails" {
        CUSTOM
    } else {
        APPSTREAM2
    };
    json!({
        "Name": name,
        "PackagingType": packaging,
        "SourceS3Location": { "S3Bucket": "app-packages", "S3Key": "disks/app.vhd" },
        member: script(timeout),
    })
}

/// The two members a `ScriptDetails` travels in on a create.
const SCRIPT_MEMBERS: &[&str] = &["SetupScriptDetails", "PostSetupScriptDetails"];

/// Timeouts inside the window: both published bounds and a value between them.
const ADMITTED: &[i64] = &[MINIMUM, 30, MAXIMUM];

/// Timeouts outside it: one past each bound, and values far outside on either side.
const REFUSED: &[i64] = &[0, MAXIMUM + 1, -1, 3600];

/// Which app blocks the account holds, by name.
async fn held(emulator: &Emulator, case: &str) -> Vec<String> {
    let answered = emulator.ok(case, "DescribeAppBlocks", json!({})).await;
    answered["AppBlocks"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|block| block["Name"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn a_run_timeout_inside_the_window_is_accepted_and_reported_back() {
    let emulator = Emulator::new();
    let mut expected: Vec<String> = Vec::new();
    for member in SCRIPT_MEMBERS {
        for timeout in ADMITTED {
            let case = format!("{member} asking for {timeout}s");
            let name = format!(
                "{}-{timeout}",
                member.to_lowercase().replace("scriptdetails", "")
            );
            let created = emulator
                .ok(&case, "CreateAppBlock", create(&name, member, *timeout))
                .await;
            assert_eq!(
                created["AppBlock"][*member]["TimeoutInSeconds"].as_i64(),
                Some(*timeout),
                "case {case:?}: expected the app block to report the timeout it was created \
                 with, got {created}"
            );
            expected.push(name);
        }
    }

    let mut stored = held(&emulator, "every accepted create").await;
    stored.sort();
    expected.sort();
    assert_eq!(
        stored, expected,
        "expected every accepted create to leave an app block, got {stored:?}"
    );
}

#[tokio::test]
async fn a_run_timeout_outside_the_window_is_refused_and_writes_nothing() {
    let emulator = Emulator::new();
    for member in SCRIPT_MEMBERS {
        for timeout in REFUSED {
            let case = format!("{member} asking for {timeout}s");
            let name = format!("refused{}", timeout.unsigned_abs());
            let message = refusal(
                &emulator,
                &case,
                "CreateAppBlock",
                create(&name, member, *timeout),
                400,
                "ValidationException",
            )
            .await;
            let expected = out_of_range_sentence(*timeout);
            assert_eq!(
                message, expected,
                "case {case:?}: expected message {expected:?}, got {message:?}"
            );
        }
    }

    assert!(
        held(&emulator, "every refused create").await.is_empty(),
        "expected a refused create to write no app block, the account holds {:?}",
        held(&emulator, "every refused create").await
    );
}
