// SPDX-License-Identifier: CC0-1.0

//! Where a conformance pack's deployment is asked to STORE the pack's template, end to end
//! over the wire.
//!
//! The rule pinned here: **a conformance pack's deployment creates what the deployment
//! needs, and a deployment naming an Amazon S3 location for the pack's own template
//! (`DeliveryS3Bucket`, "the name of the Amazon S3 bucket where Config stores conformance
//! pack templates") stores it there — so a location it cannot be stored at is a resource the
//! deployment could not create: the pack settles in the modelled `CREATE_FAILED` state
//! carrying the `ConformancePackStatusReason` that names the bucket, with no CloudFormation
//! `StackArn` and none of the template's Config rules created, while a deployment whose
//! location Amazon S3 holds completes and is given its stack.**
//!
//! Config and Amazon S3 are mounted on ONE engine (the harness
//! `config_recorded_resource_compliance` builds), because whether a bucket exists is Amazon
//! S3's own answer, read over the emulator's in-process callback: the rows that deploy into
//! a bucket create it through S3's own `CreateBucket`.
//!
//! The rows differ along what the deployment names as its location (no bucket at all, a
//! bucket S3 holds, one nothing created, one created and then removed, one differing from a
//! held bucket only in case), along the key prefix beside it, and along how many Config
//! rules the template declares.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    conformance_pack_rule_name, CONFORMANCE_PACK_STATE_CREATE_COMPLETE,
    CONFORMANCE_PACK_STATE_CREATE_FAILED, CONFORMANCE_PACK_STATE_CREATE_IN_PROGRESS,
};

use crate::config_recorded_resource_compliance::Emulator;
use crate::conformance_pack_compliance::template;

/// How long a deployment is given to settle before the test gives up on it: far more than
/// the span the service owes, so a loaded host cannot fail this suite.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How often the deployment is looked at again while it is in flight.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// The pack every row below deploys, so each case reads one pack of its own emulator.
const PACK: &str = "delivery-location-pack";

/// Look at the pack's status again until its deployment has settled — whatever it settled
/// at — and answer that status entry.
///
/// A CONDITION, polled: the span a deployment takes belongs to the service, so no case here
/// may depend on how fast the host runs.
async fn settled(case: &str, emulator: &Emulator, name: &str) -> Value {
    let give_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let body = emulator
            .config(
                "DescribeConformancePackStatus",
                &json!({ "ConformancePackNames": [name] }),
            )
            .await;
        let entries = body["ConformancePackStatusDetails"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected ConformancePackStatusDetails, got {body}")
            });
        let [entry] = entries.as_slice() else {
            panic!("case {case:?}: expected exactly one pack named {name:?}, got {body}");
        };
        if entry["ConformancePackState"].as_str() != Some(CONFORMANCE_PACK_STATE_CREATE_IN_PROGRESS)
        {
            return entry.clone();
        }
        assert!(
            Instant::now() < give_up_at,
            "case {case:?}: the deployment of {name:?} never settled, last status {entry}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Every Config rule name this account holds.
async fn rule_names(case: &str, emulator: &Emulator) -> Vec<String> {
    let body = emulator.config("DescribeConfigRules", &json!({})).await;
    body["ConfigRules"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected ConfigRules, got {body}"))
        .iter()
        .filter_map(|rule| rule["ConfigRuleName"].as_str().map(str::to_string))
        .collect()
}

/// One row: what the deployment names as the location of the pack's template, and what the
/// emulator's Amazon S3 holds under that name.
struct Row {
    /// What the row is called in every assertion of it.
    case: &'static str,
    /// The bucket the deployment names, where it names one.
    bucket: Option<&'static str>,
    /// The key prefix beside it, where the deployment carries one.
    prefix: Option<&'static str>,
    /// The bucket, if any, this account creates before the deployment.
    created: Option<&'static str>,
    /// Whether that bucket is removed again before the deployment.
    then_removed: bool,
    /// The Config rules the pack's template declares.
    declared: &'static [&'static str],
    /// Whether the deployment is expected to have been performed.
    deploys: bool,
}

/// The deployments this suite reads back.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no delivery location at all",
            bucket: None,
            prefix: None,
            created: None,
            then_removed: false,
            declared: &["only-rule"],
            deploys: true,
        },
        Row {
            case: "a bucket Amazon S3 holds",
            bucket: Some("pack-template-bucket"),
            prefix: None,
            created: Some("pack-template-bucket"),
            then_removed: false,
            declared: &["only-rule"],
            deploys: true,
        },
        Row {
            case: "a bucket Amazon S3 holds, under a key prefix, with two rules declared",
            bucket: Some("pack-template-bucket"),
            prefix: Some("templates/packs"),
            created: Some("pack-template-bucket"),
            then_removed: false,
            declared: &["first-rule", "second-rule"],
            deploys: true,
        },
        Row {
            case: "a bucket nothing created",
            bucket: Some("pack-absent-bucket"),
            prefix: None,
            created: None,
            then_removed: false,
            declared: &["only-rule"],
            deploys: false,
        },
        Row {
            case: "a bucket nothing created, under a key prefix, with two rules declared",
            bucket: Some("pack-absent-bucket"),
            prefix: Some("templates/packs"),
            created: None,
            then_removed: false,
            declared: &["first-rule", "second-rule"],
            deploys: false,
        },
        Row {
            case: "a bucket that was created and then removed",
            bucket: Some("pack-removed-bucket"),
            prefix: None,
            created: Some("pack-removed-bucket"),
            then_removed: true,
            declared: &["only-rule"],
            deploys: false,
        },
        Row {
            case: "a held bucket's name in capitals",
            bucket: Some("PACK-TEMPLATE-BUCKET"),
            prefix: None,
            created: Some("pack-template-bucket"),
            then_removed: false,
            declared: &["only-rule"],
            deploys: false,
        },
        Row {
            // The member admits the empty string (`DeliveryS3Bucket`, @length 0..63), which
            // names no bucket at all, so there is no location to store the template at.
            case: "an empty bucket name",
            bucket: Some(""),
            prefix: None,
            created: None,
            then_removed: false,
            declared: &["only-rule"],
            deploys: true,
        },
    ]
}

#[tokio::test]
async fn a_pack_deploys_exactly_when_its_template_can_be_stored_where_it_asked() {
    for row in rows() {
        let Row {
            case,
            bucket,
            prefix,
            created,
            then_removed,
            declared,
            deploys,
        } = row;
        let emulator = Emulator::new();
        if let Some(created) = created {
            emulator.create_bucket(created, &[]).await;
            if then_removed {
                emulator.delete_bucket(created).await;
            }
        }

        let mut request = json!({
            "ConformancePackName": PACK,
            "TemplateBody": template(declared),
        });
        if let Some(bucket) = bucket {
            request["DeliveryS3Bucket"] = json!(bucket);
        }
        if let Some(prefix) = prefix {
            request["DeliveryS3KeyPrefix"] = json!(prefix);
        }
        emulator.config("PutConformancePack", &request).await;

        let detail = settled(case, &emulator, PACK).await;
        let pack_id = detail["ConformancePackId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the pack id, got {detail}"))
            .to_string();
        let mut names = rule_names(case, &emulator).await;
        names.sort();

        if deploys {
            assert_eq!(
                detail["ConformancePackState"].as_str(),
                Some(CONFORMANCE_PACK_STATE_CREATE_COMPLETE),
                "case {case:?}: a deployment Config could perform completes, got {detail}"
            );
            assert!(
                detail["ConformancePackStatusReason"].is_null(),
                "case {case:?}: a deployment that succeeded carries no failure reason, got \
                 {detail}"
            );
            assert!(
                detail["StackArn"].as_str().is_some(),
                "case {case:?}: a deployment that was performed created a stack, got {detail}"
            );
            let mut expected: Vec<String> = declared
                .iter()
                .map(|name| conformance_pack_rule_name(name, &pack_id))
                .collect();
            expected.sort();
            assert_eq!(
                names, expected,
                "case {case:?}: expected the declared rules under the names Config gives a \
                 pack's rules, got {names:?}"
            );
            continue;
        }

        // A template the deployment could not store where it was asked to is work the
        // deployment could not do, so it created nothing at all.
        assert_eq!(
            detail["ConformancePackState"].as_str(),
            Some(CONFORMANCE_PACK_STATE_CREATE_FAILED),
            "case {case:?}: a deployment Config could not perform is \
             {CONFORMANCE_PACK_STATE_CREATE_FAILED}, got {detail}"
        );
        let reason = detail["ConformancePackStatusReason"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a failure reason, got {detail}"));
        let named = bucket.unwrap_or_default();
        assert!(
            reason.contains(named),
            "case {case:?}: the reason names the bucket the deployment asked for, expected \
             {named:?} in it, got {reason:?}"
        );
        assert!(
            detail.get("StackArn").is_none(),
            "case {case:?}: a deployment that created no stack reports no StackArn member at \
             all, got {detail}"
        );
        assert!(
            !detail["LastUpdateCompletedTime"].is_null(),
            "case {case:?}: a deployment that settled reports when its workflow finished, got \
             {detail}"
        );
        assert!(
            names.is_empty(),
            "case {case:?}: a deployment that failed creates no Config rule, got {names:?}"
        );

        // And the SAME pack redeployed with a location Amazon S3 holds completes: what
        // failed the deployment is the location it named, not the pack.
        emulator.create_bucket("pack-repair-bucket", &[]).await;
        emulator
            .config(
                "PutConformancePack",
                &json!({
                    "ConformancePackName": PACK,
                    "TemplateBody": template(declared),
                    "DeliveryS3Bucket": "pack-repair-bucket",
                }),
            )
            .await;
        let repaired = settled(case, &emulator, PACK).await;
        assert_eq!(
            repaired["ConformancePackState"].as_str(),
            Some(CONFORMANCE_PACK_STATE_CREATE_COMPLETE),
            "case {case:?}: the redeploy into a bucket S3 holds completes, got {repaired}"
        );
        assert!(
            repaired["StackArn"].as_str().is_some(),
            "case {case:?}: the deployment that was performed created the stack, got {repaired}"
        );
        let mut after = rule_names(case, &emulator).await;
        after.sort();
        let mut expected: Vec<String> = declared
            .iter()
            .map(|name| conformance_pack_rule_name(name, &pack_id))
            .collect();
        expected.sort();
        assert_eq!(
            after, expected,
            "case {case:?}: the redeploy created the rules its template declares, got {after:?}"
        );
    }
}
