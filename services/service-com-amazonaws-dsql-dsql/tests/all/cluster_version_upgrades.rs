// SPDX-License-Identifier: CC0-1.0

//! The MAJOR VERSION UPGRADE an `UpdateCluster` asks for: the `versions` a cluster
//! runs on and the action for each of them.
//!
//! RULE: `versions` is "the complete list of major versions for the cluster, with the
//! action for each version. This list replaces the current list. If you omit this
//! parameter, the versions don't change", so every update puts the cluster on exactly
//! the entries its list names and `GetCluster` reports each of them with that action
//! and the status of the action — in progress until the change the clock owes the
//! cluster is complete. A version the list stops naming is an upgrade the call
//! cancels, which `CANCEL` reports while Aurora DSQL removes the version; a version
//! the list retires with `DECOMMISSION` is retired permanently and keeps being
//! reported afterwards. A list outside one of the documented conditions — a cluster
//! without the `version-upgrades` early-access feature, more versions than the list
//! admits, one version named twice, an action that appears only in responses, no
//! single `DEFAULT`, a version added as `DEFAULT`, or a retired version put back on
//! another action — is refused with `ValidationException` (400) naming the member,
//! with the cluster left on the versions it was on.
//!
//! The tables span the class rather than one case: each step of the documented
//! upgrade walk, each documented condition, and the member absent. Everything is
//! driven over the wire through the `Dsql` harness in `tests/all/harness.rs`.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_dsql_dsql::state::{
    FEATURE_VERSION_UPGRADES, STATUS_ACTIVE, STATUS_UPDATING, VERSION_ACTION_ALLOW,
    VERSION_ACTION_CANCEL, VERSION_ACTION_DECOMMISSION, VERSION_ACTION_DEFAULT,
    VERSION_ACTION_DRAIN, VERSION_STATUS_COMPLETE, VERSION_STATUS_IN_PROGRESS,
};

use crate::harness::{Answer, Dsql};

/// How long a case waits for a change the clock owes before giving up. Generous: it
/// bounds a wait for a condition, not the span the emulator settles in.
const DEADLINE: Duration = Duration::from_secs(30);

/// How often a case looks again while waiting for such a change.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(20);

/// The version a cluster of these cases is created on, and the one an upgrade moves
/// it to: two values of `MvrVersion`'s `^MVR\.[0-9]{4}\.[1-9][0-9]?$`
/// (`smithy_query(query="shape", shape="MvrVersion")`).
const FIRST_VERSION: &str = "MVR.2026.1";
/// See [`FIRST_VERSION`].
const NEXT_VERSION: &str = "MVR.2026.2";

/// One step of the upgrade walk: what it is, the `versions` the request names and
/// the version-and-action pairs the cluster holds once the change is complete.
type UpgradeStep<'a> = (&'a str, Value, Vec<(&'a str, &'a str)>);

/// RULE: each step of the documented upgrade walk puts the cluster on exactly the
/// entries the list names, and a read reports each with its action and the status of
/// that action.
#[tokio::test]
async fn every_update_puts_the_cluster_on_the_versions_its_list_names() {
    let dsql = Dsql::new();
    let identifier = a_cluster_that_can_be_upgraded(&dsql).await;

    // The walk the member's own documentation states, each step with the entries the
    // cluster holds once the change is complete: start the upgrade, make the new
    // version the default, drain the previous one, then retire it.
    let steps: [UpgradeStep<'_>; 4] = [
        (
            "starting the upgrade",
            json!([
                {"version": FIRST_VERSION, "action": VERSION_ACTION_DEFAULT},
                {"version": NEXT_VERSION, "action": VERSION_ACTION_ALLOW},
            ]),
            vec![
                (FIRST_VERSION, VERSION_ACTION_DEFAULT),
                (NEXT_VERSION, VERSION_ACTION_ALLOW),
            ],
        ),
        (
            "making the new version the default",
            json!([
                {"version": NEXT_VERSION, "action": VERSION_ACTION_DEFAULT},
                {"version": FIRST_VERSION, "action": VERSION_ACTION_ALLOW},
            ]),
            vec![
                (NEXT_VERSION, VERSION_ACTION_DEFAULT),
                (FIRST_VERSION, VERSION_ACTION_ALLOW),
            ],
        ),
        (
            "draining the previous version",
            json!([
                {"version": NEXT_VERSION, "action": VERSION_ACTION_DEFAULT},
                {"version": FIRST_VERSION, "action": VERSION_ACTION_DRAIN},
            ]),
            vec![
                (NEXT_VERSION, VERSION_ACTION_DEFAULT),
                (FIRST_VERSION, VERSION_ACTION_DRAIN),
            ],
        ),
        (
            "retiring the previous version",
            json!([
                {"version": NEXT_VERSION, "action": VERSION_ACTION_DEFAULT},
                {"version": FIRST_VERSION, "action": VERSION_ACTION_DECOMMISSION},
            ]),
            vec![
                (NEXT_VERSION, VERSION_ACTION_DEFAULT),
                (FIRST_VERSION, VERSION_ACTION_DECOMMISSION),
            ],
        ),
    ];
    for (case, list, expected) in steps {
        let updated = dsql
            .update(&identifier, json!({"versions": list.clone()}))
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case}: UpdateCluster must be served, got {} {:?}",
            updated.status, updated.body
        );
        // "UpdateCluster returns before the change is complete": the cluster is
        // reconfiguring, exactly as it is for every other member of this operation.
        assert_eq!(
            updated.str("status"),
            STATUS_UPDATING,
            "case {case}: the cluster must be reconfiguring, got {:?}",
            updated.get("status")
        );

        let settled = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
        let reported: Vec<(String, String)> = entries(&settled)
            .into_iter()
            .map(|(version, action, _status)| (version, action))
            .collect();
        let expected: Vec<(String, String)> = expected
            .into_iter()
            .map(|(version, action)| (version.to_string(), action.to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case}: expected {expected:?}, got {:?}",
            settled.get("versions")
        );
        // The change is complete, so every action the cluster carries is.
        for (version, action, status) in entries(&settled) {
            assert_eq!(
                status, VERSION_STATUS_COMPLETE,
                "case {case}: the {action} of {version} is complete once the cluster \
                 is up, got {status}"
            );
        }
    }

    // "After the decommission is complete, GetCluster continues to return the most
    // recently decommissioned version, with the DECOMMISSION action and the COMPLETE
    // status" — so a later list that names only the version the cluster runs on does
    // not take the retired one away.
    let afterwards = dsql
        .update(
            &identifier,
            json!({"versions": [{"version": NEXT_VERSION, "action": VERSION_ACTION_DEFAULT}]}),
        )
        .await;
    assert_eq!(
        afterwards.status, 200,
        "the later update must be served, got {} {:?}",
        afterwards.status, afterwards.body
    );
    let settled = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
    assert_eq!(
        entries(&settled),
        vec![
            (
                NEXT_VERSION.to_string(),
                VERSION_ACTION_DEFAULT.to_string(),
                VERSION_STATUS_COMPLETE.to_string()
            ),
            (
                FIRST_VERSION.to_string(),
                VERSION_ACTION_DECOMMISSION.to_string(),
                VERSION_STATUS_COMPLETE.to_string()
            ),
        ],
        "the retired version must still be reported, got {:?}",
        settled.get("versions")
    );

    // An update that names no `versions` asks for no change to them.
    let unchanged = dsql
        .update(&identifier, json!({"deletionProtectionEnabled": false}))
        .await;
    assert_eq!(
        unchanged.status, 200,
        "an update carrying no versions must be served, got {} {:?}",
        unchanged.status, unchanged.body
    );
    let read = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
    assert_eq!(
        entries(&read),
        entries(&settled),
        "case the member absent: the versions must not change, got {:?} after {:?}",
        read.get("versions"),
        settled.get("versions")
    );
}

/// RULE: "to cancel an upgrade, omit the new version from the list" — the version is
/// reported with `CANCEL` while Aurora DSQL removes it, and is gone once the change
/// is complete.
#[tokio::test]
async fn an_upgrade_is_cancelled_by_omitting_the_new_version() {
    let dsql = Dsql::new();
    let identifier = a_cluster_that_can_be_upgraded(&dsql).await;

    let started = dsql
        .update(
            &identifier,
            json!({"versions": [
                {"version": FIRST_VERSION, "action": VERSION_ACTION_DEFAULT},
                {"version": NEXT_VERSION, "action": VERSION_ACTION_ALLOW},
            ]}),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "the upgrade must be started, got {} {:?}",
        started.status, started.body
    );
    waited_for(&dsql, &identifier, STATUS_ACTIVE).await;

    let cancelled = dsql
        .update(
            &identifier,
            json!({"versions": [{"version": FIRST_VERSION, "action": VERSION_ACTION_DEFAULT}]}),
        )
        .await;
    assert_eq!(
        cancelled.status, 200,
        "the cancellation must be served, got {} {:?}",
        cancelled.status, cancelled.body
    );

    // While the change is in flight the removal is reported as the action it is.
    let in_flight = dsql.get(&identifier).await;
    assert_eq!(
        in_flight.str("status"),
        STATUS_UPDATING,
        "the cluster must still be reconfiguring, got {:?}",
        in_flight.get("status")
    );
    assert_eq!(
        entries(&in_flight),
        vec![
            (
                FIRST_VERSION.to_string(),
                VERSION_ACTION_DEFAULT.to_string(),
                VERSION_STATUS_COMPLETE.to_string()
            ),
            (
                NEXT_VERSION.to_string(),
                VERSION_ACTION_CANCEL.to_string(),
                VERSION_STATUS_IN_PROGRESS.to_string()
            ),
        ],
        "the cancelled version must be reported while it is removed, got {:?}",
        in_flight.get("versions")
    );

    let settled = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
    assert_eq!(
        entries(&settled),
        vec![(
            FIRST_VERSION.to_string(),
            VERSION_ACTION_DEFAULT.to_string(),
            VERSION_STATUS_COMPLETE.to_string()
        )],
        "the cancelled version must be gone once the change is complete, got {:?}",
        settled.get("versions")
    );
}

/// RULE: a `versions` outside one of the documented conditions is refused with
/// `ValidationException` (400) naming the member, and the cluster is left on the
/// versions it was on.
#[tokio::test]
async fn the_documented_conditions_are_refused() {
    let dsql = Dsql::new();
    let identifier = a_cluster_that_can_be_upgraded(&dsql).await;
    let before = entries(&dsql.get(&identifier).await);

    let cases: [(&str, Value); 6] = [
        (
            "more versions than the list admits",
            json!([
                {"version": FIRST_VERSION, "action": VERSION_ACTION_DEFAULT},
                {"version": NEXT_VERSION, "action": VERSION_ACTION_ALLOW},
                {"version": "MVR.2026.3", "action": VERSION_ACTION_ALLOW},
            ]),
        ),
        (
            "one version named twice",
            json!([
                {"version": FIRST_VERSION, "action": VERSION_ACTION_DEFAULT},
                {"version": FIRST_VERSION, "action": VERSION_ACTION_ALLOW},
            ]),
        ),
        (
            "no version with the default action",
            json!([{"version": FIRST_VERSION, "action": VERSION_ACTION_DRAIN}]),
        ),
        (
            "two versions with the default action",
            json!([
                {"version": FIRST_VERSION, "action": VERSION_ACTION_DEFAULT},
                {"version": NEXT_VERSION, "action": VERSION_ACTION_DEFAULT},
            ]),
        ),
        (
            "the action that appears only in responses",
            json!([{"version": FIRST_VERSION, "action": VERSION_ACTION_CANCEL}]),
        ),
        (
            "a version the cluster is not on, added as the default",
            json!([{"version": NEXT_VERSION, "action": VERSION_ACTION_DEFAULT}]),
        ),
    ];
    for (case, list) in cases {
        let refused = dsql.update(&identifier, json!({"versions": list})).await;
        assert_eq!(
            refused.status, 400,
            "case {case}: expected the modelled 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ValidationException"),
            "case {case}: expected a ValidationException, got {:?}",
            refused.error
        );
        assert!(
            named_members(&refused).iter().any(|name| name == "versions"),
            "case {case}: the refusal must name versions, got {:?}",
            refused.body
        );
        let read = dsql.get(&identifier).await;
        assert_eq!(
            entries(&read),
            before,
            "case {case}: a refused update must leave the versions alone, got {:?}",
            read.get("versions")
        );
        assert_eq!(
            read.str("status"),
            STATUS_ACTIVE,
            "case {case}: a refused update must not move the cluster, got {:?}",
            read.get("status")
        );
    }
}

/// RULE: "you can specify versions only for a cluster that has the version-upgrades
/// early-access feature", which is fixed when the cluster is created.
#[tokio::test]
async fn a_cluster_without_the_feature_takes_no_version_list() {
    let dsql = Dsql::new();

    // A cluster created on a major version but WITHOUT the feature, and one created
    // with neither: the member is admitted by the feature and not by the version.
    let without_the_feature = dsql
        .create(json!({
            "deletionProtectionEnabled": false,
            "versions": [{"version": FIRST_VERSION}],
        }))
        .await;
    assert_eq!(
        without_the_feature.status, 200,
        "CreateCluster must be served, got {} {:?}",
        without_the_feature.status, without_the_feature.body
    );
    let plain = dsql.create(json!({"deletionProtectionEnabled": false})).await;
    assert_eq!(
        plain.status, 200,
        "CreateCluster must be served, got {} {:?}",
        plain.status, plain.body
    );
    let cases = [
        ("a cluster on a version without the feature", without_the_feature),
        ("a cluster created without either member", plain),
    ];
    for (case, created) in cases {
        let identifier = created.str("identifier");
        waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
        let refused = dsql
            .update(
                &identifier,
                json!({"versions": [{"version": FIRST_VERSION, "action": VERSION_ACTION_DEFAULT}]}),
            )
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case}: expected the modelled 400, got {} {:?}",
            refused.status, refused.body
        );
        assert!(
            named_members(&refused).iter().any(|name| name == "versions"),
            "case {case}: the refusal must name versions, got {:?}",
            refused.body
        );
        assert!(
            refused.message().contains(FEATURE_VERSION_UPGRADES),
            "case {case}: the refusal must name the feature the member needs, got {:?}",
            refused.message()
        );
    }
}

/// RULE: a retry carrying the `clientToken` of a served update is the same request, so
/// it answers from the cluster the first call acted on; the same token asking for a
/// different list is a conflict and changes nothing.
#[tokio::test]
async fn a_retry_asking_for_the_same_list_is_the_same_request() {
    let dsql = Dsql::new();
    let identifier = a_cluster_that_can_be_upgraded(&dsql).await;
    let token = "version-upgrade-token";
    let body = json!({
        "clientToken": token,
        "versions": [
            {"version": FIRST_VERSION, "action": VERSION_ACTION_DEFAULT},
            {"version": NEXT_VERSION, "action": VERSION_ACTION_ALLOW},
        ],
    });

    let served = dsql.update(&identifier, body.clone()).await;
    assert_eq!(
        served.status, 200,
        "UpdateCluster must be served, got {} {:?}",
        served.status, served.body
    );
    let settled = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;

    let replayed = dsql.update(&identifier, body).await;
    assert_eq!(
        replayed.status, 200,
        "the retry must be served, got {} {:?}",
        replayed.status, replayed.body
    );
    assert_eq!(
        replayed.str("status"),
        served.str("status"),
        "the retry must answer the status the first call reported, got {:?} after {:?}",
        replayed.get("status"),
        served.get("status")
    );
    let read = dsql.get(&identifier).await;
    assert_eq!(
        read.str("status"),
        STATUS_ACTIVE,
        "the retry must not reconfigure the cluster again, got {:?}",
        read.get("status")
    );
    assert_eq!(
        entries(&read),
        entries(&settled),
        "the retry must leave the versions the first call set, got {:?} after {:?}",
        read.get("versions"),
        settled.get("versions")
    );

    let conflicting = dsql
        .update(
            &identifier,
            json!({
                "clientToken": token,
                "versions": [
                    {"version": FIRST_VERSION, "action": VERSION_ACTION_DEFAULT},
                    {"version": NEXT_VERSION, "action": VERSION_ACTION_DRAIN},
                ],
            }),
        )
        .await;
    assert_eq!(
        conflicting.status, 409,
        "case a used token with another list: expected the modelled 409, got {} {:?}",
        conflicting.status, conflicting.body
    );
    let after = dsql.get(&identifier).await;
    assert_eq!(
        entries(&after),
        entries(&settled),
        "a refused retry must change nothing, got {:?} after {:?}",
        after.get("versions"),
        settled.get("versions")
    );
}

/// A cluster that takes a version list: created on [`FIRST_VERSION`] with the
/// early-access feature the member needs, settled and ready for a mutation.
///
/// The feature "requires an ephemeral cluster, so you must also specify `ephemeral`"
/// (`smithy_query(query="doc", shape="CreateClusterInput", member="earlyAccess")`),
/// and the lifetime is long enough that no case races the clock that deletes it.
async fn a_cluster_that_can_be_upgraded(dsql: &Dsql) -> String {
    let created = dsql
        .create(json!({
            "deletionProtectionEnabled": false,
            "ephemeral": "PT12H",
            "earlyAccess": [FEATURE_VERSION_UPGRADES],
            "versions": [{"version": FIRST_VERSION}],
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "CreateCluster must be served, got {} {:?}",
        created.status, created.body
    );
    let identifier = created.str("identifier");
    waited_for(dsql, &identifier, STATUS_ACTIVE).await;
    identifier
}

/// The `versions` an answer reports, as the version, the action and the status of
/// each entry in the order the answer carries them.
fn entries(answer: &Answer) -> Vec<(String, String, String)> {
    answer
        .get("versions")
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|entry| {
            let member = |name: &str| {
                entry
                    .get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            (member("version"), member("action"), member("status"))
        })
        .collect()
}

/// The members a refusal's `fieldList` names.
fn named_members(refused: &Answer) -> Vec<String> {
    refused
        .get("fieldList")
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .filter_map(|field| field.get("name").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// Look at `GetCluster` until the cluster reports `status`, or the deadline passes.
///
/// The emulator never sleeps for a change it owes — it stores the instant it falls
/// due — so a case that wants the settled state waits for the CONDITION.
async fn waited_for(dsql: &Dsql, identifier: &str, status: &str) -> Answer {
    let giving_up_at = SystemTime::now() + DEADLINE;
    loop {
        let read = dsql.get(identifier).await;
        if read.status == 200 && read.str("status") == status {
            return read;
        }
        assert!(
            SystemTime::now() < giving_up_at,
            "the cluster {identifier} must reach {status}, got {} {:?}",
            read.status,
            read.body
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}
