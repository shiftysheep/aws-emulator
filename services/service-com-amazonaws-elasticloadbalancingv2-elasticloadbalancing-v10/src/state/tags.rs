// SPDX-License-Identifier: CC0-1.0

//! The TAGS of this service's resources: where each kind of resource keeps its tag
//! collection, and how a tag operation reaches it from an ARN.
//!
//! `DescribeTags` "can describe the tags for one or more Application Load Balancers, Network
//! Load Balancers, Gateway Load Balancers, target groups, listeners, or rules", and `AddTags`
//! and `RemoveTags` write the same collections, so one pair of accessors serves every tag
//! operation: the read ([`ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State::tags_of`])
//! and its mutable half ([`ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State::tags_of_mut`]).
//! Every taggable resource keeps its tags on its own record, so one lookup per store finds
//! them whatever kind the ARN names — including the one rule that has no record of its own,
//! a listener's DEFAULT rule, whose tags live on the listener beside it.

use super::*;

impl ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State {
    /// The tags stored on the resource `arn` names, or `None` when this store holds no
    /// resource with that ARN.
    ///
    /// Every taggable resource keeps its tags on its own record, so one lookup per store
    /// finds them whatever kind the ARN names. A listener rule's record lives on its
    /// listener, which [`Self::rule_record`] resolves through the ARN itself rather than
    /// through a scan — and a listener's DEFAULT rule, which has no record of its own, keeps
    /// its tags on the listener beside it ([`Self::default_rule_tags`]).
    pub fn tags_of(&self, arn: &str) -> Option<&HashMap<String, String>> {
        self.load_balancers
            .get(arn)
            .map(|record| &record.tags)
            .or_else(|| self.target_groups.get(arn).map(|record| &record.tags))
            .or_else(|| self.listeners.get(arn).map(|record| &record.tags))
            .or_else(|| self.trust_stores.get(arn).map(|record| &record.tags))
            .or_else(|| self.rule_record(arn).map(|record| &record.tags))
            .or_else(|| self.default_rule_tags(arn))
    }

    /// The tags stored on the DEFAULT rule `arn` names, or `None` when `arn` is no default
    /// rule of any listener this store holds.
    ///
    /// A listener's default rule is "created … with the listener" and carries its default
    /// actions, so it has no record of its own ([`ListenerRecord::default_rule`]) — but it IS
    /// a rule resource of this service, which a client that enumerates a listener's rules and
    /// then reads or writes their tags addresses by its ARN. Resolved through the one listener
    /// lookup [`Self::rule_record`] uses, so it costs no scan of the store.
    pub fn default_rule_tags(&self, arn: &str) -> Option<&HashMap<String, String>> {
        let listener = self.listeners.get(&rule_listener_arn(arn)?)?;
        listener
            .is_default_rule(arn)
            .then_some(&listener.default_rule_tags)
    }

    /// The tags stored on the resource `arn` names, to WRITE, or `None` when this store
    /// holds no resource with that ARN — the mutable half of [`Self::tags_of`], which a
    /// tag write goes through.
    ///
    /// The kind the ARN itself declares picks the store to look in ([`taggable_resource`]),
    /// so one lookup resolves the record and an ARN of no kind this service knows
    /// resolves nothing to write to.
    pub fn tags_of_mut(&mut self, arn: &str) -> Option<&mut HashMap<String, String>> {
        match taggable_resource(arn)? {
            TaggableResource::LoadBalancer => {
                self.load_balancers.get_mut(arn).map(|rec| &mut rec.tags)
            }
            TaggableResource::TargetGroup => {
                self.target_groups.get_mut(arn).map(|rec| &mut rec.tags)
            }
            TaggableResource::Listener => self.listeners.get_mut(arn).map(|rec| &mut rec.tags),
            TaggableResource::TrustStore => {
                self.trust_stores.get_mut(arn).map(|rec| &mut rec.tags)
            }
            TaggableResource::Rule => {
                // One listener lookup serves both: the rule a caller added keeps its tags on
                // its own record, and the listener's DEFAULT rule — which has none — keeps
                // them on the listener ([`Self::default_rule_tags`]).
                let listener = self.listeners.get_mut(&rule_listener_arn(arn)?)?;
                if listener.is_default_rule(arn) {
                    return Some(&mut listener.default_rule_tags);
                }
                listener
                    .rules
                    .iter_mut()
                    .find(|rule| rule.arn == arn)
                    .map(|rec| &mut rec.tags)
            }
        }
    }
}
