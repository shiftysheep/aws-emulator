// SPDX-License-Identifier: CC0-1.0

//! The AgentCore Memory a harness MANAGES: the memory resource the service creates for a
//! harness whose memory configuration is the managed one, and what the harness's own
//! deletion does to it.
//!
//! `HarnessMemoryConfiguration.managedMemoryConfiguration` is "Harness creates and
//! manages a memory resource in the customer's account"
//! (`smithy_query shape=HarnessMemoryConfiguration`), and the memory that resource is
//! reports the harness that manages it (`Memory.managedByResourceArn`: "ARN of the
//! resource managing this memory (e.g. a harness)"), so the ARN a harness reports under
//! `managedMemoryConfiguration.arn` is the ARN of a memory this account really holds —
//! `GetMemory` resolves it, a listing reports it, and `DeleteHarness` decides its fate
//! through `deleteManagedMemory`.
//!
//! Kept beside the memory record rather than in either handler, so the create of the
//! managed memory and the harness's deletion of it cannot drift apart.

use super::*;
use crate::ops::types_local::harness_types::HarnessManagedMemoryConfiguration;

/// The strategy types a harness's managed memory enables when the configuration names
/// none: "Strategy types to enable. Defaults to [SEMANTIC, SUMMARIZATION]"
/// (`smithy_query doc shape=HarnessManagedMemoryConfiguration member=strategies`). The
/// values are `HarnessManagedMemoryStrategyType`'s, which name the same four extraction
/// kinds `MemoryStrategyType` does, so the memory's own strategies carry them unchanged.
pub const DEFAULT_MANAGED_MEMORY_STRATEGIES: [&str; 2] =
    [STRATEGY_TYPE_SEMANTIC, STRATEGY_TYPE_SUMMARIZATION];

/// How long a harness's managed memory retains events when the configuration names no
/// duration: "Event retention in days. Defaults to 30"
/// (`smithy_query doc shape=HarnessManagedMemoryConfiguration member=eventExpiryDuration`).
pub const DEFAULT_MANAGED_MEMORY_EVENT_EXPIRY_DAYS: i32 = 30;

/// The `MemoryStrategyType` a `HarnessManagedMemoryStrategyType` value names, or `None`
/// for a value the memory plane has no strategy for.
///
/// `HarnessManagedMemoryStrategyType` is `SEMANTIC | SUMMARIZATION | USER_PREFERENCE |
/// EPISODIC` and `MemoryStrategyType` carries each of those names
/// (`smithy_query shape=HarnessManagedMemoryStrategyType,MemoryStrategyType`), so the
/// mapping is the identity over the four — resolved against the memory plane's own
/// constants rather than by passing the request's string through, so a managed memory's
/// strategies are the same values a caller-created memory's are.
fn managed_memory_strategy_type(requested: &str) -> Option<&'static str> {
    [
        STRATEGY_TYPE_SEMANTIC,
        STRATEGY_TYPE_SUMMARIZATION,
        STRATEGY_TYPE_USER_PREFERENCE,
        STRATEGY_TYPE_EPISODIC,
    ]
    .into_iter()
    .find(|known| *known == requested)
}

/// The memory configuration a harness is STORED with for a request: the caller's, or —
/// for a harness created without one — the managed configuration the service applies, in
/// which the service creates and manages the memory the harness uses. A caller who wants
/// no memory at all says so with `disabled`, the member the model provides to "Explicitly
/// opt out of memory" (`smithy_query shape=HarnessMemoryConfiguration`).
pub fn effective_harness_memory(
    requested: Option<HarnessMemoryConfiguration>,
) -> HarnessMemoryConfiguration {
    requested.unwrap_or_else(|| {
        HarnessMemoryConfiguration::managedMemoryConfiguration(
            HarnessManagedMemoryConfiguration::default(),
        )
    })
}

/// The managed configuration a harness memory carries, for a harness whose memory the
/// SERVICE manages; `None` for one that names another memory or opts out.
pub fn requested_managed_memory(
    memory: &HarnessMemoryConfiguration,
) -> Option<&HarnessManagedMemoryConfiguration> {
    match memory {
        HarnessMemoryConfiguration::managedMemoryConfiguration(managed) => Some(managed),
        _ => None,
    }
}

/// The `MemoryStrategyType`s a managed configuration's `strategies` names, de-duplicated and
/// capped, or `None` for a configuration that names none (which takes
/// [`DEFAULT_MANAGED_MEMORY_STRATEGIES`] instead).
///
/// One strategy per type, at most [`MAX_STRATEGIES_PER_MEMORY`] of them: a memory holds one
/// strategy per type the harness enabled, so neither the ids minted here nor the strategies
/// the memory stores grow with the length of the request's list — the same ceiling
/// [`prepared_strategies`] applies to a memory a caller creates.
fn resolved_strategy_types(requested: Option<&[String]>) -> Option<Vec<&'static str>> {
    let named = requested?;
    let mut resolved: Vec<&'static str> = Vec::new();
    for value in named {
        let Some(known) = managed_memory_strategy_type(value) else {
            continue;
        };
        if resolved.contains(&known) || resolved.len() >= MAX_STRATEGIES_PER_MEMORY {
            continue;
        }
        resolved.push(known);
    }
    Some(resolved)
}

impl ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState {
    /// Create the AgentCore Memory a harness manages, and report the configuration the
    /// harness stores for it: the memory's ARN, the strategy types it enabled and the
    /// event retention it was created with.
    ///
    /// The memory is a resource of this account like any other — minted id, minted
    /// strategy ids, the `CREATING` -> `ACTIVE` transition the clock owes it — so every
    /// read of it reports what the harness says exists. `arn` is "Read-only on Get,
    /// ignored on Create/Update input"
    /// (`smithy_query doc shape=HarnessManagedMemoryConfiguration member=arn`), so a
    /// request naming one is answered with the ARN of the memory this call created.
    ///
    /// `None` when this account already holds [`MAX_MEMORIES`] memories: the memory store is
    /// bounded whoever grows it, so the caller answers the modelled quota error instead of
    /// writing past the ceiling `CreateMemory` refuses at ([`memory_quota_met`]).
    pub fn create_harness_managed_memory(
        &mut self,
        region: &str,
        harness_arn: &str,
        harness_name: &str,
        requested: &HarnessManagedMemoryConfiguration,
        now: SystemTime,
    ) -> Option<(String, HarnessManagedMemoryConfiguration)> {
        if self.memories.len() >= MAX_MEMORIES {
            return None;
        }
        // The memory a harness manages carries the HARNESS's own name: its ARN's `memory/`
        // segment is `<harnessName>-<the 10-character suffix the id is minted with>`
        // (`MemoryArn`'s pattern, `smithy_query doc shape=HarnessManagedMemoryConfiguration
        // member=arn`), so a client resolves it by the one name it already knows. The
        // prefix the service puts on the RUNTIME it manages for the harness
        // ([`harness_managed_runtime_name`]) is the runtime's alone; carrying it here would
        // name a memory no `GetMemory` resolves and could push a near-limit harness name
        // past `Name`'s own bound.
        let name = harness_name.to_string();
        // The default applies to a configuration that NAMES no strategies; a list the caller
        // did name is the caller's own, so a memory asked for none holds none.
        let strategy_types = resolved_strategy_types(requested.strategies.as_deref())
            .unwrap_or_else(|| DEFAULT_MANAGED_MEMORY_STRATEGIES.to_vec());
        let event_expiry_duration = requested
            .event_expiry_duration
            .unwrap_or(DEFAULT_MANAGED_MEMORY_EVENT_EXPIRY_DAYS);

        let memory_id = self.mint_memory_id(&name, now);
        let mut minted_ids: BTreeSet<String> = BTreeSet::new();
        let mut strategies: Vec<MemoryStrategy> = Vec::with_capacity(strategy_types.len());
        for strategy_type in &strategy_types {
            let strategy_id = self.mint_memory_strategy_id(strategy_type, now, &minted_ids);
            minted_ids.insert(strategy_id.clone());
            strategies.push(memory_strategy(
                builtin_prepared_strategy(strategy_type),
                strategy_id,
                now,
            ));
        }
        let record = MemoryRecord {
            arn: memory_arn(region, &memory_id),
            id: memory_id.clone(),
            name: name.clone(),
            description: None,
            // The only member of the managed configuration the caller may set that the
            // memory itself carries: "Customer-managed KMS key. Defaults to Amazon Web
            // Services-owned key", which the memory reports as none of the caller's.
            encryption_key_arn: requested.encryption_key_arn.clone(),
            // A memory the HARNESS plane mints is created inside this store, which is reached
            // with no call on another service available, so it holds no grant of its own: the
            // authorization a memory's key needs is taken where the key can be reached, which
            // is the memory's own create (`crate::state::memory_encryption_key`).
            kms_grants: Vec::new(),
            memory_execution_role_arn: None,
            event_expiry_duration,
            created_at: now,
            updated_at: now,
            // A new memory is created, not active, exactly as it is for a memory
            // `CreateMemory` minted — and its provisioning is complete when the call that
            // minted it answers, so the clock owes the stored record no later transition
            // (`crate::ops::create_memory`).
            transient_status: MEMORY_STATUS_CREATING.to_string(),
            settled_status: MEMORY_STATUS_ACTIVE.to_string(),
            settles_at: now,
            creating_strategy_ids: minted_ids,
            deleting_strategy_ids: BTreeMap::new(),
            strategies,
            indexed_keys: None,
            namespace_keys: None,
            stream_delivery_resources: None,
            tags: BTreeMap::new(),
            removal_due_at: None,
            managed_by_resource_arn: Some(harness_arn.to_string()),
            // No extraction job of this memory has run, let alone failed.
            failed_extraction_jobs: BTreeMap::new(),
        };
        let configuration = HarnessManagedMemoryConfiguration {
            arn: Some(record.arn.clone()),
            strategies: Some(
                strategy_types
                    .iter()
                    .map(|strategy_type| (*strategy_type).to_string())
                    .collect(),
            ),
            event_expiry_duration: Some(event_expiry_duration),
            encryption_key_arn: record.encryption_key_arn.clone(),
        };

        // The name index is the memory plane's own: a name a memory of this account
        // already holds is left pointing at that memory, so a managed memory never takes
        // a name index entry away from the resource holding it. The harness reports its
        // managed memory by ARN and every memory operation addresses it by the id minted
        // here, so the memory is reachable either way; what the index decides is only
        // which memory `CreateMemory` refuses a duplicate name for.
        self.memory_names
            .entry(name)
            .or_insert_with(|| memory_id.clone());
        self.memories.insert(memory_id.clone(), record);
        Some((memory_id, configuration))
    }

    /// Apply a managed memory configuration an UPDATE of the harness asked for to the
    /// memory the harness already manages, and report the configuration the harness
    /// stores for it.
    ///
    /// A managed memory's "strategy modifications and deletion are only allowed through
    /// the managing resource" (`smithy_query doc shape=Memory
    /// member=managedByResourceArn`), so this is where they happen: a strategy type the
    /// configuration adds is minted on the memory, one it no longer names is removed the
    /// way every strategy removal is (reported `DELETING` until the clock takes it), and
    /// the retention it names becomes the memory's. A configuration naming neither leaves
    /// the memory exactly as it is. `encryptionKeyArn` is "Not updatable after creation",
    /// so the memory keeps the key it was created under.
    pub fn reconcile_harness_managed_memory(
        &mut self,
        memory_id: &str,
        requested: &HarnessManagedMemoryConfiguration,
        now: SystemTime,
    ) -> Option<HarnessManagedMemoryConfiguration> {
        let requested_types = resolved_strategy_types(requested.strategies.as_deref());
        let held: Vec<(String, String)> = self
            .memories
            .get(memory_id)?
            .strategies
            .iter()
            .map(|strategy| (strategy.r#type.clone(), strategy.strategy_id.clone()))
            .collect();
        let mut minted: Vec<(&'static str, String)> = Vec::new();
        if let Some(requested_types) = &requested_types {
            for strategy_type in requested_types {
                if held.iter().any(|(held_type, _)| held_type == *strategy_type) {
                    continue;
                }
                // One strategy per type, and never more than the memory may hold.
                if held.len() + minted.len() >= MAX_STRATEGIES_PER_MEMORY {
                    break;
                }
                let minted_ids = minted.iter().map(|(_, id)| id.clone()).collect();
                let strategy_id = self.mint_memory_strategy_id(strategy_type, now, &minted_ids);
                minted.push((strategy_type, strategy_id));
            }
        }
        let record = self.memories.get_mut(memory_id)?;
        for (strategy_type, strategy_id) in minted {
            // A strategy an UPDATE adds is reported `ACTIVE` by the update itself, so no
            // id is added to the memory's `CREATING` set.
            record.strategies.push(memory_strategy(
                builtin_prepared_strategy(strategy_type),
                strategy_id,
                now,
            ));
        }
        if let Some(requested_types) = &requested_types {
            for (held_type, strategy_id) in &held {
                if requested_types.iter().any(|wanted| wanted == held_type) {
                    continue;
                }
                record
                    .deleting_strategy_ids
                    .insert(strategy_id.clone(), now + MEMORY_SETTLE_DELAY);
            }
        }
        if let Some(event_expiry_duration) = requested.event_expiry_duration {
            record.event_expiry_duration = event_expiry_duration;
        }
        record.updated_at = now;
        Some(HarnessManagedMemoryConfiguration {
            arn: Some(record.arn.clone()),
            // What the memory now holds, read off the memory itself rather than off the
            // request, so the harness reports the strategies that exist.
            strategies: Some(
                record
                    .strategies
                    .iter()
                    .filter(|strategy| {
                        !record
                            .deleting_strategy_ids
                            .contains_key(&strategy.strategy_id)
                    })
                    .map(|strategy| strategy.r#type.clone())
                    .collect(),
            ),
            event_expiry_duration: Some(record.event_expiry_duration),
            encryption_key_arn: record.encryption_key_arn.clone(),
        })
    }

    /// What the deletion of a harness does to the memory the harness managed.
    ///
    /// `deleteManagedMemory` is "whether to delete the managed memory on harness
    /// deletion. Default: true. If false, the memory is disassociated and becomes a
    /// regular customer-owned resource"
    /// (`smithy_query doc shape=DeleteHarnessRequest member=deleteManagedMemory`), so the
    /// deletion is ACCEPTED the way `DeleteMemory` accepts one — the memory reports
    /// `DELETING` and the clock owes its removal — while the disassociation leaves the
    /// memory exactly where it is, managed by nothing from then on.
    ///
    /// Returns whether the memory was deleted, which is what decides if the AgentCore
    /// data plane stops resolving it.
    pub fn release_harness_managed_memory(
        &mut self,
        memory_id: &str,
        delete_managed_memory: Option<bool>,
        now: SystemTime,
    ) -> bool {
        let delete = delete_managed_memory.unwrap_or(true);
        let Some(record) = self.memories.get_mut(memory_id) else {
            return false;
        };
        if !delete {
            record.managed_by_resource_arn = None;
            record.updated_at = now;
            return false;
        }
        if !record.is_deleting() {
            record.transient_status = MEMORY_STATUS_DELETING.to_string();
            record.settled_status = MEMORY_STATUS_DELETING.to_string();
            record.settles_at = now;
            record.removal_due_at = Some(now + MEMORY_SETTLE_DELAY);
            record.updated_at = now;
        }
        true
    }
}
