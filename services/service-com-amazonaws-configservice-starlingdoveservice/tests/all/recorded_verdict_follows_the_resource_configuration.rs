// SPDX-License-Identifier: CC0-1.0

//! What a client reading Config's COMPLIANCE surfaces sees while the resource a rule is about
//! changes under it.
//!
//! RULE: while a configuration recorder is recording, Config records a configuration item for
//! each resource of the types it records and re-evaluates every active rule against the item
//! it holds NOW, so each compliance read reports, for every resource a rule's scope covers and
//! for no other resource, the verdict that rule reaches on that resource's CURRENT recorded
//! configuration — a configuration change that changes the outcome moves the reported verdict,
//! in either direction, and a rule whose scope names one resource id places no other resource
//! at all.
//!
//! Why it matters: the way a client learns a managed rule's answer is to create the resource,
//! read its configuration item back, and then poll a compliance read until the verdict appears
//! — and poll again, after fixing the resource, until the verdict follows. Each of those three
//! surfaces has to answer from state the recorder really wrote, or the client waits for ever
//! on a verdict that never arrives.
//!
//! The rows differ along what the rule generalises over: the recorded configuration the
//! verdict is computed from (versioning never set, enabled, suspended again), the DIRECTION
//! the change moves the verdict in (noncompliant to compliant, and back), and whether the
//! resource is the one the rule's scope names — one bucket is in scope and one is not, and the
//! rule places only the first however often it is re-evaluated.
//!
//! Config and Amazon S3 are mounted on ONE engine (the harness
//! `config_recorded_resource_compliance` builds), so the bucket the recorder observes and the
//! configuration each verdict is computed from are S3's own answer about a bucket this suite
//! created through S3's own API. Config is driven over the wire, the way a client drives it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::config_recorded_resource_compliance::{
    Emulator, BUCKET_RESOURCE_TYPE, COMPLIANT, ENABLED, NON_COMPLIANT, VERSIONING_RULE,
};

/// The `BucketVersioningStatus` that turns versioning OFF again
/// (`com.amazonaws.s3#BucketVersioningStatus`: `Enabled`, `Suspended`). `Enabled` comes from
/// the harness.
const SUSPENDED: &str = "Suspended";

/// The rule every case writes: the managed versioning check, scoped to one bucket.
const SCOPED_RULE: &str = "versioning-of-one-bucket";

/// The bucket the rule's scope names, and the one it does not.
const IN_SCOPE_BUCKET: &str = "in-scope-bucket";
/// See [`IN_SCOPE_BUCKET`].
const OUT_OF_SCOPE_BUCKET: &str = "out-of-scope-bucket";

/// How long a poll waits for the work the clock owes — a recording-and-evaluation pass, due a
/// fraction of a second after the call or the change that made it due, with each recorded type
/// taking its turn. Many passes' worth of slack: the deadline is here only so a condition that
/// never holds reports what the read DID answer instead of hanging, and nothing below asserts
/// on how long anything took.
const CONVERGENCE_BUDGET: Duration = Duration::from_secs(90);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How long a read is repeated over while asserting that a verdict does NOT appear: several
/// passes' worth of time, so the resource the rule's scope leaves out has been observed and
/// re-observed meanwhile.
const QUIET_BUDGET: Duration = Duration::from_secs(3);

/// `value` as the string a reported member carries, or the empty string for a member the
/// answer did not carry — which is what the assertions below then report as the actual value.
fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// The results `rule` holds now, as `(resourceType, resourceId, complianceType)` triples in a
/// stable order — `GetComplianceDetailsByConfigRule`'s answer, which is the per-rule read.
async fn rule_results(emulator: &Emulator, rule: &str) -> Vec<(String, String, String)> {
    let mut results = emulator.recorded_verdicts(rule).await;
    results.sort();
    results
}

/// The verdicts `DescribeComplianceByResource` rolls the account's recorded buckets up to, as
/// `(resourceType, resourceId, complianceType)` triples in a stable order — the per-RESOURCE
/// read, narrowed to the one type this suite records.
async fn compliance_by_resource(emulator: &Emulator) -> Vec<(String, String, String)> {
    let body = emulator
        .config(
            "DescribeComplianceByResource",
            &json!({ "ResourceType": BUCKET_RESOURCE_TYPE }),
        )
        .await;
    let mut reported: Vec<(String, String, String)> = body["ComplianceByResources"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                text(&entry["ResourceType"]),
                text(&entry["ResourceId"]),
                text(&entry["Compliance"]["ComplianceType"]),
            )
        })
        .collect();
    reported.sort();
    reported
}

/// Poll the per-rule read until `rule` reports `want` for `resource`, or the budget ends;
/// answer whatever the last read saw either way, so the caller asserts on the real answer
/// rather than on having given up.
async fn await_verdict(
    emulator: &Emulator,
    rule: &str,
    resource: &str,
    want: &str,
) -> Vec<(String, String, String)> {
    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    loop {
        let results = rule_results(emulator, rule).await;
        let settled = results
            .iter()
            .any(|(_, id, verdict)| id == resource && verdict == want);
        if settled || Instant::now() >= deadline {
            return results;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Poll `GetResourceConfigHistory` until it reports a configuration item for `bucket`, or the
/// budget ends; answer the status and body of the last read either way. The read REFUSES a
/// resource the inventory holds no item for, so the status is part of what a caller asserts on.
async fn await_configuration_item(emulator: &Emulator, bucket: &str) -> (u16, Value) {
    let request = json!({
        "resourceType": BUCKET_RESOURCE_TYPE,
        "resourceId": bucket,
    });
    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    loop {
        let (status, body) = emulator
            .call(
                "config",
                "StarlingDoveService",
                "1.1",
                "GetResourceConfigHistory",
                &request,
            )
            .await;
        let recorded = status == 200
            && body["configurationItems"]
                .as_array()
                .is_some_and(|items| !items.is_empty());
        if recorded || Instant::now() >= deadline {
            return (status, body);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the configuration change made to the in-scope bucket before the read (`None` for
/// the first row, which reads the bucket as created), and the verdict both compliance reads
/// must then report for it.
struct Case {
    case: &'static str,
    versioning: Option<&'static str>,
    expected: &'static str,
}

#[tokio::test]
async fn a_scoped_rules_verdict_follows_the_configuration_of_the_resource_it_names() {
    let emulator = Emulator::new();
    emulator.recording().await;
    emulator.create_bucket(IN_SCOPE_BUCKET, &[]).await;
    emulator.create_bucket(OUT_OF_SCOPE_BUCKET, &[]).await;

    // The rule names ONE resource id: "If you specify a resource ID, you must specify one
    // resource type for `ComplianceResourceTypes`" (`Scope$ComplianceResourceId`).
    emulator
        .config(
            "PutConfigRule",
            &json!({
                "ConfigRule": {
                    "ConfigRuleName": SCOPED_RULE,
                    "Source": { "Owner": "AWS", "SourceIdentifier": VERSIONING_RULE },
                    "Scope": {
                        "ComplianceResourceTypes": [BUCKET_RESOURCE_TYPE],
                        "ComplianceResourceId": IN_SCOPE_BUCKET,
                    },
                }
            }),
        )
        .await;

    // What a client waits for first: the configuration item the recorder writes for the
    // resource it observes.
    let (status, history) = await_configuration_item(&emulator, IN_SCOPE_BUCKET).await;
    assert_eq!(
        status, 200,
        "case \"the recorded bucket's own history\": expected the history read to answer 200 \
         once the recorder has recorded {IN_SCOPE_BUCKET}, got {status} with {history}"
    );
    let recorded: Vec<(String, String)> = history["configurationItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| (text(&item["resourceType"]), text(&item["resourceId"])))
        .collect();
    assert!(
        !recorded.is_empty()
            && recorded.iter().all(|(resource_type, resource_id)| {
                resource_type == BUCKET_RESOURCE_TYPE && resource_id == IN_SCOPE_BUCKET
            }),
        "case \"the recorded bucket's own history\": expected at least one configuration item, \
         each about {BUCKET_RESOURCE_TYPE} {IN_SCOPE_BUCKET}, got {recorded:?}"
    );

    // The rows walk the resource through three recorded configurations, so the verdict is
    // asked to move in BOTH directions off the one it last held.
    let cases: [Case; 3] = [
        Case {
            case: "versioning never set, as the bucket was created",
            versioning: None,
            expected: NON_COMPLIANT,
        },
        Case {
            case: "versioning enabled — the resource is fixed",
            versioning: Some(ENABLED),
            expected: COMPLIANT,
        },
        Case {
            case: "versioning suspended again — the fix is undone",
            versioning: Some(SUSPENDED),
            expected: NON_COMPLIANT,
        },
    ];

    for Case {
        case,
        versioning,
        expected,
    } in cases
    {
        if let Some(status) = versioning {
            emulator.set_versioning(IN_SCOPE_BUCKET, status).await;
        }

        // The per-rule read: exactly the one resource the scope names, at the verdict its
        // current configuration earns.
        let results = await_verdict(&emulator, SCOPED_RULE, IN_SCOPE_BUCKET, expected).await;
        let wanted = vec![(
            BUCKET_RESOURCE_TYPE.to_string(),
            IN_SCOPE_BUCKET.to_string(),
            expected.to_string(),
        )];
        assert_eq!(
            results, wanted,
            "case {case:?}: {SCOPED_RULE} must hold exactly the one result its scope covers, \
             got {results:?}"
        );

        // The per-resource read, rolled up over the rules that evaluated each bucket: the same
        // verdict, and still nothing about the bucket the scope leaves out.
        let reported = compliance_by_resource(&emulator).await;
        assert_eq!(
            reported, wanted,
            "case {case:?}: the compliance read over {BUCKET_RESOURCE_TYPE} must report the \
             scoped bucket alone, got {reported:?}"
        );
    }

    // The bucket outside the scope is recorded — the recorder observes it like any other — and
    // is still placed by no rule, however many passes have re-evaluated it since.
    let (status, other_history) = await_configuration_item(&emulator, OUT_OF_SCOPE_BUCKET).await;
    assert_eq!(
        status, 200,
        "case \"the unscoped bucket is recorded all the same\": expected the history read to \
         answer 200 for {OUT_OF_SCOPE_BUCKET}, got {status} with {other_history}"
    );
    let deadline = Instant::now() + QUIET_BUDGET;
    while Instant::now() < deadline {
        let reported = compliance_by_resource(&emulator).await;
        assert!(
            reported
                .iter()
                .all(|(_, resource_id, _)| resource_id != OUT_OF_SCOPE_BUCKET),
            "case \"the unscoped bucket is placed by nothing\": a rule scoped to \
             {IN_SCOPE_BUCKET} must place no other resource, got {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
