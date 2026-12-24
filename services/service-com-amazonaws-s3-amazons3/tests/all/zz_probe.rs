// SPDX-License-Identifier: CC0-1.0

//! The Object Lock flag a CREATE states, probed across the values a client may state it with.
//!
//! `CreateBucket` is the call that MINTS a bucket, and the one boolean header it binds
//! "specifies whether you want S3 Object Lock to be enabled for the new bucket"
//! (`CreateBucketRequest$ObjectLockEnabledForBucket`). The flag ASKS for a feature on the bucket
//! being minted rather than naming something the call must carry out, so a value that does not
//! state the enabled state asks for nothing: the bucket is created with Object Lock not enabled,
//! rather than not created at all (recorded behaviour — such a create is served, with its
//! `Location` and `x-amz-bucket-arn`).
//!
//! The rows differ along the state the value names, the case it names it in, and the values that
//! name neither state — including the header sent with no value at all. A state spelled in
//! another CASE names the state it spells: a boolean field carries the NAME of a state, which S3
//! reads case-insensitively ([`super::request_value_parse_refusals`] pins that reading).
//!
//! The strict side of the same reading — a boolean header naming something the operation must
//! CARRY OUT, which is refused for a value naming neither state — is pinned beside this suite
//! ([`super::request_header_value_readings`]).

use super::bucket_lifecycle::{router, send};
use super::object_and_tagging_roundtrip::text;

#[tokio::test]
async fn the_object_lock_flag_of_a_create_states_a_state_and_refuses_nothing() {
    let router = router();

    // (case, the value the flag carries, whether the bucket must be minted with Object Lock)
    let rows: [(&str, &str, bool); 7] = [
        ("the model's own spelling of the enabled state", "true", true),
        ("that state in upper case", "TRUE", true),
        ("that state in mixed case", "True", true),
        ("the disabled state", "false", false),
        ("the disabled state in upper case", "FALSE", false),
        ("a value that states neither", "yes", false),
        ("a header sent with no value at all", "", false),
    ];

    for (index, (case, value, enabled)) in rows.iter().enumerate() {
        let name = format!("object-lock-flag-{index}");
        let created = send(
            &router,
            "PUT",
            &format!("/{name}"),
            &[("x-amz-bucket-object-lock-enabled", value)],
            "",
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be served, got {} with body {:?}",
            created.status,
            text(&created)
        );
        assert_eq!(
            created.header("location").as_deref(),
            Some(format!("/{name}").as_str()),
            "case {case:?}: the create must report where the bucket is, got {:?}",
            created.header("location")
        );
        assert!(
            created
                .header("x-amz-bucket-arn")
                .is_some_and(|arn| arn.ends_with(&name)),
            "case {case:?}: the create must report the bucket's ARN, got {:?}",
            created.header("x-amz-bucket-arn")
        );

        // What the bucket was MINTED with, read back through the configuration's own reader:
        // the state the value named, and no Object Lock at all for a value naming neither.
        let configured = send(&router, "GET", &format!("/{name}?object-lock"), &[], "").await;
        let reported = configured.element("ObjectLockEnabled");
        assert_eq!(
            reported.as_deref(),
            enabled.then_some("Enabled"),
            "case {case:?}: expected Object Lock {}, got {reported:?} in body {:?}",
            if *enabled { "enabled" } else { "unconfigured" },
            text(&configured)
        );
    }
}
