// SPDX-License-Identifier: CC0-1.0

//! What an IPAM prefix list resolver SELECTS, and the snapshot each of its versions holds.
//!
//! "CIDR selection rules define the business logic for selecting CIDRs from IPAM. If a CIDR
//! matches any of the rules, it will be included. If a rule has multiple conditions, the CIDR has
//! to match every condition of that rule" (`IpamPrefixListResolverRule`): the rules of a resolver
//! are evaluated against the IPAM data this store already holds — the resource CIDRs of a scope
//! ([`ComAmazonawsEc2Amazonec2State::ipam_resource_cidrs_in_scope`]) and the CIDRs provisioned to
//! the pools of a scope — so what a resolver selects follows from the account's own resources
//! rather than from anything a reader makes up.
//!
//! Which SOURCE a rule selects from is its `RuleType`, the model's own
//! `IpamPrefixListResolverRuleType` catalog: `static-cidr` is "a fixed list of CIDRs that do not
//! change" (`IpamPrefixListResolverRule$StaticCidr`), `ipam-resource-cidr` selects the monitored
//! resource CIDRs of the scope the rule names, and `ipam-pool-cidr` the CIDRs provisioned to that
//! scope's pools. A condition then narrows the candidates by one attribute each, under the
//! operation it names (`equals`, `not-equals`, `subnet-of`).
//!
//! "Each version is a snapshot of what CIDRs matched your rules at that moment in time"
//! (`IpamPrefixListResolverVersion`): a snapshot is a fact about an INSTANT, so it cannot be
//! recomputed by whoever reads it later — it is stored when the version is created
//! ([`ComAmazonawsEc2Amazonec2State::create_ipam_prefix_list_resolver_version`]) and reported
//! unchanged by `GetIpamPrefixListResolverVersionEntries`.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;
use crate::ops::types::IpamPrefixListResolverRuleCondition;

/// The `IpamPrefixListResolverRuleType` of a rule naming a fixed prefix: `static-cidr`
/// (`smithy_query(query="shape",shape="IpamPrefixListResolverRuleType")`, whose members are
/// `static-cidr`, `ipam-resource-cidr` and `ipam-pool-cidr`).
pub const IPAM_PREFIX_LIST_RESOLVER_RULE_TYPE_STATIC_CIDR: &str = "static-cidr";

/// That catalog's `ipam-resource-cidr` member: a rule selecting the resource CIDRs IPAM
/// monitors in the scope the rule names.
pub const IPAM_PREFIX_LIST_RESOLVER_RULE_TYPE_IPAM_RESOURCE_CIDR: &str = "ipam-resource-cidr";

/// That catalog's `ipam-pool-cidr` member: a rule selecting the CIDRs provisioned to the pools
/// of the scope the rule names.
pub const IPAM_PREFIX_LIST_RESOLVER_RULE_TYPE_IPAM_POOL_CIDR: &str = "ipam-pool-cidr";

/// The `IpamPrefixListResolverRuleConditionOperation` that holds when the attribute EQUALS the
/// condition's value (`smithy_query(query="shape",shape="IpamPrefixListResolverRuleConditionOperation")`,
/// whose members are `equals`, `not-equals` and `subnet-of`).
pub const IPAM_PREFIX_LIST_RESOLVER_CONDITION_EQUALS: &str = "equals";

/// That catalog's `not-equals` member: the condition holds when the attribute differs from the
/// value it names.
pub const IPAM_PREFIX_LIST_RESOLVER_CONDITION_NOT_EQUALS: &str = "not-equals";

/// That catalog's `subnet-of` member: the condition holds when the candidate prefix lies inside
/// the one it names, which is the only operation whose comparison is about ADDRESSES rather than
/// about a value being equal ([`cidr_block_contains_block`]).
pub const IPAM_PREFIX_LIST_RESOLVER_CONDITION_SUBNET_OF: &str = "subnet-of";

/// The most CIDRs one version's snapshot holds.
///
/// A capacity bound of this emulator rather than an AWS quota: a snapshot is kept for as long as
/// the version is, so the number of prefixes one of them can hold has to be finite. Well above
/// what a prefix list resolver plausibly selects — a customer-managed prefix list itself holds a
/// comparable number of entries — so a test is never truncated for a reason this emulator
/// cannot have.
pub const MAX_IPAM_PREFIX_LIST_RESOLVER_VERSION_ENTRIES: usize = 256;

/// How many of a resolver's versions keep their snapshot.
///
/// A resolver mints a version every time its CIDR list changes, and nothing ever reclaims one,
/// so the snapshots of ONE resolver have to be bounded too: the newest versions keep theirs and
/// the oldest snapshot is dropped as a new one arrives — with its bytes given back to the
/// store's budget. The version NUMBER a resolver stands at is unaffected: it keeps climbing
/// ([`ComAmazonawsEc2Amazonec2State::ipam_prefix_list_resolver_versions`]), and the versions a
/// report of them answers are the ones whose snapshot is still held, which is also exactly the
/// set whose entries can be reported.
pub const MAX_IPAM_PREFIX_LIST_RESOLVER_VERSIONS_RETAINED: usize = 16;

/// The bytes one stored snapshot holds: every prefix it carries, on top of the fixed
/// [`STORED_RECORD_OVERHEAD_BYTES`] every stored record costs.
fn ipam_prefix_list_resolver_version_entry_bytes(entries: &[String]) -> usize {
    entries
        .iter()
        .map(String::len)
        .fold(STORED_RECORD_OVERHEAD_BYTES, usize::saturating_add)
}

impl ComAmazonawsEc2Amazonec2State {
    /// The CIDRs the resolver `resolver_id` names selects from this store RIGHT NOW, in
    /// ascending prefix order and each named once.
    ///
    /// A READ: it derives the set from the resolver's rules and the IPAM data the store already
    /// holds and writes nothing, so two callers reading the same store are told the same thing.
    /// "If a CIDR matches any of the rules, it will be included" — the union over the rules — and
    /// "if a rule has multiple conditions, the CIDR has to match every condition of that rule" —
    /// the AND within one ([`ipam_prefix_list_resolver_rule_selects`]).
    ///
    /// A resolver this store holds none of, or one whose rules name a scope it holds none of,
    /// selects nothing: there is nothing to select from.
    pub fn ipam_prefix_list_resolver_selected_cidrs(&self, resolver_id: &str) -> Vec<String> {
        let mut selected: BTreeSet<String> = BTreeSet::new();
        for rule in self.ipam_prefix_list_resolver_rules_of(resolver_id) {
            for cidr in self.ipam_prefix_list_resolver_rule_candidates(&rule) {
                if selected.len() >= MAX_IPAM_PREFIX_LIST_RESOLVER_VERSION_ENTRIES {
                    break;
                }
                selected.insert(cidr);
            }
        }
        selected.into_iter().collect()
    }

    /// The CIDRs ONE rule selects, before they are merged with the other rules'.
    ///
    /// The rule's `RuleType` decides the SOURCE and its conditions decide which of that source's
    /// candidates are kept; a rule naming a type this service does not know selects nothing,
    /// which can only happen if the model's catalog grows a member this file has not been taught.
    fn ipam_prefix_list_resolver_rule_candidates(
        &self,
        rule: &IpamPrefixListResolverRule,
    ) -> Vec<String> {
        let candidates: Vec<IpamPrefixListResolverCandidate> =
            match rule.rule_type.as_deref().unwrap_or_default() {
                IPAM_PREFIX_LIST_RESOLVER_RULE_TYPE_STATIC_CIDR => rule
                    .static_cidr
                    .as_deref()
                    .map(|cidr| IpamPrefixListResolverCandidate {
                        cidr: cidr.to_string(),
                        ..IpamPrefixListResolverCandidate::default()
                    })
                    .into_iter()
                    .collect(),
                IPAM_PREFIX_LIST_RESOLVER_RULE_TYPE_IPAM_RESOURCE_CIDR => self
                    .ipam_resource_cidrs_in_scope(rule.ipam_scope_id.as_deref().unwrap_or_default())
                    .into_iter()
                    .filter(|resource| {
                        rule.resource_type.is_none()
                            || resource.resource_type == rule.resource_type
                    })
                    .filter_map(|resource| {
                        Some(IpamPrefixListResolverCandidate {
                            cidr: resource.resource_cidr?,
                            ipam_pool_id: resource.ipam_pool_id,
                            resource_id: resource.resource_id,
                            resource_owner: resource.resource_owner_id,
                            resource_region: resource.resource_region,
                            resource_tags: resource.resource_tags.unwrap_or_default(),
                        })
                    })
                    .collect(),
                IPAM_PREFIX_LIST_RESOLVER_RULE_TYPE_IPAM_POOL_CIDR => self
                    .ipam_prefix_list_resolver_pool_cidrs(
                        rule.ipam_scope_id.as_deref().unwrap_or_default(),
                    ),
                _ => Vec::new(),
            };
        candidates
            .into_iter()
            .filter(|candidate| {
                rule.conditions
                    .iter()
                    .flatten()
                    .all(|condition| candidate.satisfies(condition))
            })
            .map(|candidate| candidate.cidr)
            .collect()
    }

    /// The CIDRs provisioned to the pools of the scope `scope_id`, as candidates a rule's
    /// conditions are applied to.
    ///
    /// Only the ranges a pool still HOLDS count: a range whose deprovision has settled has left
    /// its pool ([`ipam_pool_cidr_has_left_pool`]), so it is no part of the space the scope
    /// covers any more, and one whose provision has not settled is not in it yet.
    fn ipam_prefix_list_resolver_pool_cidrs(
        &self,
        scope_id: &str,
    ) -> Vec<IpamPrefixListResolverCandidate> {
        let Some(scope_arn) = self
            .ipam_scopes
            .get(scope_id)
            .and_then(|scope| scope.ipam_scope_arn.clone())
        else {
            return Vec::new();
        };
        self.ipam_pool_cidrs
            .values()
            .filter(|record| {
                record.view.state.as_deref() == Some(IPAM_POOL_CIDR_STATE_PROVISIONED)
                    && self
                        .ipam_pools
                        .get(&record.ipam_pool_id)
                        .and_then(|pool| pool.ipam_scope_arn.as_deref())
                        == Some(scope_arn.as_str())
            })
            .filter_map(|record| {
                Some(IpamPrefixListResolverCandidate {
                    cidr: record.view.cidr.clone()?,
                    ipam_pool_id: Some(record.ipam_pool_id.clone()),
                    ..IpamPrefixListResolverCandidate::default()
                })
            })
            .collect()
    }

    /// The versions of the resolver `resolver_id` names whose snapshot this store still holds,
    /// in ascending version order.
    ///
    /// What `GetIpamPrefixListResolverVersions` reports, and exactly the set whose entries
    /// `GetIpamPrefixListResolverVersionEntries` can answer — see
    /// [`MAX_IPAM_PREFIX_LIST_RESOLVER_VERSIONS_RETAINED`] for why that is not every version the
    /// resolver has ever created.
    pub fn ipam_prefix_list_resolver_held_versions(&self, resolver_id: &str) -> Vec<i64> {
        self.ipam_prefix_list_resolver_version_entries
            .keys()
            .filter(|(held_id, _)| held_id == resolver_id)
            .map(|(_, version)| *version)
            .collect()
    }

    /// The CIDRs the version `version` of the resolver `resolver_id` names snapshotted, or
    /// `None` when this store holds no snapshot of that version.
    pub fn ipam_prefix_list_resolver_version_entries_of(
        &self,
        resolver_id: &str,
        version: i64,
    ) -> Option<&[String]> {
        self.ipam_prefix_list_resolver_version_entries
            .get(&(resolver_id.to_string(), version))
            .map(Vec::as_slice)
    }

    /// Snapshot what the resolver `resolver_id` selects as the version `version`, dropping the
    /// resolver's oldest snapshot once it holds
    /// [`MAX_IPAM_PREFIX_LIST_RESOLVER_VERSIONS_RETAINED`] of them.
    ///
    /// Called by [`Self::create_ipam_prefix_list_resolver_version`], its one caller, so a
    /// version's entries are taken at the instant the version is created and never recomputed
    /// afterwards. The bytes a snapshot holds are charged to the store's budget and the dropped
    /// one's are given back, so the budget keeps tracking what this store holds; a snapshot the
    /// budget has no room for is not stored, and the version then holds no entries rather than
    /// the store growing past [`MAX_STORED_BYTES`].
    pub(super) fn snapshot_ipam_prefix_list_resolver_version(
        &mut self,
        resolver_id: &str,
        version: i64,
    ) {
        let entries = self.ipam_prefix_list_resolver_selected_cidrs(resolver_id);
        let charge = ipam_prefix_list_resolver_version_entry_bytes(&entries);
        if self.would_exceed_stored_bytes(charge) {
            return;
        }
        self.add_stored_bytes(charge);
        self.ipam_prefix_list_resolver_version_entries
            .insert((resolver_id.to_string(), version), entries);
        while self.ipam_prefix_list_resolver_held_versions(resolver_id).len()
            > MAX_IPAM_PREFIX_LIST_RESOLVER_VERSIONS_RETAINED
        {
            let Some(oldest) = self
                .ipam_prefix_list_resolver_held_versions(resolver_id)
                .first()
                .copied()
            else {
                break;
            };
            let dropped = self
                .ipam_prefix_list_resolver_version_entries
                .remove(&(resolver_id.to_string(), oldest));
            if let Some(dropped) = dropped {
                self.release_stored_bytes(ipam_prefix_list_resolver_version_entry_bytes(&dropped));
            }
        }
    }
}

/// One CIDR a rule may select, with the attributes a condition compares against.
///
/// A rule's conditions ask about the RESOURCE a prefix comes from — "conditions specify criteria
/// such as resource type, tags, account IDs, and Regions"
/// (`IpamPrefixListResolverRule$Conditions`) — so each candidate carries what its source knows
/// about it and a condition about an attribute the source does not carry selects nothing, the
/// same answer any absent attribute gives.
#[derive(Debug, Clone, Default)]
struct IpamPrefixListResolverCandidate {
    /// The prefix itself, which is what a selection ultimately reports.
    cidr: String,
    /// The IPAM pool the prefix comes out of, when its source knows one.
    ipam_pool_id: Option<String>,
    /// The resource holding the prefix, when its source knows one.
    resource_id: Option<String>,
    /// The account owning that resource, when its source knows one.
    resource_owner: Option<String>,
    /// The Region that resource is in, when its source knows one.
    resource_region: Option<String>,
    /// The tags of that resource.
    resource_tags: Vec<IpamResourceTag>,
}

impl IpamPrefixListResolverCandidate {
    /// Does this candidate satisfy `condition`?
    ///
    /// A condition names ONE attribute and compares it under its own operation: `equals` keeps a
    /// candidate whose attribute is the named value, `not-equals` keeps one whose attribute is
    /// anything else, and `subnet-of` — "a CIDR block to match against. This condition selects
    /// CIDRs that fall within or match the specified CIDR range"
    /// (`IpamPrefixListResolverRuleCondition$Cidr`) — keeps a prefix inside the named range. A
    /// condition naming no attribute at all narrows nothing, so it holds.
    fn satisfies(&self, condition: &IpamPrefixListResolverRuleCondition) -> bool {
        let operation = condition.operation.as_deref().unwrap_or_default();
        if let Some(cidr) = condition.cidr.as_deref() {
            let inside = cidr_block_contains_block(cidr, &self.cidr);
            let matched = match operation {
                IPAM_PREFIX_LIST_RESOLVER_CONDITION_SUBNET_OF => inside,
                IPAM_PREFIX_LIST_RESOLVER_CONDITION_NOT_EQUALS => self.cidr != cidr,
                _ => self.cidr == cidr,
            };
            if !matched {
                return false;
            }
        }
        for (named, held) in [
            (condition.ipam_pool_id.as_deref(), self.ipam_pool_id.as_deref()),
            (condition.resource_id.as_deref(), self.resource_id.as_deref()),
            (
                condition.resource_owner.as_deref(),
                self.resource_owner.as_deref(),
            ),
            (
                condition.resource_region.as_deref(),
                self.resource_region.as_deref(),
            ),
        ] {
            let Some(named) = named else {
                continue;
            };
            let equal = held == Some(named);
            if operation == IPAM_PREFIX_LIST_RESOLVER_CONDITION_NOT_EQUALS {
                if equal {
                    return false;
                }
            } else if !equal {
                return false;
            }
        }
        if let Some(tag) = condition.resource_tag.as_ref() {
            let held = self
                .resource_tags
                .iter()
                .any(|carried| carried.key == tag.key && carried.value == tag.value);
            if (operation == IPAM_PREFIX_LIST_RESOLVER_CONDITION_NOT_EQUALS) == held {
                return false;
            }
        }
        true
    }
}
