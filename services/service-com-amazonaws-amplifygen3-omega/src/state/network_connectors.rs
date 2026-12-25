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
//! transition it started and the connector reports `ACTIVE` from
//! [`NETWORK_CONNECTOR_SETTLE_SPAN`] onwards. The instant the transition comes due is
//! STORED and never slept on, so a read performs no transition of its own and two reads at
//! one instant agree.
//!
//! The `*_FAILED` values are the reasons a connector would carry a `StatusReason`; nothing
//! here fails, so nothing reports one.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

/// `NetworkConnectorStatus`'s value while a just-created connector is still being put in
/// place (`smithy_query shape=NetworkConnectorStatus`).
pub const NETWORK_CONNECTOR_STATUS_CREATING: &str = "CREATING";

/// `NetworkConnectorStatus`'s value for a connector that is in place: the state every
/// transition of this emulator settles into.
pub const NETWORK_CONNECTOR_STATUS_ACTIVE: &str = "ACTIVE";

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
    /// When it was last changed, absent while nothing has changed it since it was created
    /// — which is what `UpdatedAt` being optional while `CreatedAt` is `@required`
    /// allows (`smithy_query query="operation" operation="GetNetworkConnector"`).
    pub updated_at: Option<SystemTime>,
    /// The status the last write started, reported until [`Self::settled_at`].
    pub pending_status: String,
    /// The instant that transition settles at, from where the connector reports
    /// [`NETWORK_CONNECTOR_STATUS_ACTIVE`] ([`NETWORK_CONNECTOR_SETTLE_SPAN`]).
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
            // Nothing has changed the connector since this call created it.
            updated_at: None,
            pending_status: NETWORK_CONNECTOR_STATUS_CREATING.to_string(),
            settled_at: now + NETWORK_CONNECTOR_SETTLE_SPAN,
        }
    }

    /// The status a read reports at `now`: the transition the CLOCK owes — the one the
    /// last write started until [`Self::settled_at`], and `ACTIVE` from then on — never a
    /// transition a read performs.
    pub fn reported_status(&self, now: SystemTime) -> String {
        if now < self.settled_at {
            self.pending_status.clone()
        } else {
            NETWORK_CONNECTOR_STATUS_ACTIVE.to_string()
        }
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

/// The 404 clause for a name this account holds no network connector under, worded like
/// every other "not found" clause of this service ([`super::app_not_found_message`]): the
/// resource class, the name it was addressed by, and the fixed text. The name is its only
/// variable part.
pub fn network_connector_not_found_message(network_connector_name: &str) -> String {
    format!("Network connector with name '{network_connector_name}' not found")
}

/// The 409 clause for a create whose name a connector already holds: the name the request
/// carried, quoted, and the fixed text AWS words that conflict with
/// ([`super::app_exists_message`]).
pub fn network_connector_exists_message(network_connector_name: &str) -> String {
    format!("Network connector with name '{network_connector_name}' already exists")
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
                connector.updated_at, None,
                "case {case:?}: a connector nothing has changed has no update instant, got \
                 {:?}",
                connector.updated_at
            );
        }
    }
}
