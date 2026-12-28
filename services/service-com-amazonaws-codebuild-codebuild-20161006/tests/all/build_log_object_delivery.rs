// SPDX-License-Identifier: CC0-1.0

//! WHERE a build's log file really lands when its S3 delivery is enabled — read back from the
//! object store that holds it.
//!
//! RULE under test: a build delivers its log to every destination the log configuration it RUNS
//! WITH enables, so a build whose `s3Logs` status is `ENABLED` leaves exactly ONE
//! gzip-compressed object, holding that build's own records, at the location the configuration
//! names — under the path prefix it states, named after the build's own half of its id, in
//! either of the two forms the `location` member accepts. The build then ADDRESSES that object:
//! `logs.s3LogsArn` carries the object's own ARN and `logs.s3DeepLink` a URL to it, both absent
//! for a build whose log was delivered to no bucket. The configuration a build runs with is
//! reported on the BUILD — a `logsConfigOverride` reaches the build and never mutates the
//! project, which keeps reporting its own.
//!
//! The write is made as the build's service role, so a role whose documents withhold the object
//! write leaves nothing in the bucket and the build addresses no object.
//!
//! Three services have to agree for that to hold — IAM holds the role's policies, Amazon S3
//! holds the bucket and the object, CloudWatch Logs holds the group a build's output is
//! otherwise delivered to — so this suite drives the same four-service assembly its sibling
//! artifact suite does, and reads what arrived through Amazon S3's own reads rather than out of
//! CodeBuild.
//!
//! The rows differ along what the rule generalises over: the form the configured location takes,
//! how much of a path prefix it names, the bucket-owner access the override carries, and whether
//! the override enables S3 delivery at all.

use std::io::Read;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::artifact_upload_authorization::{create_bucket, emulator, keys_held, s3};
use super::build_log_delivery::{buildspec, codebuild, project_body, role_stating, LOG_ACTIONS};

/// The line every build of this suite echoes, which its delivered log file must hold.
const MARKER: &str = "the-s3-log-marker";

/// The extension the one object a build's log is delivered as carries.
const LOG_SUFFIX: &str = ".gz";

/// How long a wait for a build to settle may take before the suite calls it stalled. Generous
/// on purpose: the wait ends on the CONDITION, and the deadline is only there so a build that
/// never settles fails the test instead of hanging it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long the wait below leaves before it looks again.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// The `CreateProject` members every project here carries: a project that configures BOTH
/// deliveries off, so every delivery a row observes is the one its override asked for.
fn logs_disabled() -> Value {
    json!({"logsConfig": {
        "cloudWatchLogs": {"status": "DISABLED"},
        "s3Logs": {"status": "DISABLED"},
    }})
}

/// Start the build `body` describes and look again until the transition the clock owes it has
/// fallen due, answering the settled record `BatchGetBuilds` reports.
async fn settled_build(router: &MultiServiceRouter, case: &str, body: &Value) -> Value {
    let started = codebuild(router, case, "StartBuild", body).await;
    let id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the start must report a build id, got {started}"))
        .to_string();
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = codebuild(router, case, "BatchGetBuilds", &json!({"ids": [id.clone()]})).await;
        let build = read["builds"][0].clone();
        if build["buildComplete"] == json!(true) {
            return build;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the build {id} must settle, last read {build}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The body of the object `key` of `bucket`, as Amazon S3's own read serves it.
async fn object_body(router: &MultiServiceRouter, case: &str, bucket: &str, key: &str) -> Vec<u8> {
    let object = s3(router)
        .get_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the object {bucket}/{key} must be served, got {error:?}")
        });
    object
        .body
        .collect()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the object body must read, got {error:?}"))
        .into_bytes()
        .to_vec()
}

/// What a gzip-compressed log object holds, inflated.
fn inflated(case: &str, body: &[u8]) -> String {
    assert_eq!(
        body.get(..2),
        Some([0x1f, 0x8b].as_slice()),
        "case {case:?}: expected a gzip-compressed log object, got {:?}",
        body.get(..2)
    );
    let mut text = String::new();
    flate2::read::GzDecoder::new(body)
        .read_to_string(&mut text)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the log object must inflate, got {error:?}")
        });
    text
}

/// RULE: a build whose S3 log delivery is enabled leaves exactly one gzipped log object at the
/// configured location, reports the configuration it ran with and addresses that object, while
/// the project keeps its own configuration.
#[tokio::test]
async fn an_s3_log_delivery_leaves_one_gzipped_object_the_build_addresses() {
    let router = emulator();
    // A role allowed the log actions a build needs and the object write its log delivery
    // performs.
    let mut actions: Vec<&str> = LOG_ACTIONS.to_vec();
    actions.push("s3:PutObject");
    let role = role_stating(
        &router,
        "codebuild-s3-logs-role",
        json!([{"Effect": "Allow", "Action": actions, "Resource": "*"}]),
    )
    .await;

    /// One row: the case, the path prefix the location names (empty for the bucket's own
    /// root), whether the location is stated as an ARN, the bucket-owner access the override
    /// carries, and whether S3 delivery is enabled at all.
    type Row = (&'static str, &'static str, bool, Option<&'static str>, bool);

    // `bucketOwnerAccess` spans the model's own value set
    // (`smithy_query(query="shape",shape="BucketOwnerAccess")`: NONE, READ_ONLY, FULL) plus an
    // override that states none.
    let rows: Vec<Row> = vec![
        (
            "a bucket and a path prefix, with full owner access",
            "build-logs",
            false,
            Some("FULL"),
            true,
        ),
        (
            "the same location stated as an ARN, with read-only owner access",
            "arn-logs",
            true,
            Some("READ_ONLY"),
            true,
        ),
        (
            "a nested path prefix, with no owner access",
            "deep/logs",
            false,
            Some("NONE"),
            true,
        ),
        (
            "a location naming the bucket alone, stating no owner access",
            "",
            false,
            None,
            true,
        ),
        (
            "an override that leaves S3 delivery disabled",
            "build-logs",
            false,
            Some("FULL"),
            false,
        ),
    ];

    for (index, (case, prefix, as_arn, owner_access, enabled)) in rows.iter().enumerate() {
        let bucket = format!("s3-log-bucket-{index}");
        create_bucket(case, &router, &bucket).await;
        let project = format!("s3-log-proj-{index}");
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(
                &project,
                &role,
                &buildspec(&[&format!("echo {MARKER}")]),
                logs_disabled(),
            ),
        )
        .await;

        let located = if prefix.is_empty() {
            bucket.clone()
        } else {
            format!("{bucket}/{prefix}")
        };
        let location = if *as_arn {
            format!("arn:aws:s3:::{located}")
        } else {
            located
        };
        let mut s3_logs = json!({
            "status": if *enabled { "ENABLED" } else { "DISABLED" },
            "location": location,
        });
        if let (Value::Object(members), Some(access)) = (&mut s3_logs, owner_access) {
            members.insert("bucketOwnerAccess".to_string(), json!(access));
        }
        let build = settled_build(
            &router,
            case,
            &json!({
                "projectName": project,
                "logsConfigOverride": {
                    "cloudWatchLogs": {"status": "DISABLED"},
                    "s3Logs": s3_logs,
                },
            }),
        )
        .await;
        assert_eq!(
            build["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: expected the build to settle SUCCEEDED, got {build}"
        );

        // The configuration the build RAN WITH is the override, reported on the build.
        let reported = build["logs"]["s3Logs"].clone();
        assert_eq!(
            reported["status"],
            json!(if *enabled { "ENABLED" } else { "DISABLED" }),
            "case {case:?}: expected the build to report the delivery it ran with, got {reported}"
        );
        assert_eq!(
            reported["bucketOwnerAccess"].as_str(),
            *owner_access,
            "case {case:?}: expected the overridden bucket-owner access {owner_access:?}, \
             got {reported}"
        );
        // An override never mutates the project, which keeps reporting its own.
        let read = codebuild(
            &router,
            case,
            "BatchGetProjects",
            &json!({"names": [project.clone()]}),
        )
        .await;
        assert_eq!(
            read["projects"][0]["logsConfig"]["s3Logs"]["status"],
            json!("DISABLED"),
            "case {case:?}: expected the project to keep its own delivery, got {read}"
        );

        let held = keys_held(case, &router, &bucket).await;
        if !*enabled {
            assert!(
                held.is_empty(),
                "case {case:?}: expected no log object for a disabled delivery, got {held:?}"
            );
            assert_eq!(
                (
                    build["logs"]["s3LogsArn"].clone(),
                    build["logs"]["s3DeepLink"].clone()
                ),
                (json!(null), json!(null)),
                "case {case:?}: expected no object addressed, got {}",
                build["logs"]
            );
            continue;
        }
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: expected exactly one log object under {prefix:?}, got {held:?}"
        );
        let key = held[0].clone();
        // The object sits under the configured prefix and is named after the build's own half
        // of its id, compressed.
        let uuid = build["id"]
            .as_str()
            .and_then(|id| id.split_once(':'))
            .map(|(_, uuid)| uuid.to_string())
            .unwrap_or_else(|| panic!("case {case:?}: the build must report its id, got {build}"));
        let expected_key = if prefix.is_empty() {
            format!("{uuid}{LOG_SUFFIX}")
        } else {
            format!("{prefix}/{uuid}{LOG_SUFFIX}")
        };
        assert_eq!(
            key, expected_key,
            "case {case:?}: expected the log object at {expected_key:?}, got {key:?}"
        );
        // It holds this build's own records, including the line its command echoed.
        let body = object_body(&router, case, &bucket, &key).await;
        let text = inflated(case, &body);
        assert!(
            text.contains(MARKER),
            "case {case:?}: expected the build's own output in the log object, got {text:?}"
        );
        // And the build ADDRESSES it: the object's ARN, and a URL naming the same object.
        assert_eq!(
            build["logs"]["s3LogsArn"],
            json!(format!("arn:aws:s3:::{bucket}/{key}")),
            "case {case:?}: expected the object's own ARN, got {}",
            build["logs"]
        );
        assert!(
            build["logs"]["s3DeepLink"]
                .as_str()
                .is_some_and(|link| link.contains(&format!("{bucket}/{key}"))),
            "case {case:?}: expected a URL naming the log object, got {}",
            build["logs"]
        );
    }
}

/// RULE: the log object is written AS the build's service role, so a role whose documents
/// withhold that object write leaves nothing in the bucket and the build addresses no object.
#[tokio::test]
async fn a_role_that_may_not_write_the_log_object_leaves_none() {
    let router = emulator();
    let case = "a role allowed every log action and denied the object write";
    let role = role_stating(
        &router,
        "codebuild-s3-logs-denied",
        json!([
            {"Effect": "Allow", "Action": LOG_ACTIONS.to_vec(), "Resource": "*"},
            {"Effect": "Deny", "Action": "s3:PutObject", "Resource": "*"},
        ]),
    )
    .await;
    let bucket = "s3-log-denied-bucket";
    create_bucket(case, &router, bucket).await;
    codebuild(
        &router,
        case,
        "CreateProject",
        &project_body(
            "s3-log-denied-proj",
            &role,
            &buildspec(&[&format!("echo {MARKER}")]),
            logs_disabled(),
        ),
    )
    .await;
    let build = settled_build(
        &router,
        case,
        &json!({
            "projectName": "s3-log-denied-proj",
            "logsConfigOverride": {
                "cloudWatchLogs": {"status": "DISABLED"},
                "s3Logs": {"status": "ENABLED", "location": format!("{bucket}/build-logs")},
            },
        }),
    )
    .await;
    let held = keys_held(case, &router, bucket).await;
    assert!(
        held.is_empty(),
        "case {case:?}: expected no log object to have been written, got {held:?}"
    );
    assert_eq!(
        build["logs"]["s3LogsArn"],
        json!(null),
        "case {case:?}: expected no object addressed, got {}",
        build["logs"]
    );
    // The build still reports WHERE its log would have gone.
    assert_eq!(
        build["logs"]["s3Logs"]["status"],
        json!("ENABLED"),
        "case {case:?}: expected the build to report the delivery it ran with, got {build}"
    );
}
