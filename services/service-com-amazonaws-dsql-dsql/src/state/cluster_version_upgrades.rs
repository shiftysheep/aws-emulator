// SPDX-License-Identifier: CC0-1.0

//! The MAJOR VERSION UPGRADE an `UpdateCluster` asks for: the list of versions and
//! the action for each of them, what the cluster holds afterwards and when those
//! actions are complete.
//!
//! # The rule
//!
//! `versions` is "the complete list of major versions for the cluster, with the
//! action for each version. This list replaces the current list. If you omit this
//! parameter, the versions don't change" (`smithy_query(query="doc",
//! shape="UpdateClusterInput", member="versions")`), so the member is read exactly as
//! `metricGroups` is ([`crate::state::requested_metric_groups`]): the absent member
//! asks for no change, and a list that is there REPLACES what the cluster carried.
//!
//! The same documentation states the conditions a list has to satisfy, none of which
//! the model can express — they weigh one entry against another, or against the
//! cluster the request addresses — so the boundary constraint walk passes such a
//! request through and the update refuses it here, with the cluster left unchanged
//! ([`requested_cluster_versions`]):
//!
//! * "You can specify `versions` only for a cluster that has the `version-upgrades`
//!   early-access feature" ([`crate::state::FEATURE_VERSION_UPGRADES`]);
//! * "The list can contain at most two versions" ([`MAX_CLUSTER_VERSIONS`],
//!   `smithy_query(query="shape", shape="VersionEntryRequestList")`);
//! * "Each version can appear only once, and exactly one version must have the
//!   `DEFAULT` action";
//! * "To start an upgrade, keep the current version as `DEFAULT` and add the new
//!   version with the `ALLOW` action. You can't add a new version as `DEFAULT`";
//! * "`CANCEL` appears only in responses. You can't specify it in an *UpdateCluster*
//!   request" — and `DECOMMISSION` "retires the version permanently. You can't undo
//!   this action", so a version already retired takes no further action.
//!
//! What the cluster holds afterwards is the list the request named, plus the entries
//! the request DROPPED, which it keeps reporting for as long as each documents: a
//! retired version, because "after the decommission is complete, *GetCluster*
//! continues to return the most recently decommissioned version, with the
//! `DECOMMISSION` action and the `COMPLETE` status", and a version whose upgrade the
//! request cancelled — "to cancel an upgrade, omit the new version from the list" —
//! for as long as its removal is in flight, because `CANCEL` is "Aurora DSQL removes
//! the version because the upgrade to it was canceled" and that removal is the change
//! the clock owes the cluster ([`complete_version_actions`]).
//!
//! An action the cluster has finished applying is `COMPLETE`: "*UpdateCluster*
//! returns before the change is complete. To view the action and status of each
//! version, use *GetCluster*", so the status of each entry follows the change the
//! clock owes the cluster, exactly as the status of the version it was created on
//! does ([`crate::state::reported_versions`]).

use std::collections::BTreeSet;

use crate::ops::types::{ValidationException, VersionEntryRequest};

use super::{
    Cluster, ClusterVersion, FEATURE_VERSION_UPGRADES, VERSION_ACTION_ALLOW, VERSION_ACTION_CANCEL,
    VERSION_ACTION_DECOMMISSION, VERSION_ACTION_DEFAULT, VERSION_ACTION_DRAIN, VERSIONS_MEMBER,
    invalid_member_value,
};

/// The most versions one list may name: "the list can contain at most two versions"
/// (`smithy_query(query="shape", shape="VersionEntryRequestList")`).
pub const MAX_CLUSTER_VERSIONS: usize = 2;

/// The actions a REQUEST may name, as `VersionAction` spells them minus the one that
/// "appears only in responses" ([`VERSION_ACTION_CANCEL`]).
pub const REQUESTABLE_VERSION_ACTIONS: &[&str] = &[
    VERSION_ACTION_DEFAULT,
    VERSION_ACTION_ALLOW,
    VERSION_ACTION_DRAIN,
    VERSION_ACTION_DECOMMISSION,
];

/// How a list that names NOTHING is quoted back by a refusal about the list: there
/// is no version in it to report.
const NO_MAJOR_VERSION: &str = "no version at all";

/// The versions `requested` names, as a refusal quotes them back.
#[must_use]
fn named_versions(requested: &[VersionEntryRequest]) -> String {
    if requested.is_empty() {
        return NO_MAJOR_VERSION.to_string();
    }
    requested
        .iter()
        .map(|entry| entry.version.as_str())
        .collect::<Vec<&str>>()
        .join(", ")
}

/// The versions `cluster` holds after an update whose `versions` is `requested`, or
/// the modelled refusal the list fails a documented condition with.
///
/// `Ok(None)` is the member ABSENT, which asks for no change at all — told from the
/// empty list, which replaces the cluster's versions with none.
///
/// Every refusal names the member the caller has to fix and the requirement it
/// failed, through the one refusal this crate words an input-constraint failure with
/// ([`invalid_member_value`]).
pub fn requested_cluster_versions(
    cluster: &Cluster,
    requested: Option<&[VersionEntryRequest]>,
) -> Result<Option<Vec<ClusterVersion>>, ValidationException> {
    let Some(requested) = requested else {
        return Ok(None);
    };

    // The feature is fixed at creation and cannot be added later, so a cluster
    // without it has no upgrade to ask for.
    if !cluster.early_access.contains(FEATURE_VERSION_UPGRADES) {
        return Err(invalid_member_value(
            VERSIONS_MEMBER,
            &format!(
                "can be named only for a cluster with the {FEATURE_VERSION_UPGRADES} \
                 early-access feature"
            ),
            &named_versions(requested),
        ));
    }
    if requested.len() > MAX_CLUSTER_VERSIONS {
        return Err(invalid_member_value(
            VERSIONS_MEMBER,
            &format!("must name at most {MAX_CLUSTER_VERSIONS} major versions"),
            &requested.len().to_string(),
        ));
    }

    let mut named = BTreeSet::new();
    for entry in requested {
        if !named.insert(entry.version.as_str()) {
            return Err(invalid_member_value(
                VERSIONS_MEMBER,
                "must name each major version only once",
                &entry.version,
            ));
        }
        if entry.action == VERSION_ACTION_CANCEL {
            return Err(invalid_member_value(
                VERSIONS_MEMBER,
                "cannot name an action that appears only in responses: to cancel an \
                 upgrade, omit the new version from the list",
                &entry.action,
            ));
        }
        if !REQUESTABLE_VERSION_ACTIONS.contains(&entry.action.as_str()) {
            return Err(invalid_member_value(
                VERSIONS_MEMBER,
                &format!(
                    "must name an action of [{}]",
                    REQUESTABLE_VERSION_ACTIONS.join(", ")
                ),
                &entry.action,
            ));
        }
        // A version Aurora DSQL has retired is retired permanently, so no later
        // request puts it back on any other action.
        if held(cluster, &entry.version)
            .is_some_and(|held| held.action == VERSION_ACTION_DECOMMISSION)
            && entry.action != VERSION_ACTION_DECOMMISSION
        {
            return Err(invalid_member_value(
                VERSIONS_MEMBER,
                &format!(
                    "cannot name a {VERSION_ACTION_DECOMMISSION} version on another \
                     action: the version is retired permanently"
                ),
                &entry.version,
            ));
        }
        // The default a cluster already serves its connections on is the only
        // version that may be the default: an upgrade adds the new version with
        // `ALLOW` first and makes it the default afterwards. A cluster this service
        // holds no version of has no current default to weigh the entry against.
        if entry.action == VERSION_ACTION_DEFAULT
            && !cluster.versions.is_empty()
            && held(cluster, &entry.version).is_none()
        {
            return Err(invalid_member_value(
                VERSIONS_MEMBER,
                &format!(
                    "cannot add a major version the cluster is not on with the \
                     {VERSION_ACTION_DEFAULT} action"
                ),
                &entry.version,
            ));
        }
    }

    let defaults = requested
        .iter()
        .filter(|entry| entry.action == VERSION_ACTION_DEFAULT)
        .count();
    if !requested.is_empty() && defaults != 1 {
        return Err(invalid_member_value(
            VERSIONS_MEMBER,
            &format!("must name exactly one major version with the {VERSION_ACTION_DEFAULT} action"),
            &defaults.to_string(),
        ));
    }

    Ok(Some(updated_versions(cluster, requested)))
}

/// The entry `cluster` holds for `version`, if it is on it.
#[must_use]
fn held<'a>(cluster: &'a Cluster, version: &str) -> Option<&'a ClusterVersion> {
    cluster
        .versions
        .iter()
        .find(|entry| entry.version == version)
}

/// The list the cluster holds once `requested` replaces the one it carried ([the
/// module docs](self)): every entry the request names, then every entry it dropped
/// that the cluster keeps reporting.
#[must_use]
fn updated_versions(cluster: &Cluster, requested: &[VersionEntryRequest]) -> Vec<ClusterVersion> {
    let mut updated: Vec<ClusterVersion> = requested
        .iter()
        .map(|entry| ClusterVersion {
            version: entry.version.clone(),
            action: entry.action.clone(),
            // An action the cluster already carries is not asked for again, so a
            // request that repeats it leaves the progress of that action where it
            // was; any other action is one this update starts.
            action_in_progress: match held(cluster, &entry.version) {
                Some(held) if held.action == entry.action => held.action_in_progress,
                _ => true,
            },
        })
        .collect();
    for dropped in &cluster.versions {
        if updated.iter().any(|entry| entry.version == dropped.version) {
            continue;
        }
        if dropped.action == VERSION_ACTION_DECOMMISSION {
            // The most recently decommissioned version keeps being reported: the
            // list a request names is the list of versions the cluster RUNS, and a
            // retired one is no longer among them.
            updated.push(dropped.clone());
        } else {
            // The upgrade to a version the list no longer names is cancelled, which
            // Aurora DSQL reports while it removes the version.
            updated.push(ClusterVersion {
                version: dropped.version.clone(),
                action: VERSION_ACTION_CANCEL.to_string(),
                action_in_progress: true,
            });
        }
    }
    updated
}

/// Complete the actions on `versions`: the change the clock owed the cluster has come
/// due, so every action it was applying is applied and a version whose upgrade was
/// cancelled is gone ([the module docs](self)).
///
/// Reached from the clock alone ([`super::ComAmazonawsDsqlDsqlState::settle`]) and
/// only where it carries a cluster into a status in which it serves connections: a
/// cluster still coming up, waiting for its peering or left failed is still applying
/// the actions it was given.
pub fn complete_version_actions(versions: &mut Vec<ClusterVersion>) {
    versions.retain(|entry| entry.action != VERSION_ACTION_CANCEL);
    for entry in versions.iter_mut() {
        entry.action_in_progress = false;
    }
}

/// Render a `versions` into one fingerprint part: a retry carrying a `clientToken`
/// already used is the same request only when it asks for the same actions on the
/// same versions.
///
/// The order is part of nothing but the spelling — the list names each version once
/// and carries its own action — so the entries are rendered in version order, and a
/// member the request OMITS renders as the empty string
/// [`crate::state::fingerprint_optional`] reserves for it, which a list that is there
/// never renders to.
#[must_use]
pub fn fingerprint_versions(requested: Option<&[VersionEntryRequest]>) -> String {
    match requested {
        None => String::new(),
        Some(entries) => {
            let sorted: BTreeSet<(&str, &str)> = entries
                .iter()
                .map(|entry| (entry.version.as_str(), entry.action.as_str()))
                .collect();
            crate::state::fingerprint_sequence(
                sorted.into_iter().flat_map(|(version, action)| [version, action]),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    //! The reading of the member, the refusals its documented conditions state, and
    //! what the cluster holds afterwards. What reaches the wire, for which request,
    //! is pinned over the router in `tests/all/cluster_version_upgrades.rs`.

    use super::*;

    use crate::state::{
        STATUS_ACTIVE, STATUS_UPDATING, VERSION_STATUS_COMPLETE, VERSION_STATUS_IN_PROGRESS,
    };

    /// A cluster on `versions`, with the upgrade feature enabled unless
    /// `with_the_feature` says otherwise, every action already complete.
    fn cluster_on(versions: &[(&str, &str)], with_the_feature: bool) -> Cluster {
        let mut cluster = Cluster {
            identifier: "aaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
            vpc_endpoint_service_suffix: "abcd".to_string(),
            arn: "arn:aws:dsql:us-east-1:000000000000:cluster/aaaaaaaaaaaaaaaaaaaaaaaaaa"
                .to_string(),
            status: STATUS_ACTIVE.to_string(),
            creation_time: ::std::time::SystemTime::now(),
            deletion_protection_enabled: false,
            kms_encryption_key: None,
            encryption_details: None,
            multi_region_properties: None,
            multi_region_enabled: false,
            tags: Default::default(),
            metric_groups: Default::default(),
            policy: None,
            last_policy_version: 0,
            streams: Default::default(),
            pending: None,
            encryption_pending: None,
            recovery_period_in_days: 0,
            source_cluster_arn: None,
            deletion_time: None,
            has_been_active: true,
            failure: None,
            database: None,
            ephemeral_deleted_at: None,
            early_access: Default::default(),
            versions: Default::default(),
        };
        if with_the_feature {
            cluster
                .early_access
                .insert(FEATURE_VERSION_UPGRADES.to_string());
        }
        cluster.versions = versions
            .iter()
            .map(|(version, action)| ClusterVersion {
                version: (*version).to_string(),
                action: (*action).to_string(),
                action_in_progress: false,
            })
            .collect();
        cluster
    }

    /// A request naming `entries`.
    fn requested(entries: &[(&str, &str)]) -> Vec<VersionEntryRequest> {
        entries
            .iter()
            .map(|(version, action)| VersionEntryRequest {
                version: (*version).to_string(),
                action: (*action).to_string(),
            })
            .collect()
    }

    /// The versions a cluster holds, as the pairs a case spells them in.
    fn holds(versions: &[ClusterVersion]) -> Vec<(String, String)> {
        versions
            .iter()
            .map(|entry| (entry.version.clone(), entry.action.clone()))
            .collect()
    }

    /// Every documented condition a list has to satisfy is refused, naming the
    /// member the caller has to fix.
    #[test]
    fn the_documented_conditions_are_refused() {
        let on_one = cluster_on(&[("MVR.2026.1", VERSION_ACTION_DEFAULT)], true);
        let retired = cluster_on(
            &[
                ("MVR.2026.2", VERSION_ACTION_DEFAULT),
                ("MVR.2026.1", VERSION_ACTION_DECOMMISSION),
            ],
            true,
        );
        let cases: [(&str, &Cluster, Vec<VersionEntryRequest>); 7] = [
            (
                "a cluster without the early-access feature",
                &cluster_on(&[("MVR.2026.1", VERSION_ACTION_DEFAULT)], false),
                requested(&[("MVR.2026.1", VERSION_ACTION_DEFAULT)]),
            ),
            (
                "more versions than the list admits",
                &on_one,
                requested(&[
                    ("MVR.2026.1", VERSION_ACTION_DEFAULT),
                    ("MVR.2026.2", VERSION_ACTION_ALLOW),
                    ("MVR.2026.3", VERSION_ACTION_ALLOW),
                ]),
            ),
            (
                "one version named twice",
                &on_one,
                requested(&[
                    ("MVR.2026.1", VERSION_ACTION_DEFAULT),
                    ("MVR.2026.1", VERSION_ACTION_ALLOW),
                ]),
            ),
            (
                "no version with the default action",
                &on_one,
                requested(&[("MVR.2026.1", VERSION_ACTION_DRAIN)]),
            ),
            (
                "the action that appears only in responses",
                &on_one,
                requested(&[("MVR.2026.1", VERSION_ACTION_CANCEL)]),
            ),
            (
                "a new version as the default",
                &on_one,
                requested(&[("MVR.2026.2", VERSION_ACTION_DEFAULT)]),
            ),
            (
                "a retired version put back on another action",
                &retired,
                requested(&[
                    ("MVR.2026.2", VERSION_ACTION_DEFAULT),
                    ("MVR.2026.1", VERSION_ACTION_ALLOW),
                ]),
            ),
        ];
        for (case, cluster, list) in cases {
            let refusal = requested_cluster_versions(cluster, Some(&list))
                .err()
                .unwrap_or_else(|| panic!("case {case:?}: must be refused"));
            assert!(
                refusal
                    .field_list
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .any(|field| field.name == VERSIONS_MEMBER),
                "case {case:?}: the refusal must name {VERSIONS_MEMBER}, got {:?}",
                refusal.field_list
            );
            assert_eq!(
                refusal.reason,
                crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED,
                "case {case:?}: expected the field-validation reason, got {:?}",
                refusal.reason
            );
            assert!(
                !refusal.message.is_empty(),
                "case {case:?}: the modelled @required members must be filled, got \
                 {refusal:?}"
            );
        }
    }

    /// One case of the replacement table: what it is, the cluster the update
    /// addresses, the list the request names and the entries the cluster holds
    /// afterwards.
    type ReplacementCase<'a> = (
        &'a str,
        &'a Cluster,
        Vec<VersionEntryRequest>,
        Vec<(&'a str, &'a str)>,
    );

    /// The list a request names replaces the one the cluster carried, and the absent
    /// member changes nothing.
    #[test]
    fn the_list_replaces_the_versions_the_cluster_carried() {
        let on_one = cluster_on(&[("MVR.2026.1", VERSION_ACTION_DEFAULT)], true);
        let upgrading = cluster_on(
            &[
                ("MVR.2026.1", VERSION_ACTION_DEFAULT),
                ("MVR.2026.2", VERSION_ACTION_ALLOW),
            ],
            true,
        );
        let cases: [ReplacementCase<'_>; 5] = [
            (
                "starting an upgrade",
                &on_one,
                requested(&[
                    ("MVR.2026.1", VERSION_ACTION_DEFAULT),
                    ("MVR.2026.2", VERSION_ACTION_ALLOW),
                ]),
                vec![
                    ("MVR.2026.1", VERSION_ACTION_DEFAULT),
                    ("MVR.2026.2", VERSION_ACTION_ALLOW),
                ],
            ),
            (
                "making the new version the default",
                &upgrading,
                requested(&[
                    ("MVR.2026.2", VERSION_ACTION_DEFAULT),
                    ("MVR.2026.1", VERSION_ACTION_ALLOW),
                ]),
                vec![
                    ("MVR.2026.2", VERSION_ACTION_DEFAULT),
                    ("MVR.2026.1", VERSION_ACTION_ALLOW),
                ],
            ),
            (
                "draining the previous version",
                &upgrading,
                requested(&[
                    ("MVR.2026.2", VERSION_ACTION_DEFAULT),
                    ("MVR.2026.1", VERSION_ACTION_DRAIN),
                ]),
                vec![
                    ("MVR.2026.2", VERSION_ACTION_DEFAULT),
                    ("MVR.2026.1", VERSION_ACTION_DRAIN),
                ],
            ),
            (
                "cancelling the upgrade by omitting the new version",
                &upgrading,
                requested(&[("MVR.2026.1", VERSION_ACTION_DEFAULT)]),
                vec![
                    ("MVR.2026.1", VERSION_ACTION_DEFAULT),
                    ("MVR.2026.2", VERSION_ACTION_CANCEL),
                ],
            ),
            (
                "an empty list",
                &on_one,
                Vec::new(),
                vec![("MVR.2026.1", VERSION_ACTION_CANCEL)],
            ),
        ];
        for (case, cluster, list, expected) in cases {
            let updated = requested_cluster_versions(cluster, Some(&list))
                .unwrap_or_else(|why| panic!("case {case:?}: must be served, got {why:?}"))
                .unwrap_or_else(|| panic!("case {case:?}: the member is there"));
            let expected: Vec<(String, String)> = expected
                .into_iter()
                .map(|(version, action)| (version.to_string(), action.to_string()))
                .collect();
            assert_eq!(
                holds(&updated),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                holds(&updated)
            );
        }

        let unchanged = requested_cluster_versions(&upgrading, None)
            .expect("the absent member is served");
        assert_eq!(
            unchanged, None,
            "case the member absent: expected no change at all, got {unchanged:?}"
        );
    }

    /// A version retired permanently keeps being reported once the list stops naming
    /// it, and a decommission the list repeats is not asked for again.
    #[test]
    fn a_retired_version_is_still_reported() {
        let mut retiring = cluster_on(
            &[
                ("MVR.2026.2", VERSION_ACTION_DEFAULT),
                ("MVR.2026.1", VERSION_ACTION_DRAIN),
            ],
            true,
        );
        let decommissioned = requested_cluster_versions(
            &retiring,
            Some(&requested(&[
                ("MVR.2026.2", VERSION_ACTION_DEFAULT),
                ("MVR.2026.1", VERSION_ACTION_DECOMMISSION),
            ])),
        )
        .expect("the decommission is served")
        .expect("the member is there");
        retiring.versions = decommissioned;
        complete_version_actions(&mut retiring.versions);

        let afterwards = requested_cluster_versions(
            &retiring,
            Some(&requested(&[("MVR.2026.2", VERSION_ACTION_DEFAULT)])),
        )
        .expect("the later update is served")
        .expect("the member is there");
        assert_eq!(
            holds(&afterwards),
            vec![
                ("MVR.2026.2".to_string(), VERSION_ACTION_DEFAULT.to_string()),
                (
                    "MVR.2026.1".to_string(),
                    VERSION_ACTION_DECOMMISSION.to_string()
                ),
            ],
            "case a list that stops naming the retired version: it is still reported, \
             got {:?}",
            holds(&afterwards)
        );
        assert!(
            afterwards
                .iter()
                .all(|entry| !entry.action_in_progress),
            "case a list that stops naming the retired version: its action stays \
             complete, got {afterwards:?}"
        );
    }

    /// An action an update asks for is in progress until the change the clock owes the
    /// cluster is complete, and a cancelled version is gone by then.
    #[test]
    fn the_clock_completes_the_actions_an_update_asked_for() {
        let upgrading = cluster_on(
            &[
                ("MVR.2026.1", VERSION_ACTION_DEFAULT),
                ("MVR.2026.2", VERSION_ACTION_ALLOW),
            ],
            true,
        );
        let mut cancelled = upgrading.clone();
        cancelled.versions = requested_cluster_versions(
            &upgrading,
            Some(&requested(&[("MVR.2026.1", VERSION_ACTION_DEFAULT)])),
        )
        .expect("the cancellation is served")
        .expect("the member is there");
        // The update moves the cluster to `UPDATING` and the clock owes it the status
        // its new configuration settles into, exactly as the handler does.
        cancelled.status = STATUS_UPDATING.to_string();

        // The version the cluster stays on was already on that action, so the change
        // is the removal of the other one.
        let reported = |cluster: &Cluster| {
            crate::state::reported_versions(cluster)
                .unwrap_or_default()
                .into_iter()
                .map(|entry| (entry.version, entry.action, entry.status))
                .collect::<Vec<(String, String, String)>>()
        };
        assert_eq!(
            reported(&cancelled),
            vec![
                (
                    "MVR.2026.1".to_string(),
                    VERSION_ACTION_DEFAULT.to_string(),
                    VERSION_STATUS_COMPLETE.to_string()
                ),
                (
                    "MVR.2026.2".to_string(),
                    VERSION_ACTION_CANCEL.to_string(),
                    VERSION_STATUS_IN_PROGRESS.to_string()
                ),
            ],
            "case a cancellation in flight: expected the cancelled version in progress, \
             got {:?}",
            reported(&cancelled)
        );

        complete_version_actions(&mut cancelled.versions);
        assert_eq!(
            holds(&cancelled.versions),
            vec![("MVR.2026.1".to_string(), VERSION_ACTION_DEFAULT.to_string())],
            "case the cancellation complete: the version is gone, got {:?}",
            holds(&cancelled.versions)
        );
    }

    /// Two requests asking for the same actions on the same versions fingerprint
    /// alike however they spell them, and requests asking for different ones
    /// fingerprint differently.
    #[test]
    fn the_fingerprint_is_decided_by_the_versions_and_their_actions() {
        let one = requested(&[
            ("MVR.2026.1", VERSION_ACTION_DEFAULT),
            ("MVR.2026.2", VERSION_ACTION_ALLOW),
        ]);
        let reordered = requested(&[
            ("MVR.2026.2", VERSION_ACTION_ALLOW),
            ("MVR.2026.1", VERSION_ACTION_DEFAULT),
        ]);
        assert_eq!(
            fingerprint_versions(Some(&one)),
            fingerprint_versions(Some(&reordered)),
            "case the same entries in another order: expected one fingerprint"
        );
        let distinct = [
            fingerprint_versions(None),
            fingerprint_versions(Some(&[])),
            fingerprint_versions(Some(&requested(&[("MVR.2026.1", VERSION_ACTION_DEFAULT)]))),
            fingerprint_versions(Some(&requested(&[("MVR.2026.2", VERSION_ACTION_DEFAULT)]))),
            fingerprint_versions(Some(&one)),
        ];
        for (left, right) in [(0, 1), (0, 2), (1, 2), (2, 3), (2, 4), (3, 4)] {
            assert_ne!(
                distinct[left], distinct[right],
                "case {left} against {right}: different requests must fingerprint \
                 differently"
            );
        }
    }
}
