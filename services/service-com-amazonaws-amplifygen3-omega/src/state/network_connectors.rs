// SPDX-License-Identifier: CC0-1.0

//! The network connectors this account holds: what `CreateNetworkConnector` stores and
//! what `GetNetworkConnector` reports.
//!
//! A network connector "provides a Gen 3 app with access to a virtual private cloud
//! (VPC)" (`smithy_query query="operation" operation="CreateNetworkConnector"`) and is
//! addressed by its own name rather than through an app
//! (`GET /network-connectors/{NetworkConnectorName}`), so the connectors are a root of
//! this service's store beside the apps, keyed by the name each is addressed by. A
//! `BTreeMap` for the same reason as the apps: one total order for a listing to walk and
//! for a continuation token to resume in.
//!
//! ## The status a read reports
//!
//! `NetworkConnectorStatus` carries `CREATING`, `UPDATING` and `DELETING` beside the
//! settled `ACTIVE` (`smithy_query shape=NetworkConnectorStatus`), so a write is work the
//! service does AFTER the call returns rather than within it: the write reports the
//! transition it started and the connector reports the state that transition settles into
//! from [`NETWORK_CONNECTOR_SETTLE_SPAN`] onwards. The instant the transition comes due is
//! STORED and never slept on, so a read performs no transition of its own and two reads at
//! one instant agree.
//!
//! A delete is such a transition too: the connector reports `DELETING` while it is being
//! taken away and is GONE from then on ([`NetworkConnector::exists`]), so every read of its
//! name reports it was not found and the name is free for another create. The record a
//! settled delete leaves behind is dropped by the next write that walks the connectors
//! ([`super::ComAmazonawsAmplifygen3OmegaState::reclaim_deleted_network_connectors`]),
//! which is also what keeps [`MAX_NETWORK_CONNECTORS`] a bound on what is stored.
//!
//! ## The instant a read reports
//!
//! `GetNetworkConnector` reports `CreatedAt` beside `UpdatedAt`, "the time at which the
//! network connector was last updated" (`smithy_query query="operation"
//! operation="GetNetworkConnector"`): recorded behavior reports it for a connector nothing
//! has changed since it was created too, whose last write IS its create, so
//! [`NetworkConnector::updated_at`] is stamped by every write including the create.
//!
//! The `*_FAILED` values are the reasons a connector would carry a `StatusReason`; nothing
//! here fails, so nothing reports one.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

/// `NetworkConnectorStatus`'s value while a just-created connector is still being put in
/// place (`smithy_query shape=NetworkConnectorStatus`).
pub const NETWORK_CONNECTOR_STATUS_CREATING: &str = "CREATING";

/// `NetworkConnectorStatus`'s value for a connector that is in place: the state a create
/// and an update settle into.
pub const NETWORK_CONNECTOR_STATUS_ACTIVE: &str = "ACTIVE";

/// `NetworkConnectorStatus`'s value while a written change is being applied to a connector
/// that is already in place.
pub const NETWORK_CONNECTOR_STATUS_UPDATING: &str = "UPDATING";

/// `NetworkConnectorStatus`'s value while a connector is being taken away, up to the
/// instant this account stops holding it at all.
pub const NETWORK_CONNECTOR_STATUS_DELETING: &str = "DELETING";

/// How long after the call that starts it a network connector transition takes to settle.
///
/// A CHOSEN span, not an AWS-documented one, picked like
/// [`super::access_control::ACCESS_CONTROL_SETTLE_SPAN`]: long enough that a caller
/// reading the connector straight after writing it still sees the transition it started,
/// short enough that a caller polling for `ACTIVE` is not kept waiting. Stored as an
/// instant and never slept on.
pub const NETWORK_CONNECTOR_SETTLE_SPAN: Duration = Duration::from_secs(3);

/// The most network connectors this emulator stores.
///
/// A MEMORY BOUND, not an AWS quota, for the reason [`super::MAX_APPS`] states:
/// `CreateNetworkConnector` is reachable by any caller and stores a caller-sized record
/// (subnets, security groups, a role and tags) per call. Past it the create answers its
/// own modelled `ServiceQuotaExceededException` (HTTP 402).
pub const MAX_NETWORK_CONNECTORS: usize = 50;

/// The transition the last write started, which is what decides the status a read reports
/// before that write has settled and what the connector becomes once it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkConnectorTransition {
    /// `CreateNetworkConnector` put the connector in place.
    Creating,
    /// `UpdateNetworkConnector` changed it.
    Updating,
    /// `DeleteNetworkConnector` is taking it away, after which this account holds none
    /// under its name.
    Deleting,
}

impl NetworkConnectorTransition {
    /// The status a connector reports while this transition is still under way.
    fn in_progress_status(self) -> &'static str {
        match self {
            Self::Creating => NETWORK_CONNECTOR_STATUS_CREATING,
            Self::Updating => NETWORK_CONNECTOR_STATUS_UPDATING,
            Self::Deleting => NETWORK_CONNECTOR_STATUS_DELETING,
        }
    }

    /// The status a connector reports once this transition has settled.
    ///
    /// A settled delete leaves no connector to report a status at all
    /// ([`NetworkConnector::exists`]), so its value here is reported by nothing: `DELETING`
    /// is what the connector reported up to that instant.
    fn settled_status(self) -> &'static str {
        match self {
            Self::Creating | Self::Updating => NETWORK_CONNECTOR_STATUS_ACTIVE,
            Self::Deleting => NETWORK_CONNECTOR_STATUS_DELETING,
        }
    }
}

/// One network connector, as the operations that read it report it.
#[derive(Debug, Clone)]
pub struct NetworkConnector {
    /// The name this connector is addressed by, and the key it is stored under.
    pub network_connector_name: String,
    /// The ARN minted for it when it was created, from [`network_connector_arn`].
    pub network_connector_arn: String,
    /// "The IDs of the subnets for the network connector", in the order the request that
    /// last stated them stated them: the list is what the caller sent, not a set this
    /// service reorders.
    pub subnet_ids: Vec<String>,
    /// "The IDs of the security groups for the network connector", in the order the
    /// request that last stated them stated them.
    pub security_group_ids: Vec<String>,
    /// "The Amazon Resource Name (ARN) of the IAM role for the network connector".
    pub network_connector_role_arn: String,
    /// The tags the create stored, which the tagging surface reports under
    /// [`Self::network_connector_arn`].
    pub tags: BTreeMap<String, String>,
    /// When the connector was created.
    pub created_at: SystemTime,
    /// When the connector was last written: the instant of the create until a write
    /// changes it, and the instant of that write from then on.
    ///
    /// "The time at which the network connector was last updated"
    /// (`smithy_query query="operation" operation="GetNetworkConnector"`), which a
    /// connector nothing has changed since it was created has too: its create is the last
    /// write it carries.
    pub updated_at: SystemTime,
    /// The transition the last write started, reported until [`Self::settled_at`].
    pub transition: NetworkConnectorTransition,
    /// The instant that transition settles at, from where the connector reports the state
    /// it settles into ([`NETWORK_CONNECTOR_SETTLE_SPAN`]).
    pub settled_at: SystemTime,
}

impl NetworkConnector {
    /// The connector `CreateNetworkConnector` puts in place at `now`.
    pub fn created(
        network_connector_name: String,
        network_connector_arn: String,
        subnet_ids: Vec<String>,
        security_group_ids: Vec<String>,
        network_connector_role_arn: String,
        tags: BTreeMap<String, String>,
        now: SystemTime,
    ) -> Self {
        Self {
            network_connector_name,
            network_connector_arn,
            subnet_ids,
            security_group_ids,
            network_connector_role_arn,
            tags,
            created_at: now,
            // The create is the last write the connector carries until another one
            // changes it.
            updated_at: now,
            transition: NetworkConnectorTransition::Creating,
            settled_at: now + NETWORK_CONNECTOR_SETTLE_SPAN,
        }
    }

    /// The status a read reports at `now`: the transition the CLOCK owes — the one the
    /// last write started until [`Self::settled_at`], and the state it settles into from
    /// then on — never a transition a read performs.
    pub fn reported_status(&self, now: SystemTime) -> String {
        if now < self.settled_at {
            self.transition.in_progress_status()
        } else {
            self.transition.settled_status()
        }
        .to_string()
    }

    /// Whether this account still holds the connector at `now`: a settled delete has taken
    /// it away, so every read and every write addresses it only while this holds.
    pub fn exists(&self, now: SystemTime) -> bool {
        self.transition != NetworkConnectorTransition::Deleting || now < self.settled_at
    }

    /// Whether a delete of this connector is already under way, which is what makes a
    /// repeat of that delete a RETRY of the one request rather than a second one.
    pub fn is_deleting(&self) -> bool {
        self.transition == NetworkConnectorTransition::Deleting
    }

    /// Apply `UpdateNetworkConnector` at `now`: a member the request states replaces the
    /// one stored, and a member it leaves out keeps the stored value — the connector is
    /// addressed as one resource and the request states a change to it, so an unstated
    /// member states no change.
    ///
    /// The change is work the service does after the call returns, so the connector reports
    /// `UPDATING` until [`NETWORK_CONNECTOR_SETTLE_SPAN`] has passed, and `UpdatedAt` is the
    /// instant of this write from then on.
    pub fn update(
        &mut self,
        subnet_ids: Option<Vec<String>>,
        security_group_ids: Option<Vec<String>>,
        network_connector_role_arn: Option<String>,
        now: SystemTime,
    ) {
        if let Some(subnet_ids) = subnet_ids {
            self.subnet_ids = subnet_ids;
        }
        if let Some(security_group_ids) = security_group_ids {
            self.security_group_ids = security_group_ids;
        }
        if let Some(network_connector_role_arn) = network_connector_role_arn {
            self.network_connector_role_arn = network_connector_role_arn;
        }
        self.updated_at = now;
        self.transition = NetworkConnectorTransition::Updating;
        self.settled_at = now + NETWORK_CONNECTOR_SETTLE_SPAN;
    }

    /// Apply `DeleteNetworkConnector` at `now`: the connector reports `DELETING` until the
    /// span taking it away has passed, and this account holds none under its name from then
    /// on ([`Self::exists`]).
    pub fn delete(&mut self, now: SystemTime) {
        self.updated_at = now;
        self.transition = NetworkConnectorTransition::Deleting;
        self.settled_at = now + NETWORK_CONNECTOR_SETTLE_SPAN;
    }
}

/// The ARN of the network connector named `network_connector_name`:
/// `arn:aws:amplifygen3:<region>:<account>:network-connector/<NetworkConnectorName>`.
///
/// The form the model's own pattern describes:
/// `^arn:(aws|aws-cn|aws-us-gov):amplifygen3:[a-z0-9-]+:[0-9]{12}:network-connector/[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?$`
/// (`smithy_query shape=NetworkConnectorArn`).
pub fn network_connector_arn(region: &str, network_connector_name: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_SERVICE,
        region,
        &format!("network-connector/{network_connector_name}"),
    )
}

/// The 404 clause for a name this account holds no network connector under — never
/// created, or deleted since.
///
/// Recorded behavior: the sentence names the resource class, quotes the name the request
/// carried and ends with the state it reports, and the name is its only variable part.
pub fn network_connector_not_found_message(network_connector_name: &str) -> String {
    format!("Network connector '{network_connector_name}' not found")
}

/// The 409 clause for a create whose name a connector already holds.
///
/// Recorded behavior: worded like the not-found clause beside it — the resource class, the
/// name the request carried, quoted, and the state that conflicts with it.
pub fn network_connector_exists_message(network_connector_name: &str) -> String {
    format!("Network connector '{network_connector_name}' already exists")
}

/// The 409 clause for a write addressing a connector a delete is already taking away: a
/// change to it would be a change to a resource that is on its way out, which is the state
/// the request conflicts with. Worded like the clauses beside it.
pub fn network_connector_deleting_message(network_connector_name: &str) -> String {
    format!("Network connector '{network_connector_name}' is being deleted")
}

/// The 402 clause for a create [`MAX_NETWORK_CONNECTORS`] stops, worded like
/// [`super::too_many_apps_message`].
pub fn too_many_network_connectors_message() -> String {
    format!(
        "This account holds the maximum of {MAX_NETWORK_CONNECTORS} network connectors. \
         Delete one before creating another."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant every case below starts from.
    fn start() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    /// One connector and the instants a read of it is taken at.
    struct StatusRow {
        case: &'static str,
        /// How far past the create the read is taken.
        at: Duration,
        expected: &'static str,
    }

    /// RULE: the status a read reports is the transition the clock owes — `CREATING`
    /// until the span putting the connector in place has passed, and `ACTIVE` from then
    /// on — and reading it performs no transition of its own.
    ///
    /// The rows differ along what the rule generalises over: which side of the settling
    /// instant the read is taken on.
    #[test]
    fn a_reported_status_is_the_transition_the_clock_owes() {
        let created_at = start();
        let rows = [
            StatusRow {
                case: "the instant of the create",
                at: Duration::ZERO,
                expected: NETWORK_CONNECTOR_STATUS_CREATING,
            },
            StatusRow {
                case: "one millisecond before the span is up",
                at: NETWORK_CONNECTOR_SETTLE_SPAN - Duration::from_millis(1),
                expected: NETWORK_CONNECTOR_STATUS_CREATING,
            },
            StatusRow {
                case: "the instant the span is up",
                at: NETWORK_CONNECTOR_SETTLE_SPAN,
                expected: NETWORK_CONNECTOR_STATUS_ACTIVE,
            },
            StatusRow {
                case: "long after the span is up",
                at: NETWORK_CONNECTOR_SETTLE_SPAN + Duration::from_secs(3_600),
                expected: NETWORK_CONNECTOR_STATUS_ACTIVE,
            },
        ];

        let connector = NetworkConnector::created(
            "vpc-access".to_string(),
            network_connector_arn("us-east-1", "vpc-access"),
            vec!["subnet-0123456789abcdef0".to_string()],
            vec!["sg-0123456789abcdef0".to_string()],
            "arn:aws:iam::000000000000:role/vpc-access".to_string(),
            BTreeMap::new(),
            created_at,
        );

        for row in rows {
            let case = row.case;
            let expected = row.expected;
            let reported = connector.reported_status(created_at + row.at);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected}, got {reported:?}"
            );
            // A read is a read: the record it reported from is unchanged by it, so the
            // status at the instant of the create is still what it was.
            let at_create = connector.reported_status(created_at);
            assert_eq!(
                at_create, NETWORK_CONNECTOR_STATUS_CREATING,
                "case {case:?}: a read must not move the connector's status, got \
                 {at_create:?} at the instant of the create"
            );
        }
    }

    /// RULE: a create stores what the request stated, in the order it stated it, and the
    /// connector it stores reports no update instant until something changes it.
    #[test]
    fn a_create_stores_what_the_request_stated() {
        let created_at = start();
        // Rows differ along the size of each list, which the rule generalises over: one
        // entry, several, and the most `SubnetIdList`/`SecurityGroupIdList` allow
        // (`@length(max: 16)` and `@length(max: 5)`).
        let rows: [(&str, usize, usize); 3] = [
            ("one of each", 1, 1),
            ("several of each", 3, 2),
            ("the most each list allows", 16, 5),
        ];
        for (case, subnets, groups) in rows {
            let subnet_ids: Vec<String> = (0..subnets)
                .map(|index| format!("subnet-{index:017}"))
                .collect();
            let security_group_ids: Vec<String> =
                (0..groups).map(|index| format!("sg-{index:017}")).collect();
            let connector = NetworkConnector::created(
                "vpc-access".to_string(),
                network_connector_arn("eu-west-1", "vpc-access"),
                subnet_ids.clone(),
                security_group_ids.clone(),
                "arn:aws:iam::000000000000:role/vpc-access".to_string(),
                BTreeMap::from([("team".to_string(), "web".to_string())]),
                created_at,
            );

            assert_eq!(
                connector.subnet_ids, subnet_ids,
                "case {case:?}: expected the subnets the request stated, got {:?}",
                connector.subnet_ids
            );
            assert_eq!(
                connector.security_group_ids, security_group_ids,
                "case {case:?}: expected the security groups the request stated, got {:?}",
                connector.security_group_ids
            );
            assert_eq!(
                connector.created_at, created_at,
                "case {case:?}: a create must record when it created the connector"
            );
            assert_eq!(
                connector.updated_at, created_at,
                "case {case:?}: the create is the last write the connector carries, got {:?}",
                connector.updated_at
            );
        }
    }

    /// A connector created at [`start`], for a case about to write to it.
    fn connector() -> NetworkConnector {
        NetworkConnector::created(
            "vpc-access".to_string(),
            network_connector_arn("us-east-1", "vpc-access"),
            vec!["subnet-0123456789abcdef0".to_string()],
            vec!["sg-0123456789abcdef0".to_string()],
            "arn:aws:iam::000000000000:role/vpc-access".to_string(),
            BTreeMap::new(),
            start(),
        )
    }

    /// One write, the status the connector reports on either side of the instant that write
    /// settles at, and whether this account still holds it once it has.
    struct WriteRow {
        case: &'static str,
        /// The write the row makes, after the connector has been created.
        write: fn(&mut NetworkConnector, SystemTime),
        in_progress: &'static str,
        settled: &'static str,
        /// Whether the connector is still held once the write has settled.
        still_held: bool,
    }

    /// The writes every case below makes: the rows differ along which write started the
    /// transition.
    fn write_rows() -> [WriteRow; 3] {
        [
            WriteRow {
                case: "a create",
                write: |_connector, _now| {},
                in_progress: NETWORK_CONNECTOR_STATUS_CREATING,
                settled: NETWORK_CONNECTOR_STATUS_ACTIVE,
                still_held: true,
            },
            WriteRow {
                case: "an update",
                write: |connector, now| connector.update(None, None, None, now),
                in_progress: NETWORK_CONNECTOR_STATUS_UPDATING,
                settled: NETWORK_CONNECTOR_STATUS_ACTIVE,
                still_held: true,
            },
            WriteRow {
                case: "a delete",
                write: NetworkConnector::delete,
                in_progress: NETWORK_CONNECTOR_STATUS_DELETING,
                settled: NETWORK_CONNECTOR_STATUS_DELETING,
                still_held: false,
            },
        ]
    }

    /// RULE: the status a read reports is the transition the clock owes — the write's own
    /// transition until the span settling it has passed, and the state it settles into from
    /// then on — and a settled delete leaves this account holding no connector under that
    /// name at all.
    ///
    /// The rows differ along what the rule generalises over: which write started the
    /// transition, and which side of the settling instant the read is taken on.
    #[test]
    fn a_write_settles_into_the_state_the_clock_owes() {
        let written_at = start();
        for row in write_rows() {
            let case = row.case;
            let mut connector = connector();
            (row.write)(&mut connector, written_at);

            // Every instant up to the settling one reports the transition itself, and the
            // connector is held throughout it.
            for at in [
                Duration::ZERO,
                NETWORK_CONNECTOR_SETTLE_SPAN - Duration::from_millis(1),
            ] {
                let reported = connector.reported_status(written_at + at);
                assert_eq!(
                    reported, row.in_progress,
                    "case {case:?}: expected {} {at:?} into the span, got {reported:?}",
                    row.in_progress
                );
                assert!(
                    connector.exists(written_at + at),
                    "case {case:?}: the connector is still held {at:?} into the span"
                );
            }

            // From the settling instant on it reports the state the write settles into, and
            // a settled delete leaves nothing held.
            for at in [
                NETWORK_CONNECTOR_SETTLE_SPAN,
                NETWORK_CONNECTOR_SETTLE_SPAN + Duration::from_secs(3_600),
            ] {
                let reported = connector.reported_status(written_at + at);
                assert_eq!(
                    reported, row.settled,
                    "case {case:?}: expected {} {at:?} past the write, got {reported:?}",
                    row.settled
                );
                assert_eq!(
                    connector.exists(written_at + at),
                    row.still_held,
                    "case {case:?}: expected still_held={} {at:?} past the write, got {}",
                    row.still_held,
                    connector.exists(written_at + at)
                );
            }

            // A read performs no transition of its own: the record still reports what it
            // did at the instant of the write.
            let at_write = connector.reported_status(written_at);
            assert_eq!(
                at_write, row.in_progress,
                "case {case:?}: a read must not move the connector, got {at_write:?} at the \
                 instant of the write"
            );
        }
    }

    /// One write, and whether it records its own instant as the connector's last.
    struct StampRow {
        case: &'static str,
        write: fn(&mut NetworkConnector, SystemTime),
        /// Whether the write records the instant it was made.
        records_the_instant: bool,
    }

    /// RULE: a connector records when it was last written — the instant of its create
    /// until a write changes it, and the instant of that write from then on — which is
    /// what `UpdatedAt` reports (`smithy_query query="operation"
    /// operation="GetNetworkConnector"`).
    ///
    /// The rows differ along which write was made, which is what the rule generalises over.
    #[test]
    fn a_change_records_the_instant_it_was_made() {
        let written_at = start() + Duration::from_secs(90);
        let rows = [
            StampRow {
                case: "no write at all",
                write: |_connector, _now| {},
                records_the_instant: false,
            },
            StampRow {
                case: "an update",
                write: |connector, now| connector.update(None, None, None, now),
                records_the_instant: true,
            },
            StampRow {
                case: "a delete",
                write: NetworkConnector::delete,
                records_the_instant: true,
            },
        ];
        for row in rows {
            let case = row.case;
            // A write records its own instant; with no write at all the connector still
            // carries the instant of the create that is its last write.
            let expected = if row.records_the_instant {
                written_at
            } else {
                start()
            };
            let mut connector = connector();
            (row.write)(&mut connector, written_at);
            assert_eq!(
                connector.updated_at, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                connector.updated_at
            );
        }
    }

    /// One update, by the members the request states.
    struct UpdateRow {
        case: &'static str,
        subnet_ids: Option<Vec<String>>,
        security_group_ids: Option<Vec<String>>,
        network_connector_role_arn: Option<String>,
    }

    /// RULE: an update states a change to the members it names and no change to the members
    /// it leaves out.
    ///
    /// The rows differ along which of the three optional members the request states, which
    /// is what the rule generalises over.
    #[test]
    fn an_update_changes_only_the_members_it_states() {
        let stored = connector();
        let other_subnets = vec!["subnet-00000000000000001".to_string()];
        let other_groups = vec![
            "sg-00000000000000001".to_string(),
            "sg-00000000000000002".to_string(),
        ];
        let other_role = "arn:aws:iam::000000000000:role/other".to_string();
        let rows = [
            UpdateRow {
                case: "nothing stated",
                subnet_ids: None,
                security_group_ids: None,
                network_connector_role_arn: None,
            },
            UpdateRow {
                case: "only the subnets",
                subnet_ids: Some(other_subnets.clone()),
                security_group_ids: None,
                network_connector_role_arn: None,
            },
            UpdateRow {
                case: "only the security groups",
                subnet_ids: None,
                security_group_ids: Some(other_groups.clone()),
                network_connector_role_arn: None,
            },
            UpdateRow {
                case: "every member at once",
                subnet_ids: Some(other_subnets.clone()),
                security_group_ids: Some(other_groups.clone()),
                network_connector_role_arn: Some(other_role.clone()),
            },
        ];
        for row in rows {
            let case = row.case;
            let mut connector = stored.clone();
            let expected_subnets = row
                .subnet_ids
                .clone()
                .unwrap_or_else(|| stored.subnet_ids.clone());
            let expected_groups = row
                .security_group_ids
                .clone()
                .unwrap_or_else(|| stored.security_group_ids.clone());
            let expected_role = row
                .network_connector_role_arn
                .clone()
                .unwrap_or_else(|| stored.network_connector_role_arn.clone());
            connector.update(
                row.subnet_ids,
                row.security_group_ids,
                row.network_connector_role_arn,
                start() + Duration::from_secs(5),
            );

            assert_eq!(
                connector.subnet_ids, expected_subnets,
                "case {case:?}: expected {expected_subnets:?}, got {:?}",
                connector.subnet_ids
            );
            assert_eq!(
                connector.security_group_ids, expected_groups,
                "case {case:?}: expected {expected_groups:?}, got {:?}",
                connector.security_group_ids
            );
            assert_eq!(
                connector.network_connector_role_arn, expected_role,
                "case {case:?}: expected {expected_role:?}, got {:?}",
                connector.network_connector_role_arn
            );
            assert_eq!(
                connector.created_at, stored.created_at,
                "case {case:?}: an update changes the one connector, so it keeps the instant \
                 it was created at"
            );
        }
    }

    /// RULE: a refusal about a network connector names the resource class, quotes the name
    /// the request carried and ends with the state it reports; the name is its only variable
    /// part.
    ///
    /// The rows differ along the form of the name, which the rule generalises over: one
    /// character, hyphens, underscores and the longest `NetworkConnectorName` allows
    /// (`@length(min: 1, max: 64)`).
    #[test]
    fn a_refusal_quotes_the_name_the_request_carried() {
        let names = ["a", "vpc-access-west", "vpc_access_2", &"n".repeat(64)];
        for name in names {
            for (clause, message, fixed) in [
                (
                    "not found",
                    network_connector_not_found_message(name),
                    format!("Network connector '{name}' not found"),
                ),
                (
                    "already exists",
                    network_connector_exists_message(name),
                    format!("Network connector '{name}' already exists"),
                ),
                (
                    "being deleted",
                    network_connector_deleting_message(name),
                    format!("Network connector '{name}' is being deleted"),
                ),
            ] {
                assert_eq!(
                    message, fixed,
                    "case {clause:?} for {name:?}: expected {fixed:?}, got {message:?}"
                );
            }
        }
    }
}
