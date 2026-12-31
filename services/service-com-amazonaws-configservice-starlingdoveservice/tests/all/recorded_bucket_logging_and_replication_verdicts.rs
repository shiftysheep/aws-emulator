// SPDX-License-Identifier: CC0-1.0

//! What Config reports for the AWS MANAGED rules whose check reads an S3 bucket's server
//! access LOGGING and its REPLICATION configuration.
//!
//! RULE: while a configuration recorder is recording, Config evaluates every `ACTIVE` rule
//! that is an instance of an AWS managed rule this emulator implements against the CURRENT
//! configuration item the recorder holds for each resource in that rule's scope, and the
//! compliance reads then report `COMPLIANT` for every resource that satisfies the managed
//! rule's documented check and `NON_COMPLIANT` for every resource that does not — so a
//! configuration change that changes the outcome moves the reported verdict, in either
//! direction.
//!
//! The two managed rules here are the ones whose check reads a feature of the bucket that
//! the recorder had not been observing at all:
//!
//! * `S3_BUCKET_LOGGING_ENABLED` — "Checks whether logging is enabled for your S3 buckets.
//!   The rule is NON_COMPLIANT if logging is not enabled";
//! * `S3_BUCKET_REPLICATION_ENABLED` — "Checks if your Amazon S3 buckets have replication
//!   rules enabled. The rule is NON_COMPLIANT if an S3 bucket does not have replication
//!   rules enabled".
//!
//! The rows differ along what each rule generalises over: whether the feature is configured
//! at all, whether a configured replication rule is the `Enabled` one S3 applies or a
//! `Disabled` one it does not, which bucket of several the feature is configured on — the
//! buckets a feature is configured TOWARDS (a log destination, a replica) are recorded like
//! any other and are judged on their OWN configuration — and the DIRECTION a later change
//! moves each verdict in.
//!
//! Config and Amazon S3 are mounted on ONE engine (the harness
//! `config_recorded_resource_compliance` builds), so every verdict is computed from S3's own
//! answer about a bucket this suite configured through S3's own API. Config is driven over
//! the wire, the way a client drives it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::config_recorded_resource_compliance::{
    Emulator, BUCKET_RESOURCE_TYPE, COMPLIANT, ENABLED, NON_COMPLIANT,
};

/// The managed rules under test, by the `Source$SourceIdentifier` Config knows each by.
const LOGGING_RULE: &str = "S3_BUCKET_LOGGING_ENABLED";
/// See [`LOGGING_RULE`].
const REPLICATION_RULE: &str = "S3_BUCKET_REPLICATION_ENABLED";

/// The `ReplicationRuleStatus` of a rule Amazon S3 applies, and of one it does not
/// (`com.amazonaws.s3#ReplicationRuleStatus`, whose values are `Enabled` and `Disabled`).
/// `Enabled` itself comes from the harness, which spells it for bucket versioning.
const RULE_DISABLED: &str = "Disabled";

/// The buckets each case configures. The names say what each one carries.
const LOGGED_BUCKET: &str = "logged-bucket";
/// See [`LOGGED_BUCKET`].
const UNLOGGED_BUCKET: &str = "unlogged-bucket";
/// See [`LOGGED_BUCKET`].
const LOG_DESTINATION: &str = "log-destination";
/// See [`LOGGED_BUCKET`].
const REPLICATING_BUCKET: &str = "replicating-bucket";
/// See [`LOGGED_BUCKET`].
const PAUSED_REPLICATION_BUCKET: &str = "paused-replication-bucket";
/// See [`LOGGED_BUCKET`].
const REPLICA_DESTINATION: &str = "replica-destination";

/// The IAM role a replication configuration names, which Amazon S3 requires to be a role ARN.
const REPLICATION_ROLE: &str = "arn:aws:iam::000000000000:role/s3-replication";

/// How long a poll waits for the work the clock owes — a recording-and-evaluation pass, due
/// a fraction of a second after the call or the change that made it due, with each recorded
/// type taking its turn. Many passes' worth of slack: the deadline is here only so a
/// condition that never holds reports what the read DID answer instead of hanging, and
/// nothing below asserts on how long anything took.
const CONVERGENCE_BUDGET: Duration = Duration::from_secs(90);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Write the Config rule `name` as an instance of the managed rule `identifier`, over every
/// recorded S3 bucket.
async fn put_bucket_rule(emulator: &Emulator, name: &str, identifier: &str) {
    emulator
        .config(
            "PutConfigRule",
            &json!({
                "ConfigRule": {
                    "ConfigRuleName": name,
                    "Source": { "Owner": "AWS", "SourceIdentifier": identifier },
                    "Scope": { "ComplianceResourceTypes": [BUCKET_RESOURCE_TYPE] },
                }
            }),
        )
        .await;
}

/// Enable server access logging on `bucket`, delivering the logs to `target`.
async fn enable_logging(emulator: &Emulator, bucket: &str, target: &str) {
    emulator
        .s3()
        .put_bucket_logging()
        .bucket(bucket)
        .bucket_logging_status(
            aws_sdk_s3::types::BucketLoggingStatus::builder()
                .logging_enabled(
                    aws_sdk_s3::types::LoggingEnabled::builder()
                        .target_bucket(target)
                        .target_prefix(format!("{bucket}/"))
                        .build()
                        .unwrap_or_else(|error| {
                            panic!("the logging configuration must be sendable, got {error:?}")
                        }),
                )
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("logging {bucket} must succeed, got {error:?}"));
}

/// Turn server access logging off again on `bucket`: "to disable logging, you use an empty
/// BucketLoggingStatus request element" (`PutBucketLogging`).
async fn disable_logging(emulator: &Emulator, bucket: &str) {
    emulator
        .s3()
        .put_bucket_logging()
        .bucket(bucket)
        .bucket_logging_status(aws_sdk_s3::types::BucketLoggingStatus::builder().build())
        .send()
        .await
        .unwrap_or_else(|error| panic!("unlogging {bucket} must succeed, got {error:?}"));
}

/// Give `bucket` one replication rule in `status`, replicating into `destination`.
async fn set_replication(emulator: &Emulator, bucket: &str, destination: &str, status: &str) {
    let rule = aws_sdk_s3::types::ReplicationRule::builder()
        .id(format!("{bucket}-rule"))
        .status(aws_sdk_s3::types::ReplicationRuleStatus::from(status))
        .destination(
            aws_sdk_s3::types::Destination::builder()
                .bucket(format!("arn:aws:s3:::{destination}"))
                .build()
                .unwrap_or_else(|error| {
                    panic!("the replication destination must be sendable, got {error:?}")
                }),
        )
        .build()
        .unwrap_or_else(|error| panic!("the replication rule must be sendable, got {error:?}"));
    emulator
        .s3()
        .put_bucket_replication()
        .bucket(bucket)
        .replication_configuration(
            aws_sdk_s3::types::ReplicationConfiguration::builder()
                .role(REPLICATION_ROLE)
                .rules(rule)
                .build()
                .unwrap_or_else(|error| {
                    panic!("the replication configuration must be sendable, got {error:?}")
                }),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("replicating {bucket} must succeed, got {error:?}"));
}

/// The verdict `rule` holds for each recorded BUCKET right now, keyed by the bucket.
async fn bucket_verdicts(emulator: &Emulator, rule: &str) -> BTreeMap<String, String> {
    emulator
        .recorded_verdicts(rule)
        .await
        .into_iter()
        .filter(|(resource_type, _, _)| resource_type == BUCKET_RESOURCE_TYPE)
        .map(|(_, resource_id, verdict)| (resource_id, verdict))
        .collect()
}

/// Poll the per-rule read until `rule` holds exactly `expected`, or the budget ends; answer
/// whatever the last read saw either way, so the caller asserts on the real answer rather
/// than on having given up.
async fn await_bucket_verdicts(
    emulator: &Emulator,
    rule: &str,
    expected: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    loop {
        let held = bucket_verdicts(emulator, rule).await;
        if &held == expected || Instant::now() >= deadline {
            return held;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The verdict map `(bucket, verdict)` pairs amount to.
fn verdicts(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(bucket, verdict)| ((*bucket).to_string(), (*verdict).to_string()))
        .collect()
}

#[tokio::test]
async fn the_logging_and_replication_rules_grade_each_recorded_bucket_by_its_own_configuration() {
    let emulator = Emulator::new();
    emulator.recording().await;

    // The buckets a feature is configured TOWARDS are created first: Amazon S3 takes a
    // logging configuration only towards a bucket it holds in the same Region, and a
    // replication rule only towards one that keeps object versions.
    emulator.create_bucket(LOG_DESTINATION, &[]).await;
    emulator.create_bucket(REPLICA_DESTINATION, &[]).await;
    emulator.set_versioning(REPLICA_DESTINATION, ENABLED).await;

    emulator.create_bucket(LOGGED_BUCKET, &[]).await;
    emulator.create_bucket(UNLOGGED_BUCKET, &[]).await;
    emulator.create_bucket(REPLICATING_BUCKET, &[]).await;
    emulator.create_bucket(PAUSED_REPLICATION_BUCKET, &[]).await;
    enable_logging(&emulator, LOGGED_BUCKET, LOG_DESTINATION).await;
    // "A bucket whose versioning is not Enabled" takes no replication configuration at all,
    // so the source buckets keep their versions too.
    emulator.set_versioning(REPLICATING_BUCKET, ENABLED).await;
    emulator
        .set_versioning(PAUSED_REPLICATION_BUCKET, ENABLED)
        .await;
    set_replication(&emulator, REPLICATING_BUCKET, REPLICA_DESTINATION, ENABLED).await;
    set_replication(
        &emulator,
        PAUSED_REPLICATION_BUCKET,
        REPLICA_DESTINATION,
        RULE_DISABLED,
    )
    .await;

    put_bucket_rule(&emulator, LOGGING_RULE, LOGGING_RULE).await;
    put_bucket_rule(&emulator, REPLICATION_RULE, REPLICATION_RULE).await;

    // Every bucket the recorder holds is judged by each rule, each on its OWN configuration.
    let logging_verdicts = verdicts(&[
        (LOGGED_BUCKET, COMPLIANT),
        (UNLOGGED_BUCKET, NON_COMPLIANT),
        (LOG_DESTINATION, NON_COMPLIANT),
        (REPLICATING_BUCKET, NON_COMPLIANT),
        (PAUSED_REPLICATION_BUCKET, NON_COMPLIANT),
        (REPLICA_DESTINATION, NON_COMPLIANT),
    ]);
    let replication_verdicts = verdicts(&[
        (LOGGED_BUCKET, NON_COMPLIANT),
        (UNLOGGED_BUCKET, NON_COMPLIANT),
        (LOG_DESTINATION, NON_COMPLIANT),
        (REPLICATING_BUCKET, COMPLIANT),
        (PAUSED_REPLICATION_BUCKET, NON_COMPLIANT),
        (REPLICA_DESTINATION, NON_COMPLIANT),
    ]);
    for (case, rule, expected) in [
        (
            "logging: only the bucket whose logs are delivered somewhere is compliant",
            LOGGING_RULE,
            &logging_verdicts,
        ),
        (
            "replication: only the bucket whose replication rule is enabled is compliant",
            REPLICATION_RULE,
            &replication_verdicts,
        ),
    ] {
        let held = await_bucket_verdicts(&emulator, rule, expected).await;
        assert_eq!(
            &held, expected,
            "case {case:?}: {rule} must place every recorded bucket by its own recorded \
             configuration, got {held:?}"
        );
    }

    // The same rule, after the configuration each verdict is computed from has CHANGED: each
    // verdict moves in the direction the new configuration earns, and the buckets nothing was
    // changed on keep theirs.
    disable_logging(&emulator, LOGGED_BUCKET).await;
    enable_logging(&emulator, UNLOGGED_BUCKET, LOG_DESTINATION).await;
    set_replication(
        &emulator,
        REPLICATING_BUCKET,
        REPLICA_DESTINATION,
        RULE_DISABLED,
    )
    .await;
    set_replication(
        &emulator,
        PAUSED_REPLICATION_BUCKET,
        REPLICA_DESTINATION,
        ENABLED,
    )
    .await;

    let moved_logging = verdicts(&[
        (LOGGED_BUCKET, NON_COMPLIANT),
        (UNLOGGED_BUCKET, COMPLIANT),
        (LOG_DESTINATION, NON_COMPLIANT),
        (REPLICATING_BUCKET, NON_COMPLIANT),
        (PAUSED_REPLICATION_BUCKET, NON_COMPLIANT),
        (REPLICA_DESTINATION, NON_COMPLIANT),
    ]);
    let moved_replication = verdicts(&[
        (LOGGED_BUCKET, NON_COMPLIANT),
        (UNLOGGED_BUCKET, NON_COMPLIANT),
        (LOG_DESTINATION, NON_COMPLIANT),
        (REPLICATING_BUCKET, NON_COMPLIANT),
        (PAUSED_REPLICATION_BUCKET, COMPLIANT),
        (REPLICA_DESTINATION, NON_COMPLIANT),
    ]);
    for (case, rule, expected) in [
        (
            "logging: the verdict follows the configuration in both directions",
            LOGGING_RULE,
            &moved_logging,
        ),
        (
            "replication: the verdict follows the rule's status in both directions",
            REPLICATION_RULE,
            &moved_replication,
        ),
    ] {
        let held = await_bucket_verdicts(&emulator, rule, expected).await;
        assert_eq!(
            &held, expected,
            "case {case:?}: {rule} must follow the configuration each verdict is computed \
             from, got {held:?}"
        );
    }

    // And the rule itself is reported as the roll-up of those verdicts: a rule some recorded
    // resource is noncompliant under is NON_COMPLIANT.
    for (case, rule) in [
        ("logging: the rule's own compliance", LOGGING_RULE),
        ("replication: the rule's own compliance", REPLICATION_RULE),
    ] {
        let reported = emulator
            .config(
                "DescribeComplianceByConfigRule",
                &json!({ "ConfigRuleNames": [rule] }),
            )
            .await;
        let compliance = reported["ComplianceByConfigRules"][0]["Compliance"]["ComplianceType"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            compliance, NON_COMPLIANT,
            "case {case:?}: a rule that places a recorded bucket noncompliant is \
             {NON_COMPLIANT}, got {reported}"
        );
    }
}
