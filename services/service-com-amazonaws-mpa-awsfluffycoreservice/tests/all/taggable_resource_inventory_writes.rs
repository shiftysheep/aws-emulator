// SPDX-License-Identifier: CC0-1.0

//! End-to-end test for the ONE taggable-resource inventory the tagging WRITES and the
//! tagging READ share.
//!
//! The rule under test: an ARN names an existing resource exactly when this store holds a
//! resource of one of its own kinds under it, and that single decision answers the tagging
//! WRITES (`TagResource`, `UntagResource`) exactly as it answers the tagging READ
//! (`ListTagsForResource`) — every kind the read finds the writes find, each writing into
//! and reading out of the same record, and an ARN the store holds nothing under earns the
//! same `ResourceNotFoundException` (404) from all three.
//!
//! `arn_addressed_resource_inventory.rs` pins that decision for the three ARN-addressed
//! READS; this suite pins the WRITES against them, so the write path cannot resolve a
//! resource kind the read path does not, or miss one it does.
//!
//! The rows span what the rule generalises over: the resource KIND the store records (the
//! approval team and the identity source, the two kinds every create of this service
//! records) and what the record already carries (no tags, and tags a write has to merge
//! into). The contrast rows span WHY an ARN names no stored resource: a kind of this
//! service nothing was created under, a minted id form no create reached, a resource id
//! outside that form, another MPA resource kind, another service's namespace, and a
//! stored resource's own ARN with one character appended.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the `PUT /tags/{ResourceArn}`,
//! `POST /tags/{ResourceArn}` and `GET /tags/{ResourceArn}` routes, the URI label, the
//! JSON envelope and the HTTP status are all exercised.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::{encode_label, error_code, text, Harness, REGION};
use crate::identity_source_deletion::create_source;
use crate::resource_policies::create_body;

/// The catalog entry `MPAApprovalTeamPolicy1` the harness records, attached as its
/// default version — a team must attach at least one (`Policies` is
/// `@length(min: 1, max: 10)`).
const ATTACHMENT: &str = "arn:aws:mpa:::aws:policy/IdentityCenter/MPAApprovalTeamPolicy1/$DEFAULT";

/// The key the write rows add and then remove. Outside the namespace reserved for Amazon
/// Web Services ([`state::RESERVED_TAG_KEY_PREFIX`]) and inside `TagKey`'s
/// `length(min: 1, max: 128)`, so no row is refused for the key itself.
const WRITE_KEY: &str = "inventory-write";

/// The value that key is written with, inside `TagValue`'s `length(min: 0, max: 256)`.
const WRITE_VALUE: &str = "written-through-the-one-inventory";

/// `Tags` for a resource carrying `count` of them.
fn tag_map(count: usize) -> Value {
    Value::Object(
        (1..=count)
            .map(|t| (format!("key{t:02}"), json!(format!("value{t:02}"))))
            .collect(),
    )
}

/// The tags a response reports, as a map; panics when the response carries no `Tags`.
fn reported_tags(case: &str, body: &Value) -> BTreeMap<String, String> {
    body.get("Tags")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("case {case:?}: no Tags map in {body:?}"))
        .iter()
        .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
        .collect()
}

/// `PUT /tags/{ResourceArn}` — `TagResource`.
async fn tag_resource(harness: &Harness, arn: &str, key: &str, value: &str) -> (u16, Value) {
    harness
        .call(
            "PUT",
            &format!("/tags/{}", encode_label(arn)),
            Some(json!({ "Tags": { key: value } })),
        )
        .await
}

/// `POST /tags/{ResourceArn}` — `UntagResource`.
async fn untag_resource(harness: &Harness, arn: &str, key: &str) -> (u16, Value) {
    harness
        .call(
            "POST",
            &format!("/tags/{}", encode_label(arn)),
            Some(json!({ "TagKeys": [key] })),
        )
        .await
}

/// `GET /tags/{ResourceArn}` — `ListTagsForResource`.
async fn list_tags(harness: &Harness, arn: &str) -> (u16, Value) {
    harness
        .call("GET", &format!("/tags/{}", encode_label(arn)), None)
        .await
}

/// The tags the STORE holds for `arn` as the READ resolver resolves them, or `None` when
/// it records no resource under that ARN — what every answer below must agree with.
fn stored_tags(harness: &Harness, arn: &str) -> Option<BTreeMap<String, String>> {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let guard = store.lock();
    guard.resource_tags(arn).cloned()
}

/// Create an approval team carrying `tags` tags and answer the ARN this service minted.
async fn create_team(harness: &Harness, name: &str, tags: usize) -> String {
    let mut body = create_body(name, &[ATTACHMENT.to_string()]);
    if tags > 0 {
        body["Tags"] = tag_map(tags);
    }
    let (status, created) = harness.create(&body).await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateApprovalTeam returned {status} with {created:?}"
    );
    let arn = text(&created, "Arn");
    assert!(
        !arn.is_empty(),
        "case {name:?}: CreateApprovalTeam returned no Arn: {created:?}"
    );
    arn
}

/// Well-formed ARNs in the caller's own account this store records no resource under.
fn arns_no_resource_is_stored_under(stored_team: &str) -> Vec<(&'static str, String)> {
    let own = engine::emulator_account_id();
    vec![
        (
            "an approval team nothing was created under",
            format!("arn:aws:mpa:{REGION}:{own}:approval-team/never-created"),
        ),
        (
            // The id form this service mints ids in (`state::identity_source_arn`), for a
            // sequence number no create reached.
            "an identity-source ARN in the minted id form, nothing created under it",
            state::identity_source_arn(REGION, 9_999),
        ),
        (
            "an identity-source ARN whose id is outside the minted form",
            format!("arn:aws:mpa:{REGION}:{own}:identity-source/ssoins-0001"),
        ),
        (
            "an approval session's ARN, a kind no tagging operation addresses",
            format!("arn:aws:mpa:{REGION}:{own}:session/some-team/session-000000000001"),
        ),
        (
            "another service's ARN in the caller's account",
            format!("arn:aws:iam:{REGION}:{own}:role/not-an-mpa-resource"),
        ),
        (
            "a stored team's ARN with one character appended",
            format!("{stored_team}x"),
        ),
    ]
}

/// Every resource KIND this store records is resolved by the tagging WRITES exactly as it
/// is by the tagging READ: each write lands in the record the read reports, and an ARN
/// nothing is stored under earns the same refusal from all three.
#[tokio::test]
async fn the_tagging_writes_resolve_every_recorded_resource_kind_the_tagging_read_resolves() {
    let harness = Harness::new();
    let rows: Vec<(&str, String)> = vec![
        (
            "an approval team carrying no tags",
            create_team(&harness, "inventory-writes-untagged", 0).await,
        ),
        (
            "an approval team already carrying tags",
            create_team(&harness, "inventory-writes-tagged", 2).await,
        ),
        (
            "an identity source carrying no tags",
            create_source(&harness, 1, 0).await,
        ),
        (
            "an identity source already carrying tags",
            create_source(&harness, 2, 3).await,
        ),
    ];

    for (case, arn) in &rows {
        let before = stored_tags(&harness, arn)
            .unwrap_or_else(|| panic!("case {case:?}: the store records nothing under {arn}"));

        // The READ finds the record and reports its own map.
        let (status, listed) = list_tags(&harness, arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListTagsForResource answered {status} with {listed:?}"
        );
        assert_eq!(
            reported_tags(case, &listed),
            before,
            "case {case:?}: expected the record's tags {before:?}, got {listed:?}"
        );

        // The WRITE finds the SAME record: it answers 200 rather than the 404 an ARN
        // naming no resource earns, and the key it wrote is in the map the read resolves.
        let (status, tagged) = tag_resource(&harness, arn, WRITE_KEY, WRITE_VALUE).await;
        assert_eq!(
            status, 200,
            "case {case:?}: TagResource answered {status} with {tagged:?}"
        );
        let mut merged = before.clone();
        merged.insert(WRITE_KEY.to_string(), WRITE_VALUE.to_string());
        assert_eq!(
            stored_tags(&harness, arn),
            Some(merged.clone()),
            "case {case:?}: expected the record to hold {merged:?} after TagResource"
        );
        let (status, listed) = list_tags(&harness, arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListTagsForResource answered {status} with {listed:?}"
        );
        assert_eq!(
            reported_tags(case, &listed),
            merged,
            "case {case:?}: expected the merged tags {merged:?}, got {listed:?}"
        );

        // The other WRITE resolves it too, and removes exactly the key it names.
        let (status, untagged) = untag_resource(&harness, arn, WRITE_KEY).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UntagResource answered {status} with {untagged:?}"
        );
        assert_eq!(
            stored_tags(&harness, arn),
            Some(before.clone()),
            "case {case:?}: expected the record back at {before:?} after UntagResource"
        );
        let (status, listed) = list_tags(&harness, arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListTagsForResource answered {status} with {listed:?}"
        );
        assert_eq!(
            reported_tags(case, &listed),
            before,
            "case {case:?}: expected the record's tags {before:?}, got {listed:?}"
        );
    }

    // The contrast: an ARN the store holds no resource under is refused by the WRITES
    // exactly as by the READ — same status, same code, and the message the tag family
    // words that class with (the `ResourceArn` verbatim).
    let (_, stored_team) = &rows[0];
    for (case, arn) in arns_no_resource_is_stored_under(stored_team) {
        for (operation, (status, body)) in [
            ("ListTagsForResource", list_tags(&harness, &arn).await),
            (
                "TagResource",
                tag_resource(&harness, &arn, WRITE_KEY, WRITE_VALUE).await,
            ),
            ("UntagResource", untag_resource(&harness, &arn, WRITE_KEY).await),
        ] {
            assert_eq!(
                status, 404,
                "case {case:?} ({arn:?}): {operation} answered {status} with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?} ({arn:?}): {operation} answered the wrong error code in {body:?}"
            );
            assert_eq!(
                text(&body, "Message"),
                arn,
                "case {case:?} ({arn:?}): {operation} answered the wrong refusal wording in \
                 {body:?}"
            );
            assert_eq!(
                stored_tags(&harness, &arn),
                None,
                "case {case:?} ({arn:?}): {operation} began recording a resource under it"
            );
        }
    }
}
