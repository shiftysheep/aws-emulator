// SPDX-License-Identifier: CC0-1.0

//! "Is this Connect instance onboarded to Campaigns here?" asked by a WRITER of the
//! instance's configuration and by its READERS, end to end over the wire.
//!
//! Every case drives real HTTP through the router the production entrypoint serves —
//! with AWS KMS mounted beside this service on the one engine, as the assembled
//! emulator mounts it, so the row whose job settles FAILED is decided by the service
//! that owns the key — and each assertion therefore exercises the restJson1 wire
//! protocol, the modelled constraints and the handlers together.
//!
//! The rule under test: an instance is onboarded in a region exactly when that region
//! holds an onboarding record whose job has reached `SUCCEEDED`, and every operation
//! that resolves an onboarded instance — the writer
//! `PutInstanceCommunicationLimits` as much as the readers
//! `GetInstanceCommunicationLimits`, `GetConnectInstanceConfig` and `CreateCampaign`'s
//! gate — answers that one question the same way, so no record is configurable by one
//! and invisible to the other.
//!
//! Each row below puts the record in one of the states the API reaches and drives the
//! writer and the readers over it: all four are served, or all four answer the modelled
//! `ResourceNotFoundException` (HTTP 404), according to what the record's own job
//! status reports. The served row is then read back, so the write really went through
//! the record the readers resolve.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::types::COMMUNICATION_LIMIT_TIME_UNIT_VALUES;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    ONBOARDING_JOB_DURATION, ONBOARDING_STATUS_FAILED, ONBOARDING_STATUS_IN_PROGRESS,
    ONBOARDING_STATUS_SUCCEEDED,
};

use super::common::{call, error_code, onboard_instance, router_with_kms, Harness};

/// The region every case signs its Campaigns requests for.
const REGION: &str = "us-east-1";

/// The other region, for the row whose instance is onboarded somewhere this request's
/// endpoint does not serve.
const OTHER_REGION: &str = "us-west-2";

/// How long a case waits between two polls of a job's status.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long past a job's own due instant a case keeps looking for the settled status
/// before it gives up. Generous: nothing here asserts how fast the job settles.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The text a status read reports for an instance the region holds no record for at
/// all — not a value of the model's `InstanceOnboardingJobStatusCode` catalog, so it
/// can never be read as one.
const NO_RECORD: &str = "<no onboarding record>";

/// The onboarding record a case leaves behind before it drives the resolvers.
#[derive(Clone, Copy, Debug)]
enum Record {
    /// None at all: the account holds the instance, Campaigns was never asked to
    /// onboard it.
    Missing,
    /// A job that has not settled yet — the span the clock owes it is never zero, so a
    /// call straight after the start really does reach this state.
    InProgress,
    /// A job that settled on an `InstanceOnboardingJobFailureCode`.
    Failed,
    /// A job that settled `SUCCEEDED`.
    Succeeded,
    /// A job that settled `SUCCEEDED` in ANOTHER region: an onboarding record is that
    /// region's resource.
    SucceededElsewhere,
}

/// Every state the record can be in when the resolvers ask about it, so one table
/// spans both answers the predicate gives.
fn records() -> Vec<(&'static str, Record)> {
    vec![
        ("no onboarding record at all", Record::Missing),
        ("a job still in progress", Record::InProgress),
        ("a job that settled failed", Record::Failed),
        ("a job that succeeded", Record::Succeeded),
        (
            "a job that succeeded in another region",
            Record::SucceededElsewhere,
        ),
    ]
}

/// `StartInstanceOnboardingJob` for `instance` with `encryption_config` — on an
/// instance registered in the account's Connect registry first, since onboarding
/// resolves the `connectInstanceId` against it.
async fn start_onboarding(
    harness: &Harness,
    region: &str,
    instance: &str,
    encryption_config: &Value,
) -> (u16, Value) {
    harness.register_connect_instance(region, instance);
    call(
        harness,
        region,
        "PUT",
        &format!("/v2/connect-instance/{instance}/onboarding"),
        &json!({"encryptionConfig": encryption_config}),
    )
    .await
}

/// An `encryptionConfig` naming a KMS key ARN the account holds no key for, so the job
/// started on it settles FAILED rather than SUCCEEDED.
fn missing_key_config() -> Value {
    json!({
        "enabled": true,
        "encryptionType": "KMS",
        "keyArn": format!("arn:aws:kms:{REGION}:000000000000:key/11111111-2222-3333-4444-555555555555"),
    })
}

/// The `InstanceOnboardingJobStatusCode` `GetInstanceOnboardingJobStatus` reports for
/// `instance` in `region`, or [`NO_RECORD`] when the region holds none.
async fn job_status(harness: &Harness, region: &str, instance: &str) -> String {
    let (status, body) = call(
        harness,
        region,
        "GET",
        &format!("/v2/connect-instance/{instance}/onboarding"),
        &Value::Null,
    )
    .await;
    if status == 404 {
        return NO_RECORD.to_string();
    }
    assert_eq!(
        status, 200,
        "instance {instance:?}: GetInstanceOnboardingJobStatus expected 200 or 404, got \
         {status} {body}"
    );
    body.pointer("/connectInstanceOnboardingJobStatus/status")
        .and_then(Value::as_str)
        .unwrap_or("<no status>")
        .to_string()
}

/// Look again until `instance`'s job has left `IN_PROGRESS`, and answer the status it
/// settled on. Nothing in the emulator sleeps for the transition — the record carries
/// the instant it is due at — so a case waits on the CONDITION under a deadline
/// generous enough for a loaded host.
async fn settled_status(harness: &Harness, region: &str, instance: &str) -> String {
    let deadline = Instant::now() + ONBOARDING_JOB_DURATION + SETTLE_DEADLINE;
    loop {
        let reported = job_status(harness, region, instance).await;
        if reported != ONBOARDING_STATUS_IN_PROGRESS {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "instance {instance:?}: the job never left {ONBOARDING_STATUS_IN_PROGRESS}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Put `instance` in `record`'s state, in the region each state belongs to.
async fn set_up(harness: &Harness, instance: &str, record: Record, case: &str) {
    match record {
        Record::Missing => harness.register_connect_instance(REGION, instance),
        Record::InProgress => {
            let (status, body) =
                start_onboarding(harness, REGION, instance, &json!({"enabled": false})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected onboarding to start, got {status} {body}"
            );
        }
        Record::Failed => {
            let (status, body) =
                start_onboarding(harness, REGION, instance, &missing_key_config()).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected onboarding to start, got {status} {body}"
            );
            let settled = settled_status(harness, REGION, instance).await;
            assert_eq!(
                settled, ONBOARDING_STATUS_FAILED,
                "case {case:?}: expected a job on a key the account does not hold to settle \
                 {ONBOARDING_STATUS_FAILED}, got {settled:?}"
            );
        }
        Record::Succeeded => onboard_instance(harness, REGION, instance).await,
        Record::SucceededElsewhere => onboard_instance(harness, OTHER_REGION, instance).await,
    }
}

/// What one operation answered: its status and parsed body.
struct Answer {
    operation: &'static str,
    status: u16,
    body: Value,
}

/// The instance-wide limits a served row writes — one `CommunicationLimit` inside both
/// published bounds of `frequency`'s `@range` 1..30, on the only `unit` the model's
/// catalog declares (source: `COMMUNICATION_LIMIT_TIME_UNIT_VALUES`).
fn limits_config() -> Value {
    json!({"allChannelSubtypes": {"communicationLimitsList": [{
        "maxCountPerRecipient": 5,
        "frequency": 7,
        "unit": COMMUNICATION_LIMIT_TIME_UNIT_VALUES[0],
    }]}})
}

/// Drive the writer of the instance's configuration and its readers over `instance` in
/// [`REGION`], in that order, and answer what each one said.
async fn drive(harness: &Harness, instance: &str) -> Vec<Answer> {
    let mut answers = Vec::new();

    let (status, body) = call(
        harness,
        REGION,
        "PUT",
        &format!("/v2/connect-instance/{instance}/communication-limits"),
        &json!({"communicationLimitsConfig": limits_config()}),
    )
    .await;
    answers.push(Answer {
        operation: "PutInstanceCommunicationLimits",
        status,
        body,
    });

    let (status, body) = call(
        harness,
        REGION,
        "GET",
        &format!("/v2/connect-instance/{instance}/communication-limits"),
        &Value::Null,
    )
    .await;
    answers.push(Answer {
        operation: "GetInstanceCommunicationLimits",
        status,
        body,
    });

    let (status, body) = call(
        harness,
        REGION,
        "GET",
        &format!("/v2/connect-instance/{instance}/config"),
        &Value::Null,
    )
    .await;
    answers.push(Answer {
        operation: "GetConnectInstanceConfig",
        status,
        body,
    });

    let (status, body) = call(
        harness,
        REGION,
        "PUT",
        "/v2/campaigns",
        &json!({
            "name": format!("onboarded-predicate-{instance}"),
            "connectInstanceId": instance,
            // `outboundMode` and `defaultOutboundConfig` are both required by the model.
            "channelSubtypeConfig": {"telephony": {
                "outboundMode": {"agentless": {}},
                "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"}
            }},
        }),
    )
    .await;
    answers.push(Answer {
        operation: "CreateCampaign",
        status,
        body,
    });

    answers
}

/// The writer of an onboarded instance's configuration and every reader of it resolve
/// the instance by the SAME predicate: each state of the record is either served by all
/// four operations or refused by all four, as the record's own job status decides.
#[tokio::test]
async fn the_writer_and_the_readers_resolve_an_onboarded_instance_alike() {
    // What the drive actually OBSERVED, so neither answer of the predicate can be
    // missing from the run: a record every operation served, and one every operation
    // refused.
    let mut served: Vec<String> = Vec::new();
    let mut refused: Vec<String> = Vec::new();

    for (case, record) in records() {
        // One router per row, so one row's record cannot decide the next, and KMS beside
        // it for the row whose job is put on a key.
        let harness = router_with_kms();
        let instance = format!("predicate-{}", case.replace(' ', "-"));
        set_up(&harness, &instance, record, case).await;

        // The status the record reports in the request's region, read before and after
        // the drive: a job that settled while the drive was in flight was asked about in
        // two different states, and such a row decides nothing either way.
        let before = job_status(&harness, REGION, &instance).await;
        let answers = drive(&harness, &instance).await;
        let after = job_status(&harness, REGION, &instance).await;
        if before != after {
            continue;
        }

        let onboarded = before == ONBOARDING_STATUS_SUCCEEDED;
        for answer in &answers {
            if onboarded {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: {} expected HTTP 200 for a record reporting {before:?}, got \
                     {} {}",
                    answer.operation, answer.status, answer.body
                );
            } else {
                assert_eq!(
                    answer.status, 404,
                    "case {case:?}: {} expected HTTP 404 for a record reporting {before:?}, got \
                     {} {}",
                    answer.operation, answer.status, answer.body
                );
                assert!(
                    error_code(&answer.body).ends_with("ResourceNotFoundException"),
                    "case {case:?}: {} expected ResourceNotFoundException, got {}",
                    answer.operation,
                    error_code(&answer.body)
                );
            }
        }

        if onboarded {
            // The write went through the record the readers resolve: the reader projects
            // exactly what the writer was given.
            let projected = answers
                .iter()
                .find(|answer| answer.operation == "GetInstanceCommunicationLimits")
                .map(|answer| {
                    answer
                        .body
                        .get("communicationLimitsConfig")
                        .cloned()
                        .unwrap_or(Value::Null)
                })
                .unwrap_or(Value::Null);
            let expected = limits_config();
            assert_eq!(
                projected, expected,
                "case {case:?}: expected the read to project the config the write was given \
                 ({expected}), got {projected}"
            );
            served.push(case.to_string());
        } else {
            // And a refused write left nothing behind: the instance is still unknown to
            // the reader.
            let (status, body) = call(
                &harness,
                REGION,
                "GET",
                &format!("/v2/connect-instance/{instance}/communication-limits"),
                &Value::Null,
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case:?}: a refused write stores nothing, so the read is still a 404, got \
                 {status} {body}"
            );
            refused.push(case.to_string());
        }
    }

    // Both answers of the predicate were really reached: a table that had drifted to one
    // of them would otherwise satisfy every assertion above by never reaching the other.
    assert!(
        !served.is_empty(),
        "case \"the drive\": expected an onboarded record every operation serves, got none"
    );
    assert!(
        refused.len() >= 3,
        "case \"the drive\": expected every record that is not onboarded to be refused by all \
         four operations, got {refused:?}"
    );
}
