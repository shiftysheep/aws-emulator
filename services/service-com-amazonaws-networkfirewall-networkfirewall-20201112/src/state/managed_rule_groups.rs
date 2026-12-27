// SPDX-License-Identifier: CC0-1.0

//! The rule groups Amazon Web Services PUBLISHES: a second collection this
//! service answers from, beside the rule groups the account created.
//!
//! `ListRuleGroups$Scope` states that there are two: "the default setting of
//! `ACCOUNT` or a setting of `NULL` returns all of the rule groups in your
//! account. A setting of `MANAGED` returns all available managed rule groups."
//! Nothing creates a published rule group — `CreateRuleGroup` makes an account
//! one — so the published collection is SEEDED here, as a catalog, and read
//! everywhere a published rule group is named: the managed listing, and the
//! stateful rule-group references of a firewall policy, which reserve the
//! referenced rule group's capacity.
//!
//! What identifies a published rule group is its ARN in Amazon Web Services' own
//! account namespace ([`MANAGED_ACCOUNT`]) rather than the caller's, and
//! `RuleGroupMetadata$VendorName` — "the name of the Amazon Web Services
//! Marketplace seller that provides this rule group" — names Amazon Web Services
//! itself ([`MANAGED_VENDOR_NAME`]) for every one of them. The catalog holds no
//! Region: the same rule groups are published in every Region, so a listing
//! builds each ARN for the Region its request was signed for and a reference is
//! read in the Region its own ARN names.
//!
//! Each row carries the rule ORDER its rules are written for, which is what makes
//! a reference to it valid or not in a given firewall policy: a published rule
//! group is offered in a `DEFAULT_ACTION_ORDER` and a `STRICT_ORDER` form, named
//! by the suffix of its name, and the engine-form rule groups
//! ([`super::RULE_GROUP_IPS`]) carry their rules in neither order's form and so
//! run under both.
//!
//! Each row also carries its own `RuleGroupType`, which is what
//! `ListRuleGroups$Type` — "indicates whether the rule group is stateless or
//! stateful" — narrows the listing by, and which fixes the resource type of its
//! ARN ([`arn_type_of`]): the classic forms of a protection are `STATEFUL` rule
//! groups published under `stateful-rulegroup`, its engine form an `IPS` rule
//! group published under `ips-rulegroup`.

use std::sync::OnceLock;
use std::time::SystemTime;

use super::{
    DEFAULT_RULE_ORDER, RULE_GROUP_IPS, RULE_GROUP_STATEFUL, RULE_GROUP_STATELESS, RuleGroupFilter,
    STRICT_RULE_ORDER,
};
use crate::ops::types::RuleGroupMetadata;

/// The account field the ARN of a rule group Amazon Web Services publishes
/// carries in place of an account id: the rule group belongs to Amazon Web
/// Services, not to the account that references it.
pub const MANAGED_ACCOUNT: &str = "aws-managed";

/// `RuleGroupMetadata$VendorName` for every rule group in this catalog: Amazon
/// Web Services publishes them itself.
pub const MANAGED_VENDOR_NAME: &str = "AWS";

/// The ARN resource type an `IPS` rule group carries, beside the
/// [`super::ARN_TYPE_STATEFUL_RULE_GROUP`] a `STATEFUL` one carries.
pub const ARN_TYPE_IPS_RULE_GROUP: &str = "ips-rulegroup";

/// The ARN resource type a rule group of `rule_group_type` is addressed under.
///
/// `DescribeRuleGroup$Type` is "required for requests that do not include the
/// `RuleGroupARN`", so the ARN carries what the name alone does not: the engine
/// a rule group's rules run in. An `IPS` rule group is addressed under
/// [`ARN_TYPE_IPS_RULE_GROUP`]; every other type a published rule group is
/// offered in holds stateful rules and is addressed as the account's own
/// stateful rule groups are ([`super::rule_group_arn_type`]).
pub fn arn_type_of(rule_group_type: &str) -> &'static str {
    if rule_group_type == RULE_GROUP_IPS {
        ARN_TYPE_IPS_RULE_GROUP
    } else {
        super::rule_group_arn_type(rule_group_type)
    }
}

/// `ResourceManagedType` members
/// (`smithy_query(query="shape",shape="ResourceManagedType")`): "the general
/// category of the Amazon Web Services managed rule group"
/// (`ListRuleGroups$ManagedType`).
pub const MANAGED_TYPE_THREAT_SIGNATURES: &str = "AWS_MANAGED_THREAT_SIGNATURES";
/// See [`MANAGED_TYPE_THREAT_SIGNATURES`].
pub const MANAGED_TYPE_DOMAIN_LISTS: &str = "AWS_MANAGED_DOMAIN_LISTS";
/// See [`MANAGED_TYPE_THREAT_SIGNATURES`].
pub const MANAGED_TYPE_ACTIVE_THREAT_DEFENSE: &str = "ACTIVE_THREAT_DEFENSE";
/// See [`MANAGED_TYPE_THREAT_SIGNATURES`]. The category of a rule group a
/// Marketplace PARTNER publishes, of which this catalog holds none: a partner
/// listing is subscribed to through Amazon Web Services Marketplace, which this
/// emulator has none of.
pub const MANAGED_TYPE_PARTNER: &str = "PARTNER_MANAGED";

/// The `SubscriptionStatus` every rule group in this catalog reports
/// (`smithy_query(query="shape",shape="SubscriptionStatus")`).
///
/// `ListRuleGroups$SubscriptionStatus` "filters the results to show only rule
/// groups with the specified subscription status", which distinguishes a
/// Marketplace listing an account has subscribed to from one it has not. Every
/// rule group Amazon Web Services publishes is available to every account, so
/// each of them is subscribed; the rule groups that can be unsubscribed are the
/// partner ones this catalog holds none of
/// ([`MANAGED_TYPE_PARTNER`]).
pub const MANAGED_SUBSCRIPTION_STATUS: &str = "SUBSCRIBED";
/// See [`MANAGED_SUBSCRIPTION_STATUS`].
pub const UNSUBSCRIBED_STATUS: &str = "NOT_SUBSCRIBED";

/// The `RuleGroupType` the classic forms of a published protection are offered
/// in: they hold stateful rules, so a firewall policy references them through
/// its `StatefulRuleGroupReferences`.
pub const PUBLISHED_STATEFUL_TYPE: &str = RULE_GROUP_STATEFUL;

/// The `RuleGroupType` the engine form of a published protection is offered in:
/// its rules are the ones a Next Generation policy's IPS section evaluates.
/// INFERRED, not stated by the model: `RuleGroupType` names the engine a rule
/// group's rules run in, and the managed listing reports the engine form of a
/// protection beside its classic forms, under the ARN resource type that engine
/// addresses ([`arn_type_of`]).
pub const PUBLISHED_IPS_TYPE: &str = RULE_GROUP_IPS;

/// The capacity a published rule group reserves in a firewall policy that
/// references it, which is what the policy's `ConsumedStatefulRuleCapacity`
/// reports for that reference.
///
/// A rule group's capacity is "the maximum operating resources that this rule
/// group can use ... when you reference a rule group from a firewall policy,
/// Network Firewall reserves this capacity for the rule group"
/// (`CreateRuleGroupRequest$Capacity`). A published rule group is not created
/// through this API, so its capacity is the one Amazon Web Services published it
/// with: the catalog records the 1,000 units a published stateful rule group
/// reserves.
pub const MANAGED_RULE_GROUP_CAPACITY: i32 = 1_000;

/// When the rule groups this catalog publishes were last changed here.
///
/// `RuleGroupResponse$LastModifiedTime` and the metadata read's own
/// `LastModifiedTime` are "a timestamp indicating when the rule group was last
/// modified". Nothing in this API modifies a published rule group — the catalog
/// is a fixed collection, seeded rather than created ([`CATALOG`]) — so the one
/// change this service can report for its rows is the instant it published them,
/// which is the instant this collection first became readable. It is fixed on the
/// first read and never moves after that, so two reads of the same published rule
/// group report the same instant.
pub fn published_at() -> SystemTime {
    static PUBLISHED_AT: OnceLock<SystemTime> = OnceLock::new();
    *PUBLISHED_AT.get_or_init(SystemTime::now)
}

/// One rule group Amazon Web Services publishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagedRuleGroup {
    /// `RuleGroupMetadata$Name`: "the descriptive name of the rule group".
    pub name: &'static str,
    /// What the protection this rule group carries PROTECTS AGAINST, as the
    /// published listing states it — `Description` of the metadata read
    /// ("returns the metadata objects for the specified rule group").
    ///
    /// Part of the published row rather than something this service composes:
    /// the rule groups below are published with a description of the protection
    /// they carry, the same way they are published with a name and a capacity,
    /// and the forms of one protection ([`CATALOG`]) share the protection and so
    /// share its description — what differs between them is the rule ORDER their
    /// rules are written for, which [`Self::rule_order`] carries.
    pub description: &'static str,
    /// The `RuleGroupType` it is published as, which `ListRuleGroups$Type`
    /// narrows the listing by and which fixes the resource type of its ARN.
    pub rule_group_type: &'static str,
    /// Which [`MANAGED_TYPE_THREAT_SIGNATURES`]-style category it belongs to.
    pub managed_type: &'static str,
    /// The `RuleOrder` its rules are written for, or `None` for a form that runs
    /// under either order.
    pub rule_order: Option<&'static str>,
}

impl ManagedRuleGroup {
    /// The ARN resource type it is published under, which is part of its ARN and
    /// so part of what identifies it.
    pub fn arn_type(&self) -> &'static str {
        arn_type_of(self.rule_group_type)
    }

    /// Whether it holds stateful rules, the kind a firewall policy's
    /// `StatefulRuleGroupReferences` is for.
    pub fn is_stateful(&self) -> bool {
        self.rule_group_type != RULE_GROUP_STATELESS
    }

    /// The resource part of its ARN, `<type>/<name>`.
    pub fn resource_path(&self) -> String {
        format!("{}/{}", self.arn_type(), self.name)
    }

    /// Its ARN in `region`:
    /// `arn:aws:network-firewall:<region>:aws-managed:<type>/<name>`.
    pub fn arn(&self, region: &str) -> String {
        format!(
            "arn:aws:{}:{region}:{MANAGED_ACCOUNT}:{}",
            super::ARN_NAMESPACE,
            self.resource_path()
        )
    }

    /// The `RuleGroupMetadata` entry `ListRuleGroups` reports for it in
    /// `region`.
    pub fn metadata(&self, region: &str) -> RuleGroupMetadata {
        RuleGroupMetadata {
            name: Some(self.name.to_string()),
            arn: Some(self.arn(region)),
            vendor_name: Some(MANAGED_VENDOR_NAME.to_string()),
        }
    }

    /// Whether its rules run under `rule_order` — the order a firewall policy
    /// that references it is evaluated under ([`super::effective_rule_order`]).
    ///
    /// A form published for one order runs under that order only; one published
    /// for neither runs under both.
    pub fn runs_under(&self, rule_order: &str) -> bool {
        self.rule_order.is_none_or(|published| published == rule_order)
    }

    /// The capacity a reference to it reserves. See
    /// [`MANAGED_RULE_GROUP_CAPACITY`].
    pub fn capacity(&self) -> i32 {
        MANAGED_RULE_GROUP_CAPACITY
    }

    /// The capacity its own rules CONSUME of that capacity.
    ///
    /// A rule group's consumed capacity is what the rules it currently holds
    /// require of it (the account's own rule groups report
    /// [`super::required_capacity`] of their stored document). The rules of a
    /// published rule group are not written through this API — Amazon Web
    /// Services publishes the protection complete and maintains its rules — so
    /// the capacity it is published with is the capacity those rules occupy:
    /// there is no room left over in a published rule group for a caller to
    /// fill, which is why a policy that references it reserves exactly that much
    /// ([`Self::capacity`]).
    pub fn consumed_capacity(&self) -> i32 {
        self.capacity()
    }

    /// Whether `filter` — what a `ListRuleGroups` request narrows the published
    /// collection to — keeps it.
    fn matches(&self, filter: &RuleGroupFilter) -> bool {
        filter
            .managed_type
            .as_ref()
            .is_none_or(|wanted| wanted == self.managed_type)
            && filter
                .subscription_status
                .as_ref()
                .is_none_or(|wanted| wanted == MANAGED_SUBSCRIPTION_STATUS)
            && filter
                .rule_group_type
                .as_ref()
                .is_none_or(|wanted| wanted == self.rule_group_type)
    }
}

/// One published rule group, as a catalog row.
const fn published_group(
    name: &'static str,
    rule_group_type: &'static str,
    managed_type: &'static str,
    rule_order: Option<&'static str>,
    description: &'static str,
) -> ManagedRuleGroup {
    ManagedRuleGroup {
        name,
        description,
        rule_group_type,
        managed_type,
        rule_order,
    }
}

/// The protection each published DOMAIN LIST carries, as the developer guide's
/// "Domain list rule groups" table states it — one per protection, shared by the
/// forms it is published in.
const ABUSED_LEGIT_MALWARE_DOMAINS: &str =
    "Domains of compromised legitimate hosts that are distributing malware";
/// See [`ABUSED_LEGIT_MALWARE_DOMAINS`].
const MALWARE_DOMAINS: &str = "Domains that are known to be distributing malware";
/// See [`ABUSED_LEGIT_MALWARE_DOMAINS`].
const ABUSED_LEGIT_BOT_NET_DOMAINS: &str = "Domains of compromised legitimate hosts that are \
     known to host botnet command and control servers";
/// See [`ABUSED_LEGIT_MALWARE_DOMAINS`].
const BOT_NET_DOMAINS: &str =
    "Domains that are known to host botnet command and control servers";

/// The protection each published THREAT SIGNATURE set carries, as the developer
/// guide's "Threat signature rule groups" table states it — one per signature
/// category, shared by the two orders it is published in.
const SIGNATURES_BOTNET: &str = "Signatures that detect botnet command and control activity";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_BOTNET_WEB: &str =
    "Signatures that detect web-based botnet command and control activity";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_BOTNET_WINDOWS: &str =
    "Signatures that detect Windows-based botnet command and control activity";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_DOS: &str = "Signatures that detect denial of service attempts";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_EMERGING_EVENTS: &str = "Signatures that detect threats from emerging events";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_EXPLOITS: &str =
    "Signatures that detect attempts to exploit software vulnerabilities";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_FUP: &str =
    "Signatures that detect traffic that commonly breaches an acceptable use policy";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_IOC: &str = "Signatures that detect known indicators of compromise";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_MALWARE: &str = "Signatures that detect malware activity";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_MALWARE_COINMINING: &str =
    "Signatures that detect coin mining malware activity";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_MALWARE_MOBILE: &str =
    "Signatures that detect malware activity on mobile devices";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_MALWARE_WEB: &str = "Signatures that detect web-based malware activity";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_PHISHING: &str = "Signatures that detect phishing activity";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_SCANNERS: &str =
    "Signatures that detect reconnaissance and scanning activity";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_SUSPECT: &str = "Signatures that detect suspect traffic";
/// See [`SIGNATURES_BOTNET`].
const SIGNATURES_WEB_ATTACKS: &str = "Signatures that detect attacks against web applications";

/// The protection the published ACTIVE THREAT DEFENSE rule group carries, as the
/// developer guide's "Active threat defense rule group" table states it.
const ATTACK_INFRASTRUCTURE: &str = "Rules that block traffic to and from the infrastructure \
     that Amazon threat intelligence identifies as active attack infrastructure";

/// The `RuleGroupType` the classic forms of a protection are published as.
const STATEFUL: &str = PUBLISHED_STATEFUL_TYPE;
/// See [`STATEFUL`]: the type its engine form is published as.
const IPS: &str = PUBLISHED_IPS_TYPE;
/// The rule order the `…ActionOrder` form of a published rule group is written
/// for.
const ACTION: Option<&'static str> = Some(DEFAULT_RULE_ORDER);
/// The rule order the `…StrictOrder` form is written for.
const STRICT: Option<&'static str> = Some(STRICT_RULE_ORDER);
/// What an engine-form rule group is written for: either order.
const EITHER: Option<&'static str> = None;

/// Every rule group Amazon Web Services publishes, in no particular order (a
/// listing orders them by their published name — see [`catalog`]).
///
/// The rows are the managed rule groups the Network Firewall developer guide
/// publishes — its "Domain list rule groups", "Threat signature rule groups" and
/// "Active threat defense rule group" tables — each in the forms it publishes
/// them in: the domain lists and the signature sets in an `…ActionOrder` and a
/// `…StrictOrder` form as `STATEFUL` rule groups, and the domain lists and the
/// active threat defense protection in their engine form as `IPS` rule groups.
pub const CATALOG: [ManagedRuleGroup; 45] = [
    // Domain lists.
    published_group("AbusedLegitMalwareDomains", IPS, MANAGED_TYPE_DOMAIN_LISTS, EITHER, ABUSED_LEGIT_MALWARE_DOMAINS),
    published_group("AbusedLegitMalwareDomainsActionOrder", STATEFUL, MANAGED_TYPE_DOMAIN_LISTS, ACTION, ABUSED_LEGIT_MALWARE_DOMAINS),
    published_group("AbusedLegitMalwareDomainsStrictOrder", STATEFUL, MANAGED_TYPE_DOMAIN_LISTS, STRICT, ABUSED_LEGIT_MALWARE_DOMAINS),
    published_group("MalwareDomains", IPS, MANAGED_TYPE_DOMAIN_LISTS, EITHER, MALWARE_DOMAINS),
    published_group("MalwareDomainsActionOrder", STATEFUL, MANAGED_TYPE_DOMAIN_LISTS, ACTION, MALWARE_DOMAINS),
    published_group("MalwareDomainsStrictOrder", STATEFUL, MANAGED_TYPE_DOMAIN_LISTS, STRICT, MALWARE_DOMAINS),
    published_group("AbusedLegitBotNetCommandAndControlDomains", IPS, MANAGED_TYPE_DOMAIN_LISTS, EITHER, ABUSED_LEGIT_BOT_NET_DOMAINS),
    published_group("AbusedLegitBotNetCommandAndControlDomainsActionOrder", STATEFUL, MANAGED_TYPE_DOMAIN_LISTS, ACTION, ABUSED_LEGIT_BOT_NET_DOMAINS),
    published_group("AbusedLegitBotNetCommandAndControlDomainsStrictOrder", STATEFUL, MANAGED_TYPE_DOMAIN_LISTS, STRICT, ABUSED_LEGIT_BOT_NET_DOMAINS),
    published_group("BotNetCommandAndControlDomains", IPS, MANAGED_TYPE_DOMAIN_LISTS, EITHER, BOT_NET_DOMAINS),
    published_group("BotNetCommandAndControlDomainsActionOrder", STATEFUL, MANAGED_TYPE_DOMAIN_LISTS, ACTION, BOT_NET_DOMAINS),
    published_group("BotNetCommandAndControlDomainsStrictOrder", STATEFUL, MANAGED_TYPE_DOMAIN_LISTS, STRICT, BOT_NET_DOMAINS),
    // Threat signatures.
    published_group("ThreatSignaturesBotnetActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_BOTNET),
    published_group("ThreatSignaturesBotnetStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_BOTNET),
    published_group("ThreatSignaturesBotnetWebActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_BOTNET_WEB),
    published_group("ThreatSignaturesBotnetWebStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_BOTNET_WEB),
    published_group("ThreatSignaturesBotnetWindowsActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_BOTNET_WINDOWS),
    published_group("ThreatSignaturesBotnetWindowsStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_BOTNET_WINDOWS),
    published_group("ThreatSignaturesDoSActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_DOS),
    published_group("ThreatSignaturesDoSStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_DOS),
    published_group("ThreatSignaturesEmergingEventsActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_EMERGING_EVENTS),
    published_group("ThreatSignaturesEmergingEventsStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_EMERGING_EVENTS),
    published_group("ThreatSignaturesExploitsActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_EXPLOITS),
    published_group("ThreatSignaturesExploitsStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_EXPLOITS),
    published_group("ThreatSignaturesFUPActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_FUP),
    published_group("ThreatSignaturesFUPStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_FUP),
    published_group("ThreatSignaturesIOCActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_IOC),
    published_group("ThreatSignaturesIOCStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_IOC),
    published_group("ThreatSignaturesMalwareActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_MALWARE),
    published_group("ThreatSignaturesMalwareStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_MALWARE),
    published_group("ThreatSignaturesMalwareCoinminingActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_MALWARE_COINMINING),
    published_group("ThreatSignaturesMalwareCoinminingStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_MALWARE_COINMINING),
    published_group("ThreatSignaturesMalwareMobileActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_MALWARE_MOBILE),
    published_group("ThreatSignaturesMalwareMobileStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_MALWARE_MOBILE),
    published_group("ThreatSignaturesMalwareWebActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_MALWARE_WEB),
    published_group("ThreatSignaturesMalwareWebStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_MALWARE_WEB),
    published_group("ThreatSignaturesPhishingActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_PHISHING),
    published_group("ThreatSignaturesPhishingStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_PHISHING),
    published_group("ThreatSignaturesScannersActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_SCANNERS),
    published_group("ThreatSignaturesScannersStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_SCANNERS),
    published_group("ThreatSignaturesSuspectActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_SUSPECT),
    published_group("ThreatSignaturesSuspectStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_SUSPECT),
    published_group("ThreatSignaturesWebAttacksActionOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, ACTION, SIGNATURES_WEB_ATTACKS),
    published_group("ThreatSignaturesWebAttacksStrictOrder", STATEFUL, MANAGED_TYPE_THREAT_SIGNATURES, STRICT, SIGNATURES_WEB_ATTACKS),
    // Active threat defense.
    published_group("AttackInfrastructure", IPS, MANAGED_TYPE_ACTIVE_THREAT_DEFENSE, EITHER, ATTACK_INFRASTRUCTURE),
];

/// The published rule group `arn` names, or `None` when it names none.
///
/// A published rule group is addressed by an ARN of this service carrying Amazon
/// Web Services' own account field ([`MANAGED_ACCOUNT`]) and a resource field
/// naming one of the catalog's rows. The REGION the ARN names is not matched
/// against anything: the same rule groups are published in every Region, so an
/// ARN that names one of them names it wherever the caller is.
pub fn published(arn: &str) -> Option<&'static ManagedRuleGroup> {
    let parsed = ::service_common::arn::parse_of(arn, super::ARN_NAMESPACE)?;
    if parsed.account != MANAGED_ACCOUNT {
        return None;
    }
    let resource_type = parsed.resource_type();
    let name = ::service_common::arn::resource_id_of_type(arn, resource_type)?;
    CATALOG
        .iter()
        .find(|entry| entry.arn_type() == resource_type && entry.name == name)
}

/// The published rule groups `filter` selects, as the `(cursor key, metadata)`
/// pairs [`super::paginate`] cuts into a page, in catalog order.
///
/// The key is the published NAME, which identifies a rule group within this
/// catalog on its own: Amazon Web Services publishes each protection under a name
/// of its own, naming the form it is published in (`…ActionOrder`,
/// `…StrictOrder`, or the bare protection for the engine form), so no two rows
/// share one. That is what an account rule group's key cannot be — a name there
/// is unique only within its type, so the account listing keys its entries by the
/// resource path instead — and it puts the catalog in the order a client reads
/// the published names in.
pub fn catalog(region: &str, filter: &RuleGroupFilter) -> Vec<(String, RuleGroupMetadata)> {
    let mut entries: Vec<(String, RuleGroupMetadata)> = CATALOG
        .iter()
        .filter(|entry| entry.matches(filter))
        .map(|entry| (entry.name.to_string(), entry.metadata(region)))
        .collect();
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every row of the catalog is addressable by the ARN the listing
    /// reports for it, in whatever Region the caller asks from.
    #[test]
    fn every_published_rule_group_resolves_from_its_own_arn() {
        for region in ["us-west-2", "eu-west-1", "ap-southeast-2"] {
            for entry in &CATALOG {
                let arn = entry.arn(region);
                assert_eq!(
                    published(&arn),
                    Some(entry),
                    "case {region} {}: expected the ARN the listing reports to resolve back to \
                     its own row, got {:?}",
                    entry.name,
                    published(&arn)
                );
            }
        }
    }

    /// RULE: a rule group the catalog does not publish is not published, however
    /// closely its ARN resembles one that is.
    #[test]
    fn an_arn_outside_the_catalog_names_no_published_rule_group() {
        let cases = [
            // The account's own namespace, not Amazon Web Services'.
            format!(
                "arn:aws:network-firewall:us-west-2:000000000000:{}",
                CATALOG[0].resource_path()
            ),
            // A published account namespace, a name nothing publishes.
            "arn:aws:network-firewall:us-west-2:aws-managed:stateful-rulegroup/NotPublished"
                .to_string(),
            // A published name under the wrong resource type.
            "arn:aws:network-firewall:us-west-2:aws-managed:stateless-rulegroup/MalwareDomainsStrictOrder"
                .to_string(),
            // Another vendor's resource.
            "arn:aws:s3:::aws-managed/MalwareDomainsStrictOrder".to_string(),
            // Not an ARN at all.
            "MalwareDomainsStrictOrder".to_string(),
        ];
        for arn in cases {
            assert!(
                published(&arn).is_none(),
                "case {arn}: expected no published rule group, got {:?}",
                published(&arn)
            );
        }
    }

    /// RULE: each published form runs under the rule order it is published for,
    /// and an engine form under both.
    #[test]
    fn a_published_form_runs_under_the_order_it_is_published_for() {
        for entry in &CATALOG {
            for order in [DEFAULT_RULE_ORDER, STRICT_RULE_ORDER] {
                let expected = entry.rule_order.is_none_or(|published| published == order);
                assert_eq!(
                    entry.runs_under(order),
                    expected,
                    "case {} under {order}: expected {expected} for a form published for {:?}",
                    entry.name,
                    entry.rule_order
                );
            }
        }
    }

    /// RULE: a published name identifies one row, which is what lets the listing
    /// page by it.
    #[test]
    fn every_published_name_is_unique() {
        let mut names: Vec<&str> = CATALOG.iter().map(|entry| entry.name).collect();
        names.sort_unstable();
        let total = names.len();
        names.dedup();
        assert_eq!(
            names.len(),
            total,
            "case catalog: expected {total} distinct published names, got {}",
            names.len()
        );
    }

    /// RULE: every published row describes the protection it carries, within the
    /// length `Description` declares, and the forms of ONE protection describe it
    /// the same way — what differs between them is the rule order their rules are
    /// written for.
    #[test]
    fn every_published_rule_group_describes_its_protection() {
        // `Description`'s declared maximum
        // (`smithy_query(query="shape",shape="Description")`: @length 0..512).
        const MAX_DESCRIPTION: usize = 512;
        for entry in &CATALOG {
            assert!(
                !entry.description.is_empty() && entry.description.len() <= MAX_DESCRIPTION,
                "case {}: expected a description of at most {MAX_DESCRIPTION} characters, got {:?}",
                entry.name,
                entry.description
            );
        }

        // The forms one protection is published in: its engine form and the two
        // rule orders, each named by the suffix of the protection's own name.
        for protection in [
            "AbusedLegitMalwareDomains",
            "MalwareDomains",
            "AbusedLegitBotNetCommandAndControlDomains",
            "BotNetCommandAndControlDomains",
        ] {
            let forms: Vec<&ManagedRuleGroup> = CATALOG
                .iter()
                .filter(|entry| {
                    entry.name == protection
                        || entry.name == format!("{protection}ActionOrder")
                        || entry.name == format!("{protection}StrictOrder")
                })
                .collect();
            assert_eq!(
                forms.len(),
                3,
                "case {protection}: expected the engine form and both orders, got {:?}",
                forms.iter().map(|entry| entry.name).collect::<Vec<_>>()
            );
            for entry in &forms {
                assert_eq!(
                    entry.description, forms[0].description,
                    "case {}: expected every form of {protection} to carry its one description \
                     {:?}, got {:?}",
                    entry.name, forms[0].description, entry.description
                );
            }
        }
    }
}
