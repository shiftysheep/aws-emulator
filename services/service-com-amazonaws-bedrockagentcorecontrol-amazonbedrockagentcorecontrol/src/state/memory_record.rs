// SPDX-License-Identifier: CC0-1.0

//! One AgentCore Memory resource's record: what a create configured and what every
//! later read of that memory reports.
//!
//! Moved out of [`crate::state`] unchanged, so the module root stays within the
//! length the tree holds a file to; the record and the projection it answers reads
//! with are one concern and live together. Re-exported from [`crate::state`], so a
//! handler names `crate::state::MemoryRecord` exactly as it did before.

use super::*;

/// One AgentCore Memory resource: everything the caller configured, the
/// strategies minted for it, and the status the clock drives.
///
/// The strategies are stored as the `MemoryStrategy` the wire reports, minus the
/// status — that one member is the clock's, so it is computed on every read
/// ([`Self::memory`]) rather than frozen into the record, from the ids the
/// mutation in flight minted and removed.
#[derive(Debug, Clone)]
pub struct MemoryRecord {
    pub id: String,
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    pub encryption_key_arn: Option<String>,
    /// The grants this memory holds on the customer managed key it is encrypted under, as
    /// AWS KMS minted them ([`crate::state::memory_encryption_key`]); empty for a memory
    /// encrypted under a key AWS owns, and for one whose key KMS said nothing about.
    ///
    /// Held so the memory's own deletion can RETIRE them: an authorization outlives nothing
    /// it was taken for.
    pub kms_grants: Vec<MemoryKeyGrant>,
    pub memory_execution_role_arn: Option<String>,
    /// `eventExpiryDuration`, in days, as the caller set it.
    pub event_expiry_duration: i32,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// The status until [`settles_at`](Self::settles_at) passes.
    pub transient_status: String,
    /// The status from [`settles_at`](Self::settles_at) onwards.
    pub settled_status: String,
    /// The instant the transient status is owed its transition. Stored, never
    /// slept on: a read materialises the transition the clock already made due.
    pub settles_at: SystemTime,
    pub strategies: Vec<MemoryStrategy>,
    /// The `strategyId`s the CREATE of this memory minted: each is `CREATING`
    /// until [`settles_at`](Self::settles_at) passes, `ACTIVE` afterwards — a
    /// strategy created WITH the memory is provisioned for as long as the memory
    /// is.
    ///
    /// An UPDATE adds no id here and clears what it finds: the strategy an
    /// update adds is reported `ACTIVE` by the update itself, so nothing the
    /// memory holds is `CREATING` once an update of it has been accepted.
    pub creating_strategy_ids: BTreeSet<String>,
    /// The `strategyId`s a mutation REMOVED, each with the instant its removal
    /// comes due: the strategy is `DELETING` until then and is reported by no
    /// read afterwards, the way the clock owes a removal.
    ///
    /// Each removal carries its OWN deadline rather than hanging off
    /// [`settles_at`](Self::settles_at), so a later update cannot defer an
    /// earlier removal by re-arming the record's transition.
    pub deleting_strategy_ids: BTreeMap<String, SystemTime>,
    pub indexed_keys: Option<Vec<IndexedKey>>,
    pub namespace_keys: Option<Vec<NamespaceKeyEntry>>,
    pub stream_delivery_resources: Option<StreamDeliveryResources>,
    pub tags: BTreeMap<String, String>,
    /// The instant an accepted deletion removes this record, once `DeleteMemory`
    /// has accepted one; `None` for a memory nobody has deleted. Stored, never
    /// slept on, like
    /// [`GatewayRecord::removal_due_at`](GatewayRecord#structfield.removal_due_at).
    pub removal_due_at: Option<SystemTime>,
    /// The ARN of the resource that MANAGES this memory, for a memory another
    /// resource of this service created for itself (a harness); `None` for a
    /// memory the caller created through `CreateMemory` and owns outright.
    ///
    /// `Memory.managedByResourceArn` is "ARN of the resource managing this memory
    /// (e.g. a harness)" (`smithy_query shape=Memory`), so it is reported from
    /// here by every read of the memory, and a managed memory that is
    /// DISASSOCIATED from its manager (`DeleteHarness` with
    /// `deleteManagedMemory=false`) carries none from then on.
    pub managed_by_resource_arn: Option<String>,
    /// How many extraction jobs have FAILED for each of this memory's strategies,
    /// keyed by `strategyId`; a strategy with no entry has had none fail.
    ///
    /// What the `extractionHealth` every answer carrying a memory reports is read
    /// off ([`Self::memory`]): the memory's own count is the total over its
    /// strategies, and each strategy reports its own. Held here rather than
    /// rendered at the wire so a read and a mutation cannot report one memory's
    /// extraction differently, and so a failure recorded for one strategy is not
    /// reported for another.
    pub failed_extraction_jobs: BTreeMap<String, i32>,
}

impl MemoryRecord {
    /// The status this memory reports at `now`: the transient one until the
    /// transition the clock owes comes due, the settled one afterwards.
    pub fn status_at(&self, now: SystemTime) -> &str {
        if now < self.settles_at {
            &self.transient_status
        } else {
            &self.settled_status
        }
    }

    /// The status one of this memory's strategies reports at `now`: `DELETING`
    /// while the removal a mutation started is still owed, `CREATING` while the
    /// strategy the memory's own create minted is still owed its transition,
    /// `ACTIVE` afterwards.
    pub(super) fn strategy_status_at(&self, strategy_id: &str, now: SystemTime) -> &'static str {
        if self.deleting_strategy_ids.contains_key(strategy_id) {
            MEMORY_STRATEGY_STATUS_DELETING
        } else if now < self.settles_at && self.creating_strategy_ids.contains(strategy_id) {
            MEMORY_STRATEGY_STATUS_CREATING
        } else {
            MEMORY_STRATEGY_STATUS_ACTIVE
        }
    }

    /// The strategies this memory still HAS: the ones no mutation has removed.
    /// A strategy a mutation removed is addressed by no later request, however
    /// long its `DELETING` span still has to run.
    pub fn live_strategies(&self) -> impl Iterator<Item = &MemoryStrategy> {
        self.strategies
            .iter()
            .filter(|strategy| !self.deleting_strategy_ids.contains_key(&strategy.strategy_id))
    }

    /// Drop the strategies whose own removal deadline the clock has already
    /// passed, so the record stops carrying what no read reports.
    ///
    /// Called from the MUTATING paths only: a read computes what it reports
    /// ([`Self::memory`]) without writing.
    pub fn prune_settled_strategy_deletions(&mut self, now: SystemTime) {
        let removed: BTreeSet<String> = self
            .deleting_strategy_ids
            .iter()
            .filter(|(_, due)| now >= **due)
            .map(|(strategy_id, _)| strategy_id.clone())
            .collect();
        if removed.is_empty() {
            return;
        }
        self.deleting_strategy_ids
            .retain(|strategy_id, _| !removed.contains(strategy_id));
        self.strategies
            .retain(|strategy| !removed.contains(&strategy.strategy_id));
        self.creating_strategy_ids
            .retain(|strategy_id| !removed.contains(strategy_id));
        // The failures recorded against a strategy go with the strategy: a later
        // one minted under the same id would otherwise inherit them.
        self.failed_extraction_jobs
            .retain(|strategy_id, _| !removed.contains(strategy_id));
    }

    /// The namespace variable keys this memory's live strategies REFERENCE
    /// through their namespace templates, minus the three the service defines
    /// itself ([`SERVICE_NAMESPACE_VARIABLES`]).
    ///
    /// What the caller must still define under `namespaceKeys`: a template's
    /// `{variable}` resolves either to a service-defined variable or to one of
    /// those definitions. Which strategy references a variable is deliberately
    /// NOT carried: no refusal of this service names a strategy.
    pub fn referenced_namespace_variables(&self) -> BTreeSet<String> {
        let mut referenced = BTreeSet::new();
        for strategy in self.live_strategies() {
            for template in strategy
                .namespace_templates
                .iter()
                .chain(strategy.namespaces.iter())
            {
                for variable in namespace_variables(template) {
                    if SERVICE_NAMESPACE_VARIABLES.contains(&variable) {
                        continue;
                    }
                    referenced.insert(variable.to_string());
                }
            }
        }
        referenced
    }

    /// The namespace variable keys this memory DEFINES and its live strategies
    /// still reference: the stored `namespaceKeys`, in the order the memory
    /// holds them, kept where a live strategy's namespace template resolves
    /// through them ([`Self::referenced_namespace_variables`]).
    ///
    /// These are the keys a `namespaceKeys` replacement may not drop — a key
    /// the memory does not define resolves through no definition whether the
    /// replacement carries it or not — and the ones the refusal reports.
    pub fn still_referenced_namespace_keys(&self) -> Vec<String> {
        let referenced = self.referenced_namespace_variables();
        let mut keys: Vec<String> = Vec::new();
        for entry in self.namespace_keys.iter().flatten() {
            if referenced.contains(&entry.key) && !keys.contains(&entry.key) {
                keys.push(entry.key.clone());
            }
        }
        keys
    }

    /// The extraction health this memory reports: how many extraction jobs have
    /// failed across every strategy it holds.
    ///
    /// Summed over the per-strategy counts rather than counted a second time, so
    /// the memory's total and the strategies' own figures cannot disagree. A
    /// strategy whose removal has settled is not counted: it is no longer the
    /// memory's, and no read reports it.
    pub(super) fn extraction_health(&self, now: SystemTime) -> ExtractionHealth {
        let failed = self
            .strategies
            .iter()
            .filter(|strategy| {
                self.deleting_strategy_ids
                    .get(&strategy.strategy_id)
                    .is_none_or(|due| now < *due)
            })
            .map(|strategy| {
                self.strategy_extraction_health(&strategy.strategy_id)
                    .failed_memory_extraction_job_count
            })
            .sum();
        ExtractionHealth {
            failed_memory_extraction_job_count: failed,
        }
    }

    /// The extraction health one of this memory's strategies reports: the failures
    /// recorded against that strategy, zero for a strategy none of whose
    /// extraction jobs has failed.
    pub(super) fn strategy_extraction_health(&self, strategy_id: &str) -> ExtractionHealth {
        ExtractionHealth {
            failed_memory_extraction_job_count: self
                .failed_extraction_jobs
                .get(strategy_id)
                .copied()
                .unwrap_or_default(),
        }
    }

    /// This memory as the `Memory` shape every operation that reports one
    /// carries, rendered from the stored record so a create and a later read
    /// cannot differ on a member no state justifies.
    pub fn memory(&self, now: SystemTime) -> Memory {
        let strategies = self
            .strategies
            .iter()
            // A strategy whose own `DELETING` span has run is gone: the record is
            // trimmed by the next mutation, and no read reports it meanwhile.
            .filter(|strategy| {
                self.deleting_strategy_ids
                    .get(&strategy.strategy_id)
                    .is_none_or(|due| now < *due)
            })
            .map(|strategy| MemoryStrategy {
                status: Some(self.strategy_status_at(&strategy.strategy_id, now).to_string()),
                extraction_health: Some(self.strategy_extraction_health(&strategy.strategy_id)),
                ..strategy.clone()
            })
            .collect();
        Memory {
            arn: self.arn.clone(),
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            encryption_key_arn: self.encryption_key_arn.clone(),
            memory_execution_role_arn: self.memory_execution_role_arn.clone(),
            event_expiry_duration: self.event_expiry_duration,
            status: self.status_at(now).to_string(),
            // Reported only for a status that HAS a reason; a memory this
            // emulator drives reaches ACTIVE, which has none.
            failure_reason: None,
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            strategies: Some(strategies),
            indexed_keys: self.indexed_keys.clone(),
            namespace_keys: self.namespace_keys.clone(),
            stream_delivery_resources: self.stream_delivery_resources.clone(),
            // Set only on a memory another resource manages: the harness that
            // created it for itself, until a delete disassociates it.
            managed_by_resource_arn: self.managed_by_resource_arn.clone(),
            // Reported by every answer that carries a memory, so a client reading
            // extraction health can tell "healthy, zero failures" from "the
            // service reported no health at all".
            extraction_health: Some(self.extraction_health(now)),
        }
    }

    /// Whether a deletion has been accepted for this memory: it reports
    /// `DELETING` and the clock owes its removal.
    pub fn is_deleting(&self) -> bool {
        self.removal_due_at.is_some()
    }

    /// This memory as the call that CREATED it reports it: the status the create
    /// ENTERED, and the same status for each strategy that create minted.
    ///
    /// The provisioning a create starts is complete when the call answers — the
    /// recorded service's first read of a new memory reports it `ACTIVE`, with
    /// the dependent writes served from then on — so the record the create wrote
    /// owes the clock no later transition, and the status the create itself
    /// answers with is the one entering created it: a caller is told what the
    /// call started, and every read afterwards is told what the memory is.
    pub fn created_memory(&self, now: SystemTime) -> Memory {
        let mut memory = self.memory(now);
        memory.status = self.transient_status.clone();
        for strategy in memory.strategies.iter_mut().flatten() {
            if self.creating_strategy_ids.contains(&strategy.strategy_id) {
                strategy.status = Some(MEMORY_STRATEGY_STATUS_CREATING.to_string());
            }
        }
        memory
    }

    /// What the deletion of this memory reports: the id it was addressed by and
    /// the status it reports from now on.
    pub fn delete_output(&self, now: SystemTime) -> DeleteMemoryOutput {
        DeleteMemoryOutput {
            memory_id: self.id.clone(),
            status: Some(self.status_at(now).to_string()),
        }
    }
}
