// SPDX-License-Identifier: CC0-1.0

//! The NODES an appliance holds, as stored, and how a listing of them is paged.
//!
//! A node belongs to exactly one appliance — `ApplianceNodeListMember$ApplianceArn` is
//! `@required` — so the nodes live on the appliance record ([`Appliance::nodes`]) and every
//! answer about one is read out of there: a listing of an appliance's nodes and a read of one
//! node cannot disagree about an ARN, an address, a status or a timestamp, and a node is
//! released with the appliance that holds it.
//!
//! A node comes up OUT OF BAND: it registers itself with the appliance once the image this
//! service published for it is deployed and activated with the token the create minted. No
//! operation of this model registers one (which is why `VerifyNodes` takes node ARNs it
//! expects to exist already), so an appliance created through this API holds none, and a
//! listing of its nodes reports the empty collection the appliance really holds rather than
//! a node nothing brought up.

use super::*;

/// The resource type a node's ARN names:
/// `arn:aws:backup-external:<region>:<account>:appliance-node:<id>`, per `NodeArn`'s modelled
/// pattern
/// `^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance-node:[a-zA-Z0-9-]{36}$`.
pub const NODE_RESOURCE_TYPE: &str = "appliance-node";

/// The values `NodeManagementStatus` carries that this slice reaches
/// (`smithy_query(query="shape",shape="NodeManagementStatus")`: `PENDING_VERIFICATION |
/// PENDING_NODE_ADDITION | AVAILABLE | FAILED | UPDATING | DELETING | DELETED`).
///
/// `PENDING_VERIFICATION` is the status a node that has just registered itself stands in —
/// `VerifyNodes` "verifies the specified nodes, which must have a status of
/// `PENDING_VERIFICATION`" — so it is the status a node is recorded in.
pub const NODE_STATUS_PENDING_VERIFICATION: &str = "PENDING_VERIFICATION";
/// See [`NODE_STATUS_PENDING_VERIFICATION`]: the status a node stands in once it has been
/// verified and is being added to the appliance, which is what `VerifyNodes` reports back
/// ("Verifies the specified nodes [...] so that they can be added to the appliance. Returns
/// the updated management status of each node").
pub const NODE_STATUS_PENDING_NODE_ADDITION: &str = "PENDING_NODE_ADDITION";
/// See [`NODE_STATUS_PENDING_VERIFICATION`]: the status of a node that is up and serving.
pub const NODE_STATUS_AVAILABLE: &str = "AVAILABLE";
/// See [`NODE_STATUS_PENDING_VERIFICATION`]: the terminal status of a node's lifecycle.
pub const NODE_STATUS_DELETED: &str = "DELETED";

/// The ARN of the node `node_id` in `region`:
/// `arn:aws:backup-external:<region>:<account>:appliance-node:<id>`.
#[must_use]
pub fn node_arn(region: &str, node_id: &str) -> String {
    ::engine::emulator_arn(ARN_NAMESPACE, region, &format!("{NODE_RESOURCE_TYPE}:{node_id}"))
}

/// One appliance node, as stored.
///
/// Holds only what the node itself carries; what the node shares with the appliance it
/// belongs to — its `ApplianceArn` and the `EnvironmentType` the appliance runs in — is read
/// off that appliance when an answer is rendered ([`ApplianceNode::list_member`]), so the two
/// records cannot disagree about either.
#[derive(Debug, Clone)]
pub struct ApplianceNode {
    /// `NodeArn`: the ARN of the node, which every answer about it carries.
    pub arn: String,
    /// `IpAddress`, `@required`: the address the node reported when it came up.
    pub ip_address: String,
    /// `NodeManagementStatus`.
    pub management_status: String,
    /// `CreatedAt`.
    pub created_at: SystemTime,
    /// `DeletedAt`: set when the deletion of the node completes, and absent before.
    pub deleted_at: Option<SystemTime>,
    /// `SoftwareVersion`: the build this node runs, as it reported it, and `None` while it
    /// has reported none.
    pub software_version: Option<String>,
    /// The management-status transition the clock owes this node, if any — the same record
    /// the appliance's own transition is owed through ([`PendingTransition`]), so a node and
    /// the appliance holding it reach what they are owed by one rule.
    pub pending: Option<PendingTransition>,
}

impl ApplianceNode {
    /// A node that has just registered itself with its appliance at `now_at`.
    ///
    /// Recorded in [`NODE_STATUS_PENDING_VERIFICATION`], the status a node awaiting
    /// `VerifyNodes` stands in, with nothing deleted about it.
    #[must_use]
    pub fn registered(
        arn: String,
        ip_address: String,
        software_version: Option<String>,
        now_at: SystemTime,
    ) -> Self {
        Self {
            arn,
            ip_address,
            management_status: NODE_STATUS_PENDING_VERIFICATION.to_string(),
            created_at: now_at,
            deleted_at: None,
            software_version,
            // A node that has just come up is owed nothing: it stands in
            // `PENDING_VERIFICATION` until a caller verifies it.
            pending: None,
        }
    }

    /// Whether this node is one `VerifyNodes` may verify: the operation "verifies the
    /// specified nodes, which must have a status of `PENDING_VERIFICATION`".
    #[must_use]
    pub fn awaits_verification(&self) -> bool {
        self.management_status == NODE_STATUS_PENDING_VERIFICATION
    }

    /// Verify this node: it is being added to the appliance as of this call
    /// ([`NODE_STATUS_PENDING_NODE_ADDITION`]), and the clock owes it
    /// [`NODE_STATUS_AVAILABLE`] a span later — the wait for the addition to complete.
    pub fn verify(&mut self, now: Instant, now_at: SystemTime) {
        self.management_status = NODE_STATUS_PENDING_NODE_ADDITION.to_string();
        self.pending = Some(PendingTransition::due_after_span(
            NODE_STATUS_AVAILABLE,
            now,
            now_at,
        ));
    }

    /// Materialise the management-status transition the clock already owes this node by
    /// `now`, if any — the node's half of [`Appliance::settle`], which is what calls it, so
    /// every read of a node reports it as of NOW.
    pub fn settle(&mut self, now: Instant) {
        let Some(owed) = self.pending.as_ref().filter(|owed| now >= owed.due) else {
            return;
        };
        let reached = owed.status.clone();
        let reached_at = owed.due_at;
        self.pending = None;
        self.management_status = reached;
        // The deletion of a node completed at the instant it fell due, not at the instant
        // some later call materialised it.
        if self.management_status == NODE_STATUS_DELETED {
            self.deleted_at = Some(reached_at);
        }
    }

    /// `HealthStatus`: the health a node reports.
    ///
    /// A node that is not up yet, or that is on its way out, has reported nothing, which is
    /// what `UNKNOWN` says; one that is up reports `HEALTHY`. Derived from the node's own
    /// lifecycle rather than stored — the same rule [`Appliance::health_status`] follows for
    /// the appliance, over the same vocabulary (`NodeHealthStatus` carries `UNKNOWN |
    /// HEALTHY | WARNING | CRITICAL`) — so every read of one node agrees about it.
    #[must_use]
    pub fn health_status(&self) -> &'static str {
        if self.management_status == NODE_STATUS_AVAILABLE {
            HEALTH_HEALTHY
        } else {
            HEALTH_UNKNOWN
        }
    }

    /// This record as `GetNode`'s answer, for the `appliance` that holds it.
    ///
    /// Every member it shares with a `ListNodes` entry is read off the same two records, by
    /// the same rules ([`ApplianceNode::list_member`]), so a read of one node and a listing
    /// of the appliance's nodes cannot disagree about any of them.
    #[must_use]
    pub fn get_output(&self, appliance: &Appliance) -> GetNodeOutput {
        GetNodeOutput {
            appliance_arn: appliance.arn.clone(),
            node_arn: self.arn.clone(),
            ip_address: self.ip_address.clone(),
            environment_type: appliance.environment_type.clone(),
            node_management_status: self.management_status.clone(),
            health_status: Some(self.health_status().to_string()),
            // Nothing raises a notification about a node in this slice, so there are none to
            // report rather than an empty list — as the listing's own entry does.
            notifications: None,
            created_at: timestamp(self.created_at),
            deleted_at: self.deleted_at.map(timestamp),
            software_version: self.software_version.clone(),
            // Nothing tags a NODE in this slice: the appliance is the only resource the tag
            // plane resolves ([`ComAmazonawsBackupexternalBackupexternalState::resource_tags`]),
            // so a node holds no tags to report rather than an empty map.
            tags: None,
        }
    }

    /// This record as one entry of `VerifyNodes`' answer: the node and the management status
    /// it stands in once the call has been served.
    #[must_use]
    pub fn verified_member(&self) -> VerifiedApplianceNodeListMember {
        VerifiedApplianceNodeListMember {
            node_arn: self.arn.clone(),
            node_management_status: self.management_status.clone(),
        }
    }

    /// This record as one entry of a `ListNodes` page, for the `appliance` that holds it.
    #[must_use]
    pub fn list_member(&self, appliance: &Appliance) -> ApplianceNodeListMember {
        ApplianceNodeListMember {
            appliance_arn: appliance.arn.clone(),
            node_arn: self.arn.clone(),
            ip_address: self.ip_address.clone(),
            // A node runs in the environment its appliance runs in: the member is
            // documented identically on both ("The environment in which the appliance
            // runs"), so it is read off the appliance rather than held twice.
            environment_type: appliance.environment_type.clone(),
            node_management_status: self.management_status.clone(),
            health_status: Some(self.health_status().to_string()),
            // Nothing raises a notification about a node in this slice, so there are none
            // to report rather than an empty list — as the appliance's own read does.
            notifications: None,
            created_at: timestamp(self.created_at),
            deleted_at: self.deleted_at.map(timestamp),
            software_version: self.software_version.clone(),
        }
    }
}

impl Appliance {
    /// The node `node_arn` names among the nodes this appliance holds, or `None` when it
    /// holds no such node.
    ///
    /// A node belongs to exactly one appliance, so a node ARN resolves against THAT
    /// appliance's collection and against no other: an ARN naming a node of another
    /// appliance, of another Region or one nothing ever brought up all resolve to nothing
    /// here.
    #[must_use]
    pub fn node(&self, node_arn: &str) -> Option<&ApplianceNode> {
        self.nodes.iter().find(|node| node.arn == node_arn)
    }
}

impl ComAmazonawsBackupexternalBackupexternalState {
    /// One page of the nodes the appliance `appliance_arn` holds in `region`, in the order
    /// they came up, resuming after the node a previous page ended on.
    ///
    /// The second member is the `NextToken` for the page after this one, and is present only
    /// while nodes of the same appliance remain — a page that exhausted them ends the
    /// listing. An appliance this emulator holds no record of pages nothing; the operation
    /// addressed by its ARN refuses the request before it gets here.
    #[must_use]
    pub fn page_nodes(
        &self,
        region: &str,
        appliance_arn: &str,
        resume_after: Option<&str>,
        page_size: usize,
    ) -> (Vec<ApplianceNodeListMember>, Option<String>) {
        let Some(appliance) = self.appliance(region, appliance_arn) else {
            return (Vec::new(), None);
        };
        let mut members = Vec::new();
        let mut next_token = None;
        let mut skipping = resume_after.is_some();
        let mut last_included: Option<&str> = None;
        for node in &appliance.nodes {
            if skipping {
                skipping = Some(node.arn.as_str()) != resume_after;
                continue;
            }
            if members.len() >= page_size {
                // At least one more node of this appliance remains, so hand back a cursor
                // that resumes exactly where this page ended.
                next_token = last_included
                    .map(|cursor| self.page_token_in(&node_list_scope(region, appliance_arn), cursor));
                break;
            }
            members.push(node.list_member(appliance));
            last_included = Some(&node.arn);
        }
        (members, next_token)
    }

    /// The node a `NextToken` resumes a listing of `appliance_arn`'s nodes after, or `None`
    /// for any value THAT listing did not issue: one minted for another sequence — another
    /// appliance's nodes, another Region's, or the Region's appliances — and one naming a
    /// node the appliance no longer holds.
    #[must_use]
    pub fn resume_node_cursor(
        &self,
        region: &str,
        appliance_arn: &str,
        token: &str,
    ) -> Option<String> {
        let arn = self.cursor_in(&node_list_scope(region, appliance_arn), token)?;
        self.appliance(region, appliance_arn)?
            .nodes
            .iter()
            .any(|node| node.arn == arn)
            .then_some(arn)
    }
}

/// The sequence a cursor of a node listing names a position in: ONE appliance's nodes, as the
/// one digest a cursor carries it by ([`::service_common::page_tokens::scope_digest`]).
///
/// Scoped by the appliance as well as the Region, so a token minted for one appliance's nodes
/// names no page of another's — and none of the Region's appliances either, which is a
/// different sequence under a different scope.
#[must_use]
fn node_list_scope(region: &str, appliance_arn: &str) -> String {
    scope_digest(&format!("nodes?region={region}&appliance={appliance_arn}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the statuses and the health vocabulary this module names a node by are the
    /// model's own.
    #[test]
    fn the_named_node_statuses_are_the_modelled_ones() {
        for status in [NODE_STATUS_PENDING_VERIFICATION, NODE_STATUS_AVAILABLE] {
            assert!(
                crate::ops::types::NODE_MANAGEMENT_STATUS_VALUES.contains(&status),
                "the model's management-status vocabulary must carry {status:?}, it carries \
                 {:?}",
                crate::ops::types::NODE_MANAGEMENT_STATUS_VALUES
            );
        }
        for health in [HEALTH_HEALTHY, HEALTH_UNKNOWN] {
            assert!(
                crate::ops::types::NODE_HEALTH_STATUS_VALUES.contains(&health),
                "the model's node-health vocabulary must carry {health:?}, it carries {:?}",
                crate::ops::types::NODE_HEALTH_STATUS_VALUES
            );
        }
    }

    /// RULE: a node reports `HEALTHY` while it is up and `UNKNOWN` in every other status.
    ///
    /// The rows span the whole modelled vocabulary, so a status added to the model is
    /// covered too.
    #[test]
    fn a_node_reports_healthy_only_while_it_is_up() {
        for status in crate::ops::types::NODE_MANAGEMENT_STATUS_VALUES {
            let node = ApplianceNode {
                management_status: (*status).to_string(),
                ..ApplianceNode::registered(
                    node_arn(DEFAULT_REGION, "11111111-2222-3333-4444-555555555555"),
                    "10.0.0.4".to_string(),
                    None,
                    SystemTime::UNIX_EPOCH,
                )
            };
            let expected = if *status == NODE_STATUS_AVAILABLE {
                HEALTH_HEALTHY
            } else {
                HEALTH_UNKNOWN
            };
            assert_eq!(
                node.health_status(),
                expected,
                "case {status:?}: expected {expected}, got {}",
                node.health_status()
            );
        }
    }
}
