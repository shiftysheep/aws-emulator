// SPDX-License-Identifier: CC0-1.0

//! WHICH devices a command execution may be started on: ANY device the `targetArn` names.
//!
//! RULE: the only resource `StartCommandExecution` resolves is its `commandArn`. `targetArn`
//! is documented as "the Amazon Resource Number (ARN) of the device where the command
//! execution is occurring" and the model states no registry-membership precondition on it,
//! so a start whose thing name the account's registry does not hold is ACCEPTED like any
//! other: it mints an `executionId` of its own, enqueues the execution on that device's
//! queue, hands the command to whatever is listening on that device's reserved topics, and
//! creates no thing. The ARN's FORM is still judged — a target that names no addressable
//! thing is refused — but its MEMBERSHIP of the registry is not.
//!
//! Every request goes over the wire (restJson1 through the multi-service router), so what
//! is asserted is the HTTP behaviour a client sees, and every start is followed by a read
//! of the target's own queue: what the start enqueued is what that device is handed. The
//! execution such a start minted is then a record like any other, so the CLOCK settles it the
//! same way: the timer `executionTimeoutSeconds` armed takes it to `TIMED_OUT` whether or not
//! the registry holds its device. How the IoT control plane reads that record back — the
//! `targetArn` echoed verbatim, and `ListThings` still reporting no such device — needs both
//! planes and is driven in the router's own
//! `iot_absent_target_command_execution.rs`.

use serde_json::json;
use service_com_amazonaws_iot_awsiotservice::state::mqtt_jobs::notify_next_topic;
use service_com_amazonaws_iotjobsdataplane_iotlaserthingjobmanagerexternalservice::state::now_epoch_seconds;
use service_common::iot_job_executions::STATUS_TIMED_OUT;
use service_common::iot_mqtt_broker::commands::{request_topic, JSON_FORMAT};

use crate::support::{error_code, job_ids, Emulator, COMMAND_ARN};

/// A thing ARN for `thing_name`, the one target form this operation accepts.
fn thing_arn(thing_name: &str) -> String {
    format!("arn:aws:iot:us-east-1:111122223333:thing/{thing_name}")
}

/// RULE: a start whose `targetArn` names a device the registry does not hold is served
/// exactly as the SAME request against a registered device is — so the answer is about the
/// command the request named and about the form of the target, never about the device's
/// membership of the registry.
///
/// The rows span what the rule generalises over: the form of the device name (hyphens,
/// underscores, digits, mixed case, the colon the class admits, the shortest name and one of
/// exactly the modelled maximum length — `ThingName` is modelled len 1..128,
/// `^[a-zA-Z0-9:_-]+$`, the grammar `service_common::iot_job_executions` holds this family
/// to) and the partition, region and account the ARN carries. None of these changes the
/// rule: each is served while unregistered, and served again once registered.
#[tokio::test]
async fn a_start_is_served_whether_or_not_the_registry_holds_the_device() {
    const MAX_LEN: usize = ::service_common::iot_job_executions::MAX_THING_NAME_LEN;

    let longest = "L".repeat(MAX_LEN);
    // (case, the device name the target ARN carries, the whole target ARN)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a hyphenated device name",
            "laser-never-created".to_string(),
            thing_arn("laser-never-created"),
        ),
        (
            "an underscored name with digits",
            "laser_bay_42".to_string(),
            thing_arn("laser_bay_42"),
        ),
        (
            "a mixed-case name",
            "LaserBay".to_string(),
            thing_arn("LaserBay"),
        ),
        (
            "a name carrying the colon the class admits",
            "plant:laser:3".to_string(),
            thing_arn("plant:laser:3"),
        ),
        (
            "the shortest admissible name",
            "x".to_string(),
            thing_arn("x"),
        ),
        (
            "a name of exactly the modelled maximum length",
            longest.clone(),
            thing_arn(&longest),
        ),
        (
            "a device of another partition and region",
            "laser-cn".to_string(),
            "arn:aws-cn:iot:cn-north-1:444455556666:thing/laser-cn".to_string(),
        ),
        (
            "a device of another account",
            "laser-gov".to_string(),
            "arn:aws-us-gov:iot:us-gov-west-1:999988887777:thing/laser-gov".to_string(),
        ),
    ];

    let emulator = Emulator::new();
    let mut minted: Vec<String> = Vec::new();

    for (case, thing_name, target_arn) in &rows {
        let (status, body) = emulator.start_command(target_arn, COMMAND_ARN, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a device the registry does not hold is still a device work is \
             enqueued on, got {status} {body}"
        );
        let execution_id = body["executionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a served start mints an executionId, got {body}")
            })
            .to_string();
        assert!(
            minted.iter().all(|seen| seen != &execution_id),
            "case {case:?}: every start mints an execution of its own, got {execution_id:?} \
             again among {minted:?}"
        );
        minted.push(execution_id.clone());

        // The execution is enqueued on the device the target named, absent registry record
        // and all.
        let (status, queue) = emulator.pending(thing_name).await;
        assert_eq!(
            (status, queue["queuedJobs"][0]["jobId"].as_str()),
            (200, Some(execution_id.as_str())),
            "case {case:?}: the served start must queue its execution for the device, got \
             {status} {queue}"
        );
    }

    // The SAME requests, once each device is registered as `iot:CreateThing` leaves it: the
    // answer does not change, which is the other half of the rule.
    for (case, thing_name, target_arn) in &rows {
        emulator.register_thing(thing_name);
        let (status, body) = emulator.start_command(target_arn, COMMAND_ARN, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a registered device must be served, got {status} {body}"
        );
        let execution_id = body["executionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a served start mints an executionId, got {body}"))
            .to_string();
        assert!(
            minted.iter().all(|seen| seen != &execution_id),
            "case {case:?}: registering the device does not replay an earlier execution, got \
             {execution_id:?} again"
        );
        minted.push(execution_id.clone());
        let (status, queue) = emulator.pending(thing_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the queue read, got {status} {queue}"
        );
        let queued: Vec<String> = queue["queuedJobs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a queued list, got {queue}"))
            .iter()
            .filter_map(|job| job["jobId"].as_str().map(str::to_string))
            .collect();
        assert!(
            queued.contains(&execution_id),
            "case {case:?}: the served start must queue its execution for the device, got \
             {queued:?}"
        );
    }
}

/// RULE, the consequence for the DEVICE-facing side of the start: the device the target
/// names is handed the command on its reserved topics and reports the work through its own
/// reads, whether or not the registry holds it — the registry is not what makes a start
/// deliverable.
///
/// The rows are the two sides of that one rule, driven with the same request document, and
/// the device's whole reserved-topic traffic is read back from the broker.
#[tokio::test]
async fn the_target_is_handed_its_work_whether_or_not_it_is_registered() {
    // (case, the device, whether the registry holds it)
    let rows: [(&str, &str, bool); 2] = [
        ("a device the registry does not hold", "laser-absent", false),
        ("a device the registry holds", "laser-present", true),
    ];

    for (case, thing, registered) in rows {
        let emulator = Emulator::new();
        // The command carries the literal payload its create recorded, so a served start has
        // bytes to hand the device on its request topic.
        emulator.with_static_command_payload(COMMAND_ARN);
        // The device listens on both of its reserved topics: the request topic a start
        // publishes the command on, and the notify-next topic every enqueue is announced on.
        emulator.subscribe_to(
            thing,
            &[
                notify_next_topic(thing),
                format!("$aws/commands/things/{thing}/executions/+/request/{JSON_FORMAT}"),
            ],
        );
        if registered {
            emulator.register_thing(thing);
        }

        let (status, body) = emulator
            .start_command(&thing_arn(thing), COMMAND_ARN, None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the start to be served, got {status} {body}"
        );

        let published: Vec<String> = emulator
            .announcements(thing)
            .into_iter()
            .map(|(topic, _)| topic)
            .collect();
        let execution_id = body["executionId"].as_str().unwrap_or_default();
        let expected: Vec<String> = vec![
            request_topic(thing, execution_id, JSON_FORMAT),
            notify_next_topic(thing),
        ];
        assert_eq!(
            published, expected,
            "case {case:?}: expected the device to be handed {expected:?}, got {published:?}"
        );

        // What the device's own reads report: the execution the start enqueued.
        let (status, queue) = emulator.pending(thing).await;
        let queued = queue["queuedJobs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a queued list, got {queue}"))
            .len();
        assert_eq!(
            (status, queued),
            (200, 1),
            "case {case:?}: expected the started execution to be queued, got {status} {queue}"
        );

        let (status, handed) = emulator.start_next(thing, json!({})).await;
        assert_eq!(
            (status, handed["execution"].is_null()),
            (200, false),
            "case {case:?}: expected the device's poll to hand out the work the start \
             enqueued, got {status} {handed}"
        );
    }
}

/// RULE: the execution a start of a device the registry does not hold minted is a RECORD like
/// any other, so the CLOCK settles it exactly as it settles one of a registered device: the
/// timer `executionTimeoutSeconds` armed moves the execution to `TIMED_OUT` by itself once its
/// deadline has passed ("A timer is started as soon as the command execution is created. If
/// the command execution status is not set to another terminal state before the timer expires,
/// it will automatically update to TIMED_OUT"), stamped at the deadline, and the device's own
/// reads then answer from that terminal status. Nothing about the registry enters it.
///
/// The rows span what the rule generalises over: the form of the device name the target ARN
/// carries (`ThingName` is modelled len 1..128, `^[a-zA-Z0-9:_-]+$`, the grammar
/// `service_common::iot_job_executions` holds this family to) and whether the account's
/// registry holds the device at all — the registered row is the control the absent ones are
/// compared with.
///
/// The deadline is moved into the PAST rather than waited for, so the suite proves the
/// transition without depending on how fast the host runs.
#[tokio::test]
async fn an_absent_target_execution_is_settled_by_the_clock_like_any_other() {
    /// The timer the start arms. Any value of the modelled range admits the start
    /// (`CommandExecutionTimeoutInSeconds`, `range min 1`); which one it is does not matter,
    /// because the deadline it armed is then put in the past.
    const TIMEOUT_SECONDS: i64 = 10;

    let longest = "T".repeat(::service_common::iot_job_executions::MAX_THING_NAME_LEN);
    // (case, the device the target ARN names, whether the registry holds it)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a hyphenated name the registry does not hold",
            "laser-timeout-absent".to_string(),
            false,
        ),
        (
            "an unregistered name carrying the colon the class admits",
            "plant:laser:timeout".to_string(),
            false,
        ),
        (
            "an unregistered name of the modelled maximum length",
            longest.clone(),
            false,
        ),
        (
            "a registered device, the control row",
            "laser-timeout-present".to_string(),
            true,
        ),
    ];

    for (case, thing, registered) in &rows {
        let emulator = Emulator::new();
        if *registered {
            emulator.register_thing(thing);
        }

        let (status, body) = emulator
            .start_command_body(json!({
                "targetArn": thing_arn(thing),
                "commandArn": COMMAND_ARN,
                "executionTimeoutSeconds": TIMEOUT_SECONDS,
            }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the start must be served, got {status} {body}"
        );
        let execution_id = body["executionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a served start mints an executionId, got {body}"))
            .to_string();

        // The start ARMED the timer it was given, whoever the device is.
        let armed = emulator.stored_execution(thing, &execution_id);
        assert!(
            armed.execution_timeout_expires_at.is_some(),
            "case {case:?}: the start must arm the timer it was given, got {armed:?}"
        );

        // That deadline is then put at an instant already past — the state a live service
        // reaches by waiting, without a suite that waits for it.
        let deadline = now_epoch_seconds() - 1;
        emulator.with_stored_execution(thing, &execution_id, |record| {
            record.execution_timeout_expires_at = Some(deadline);
        });

        // A read of the device's own queue materialises what the clock already owed: the
        // execution is in neither pending list, and the SHARED record — the one the IoT
        // control plane reads — holds `TIMED_OUT` stamped at the deadline.
        let (status, listed) = emulator.pending(thing).await;
        assert_eq!(
            (
                status,
                job_ids(&listed["queuedJobs"]),
                job_ids(&listed["inProgressJobs"]),
            ),
            (200, Vec::<String>::new(), Vec::<String>::new()),
            "case {case:?}: a timed-out execution belongs to neither pending list, got \
             {status} {listed}"
        );
        let (stored_status, last_updated) = emulator.stored(thing, &execution_id);
        assert_eq!(
            (stored_status.as_str(), last_updated),
            (STATUS_TIMED_OUT, deadline),
            "case {case:?}: the execution must be TIMED_OUT at its deadline {deadline}, got \
             {stored_status} at {last_updated}"
        );

        // And the device's own read of that execution answers from the terminal status, the
        // same refusal a finished execution of a registered device earns.
        let (status, described) = emulator.describe(thing, &execution_id, "").await;
        assert_eq!(
            (status, error_code(&described)),
            (410, "TerminalStateException"),
            "case {case:?}: a terminal execution must be refused as terminal, got {status} \
             {described}"
        );
    }
}
