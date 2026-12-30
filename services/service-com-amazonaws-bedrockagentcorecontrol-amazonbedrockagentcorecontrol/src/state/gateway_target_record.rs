// SPDX-License-Identifier: CC0-1.0

//! One gateway TARGET as this service stores it: everything the create persisted, the
//! clock-owed transition a write of what the target serves arms, and the envelopes every
//! operation that reports a target renders off that one record.
//!
//! Split out of [`crate::state`] so the record a gateway's children are read from lives
//! beside the readings that are about it ([`super::gateway_target_credentials`],
//! [`super::gateway_target_synchronization`], [`super::gateway_target_tool_discovery`]);
//! re-exported from there, so a handler still names `crate::state::GatewayTargetRecord`.

use super::*;

/// The modelled conflict a write of a gateway TARGET owes when the gateway already holds a
/// target under the name the request carried.
///
/// "The name must be unique within the gateway" (`smithy_query(query="operation",
/// operation="CreateGatewayTarget")` on `name`), so a second target under one name is
/// refused rather than stored: a gateway holding two targets with one name is a gateway no
/// read could tell apart, and the tools of each are addressed by that name. Fixed text: the
/// lead `A target with name '` and the tail `' already exists in this gateway`; the only
/// variable part is the name the REQUEST asked for. Nothing about the target that already
/// holds the name is disclosed — the id this service minted for it is a value the caller
/// never sent.
pub fn gateway_target_name_conflict(name: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "A target with name '{name}' already exists in this gateway"
        )),
    }
}

/// One target configured on a gateway.
#[derive(Debug, Clone)]
pub struct GatewayTargetRecord {
    pub target_id: String,
    pub name: String,
    pub description: Option<String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    pub transient_status: String,
    pub settled_status: String,
    pub settles_at: SystemTime,
    /// Why the target is in the status it SETTLES into, for a status that has a
    /// reason (the `FAILED` a synchronization that could not fetch the target's
    /// tool definitions leaves behind); empty for a status that has none.
    ///
    /// Reported as `statusReasons` only once the settled status is the one the
    /// target reports ([`GatewayTargetRecord::status_reasons_at`]): while the
    /// clock still owes the transition, the target is in its transient status and
    /// that status's outcome has not happened yet.
    pub settled_status_reasons: Vec<String>,
    pub target_configuration: TargetConfiguration,
    pub credential_provider_configurations: Vec<CredentialProviderConfiguration>,
    pub metadata_configuration: Option<MetadataConfiguration>,
    pub private_endpoint: Option<PrivateEndpoint>,
    pub certificate_configurations: Option<Vec<CertificateConfiguration>>,
    /// The instant this target's tool definitions were last fetched from its
    /// endpoint by a fetch the clock has already SETTLED; `None` for a target no
    /// settled fetch has read yet. Reported as `lastSynchronizedAt` by every
    /// response that carries this target while the clock still owes the fetch in
    /// flight its transition ([`GatewayTargetRecord::last_synchronized_at_at`]), so
    /// one synchronization is reported by the create's own envelope, a read and a
    /// listing alike.
    pub last_synchronized_at: Option<SystemTime>,
    /// The instant the fetch IN FLIGHT read this target's endpoint at, reported as
    /// `lastSynchronizedAt` from [`settles_at`](Self::settles_at) onwards — the way
    /// [`settled_status`](Self::settled_status) is the status reported from that
    /// instant on; `None` for a write that read no endpoint at all (a configuration
    /// that declares its tools), which synchronizes nothing and so advances nothing.
    ///
    /// Stored, never slept on: a synchronization stamps the instant it read the
    /// endpoint at, and the target reports it once the clock has made that fetch's
    /// outcome due — which is why a second `SynchronizeGatewayTargets` answers with
    /// the instant the last SETTLED fetch established rather than with a fresh one.
    pub settled_last_synchronized_at: Option<SystemTime>,
    /// The instant an accepted deletion removes this target, once
    /// `DeleteGatewayTarget` has accepted one; `None` for a target nobody has
    /// deleted. Stored, never slept on: the removal is the clock's, materialised
    /// by
    /// [`ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState::expire_deleted_gateways_and_targets`]
    /// on the next call that reads the gateway store.
    pub removal_due_at: Option<SystemTime>,
}

impl GatewayTargetRecord {
    /// Whether a deletion has been accepted for this target: it reports
    /// `DELETING` and the clock owes its removal.
    pub fn is_deleting(&self) -> bool {
        self.removal_due_at.is_some()
    }
    /// The status this target reports at `now`, on the same clock-owed rule a
    /// gateway's status follows.
    pub fn status_at(&self, now: SystemTime) -> &str {
        if now < self.settles_at {
            &self.transient_status
        } else {
            &self.settled_status
        }
    }

    /// The `statusReasons` this target reports at `now`: the reasons of the status
    /// it settles into, once the clock has made that status due, and `None` while
    /// it is still in its transient status or when the settled status has no
    /// reason — the member is reported only for a status that HAS one.
    pub fn status_reasons_at(&self, now: SystemTime) -> Option<Vec<String>> {
        if now < self.settles_at || self.settled_status_reasons.is_empty() {
            return None;
        }
        Some(self.settled_status_reasons.clone())
    }

    /// The `lastSynchronizedAt` this target reports at `now`: "The last
    /// synchronization time" — the instant a fetch of its tool definitions last read
    /// its endpoint, on the same clock-owed rule its status follows.
    ///
    /// A fetch is in flight until [`settles_at`](Self::settles_at) passes, so until
    /// then the target reports the instant the last SETTLED fetch read its endpoint
    /// at, and from that instant on the one the fetch now settling read it at. A
    /// write that read no endpoint settles no synchronization, and then the instant
    /// the last one established stands: the member says when the target's tools were
    /// last read, so it moves only when they were read again.
    pub fn last_synchronized_at_at(&self, now: SystemTime) -> Option<SystemTime> {
        if now < self.settles_at {
            return self.last_synchronized_at;
        }
        self.settled_last_synchronized_at
            .or(self.last_synchronized_at)
    }

    /// This target as `CreateGatewayTarget`'s response envelope. `gateway_arn` is
    /// the owning gateway's, which the response reports and the target itself
    /// does not store twice.
    pub fn create_output(
        &self,
        gateway_arn: &str,
        now: SystemTime,
    ) -> CreateGatewayTargetOutput {
        CreateGatewayTargetOutput {
            gateway_arn: gateway_arn.to_string(),
            target_id: self.target_id.clone(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            status: self.status_at(now).to_string(),
            // Reported only for a status that HAS a reason, and only once the
            // clock has made that status due.
            status_reasons: self.status_reasons_at(now),
            name: self.name.clone(),
            description: self.description.clone(),
            target_configuration: self.target_configuration.clone(),
            credential_provider_configurations: self.credential_provider_configurations.clone(),
            // The instant a fetch of this target's tool definitions last read its
            // endpoint, absent until one has read it and settled.
            last_synchronized_at: self.last_synchronized_at_at(now).map(timestamp),
            metadata_configuration: self.metadata_configuration.clone(),
            private_endpoint: self.private_endpoint.clone(),
            // Reported for a target served through a private endpoint, which
            // this emulator creates no managed resources for.
            private_endpoint_managed_resources: None,
            // Carried only by a credential provider with an authorization-code
            // grant that needs user federation; none of the providers a target
            // can be created with here does.
            authorization_data: None,
            protocol_type: None,
            certificate_configurations: self.certificate_configurations.clone(),
        }
    }

    /// This target as one entry of a target listing (`TargetSummary`), with the
    /// status the clock owes it at `now` — the same status the single-target read
    /// reports, off the same record, so a listing cannot drift from a read.
    pub fn summary(&self, now: SystemTime) -> TargetSummary {
        // `resourcePriority` and `listingMode` are configurable on exactly one
        // target shape, the MCP server target
        // (`smithy_query shape=McpServerTargetConfiguration`), so they are
        // reported for that shape and omitted for every other one, which carries
        // neither.
        let mcp_server = match &self.target_configuration {
            TargetConfiguration::Mcp(McpTargetConfiguration::mcpServer(server)) => Some(server),
            _ => None,
        };
        TargetSummary {
            target_id: self.target_id.clone(),
            name: self.name.clone(),
            status: self.status_at(now).to_string(),
            description: self.description.clone(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            resource_priority: mcp_server.map(|server| {
                server
                    .resource_priority
                    .unwrap_or(DEFAULT_TARGET_RESOURCE_PRIORITY)
            }),
            // The instant a fetch of this target's tool definitions last read its
            // endpoint, read off the same record the single-target read
            // reports it from, so a listing cannot drift from a read.
            last_synchronized_at: self.last_synchronized_at_at(now).map(timestamp),
            // Carried only by a credential provider with an authorization-code
            // grant that needs user federation; none of the providers a target
            // can be created with here does.
            authorization_data: None,
            target_type: Some(target_type(&self.target_configuration).to_string()),
            listing_mode: mcp_server.and_then(|server| server.listing_mode.clone()),
        }
    }

    /// This target as `UpdateGatewayTarget`'s response envelope — the same members
    /// [`Self::create_output`] renders, so an update reports exactly the record it
    /// just wrote and a later `GetGatewayTarget` cannot differ from it.
    pub fn update_output(
        &self,
        gateway_arn: &str,
        now: SystemTime,
    ) -> UpdateGatewayTargetOutput {
        let created = self.create_output(gateway_arn, now);
        UpdateGatewayTargetOutput {
            gateway_arn: created.gateway_arn,
            target_id: created.target_id,
            created_at: created.created_at,
            updated_at: created.updated_at,
            status: created.status,
            status_reasons: created.status_reasons,
            name: created.name,
            description: created.description,
            target_configuration: created.target_configuration,
            credential_provider_configurations: created.credential_provider_configurations,
            last_synchronized_at: created.last_synchronized_at,
            metadata_configuration: created.metadata_configuration,
            private_endpoint: created.private_endpoint,
            private_endpoint_managed_resources: created.private_endpoint_managed_resources,
            authorization_data: created.authorization_data,
            protocol_type: created.protocol_type,
            certificate_configurations: created.certificate_configurations,
        }
    }

    /// This target as `DeleteGatewayTarget`'s response envelope: the target the
    /// deletion was accepted for, the gateway it was served by, and the status it
    /// reports from now on.
    pub fn delete_output(&self, gateway_arn: &str, now: SystemTime) -> DeleteGatewayTargetOutput {
        DeleteGatewayTargetOutput {
            gateway_arn: gateway_arn.to_string(),
            target_id: self.target_id.clone(),
            status: self.status_at(now).to_string(),
            // Reported only for a status that HAS a reason; a deletion this
            // emulator accepts has none.
            status_reasons: None,
        }
    }

    /// This target as `GetGatewayTarget`'s response envelope — the same members
    /// [`Self::create_output`] renders, read off the same record.
    pub fn get_output(&self, gateway_arn: &str, now: SystemTime) -> GetGatewayTargetOutput {
        let created = self.create_output(gateway_arn, now);
        GetGatewayTargetOutput {
            gateway_arn: created.gateway_arn,
            target_id: created.target_id,
            created_at: created.created_at,
            updated_at: created.updated_at,
            status: created.status,
            status_reasons: created.status_reasons,
            name: created.name,
            description: created.description,
            target_configuration: created.target_configuration,
            credential_provider_configurations: created.credential_provider_configurations,
            last_synchronized_at: created.last_synchronized_at,
            metadata_configuration: created.metadata_configuration,
            private_endpoint: created.private_endpoint,
            private_endpoint_managed_resources: created.private_endpoint_managed_resources,
            authorization_data: created.authorization_data,
            protocol_type: created.protocol_type,
            certificate_configurations: created.certificate_configurations,
        }
    }
}
