// SPDX-License-Identifier: CC0-1.0

//! The RULES of one listener as this store holds them: the records a caller's rules are
//! persisted as, and how a rule ARN resolves to the listener that owns it.
//!
//! A listener's rules are the ones `CreateRule` added, in evaluation order, followed by the
//! listener's own DEFAULT rule, which has no record of its own
//! ([`ListenerRecord::default_rule`]). Every accessor here resolves the owning listener from
//! the rule ARN itself ([`rule_listener_arn`]) rather than scanning the store, so the cost of
//! reaching one rule does not grow with the number of listeners the account holds.

use super::*;

impl ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State {
    /// Every rule of one listener, in the order a paginated read walks them.
    ///
    /// A listener's rules are the ones a caller added, in EVALUATION order — "rules are
    /// evaluated in priority order, from the lowest value to the highest value" — and
    /// then its DEFAULT rule, which is last because it is what runs when no other rule's
    /// conditions are met. Two rules of one listener never share a priority
    /// (`CreateRule` refuses that), so the order is total; the ARN breaks a tie only so
    /// that a page walk is stable whatever the store's iteration order.
    pub fn rules_of(&self, listener: &ListenerRecord) -> Vec<Rule> {
        let mut rules: Vec<Rule> = rules_in_evaluation_order(listener)
            .into_iter()
            .map(RuleRecord::to_shape)
            .collect();
        rules.push(listener.default_rule());
        rules
    }

    /// The record of the rule `arn` names, or `None` when the listener it belongs to
    /// holds no such rule. The listener's DEFAULT rule has no record: it is derived from
    /// the listener itself ([`ListenerRecord::default_rule`]).
    ///
    /// ONE listener lookup, never a scan over the store: a rule ARN is its listener's
    /// with the resource type `listener-rule` and the rule's own id appended
    /// ([`ListenerRecord::default_rule_arn`]), so the owning listener is a pure string
    /// transform of the value asked for.
    pub fn rule_record(&self, arn: &str) -> Option<&RuleRecord> {
        let listener = self.listeners.get(&rule_listener_arn(arn)?)?;
        listener.rules.iter().find(|rule| rule.arn == arn)
    }

    /// The record of the rule `arn` names, to WRITE: the mutable half of
    /// [`Self::rule_record`], resolved through the same one listener lookup.
    pub fn rule_record_mut(&mut self, arn: &str) -> Option<&mut RuleRecord> {
        let listener = self.listeners.get_mut(&rule_listener_arn(arn)?)?;
        listener.rules.iter_mut().find(|rule| rule.arn == arn)
    }

    /// The rule `arn` names, or `None` when no listener in this store holds it.
    ///
    /// Resolved through the same one listener lookup [`Self::rule_record`] uses, so the
    /// cost of resolving one rule does not grow with the number of listeners the store
    /// holds; the listener's own rule list is bounded by [`RULES_PER_LOAD_BALANCER`].
    pub fn rule_by_arn(&self, arn: &str) -> Option<Rule> {
        let listener = self.listeners.get(&rule_listener_arn(arn)?)?;
        self.rules_of(listener)
            .into_iter()
            .find(|rule| rule.rule_arn.as_deref() == Some(arn))
    }

    /// Remove ONE rule a caller added — from the listener that holds it, and with it
    /// every target group association no remaining action of its load balancer keeps
    /// alive — answering whether it was there.
    ///
    /// The owning listener is resolved from the rule ARN itself, as [`Self::rule_record`]
    /// resolves it, so nothing scans the store. A listener's DEFAULT rule is NOT removed
    /// here: it has no record of its own, being derived from the listener
    /// ([`ListenerRecord::default_rule`]), and the operation that would remove it refuses
    /// instead.
    pub fn remove_rule(&mut self, arn: &str, now: SystemTime) -> bool {
        let Some(listener_arn) = rule_listener_arn(arn) else {
            return false;
        };
        let Some(listener) = self.listeners.get_mut(&listener_arn) else {
            return false;
        };
        let held = listener.rules.len();
        listener.rules.retain(|rule| rule.arn != arn);
        if listener.rules.len() == held {
            return false;
        }
        // A load balancer routes to a target group an action of any of its rules forwards
        // to, so the rule going away can be what releases that association — and what
        // lets the target group be deleted.
        let load_balancer_arn = listener.load_balancer_arn.clone();
        self.refresh_target_group_associations(&load_balancer_arn, now);
        true
    }

    /// How many rules a caller has added across every listener of `load_balancer_arn`,
    /// which is what [`RULES_PER_LOAD_BALANCER`] bounds.
    pub fn rule_count_of_load_balancer(&self, load_balancer_arn: &str) -> usize {
        self.listeners
            .values()
            .filter(|listener| listener.load_balancer_arn == load_balancer_arn)
            .map(|listener| listener.rules.len())
            .sum()
    }
}
