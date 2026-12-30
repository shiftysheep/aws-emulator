// SPDX-License-Identifier: CC0-1.0

//! The EARLY-ACCESS options a cluster is created with: how long an EPHEMERAL cluster
//! exists before Aurora DSQL deletes it, the early-access FEATURES in effect on it,
//! and the major VERSIONS it runs on.
//!
//! # The rule
//!
//! The three members are create-only and interlocked, so one module owns the reading
//! of all of them — what a request asks for, what the cluster record holds and what a
//! read reports — rather than each being decided wherever it is touched:
//!
//! * `ephemeral` is "the amount of time that the cluster exists before Aurora DSQL
//!   deletes it automatically, as an ISO 8601 duration such as `PT12H` or `P3D`. The
//!   maximum is 7 days (`P7D`). If you omit this parameter, the cluster isn't
//!   ephemeral" (`smithy_query(query="doc", shape="CreateClusterInput",
//!   member="ephemeral")`). So the member names a SPAN, read through the one reading
//!   of an ISO 8601 duration this workspace has
//!   (`service_common::iso8601_span::iso8601_span`), measured from the instant the
//!   cluster was created, and the instant it runs out is when the clock deletes the
//!   cluster ([`ephemeral_details`],
//!   [`crate::state::ComAmazonawsDsqlDsqlState::settle`]);
//! * `earlyAccess` names "the early-access features to enable for the cluster. Each
//!   feature can appear only once… You can't add or remove early-access features
//!   after you create the cluster", so a cluster holds the SET of features its create
//!   named and every read reports it;
//! * `versions` names "the major version to create the cluster on. Specify one
//!   version. If you omit this parameter, Aurora DSQL chooses the version… You can't
//!   specify `versions` together with `source`. A cluster that you create from a
//!   source uses the source cluster's version", and a read reports "the major
//!   versions of the cluster. Each entry shows the version, the most recent action
//!   for it, and the status of that action" — so the version a cluster was created on
//!   is held and the action and its status are DERIVED from the cluster's own status
//!   ([`reported_versions`]).
//!
//! The same documentation states the conditions under which the three members
//! contradict one another, none of which the model can express — they weigh one
//! member against another — so the boundary constraint walk passes such a request
//! through and the create refuses it here, before any cluster is minted
//! ([`requested_early_access`]).
//!
//! A cluster this emulator holds no version of reports none: the emulator runs no
//! major version of its own, so it reports the version a create named (or the one its
//! source was on) and no member at all for a cluster whose version Aurora DSQL would
//! have chosen — rather than a version string nothing stands behind.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use ::service_common::iso8601_span::iso8601_span;

use crate::ops::types::{
    CreateClusterVersionEntry, EphemeralDetails, ValidationException, VersionEntryResponse,
};

use super::{
    Cluster, RECOVERY_PERIOD_IN_DAYS_MEMBER, STATUS_CREATING, STATUS_FAILED, STATUS_PENDING_SETUP,
    STATUS_UPDATING, invalid_member_value,
};

/// The member an ephemeral cluster's lifetime arrives in
/// (`smithy_query(query="operation", operation="CreateCluster")`: `ephemeral`).
pub const EPHEMERAL_MEMBER: &str = "ephemeral";

/// The member the early-access features arrive in.
pub const EARLY_ACCESS_MEMBER: &str = "earlyAccess";

/// The member the major version to create the cluster on arrives in.
pub const VERSIONS_MEMBER: &str = "versions";

/// The longest an ephemeral cluster exists: "the maximum is 7 days (`P7D`)"
/// (`smithy_query(query="doc", shape="CreateClusterInput", member="ephemeral")`).
pub const MAX_EPHEMERAL_LIFETIME: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// [`MAX_EPHEMERAL_LIFETIME`] as the documentation spells it, which is how a refusal
/// of a longer lifetime states the bound the caller has to stay inside.
const MAX_EPHEMERAL_LIFETIME_SPELLED: &str = "P7D";

/// The early-access feature that puts a cluster on a PREVIEW major version:
/// "`preview-versions`: you can create the cluster on a preview major version. You
/// must specify the preview version in `versions`" (`smithy_query(query="doc",
/// shape="CreateClusterInput", member="earlyAccess")`).
pub const FEATURE_PREVIEW_VERSIONS: &str = "preview-versions";

/// The early-access feature that makes a cluster eligible for a major version
/// upgrade, the other feature that documentation names.
pub const FEATURE_VERSION_UPGRADES: &str = "version-upgrades";

/// The early-access features that require an EPHEMERAL cluster: "both
/// `version-upgrades` and `preview-versions` require an ephemeral cluster, so you
/// must also specify `ephemeral`" (`smithy_query(query="doc",
/// shape="CreateClusterInput", member="earlyAccess")`).
///
/// The documented catalogue, not the whole of one: `EarlyAccessFeature` carries a
/// `@pattern` and no enumeration, so a feature outside this list is a feature this
/// service knows no condition for and enables as named.
pub const FEATURES_REQUIRING_AN_EPHEMERAL_CLUSTER: &[&str] =
    &[FEATURE_VERSION_UPGRADES, FEATURE_PREVIEW_VERSIONS];

/// The `VersionAction` a cluster's own major version carries: "`DEFAULT`: the version
/// accepts connections and is the default for new connections"
/// (`smithy_query(query="shape", shape="VersionAction")`) — the version a cluster was
/// created ON is the version its connections are served by, so that is the most
/// recent action for it. The other actions belong to an upgrade, a drain, a
/// cancellation or a decommission, which an update asks for
/// ([the version-upgrade module docs](crate::state::cluster_version_upgrades)).
pub const VERSION_ACTION_DEFAULT: &str = "DEFAULT";

/// "`ALLOW`: the version accepts connections that request it, but isn't the default"
/// (`smithy_query(query="shape", shape="VersionAction")`).
pub const VERSION_ACTION_ALLOW: &str = "ALLOW";

/// "`DRAIN`: the version stops accepting new connections and ends existing
/// connections" (`smithy_query(query="shape", shape="VersionAction")`).
pub const VERSION_ACTION_DRAIN: &str = "DRAIN";

/// "`CANCEL`: Aurora DSQL removes the version because the upgrade to it was canceled.
/// This action appears only in responses" (`smithy_query(query="shape",
/// shape="VersionAction")`), so it is the action a version the cluster is dropping
/// carries while the removal is in flight, and no request may name it.
pub const VERSION_ACTION_CANCEL: &str = "CANCEL";

/// "`DECOMMISSION`: Aurora DSQL retires the version permanently"
/// (`smithy_query(query="shape", shape="VersionAction")`).
pub const VERSION_ACTION_DECOMMISSION: &str = "DECOMMISSION";

/// The `VersionStatus` values the status of that action is reported with, spelled as
/// the enum spells them on the wire (`smithy_query(query="shape",
/// shape="VersionStatus")`: IN_PROGRESS | PENDING_MULTI_REGION_SYNC | COMPLETE |
/// FAILED).
pub const VERSION_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";
/// See [`VERSION_STATUS_IN_PROGRESS`].
pub const VERSION_STATUS_PENDING_MULTI_REGION_SYNC: &str = "PENDING_MULTI_REGION_SYNC";
/// See [`VERSION_STATUS_IN_PROGRESS`].
pub const VERSION_STATUS_COMPLETE: &str = "COMPLETE";
/// See [`VERSION_STATUS_IN_PROGRESS`].
pub const VERSION_STATUS_FAILED: &str = "FAILED";

/// One major version a cluster runs on, with the most recent action for it.
///
/// A read reports "the version, the most recent action for it, and the status of that
/// action" ([`reported_versions`]), so the cluster holds the version and the action
/// and the status is derived: an action the cluster is still applying reports the
/// progress of the change the clock owes, and one it has finished applying is
/// [`VERSION_STATUS_COMPLETE`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterVersion {
    /// The major version, as `MvrVersion` spells it.
    pub version: String,
    /// The most recent action for it, as `VersionAction` spells it.
    pub action: String,
    /// Whether that action is still being applied: the cluster is coming up on the
    /// version, or an update asked for the action and the change the clock owes the
    /// cluster has not come due yet ([`crate::state::complete_version_actions`]).
    pub action_in_progress: bool,
}

/// The versions a CREATE puts a cluster on: the version it named, or the one the
/// cluster it was created from runs on, each carrying the action a cluster's own
/// version carries ([`VERSION_ACTION_DEFAULT`]) while the cluster comes up on it.
#[must_use]
pub fn created_versions(named: &[String]) -> Vec<ClusterVersion> {
    named
        .iter()
        .map(|version| ClusterVersion {
            version: version.clone(),
            action: VERSION_ACTION_DEFAULT.to_string(),
            action_in_progress: true,
        })
        .collect()
}

/// The versions a cluster created FROM another one runs on: "a cluster that you
/// create from a source uses the source cluster's version", which is the version the
/// source serves its connections on — the one carrying
/// [`VERSION_ACTION_DEFAULT`] — and not a version the source is draining, retiring or
/// merely allowing.
#[must_use]
pub fn default_version_names(versions: &[ClusterVersion]) -> Vec<String> {
    versions
        .iter()
        .filter(|entry| entry.action == VERSION_ACTION_DEFAULT)
        .map(|entry| entry.version.clone())
        .collect()
}

/// What a create's early-access members ask for, as the cluster record holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EarlyAccessOptions {
    /// How long the cluster exists before Aurora DSQL deletes it automatically, or
    /// `None` for a cluster that is not ephemeral.
    pub ephemeral_lifetime: Option<Duration>,
    /// The early-access features in effect on the cluster. A SET: the member is
    /// `@uniqueItems`, so a feature is either enabled or not and the order a request
    /// named them in carries nothing — kept sorted so every read of one cluster
    /// reports them in one order, as a cluster's metric groups are
    /// ([`crate::state::requested_metric_groups`]).
    pub features: BTreeSet<String>,
    /// The major versions the cluster was created on — at most one, which is what
    /// the member admits — in the order the request named them. Empty for a cluster
    /// whose version this service holds none of.
    pub versions: Vec<String>,
}

/// The early-access members of one `CreateCluster` request, beside the members they
/// are weighed against.
///
/// A borrowed view of the request rather than the input shape itself, so this module
/// states the rule over the values and the create hands them in.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestedEarlyAccess<'a> {
    /// The request's `ephemeral`.
    pub ephemeral: Option<&'a str>,
    /// The request's `earlyAccess`.
    pub early_access: Option<&'a [String]>,
    /// The request's `versions`.
    pub versions: Option<&'a [CreateClusterVersionEntry]>,
    /// Whether the request asks for a MULTI-REGION cluster
    /// ([`crate::state::multi_region_cluster_requested`]).
    pub configures_a_multi_region_cluster: bool,
    /// The request's `recoveryPeriodInDays`.
    pub recovery_period_in_days: Option<i32>,
    /// Whether the request names a `source` to create the cluster FROM.
    pub names_a_source: bool,
}

/// How a member that is ABSENT is quoted back by a refusal that is about its
/// absence: there is no value of it to report.
const NO_EPHEMERAL_LIFETIME: &str = "no duration at all";
/// See [`NO_EPHEMERAL_LIFETIME`].
const NO_EARLY_ACCESS_FEATURE: &str = "no feature at all";

/// The early-access options `requested` asks for, or the modelled refusal its
/// members contradict one another with.
///
/// The conditions are the ones the three members' own documentation states
/// (`smithy_query(query="doc", shape="CreateClusterInput",
/// member="ephemeral|earlyAccess|versions")`), in the order a request meets them:
///
/// * `ephemeral` names a span of at most [`MAX_EPHEMERAL_LIFETIME`]: a value naming
///   no span at all — the member's `@pattern` admits `P` and `PT`, which name none —
///   and one naming a longer span are refused;
/// * "if you specify `ephemeral`, you must also specify at least one feature in
///   `earlyAccess`";
/// * "both `version-upgrades` and `preview-versions` require an ephemeral cluster, so
///   you must also specify `ephemeral`";
/// * "you can't create an ephemeral multi-Region cluster";
/// * "if you specify `ephemeral` and a `recoveryPeriodInDays` greater than 0, the
///   request fails";
/// * `versions` names one version: "the major version to create the cluster on.
///   Specify one version";
/// * "you can't specify `versions` together with `source`", nor "`preview-versions`
///   together with `source`".
///
/// Every refusal names the member the caller has to fix and the requirement it
/// failed, through the one refusal this crate words an input-constraint failure with
/// ([`invalid_member_value`]).
pub fn requested_early_access(
    requested: &RequestedEarlyAccess<'_>,
) -> Result<EarlyAccessOptions, ValidationException> {
    let features: BTreeSet<String> = requested
        .early_access
        .unwrap_or_default()
        .iter()
        .cloned()
        .collect();
    // The versions a request names, as a borrowed slice: `VersionList` carries no
    // `@length`, so nothing is copied out of it before the count below has refused a
    // list that names more than the one version the member admits.
    let named_versions = requested.versions.unwrap_or_default();

    let ephemeral_lifetime = match requested.ephemeral {
        None => None,
        Some(named) => {
            let requirement = format!(
                "must be an ISO 8601 duration naming a span of at most \
                 {MAX_EPHEMERAL_LIFETIME_SPELLED}"
            );
            let Some(lifetime) = iso8601_span(named).filter(|span| *span <= MAX_EPHEMERAL_LIFETIME)
            else {
                return Err(invalid_member_value(EPHEMERAL_MEMBER, &requirement, named));
            };
            Some(lifetime)
        }
    };

    if let Some(named) = requested.ephemeral {
        if features.is_empty() {
            return Err(invalid_member_value(
                EARLY_ACCESS_MEMBER,
                "must name at least one early-access feature for a cluster created with \
                 an ephemeral lifetime",
                NO_EARLY_ACCESS_FEATURE,
            ));
        }
        if requested.configures_a_multi_region_cluster {
            return Err(invalid_member_value(
                EPHEMERAL_MEMBER,
                "cannot be named by a multi-Region cluster",
                named,
            ));
        }
        if requested.recovery_period_in_days.is_some_and(|days| days > 0) {
            return Err(invalid_member_value(
                RECOVERY_PERIOD_IN_DAYS_MEMBER,
                "must be 0 for an ephemeral cluster, which cannot be recovered to an \
                 earlier point in time",
                &requested
                    .recovery_period_in_days
                    .unwrap_or_default()
                    .to_string(),
            ));
        }
    } else if let Some(feature) = features
        .iter()
        .find(|feature| FEATURES_REQUIRING_AN_EPHEMERAL_CLUSTER.contains(&feature.as_str()))
    {
        return Err(invalid_member_value(
            EPHEMERAL_MEMBER,
            &format!(
                "must name how long the cluster exists: the early-access feature \
                 {feature} requires an ephemeral cluster"
            ),
            NO_EPHEMERAL_LIFETIME,
        ));
    }

    if named_versions.len() > 1 {
        return Err(invalid_member_value(
            VERSIONS_MEMBER,
            "must name one major version",
            &named_versions.len().to_string(),
        ));
    }
    if requested.names_a_source {
        if let Some(entry) = named_versions.first() {
            return Err(invalid_member_value(
                VERSIONS_MEMBER,
                "cannot be named beside source: a cluster created from a source uses \
                 the source cluster's version",
                &entry.version,
            ));
        }
        if features.contains(FEATURE_PREVIEW_VERSIONS) {
            return Err(invalid_member_value(
                EARLY_ACCESS_MEMBER,
                "cannot name a preview version beside source",
                FEATURE_PREVIEW_VERSIONS,
            ));
        }
    }

    Ok(EarlyAccessOptions {
        ephemeral_lifetime,
        features,
        versions: named_versions
            .iter()
            .map(|entry| entry.version.clone())
            .collect(),
    })
}

/// WHEN the clock deletes a cluster created at `creation_time` with
/// `ephemeral_lifetime`, or `None` for a cluster that is not ephemeral.
///
/// The lifetime is a duration the CALLER asked for, so it keeps its value: the
/// cluster exists for exactly the span its create named, measured from the instant
/// that create minted it.
#[must_use]
pub fn ephemeral_deletion_due_at(
    creation_time: SystemTime,
    ephemeral_lifetime: Option<Duration>,
) -> Option<SystemTime> {
    ephemeral_lifetime.map(|lifetime| creation_time + lifetime)
}

/// The `ephemeral` a read of one cluster REPORTS: "when Aurora DSQL deletes the
/// cluster automatically. Present only on ephemeral clusters"
/// (`smithy_query(query="doc", shape="GetClusterOutput", member="ephemeral")`), so a
/// cluster the clock owes no automatic deletion reports none.
#[must_use]
pub fn ephemeral_details(cluster: &Cluster) -> Option<EphemeralDetails> {
    cluster
        .ephemeral_deleted_at
        .map(|due_at| EphemeralDetails {
            cluster_will_be_deleted_at: ::aws_smithy_types::DateTime::from(due_at),
        })
}

/// The `earlyAccess` a read of one cluster REPORTS: "the early-access features that
/// are in effect on the cluster", and no member at all for a cluster with none —
/// the features are fixed at creation, so a cluster that enabled none has none to
/// report.
#[must_use]
pub fn reported_early_access(cluster: &Cluster) -> Option<Vec<String>> {
    (!cluster.early_access.is_empty())
        .then(|| cluster.early_access.iter().cloned().collect())
}

/// The `versions` a read of one cluster REPORTS: one entry per major version the
/// cluster was created on, "the version, the most recent action for it, and the
/// status of that action" — and no member at all for a cluster whose version this
/// service holds none of ([the module docs](self)).
///
/// The action is the one a cluster's own version carries
/// ([`VERSION_ACTION_DEFAULT`]) and its STATUS is derived from the cluster's status,
/// because that action is the cluster coming up on that version: a cluster the clock
/// still owes its settled status is `IN_PROGRESS`, one waiting for its multi-Region
/// peering is "waiting for the peer clusters"
/// ([`VERSION_STATUS_PENDING_MULTI_REGION_SYNC`]), one whose creation could not be
/// performed is `FAILED`, and a cluster that is up has the action `COMPLETE`.
#[must_use]
pub fn reported_versions(cluster: &Cluster) -> Option<Vec<VersionEntryResponse>> {
    if cluster.versions.is_empty() {
        return None;
    }
    let status = version_action_status(&cluster.status);
    Some(
        cluster
            .versions
            .iter()
            .map(|entry| VersionEntryResponse {
                version: entry.version.clone(),
                action: entry.action.clone(),
                // An action the cluster has finished applying is complete whatever
                // the cluster is doing now: a later change of its own moves the
                // cluster's status again, and that change is not this action.
                status: if entry.action_in_progress {
                    status.to_string()
                } else {
                    VERSION_STATUS_COMPLETE.to_string()
                },
                // The member is "more information about the status, such as why the
                // action failed" (`smithy_query(query="shape",
                // shape="VersionEntryResponse")`), and the reason a cluster's
                // creation failed is the cluster's own `statusReason`
                // ([`Cluster::status_reason`]), so nothing is reported twice here.
                status_reason: None,
            })
            .collect(),
    )
}

/// The [`VERSION_STATUS_IN_PROGRESS`] family value for a cluster in `cluster_status`
/// ([`reported_versions`] states the mapping).
#[must_use]
fn version_action_status(cluster_status: &str) -> &'static str {
    match cluster_status {
        STATUS_FAILED => VERSION_STATUS_FAILED,
        STATUS_PENDING_SETUP => VERSION_STATUS_PENDING_MULTI_REGION_SYNC,
        STATUS_CREATING | STATUS_UPDATING => VERSION_STATUS_IN_PROGRESS,
        _ => VERSION_STATUS_COMPLETE,
    }
}

/// Render an `ephemeral` into one fingerprint part, and likewise an `earlyAccess`
/// and a `versions`: a retry carrying a `clientToken` already used is the same
/// request only when it asks for the same cluster, and these three members are part
/// of what a cluster IS.
///
/// A member the request OMITS renders as the empty string
/// [`crate::state::fingerprint_optional`] reserves for it, so an absent member and a
/// member carrying a value are never one request.
#[must_use]
pub fn fingerprint_early_access(requested: &RequestedEarlyAccess<'_>) -> Vec<String> {
    vec![
        crate::state::fingerprint_optional(requested.ephemeral),
        match requested.early_access {
            None => String::new(),
            // The features are a SET, so the order a caller sends them in is not
            // part of the request's meaning.
            Some(features) => crate::state::fingerprint_sequence(
                features.iter().collect::<BTreeSet<_>>(),
            ),
        },
        match requested.versions {
            None => String::new(),
            Some(versions) => crate::state::fingerprint_sequence(
                versions.iter().map(|entry| entry.version.as_str()),
            ),
        },
    ]
}

/// How a [`crate::state::RecordedCall`] keeps the `versions` a create answered: each
/// entry as a JSON object, so a retry of that create answers the entries the
/// original call reported — the status of a version's action moves with the
/// cluster's own status ([`reported_versions`]), which a retry arriving later must
/// not report in place of what was answered.
#[must_use]
pub fn encode_versions(reported: Option<&[VersionEntryResponse]>) -> String {
    match reported {
        None => ::serde_json::Value::Null.to_string(),
        Some(entries) => ::serde_json::Value::Array(
            entries
                .iter()
                .map(|entry| {
                    ::serde_json::json!({
                        "version": entry.version,
                        "action": entry.action,
                        "status": entry.status,
                        "statusReason": entry.status_reason,
                    })
                })
                .collect(),
        )
        .to_string(),
    }
}

/// Read back the `versions` [`encode_versions`] wrote (the outer `Option` is the
/// decoding, the inner one the answer), or `None` for a string it did not write.
#[must_use]
pub fn decode_versions(recorded: &str) -> Option<Option<Vec<VersionEntryResponse>>> {
    let encoded: ::serde_json::Value = ::serde_json::from_str(recorded).ok()?;
    if encoded.is_null() {
        return Some(None);
    }
    let ::serde_json::Value::Array(entries) = encoded else {
        return None;
    };
    entries
        .iter()
        .map(|entry| {
            let object = entry.as_object()?;
            Some(VersionEntryResponse {
                version: object.get("version")?.as_str()?.to_string(),
                action: object.get("action")?.as_str()?.to_string(),
                status: object.get("status")?.as_str()?.to_string(),
                status_reason: match object.get("statusReason") {
                    None | Some(::serde_json::Value::Null) => None,
                    Some(reason) => Some(reason.as_str()?.to_string()),
                },
            })
        })
        .collect::<Option<Vec<VersionEntryResponse>>>()
        .map(Some)
}

#[cfg(test)]
mod tests {
    //! The reading of the three members, the refusals their documented conditions
    //! state, and the reporting of what the cluster holds. What reaches the wire,
    //! for which request, is pinned over the router in
    //! `tests/all/cluster_early_access.rs`.

    use super::*;

    /// A request naming `versions`.
    fn versions(named: &[&str]) -> Vec<CreateClusterVersionEntry> {
        named
            .iter()
            .map(|version| CreateClusterVersionEntry {
                version: (*version).to_string(),
            })
            .collect()
    }

    /// The features a request names, as the owned strings the member carries.
    fn features(named: &[&str]) -> Vec<String> {
        named.iter().map(|feature| (*feature).to_string()).collect()
    }

    /// An ephemeral request: a lifetime and the features it enables.
    fn ephemeral<'a>(lifetime: &'a str, named: &'a [String]) -> RequestedEarlyAccess<'a> {
        RequestedEarlyAccess {
            ephemeral: Some(lifetime),
            early_access: Some(named),
            ..RequestedEarlyAccess::default()
        }
    }

    /// The lifetimes the member admits name the span they spell, and the values the
    /// `@pattern` admits that name no span — and every span longer than the
    /// documented maximum — are refused.
    #[test]
    fn an_ephemeral_lifetime_names_the_span_it_spells() {
        let enabled = features(&[FEATURE_VERSION_UPGRADES]);
        let spans: [(&str, u64); 6] = [
            ("PT1S", 1),
            ("PT12H", 12 * 3_600),
            ("P3D", 3 * 86_400),
            ("P7D", 7 * 86_400),
            ("PT168H", 7 * 86_400),
            ("P1DT2H3M4S", 86_400 + 2 * 3_600 + 3 * 60 + 4),
        ];
        for (named, expected) in spans {
            let options = requested_early_access(&ephemeral(named, &enabled))
                .unwrap_or_else(|why| panic!("case {named:?}: must be served, got {why:?}"));
            assert_eq!(
                options.ephemeral_lifetime,
                Some(Duration::from_secs(expected)),
                "case {named:?}: expected a span of {expected} s, got {:?}",
                options.ephemeral_lifetime
            );
        }

        // `P8D` and `P2W` are past the documented maximum; `P` and `PT` are values
        // the member's own `@pattern` admits that name no span at all.
        for named in ["P8D", "P2W", "PT169H", "P", "PT"] {
            let refusal = requested_early_access(&ephemeral(named, &enabled))
                .expect_err(&format!("case {named:?}: must be refused"));
            assert!(
                refusal
                    .field_list
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .any(|field| field.name == EPHEMERAL_MEMBER),
                "case {named:?}: the refusal must name {EPHEMERAL_MEMBER}, got {:?}",
                refusal.field_list
            );
            assert!(
                !refusal.message.is_empty() && !refusal.reason.is_empty(),
                "case {named:?}: the modelled @required members must be filled, got {refusal:?}"
            );
        }
    }

    /// A week-long lifetime is the one `P7D` names, however the caller spells it:
    /// the member's `@pattern` admits the week designator.
    #[test]
    fn a_week_is_the_span_seven_days_names() {
        let enabled = features(&[FEATURE_VERSION_UPGRADES]);
        let week = requested_early_access(&ephemeral("P1W", &enabled))
            .expect("case P1W: a week is inside the maximum")
            .ephemeral_lifetime;
        assert_eq!(
            week,
            Some(MAX_EPHEMERAL_LIFETIME),
            "case P1W: expected the seven-day maximum, got {week:?}"
        );
    }

    /// Every documented condition the three members contradict one another under is
    /// refused, naming the member the caller has to fix.
    #[test]
    fn the_documented_contradictions_are_refused() {
        let upgrades = features(&[FEATURE_VERSION_UPGRADES]);
        let preview = features(&[FEATURE_PREVIEW_VERSIONS]);
        let one_version = versions(&["MVR.2026.1"]);
        let two_versions = versions(&["MVR.2026.1", "MVR.2026.2"]);
        let cases: [(&str, RequestedEarlyAccess<'_>, &str); 7] = [
            (
                "an ephemeral lifetime with no early-access feature",
                RequestedEarlyAccess {
                    ephemeral: Some("PT12H"),
                    ..RequestedEarlyAccess::default()
                },
                EARLY_ACCESS_MEMBER,
            ),
            (
                "a feature that requires an ephemeral cluster, without one",
                RequestedEarlyAccess {
                    early_access: Some(&upgrades),
                    ..RequestedEarlyAccess::default()
                },
                EPHEMERAL_MEMBER,
            ),
            (
                "a preview version without an ephemeral cluster",
                RequestedEarlyAccess {
                    early_access: Some(&preview),
                    versions: Some(&one_version),
                    ..RequestedEarlyAccess::default()
                },
                EPHEMERAL_MEMBER,
            ),
            (
                "an ephemeral multi-Region cluster",
                RequestedEarlyAccess {
                    ephemeral: Some("PT12H"),
                    early_access: Some(&upgrades),
                    configures_a_multi_region_cluster: true,
                    ..RequestedEarlyAccess::default()
                },
                EPHEMERAL_MEMBER,
            ),
            (
                "an ephemeral cluster with a recovery period",
                RequestedEarlyAccess {
                    ephemeral: Some("PT12H"),
                    early_access: Some(&upgrades),
                    recovery_period_in_days: Some(1),
                    ..RequestedEarlyAccess::default()
                },
                RECOVERY_PERIOD_IN_DAYS_MEMBER,
            ),
            (
                "more than one major version",
                RequestedEarlyAccess {
                    versions: Some(&two_versions),
                    ..RequestedEarlyAccess::default()
                },
                VERSIONS_MEMBER,
            ),
            (
                "a major version beside a source",
                RequestedEarlyAccess {
                    versions: Some(&one_version),
                    names_a_source: true,
                    ..RequestedEarlyAccess::default()
                },
                VERSIONS_MEMBER,
            ),
        ];
        for (case, requested, member) in cases {
            let refusal = requested_early_access(&requested)
                .err()
                .unwrap_or_else(|| panic!("case {case:?}: must be refused"));
            let named: Vec<String> = refusal
                .field_list
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|field| field.name)
                .collect();
            assert!(
                named.iter().any(|name| name == member),
                "case {case:?}: the refusal must name {member}, got {named:?}"
            );
            assert_eq!(
                refusal.reason,
                crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED,
                "case {case:?}: expected the field-validation reason, got {:?}",
                refusal.reason
            );
        }

        // `preview-versions` beside a source is the one contradiction stated of the
        // feature rather than of the version list.
        let refusal = requested_early_access(&RequestedEarlyAccess {
            ephemeral: Some("PT12H"),
            early_access: Some(&preview),
            names_a_source: true,
            ..RequestedEarlyAccess::default()
        })
        .expect_err("case a preview version beside a source: must be refused");
        assert!(
            refusal.message.contains(FEATURE_PREVIEW_VERSIONS),
            "case a preview version beside a source: the refusal must name the \
             feature, got {:?}",
            refusal.message
        );
    }

    /// A request that names none of the three members asks for none of them, and one
    /// that names each of them in a form the conditions admit is served with exactly
    /// what it named.
    #[test]
    fn a_request_asks_for_the_options_it_names() {
        let nothing = requested_early_access(&RequestedEarlyAccess::default())
            .expect("a request naming none of the members is served");
        assert_eq!(
            nothing,
            EarlyAccessOptions::default(),
            "case the members absent: expected no option at all, got {nothing:?}"
        );

        let enabled = features(&[FEATURE_PREVIEW_VERSIONS, FEATURE_VERSION_UPGRADES]);
        let named = versions(&["MVR.2026.1"]);
        let options = requested_early_access(&RequestedEarlyAccess {
            ephemeral: Some("P3D"),
            early_access: Some(&enabled),
            versions: Some(&named),
            ..RequestedEarlyAccess::default()
        })
        .expect("a request naming each member in a documented form is served");
        assert_eq!(
            options.features.iter().cloned().collect::<Vec<String>>(),
            enabled,
            "case every member named: expected the features it named, got {:?}",
            options.features
        );
        assert_eq!(
            options.versions,
            vec!["MVR.2026.1".to_string()],
            "case every member named: expected the version it named, got {:?}",
            options.versions
        );
    }

    /// Two requests asking for the same options fingerprint alike however they spell
    /// them, and requests asking for different options fingerprint differently.
    #[test]
    fn the_fingerprint_is_decided_by_the_options() {
        let one = features(&["a", "b"]);
        let reordered = features(&["b", "a"]);
        let lifetime = RequestedEarlyAccess {
            ephemeral: Some("PT12H"),
            early_access: Some(&one),
            ..RequestedEarlyAccess::default()
        };
        let spelled_again = RequestedEarlyAccess {
            ephemeral: Some("PT12H"),
            early_access: Some(&reordered),
            ..RequestedEarlyAccess::default()
        };
        assert_eq!(
            fingerprint_early_access(&lifetime),
            fingerprint_early_access(&spelled_again),
            "case the same features in another order: expected one fingerprint"
        );

        let named = versions(&["MVR.2026.1"]);
        let distinct = [
            fingerprint_early_access(&RequestedEarlyAccess::default()),
            fingerprint_early_access(&lifetime),
            fingerprint_early_access(&RequestedEarlyAccess {
                ephemeral: Some("P3D"),
                early_access: Some(&one),
                ..RequestedEarlyAccess::default()
            }),
            fingerprint_early_access(&RequestedEarlyAccess {
                versions: Some(&named),
                ..RequestedEarlyAccess::default()
            }),
        ];
        for (left, right) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)] {
            assert_ne!(
                distinct[left], distinct[right],
                "case {left} against {right}: different requests must fingerprint \
                 differently"
            );
        }
    }

    /// The entries a create answered survive the ledger's string encoding, the
    /// absent member included.
    #[test]
    fn the_recorded_versions_round_trip() {
        let entries = vec![VersionEntryResponse {
            version: "MVR.2026.1".to_string(),
            action: VERSION_ACTION_DEFAULT.to_string(),
            status: VERSION_STATUS_IN_PROGRESS.to_string(),
            status_reason: None,
        }];
        let cases: [Option<Vec<VersionEntryResponse>>; 3] =
            [None, Some(Vec::new()), Some(entries)];
        for answered in cases {
            let encoded = encode_versions(answered.as_deref());
            let decoded = decode_versions(&encoded)
                .unwrap_or_else(|| panic!("case {answered:?}: {encoded:?} must decode"));
            assert_eq!(
                decoded.as_ref().map(Vec::len),
                answered.as_ref().map(Vec::len),
                "case {answered:?}: expected the same entries back out of {encoded:?}, \
                 got {decoded:?}"
            );
            assert_eq!(
                decoded
                    .unwrap_or_default()
                    .iter()
                    .map(|entry| entry.version.clone())
                    .collect::<Vec<String>>(),
                answered
                    .unwrap_or_default()
                    .iter()
                    .map(|entry| entry.version.clone())
                    .collect::<Vec<String>>(),
                "case the recorded versions: expected the versions back out of \
                 {encoded:?}"
            );
        }
        assert!(
            decode_versions("not an encoding this module wrote").is_none(),
            "case a string this module did not write: expected no entries"
        );
    }

    /// The status of a version's action follows the cluster's own status.
    #[test]
    fn the_version_action_status_follows_the_cluster_status() {
        let cases: [(&str, &str); 6] = [
            (STATUS_CREATING, VERSION_STATUS_IN_PROGRESS),
            (STATUS_UPDATING, VERSION_STATUS_IN_PROGRESS),
            (STATUS_PENDING_SETUP, VERSION_STATUS_PENDING_MULTI_REGION_SYNC),
            (STATUS_FAILED, VERSION_STATUS_FAILED),
            (crate::state::STATUS_ACTIVE, VERSION_STATUS_COMPLETE),
            (crate::state::STATUS_IDLE, VERSION_STATUS_COMPLETE),
        ];
        for (cluster_status, expected) in cases {
            let actual = version_action_status(cluster_status);
            assert_eq!(
                actual, expected,
                "case {cluster_status}: expected {expected}, got {actual}"
            );
        }
    }
}
