// SPDX-License-Identifier: CC0-1.0

//! The ANALYSIS RULE an intermediate table holds.
//!
//! "Creates an analysis rule for an intermediate table. Only the CUSTOM analysis rule type is
//! supported. Only the intermediate table owner can call this operation."
//! (`smithy_query(query="doc",shape="CreateIntermediateTableAnalysisRule")`), so a rule is a
//! sub-resource of ONE intermediate table, addressed under it and its analysis rule type by
//! every operation that reaches one.
//!
//! What is stored is the modelled [`IntermediateTableAnalysisRule`] as-is, like the analysis rule
//! a configured table holds ([`CleanRoomsState::configured_table_analysis_rule`]): every one of
//! its members is absolute (nothing about it depends on who is asking), so a read reports it
//! without deriving anything per caller. The key is the `(intermediate table id, analysis rule
//! type)` pair the analysis-rule operations address a rule by
//! (`/memberships/{membershipIdentifier}/intermediateTables/{intermediateTableIdentifier}/analysisRule/{analysisRuleType}`),
//! so a read is a lookup and not a scan, and which types a table holds a rule for stays on the
//! table itself, in `IntermediateTable$analysisRuleTypes`.

use super::*;

use crate::ops::types::{
    IntermediateTableAnalysisRule, IntermediateTableAnalysisRulePolicy,
    IntermediateTableAnalysisRulePolicyV1,
};

/// The `IntermediateTableAnalysisRuleType` an `IntermediateTableAnalysisRulePolicy` carries:
/// each member of the `IntermediateTableAnalysisRulePolicyV1` union is the policy of exactly one
/// rule type, the same pairing [`configured_table_analysis_rule_policy_type`] states for the
/// configured-table plane. The model declares ONE member of that union (`custom`) and ONE
/// catalog value (`IntermediateTableAnalysisRuleType`: CUSTOM) — "Only the CUSTOM analysis rule
/// type is supported" — so this is the type every policy the boundary admits carries.
pub fn intermediate_table_analysis_rule_policy_type(
    policy: &IntermediateTableAnalysisRulePolicy,
) -> &'static str {
    match policy {
        IntermediateTableAnalysisRulePolicy::V1(v1) => match v1 {
            IntermediateTableAnalysisRulePolicyV1::Custom(_) => ANALYSIS_RULE_TYPE_CUSTOM,
        },
    }
}

/// The internal rule-class name ([`analysis_rule_type_internal_name`]) as the intermediate-table
/// plane renders it: the class name as one CamelCase word, the form this plane's refusals report
/// a rule class by, the same form the association plane uses
/// ([`configured_table_association_analysis_rule_type_internal_name`]).
pub fn intermediate_table_analysis_rule_type_internal_name(analysis_rule_type: &str) -> String {
    capitalised_words(analysis_rule_type_internal_name(analysis_rule_type), "")
}

/// What the service says when the `(intermediate table, analysis rule type)` pair a request
/// addresses holds no analysis rule.
///
/// The variable parts are the identifier the REQUEST carried, echoed as sent, and the rule type
/// rendered by the INTERNAL name of its rule class
/// ([`intermediate_table_analysis_rule_type_internal_name`]) rather than by the catalog value the
/// path carried: the pair is the rule's identity, so the refusal names the pair that resolved to
/// nothing rather than describing the table. Worded like the configured-table and association
/// refusals ([`no_such_configured_table_analysis_rule_message`]), which name the same rule class
/// the same way, because the three name the same kind of miss.
pub fn no_such_intermediate_table_analysis_rule_message(
    intermediate_table_identifier: &str,
    analysis_rule_type: &str,
) -> String {
    format!(
        "No such analysis rule with intermediateTableId: {intermediate_table_identifier} and type {}",
        intermediate_table_analysis_rule_type_internal_name(analysis_rule_type)
    )
}

/// The message `CreateIntermediateTableAnalysisRule` reports when the intermediate table it
/// addresses already holds an analysis rule of the type the request asks for.
///
/// A rule is identified by its `(intermediate table, analysis rule type)` pair, so what a second
/// create collides with is the STORED rule of that pair, and the sentence states exactly that:
/// the membership the request addressed, the table under it, and the rule class that table
/// already holds a rule of. The three variable parts are the request's own `membershipIdentifier`
/// and `intermediateTableIdentifier` and the type the STORED rule carries — the closing clause is
/// a statement about stored state, so the type is read from that state rather than echoed from the
/// request, and it is rendered by the internal name of its rule class
/// ([`intermediate_table_analysis_rule_type_internal_name`]), the form every refusal of this plane
/// names a rule class by. Everything else is fixed text: it opens on the membership because an
/// intermediate table is addressed in a membership's namespace, and closes on the clause the
/// configured-table plane closes the same collision with
/// ([`configured_table_analysis_rule_exists_message`]), which likewise names the table addressed
/// and the rule class already held.
pub fn intermediate_table_analysis_rule_exists_message(
    membership_id: &str,
    intermediate_table_identifier: &str,
    held_analysis_rule_type: &str,
) -> String {
    format!(
        "For the membership: {membership_id}, the intermediate table: \
         {intermediate_table_identifier} already has a {} analysis rule.",
        intermediate_table_analysis_rule_type_internal_name(held_analysis_rule_type)
    )
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The analysis rule of `analysis_rule_type` stored for intermediate table
    /// `intermediate_table_id`, if any.
    pub fn intermediate_table_analysis_rule(
        &self,
        intermediate_table_id: &str,
        analysis_rule_type: &str,
    ) -> Option<&IntermediateTableAnalysisRule> {
        self.intermediate_table_analysis_rules.get(&(
            intermediate_table_id.to_string(),
            analysis_rule_type.to_string(),
        ))
    }

    /// Persist `rule` and record its type on the intermediate table it belongs to.
    ///
    /// `IntermediateTable$analysisRuleTypes` is "the types of analysis rules associated with this
    /// intermediate table", so it is maintained here rather than recomputed by every reader, and
    /// the table's `updateTime` moves to the rule's instant because that member of it has
    /// changed — the same way a configured table records the rules it holds
    /// ([`Self::insert_configured_table_analysis_rule`]).
    pub fn insert_intermediate_table_analysis_rule(&mut self, rule: IntermediateTableAnalysisRule) {
        let intermediate_table_id = rule.intermediate_table_identifier.clone();
        let rule_type = rule.analysis_rule_type.clone();
        if let Some(table) = self.intermediate_tables.get_mut(&intermediate_table_id) {
            let held = table.analysis_rule_types.get_or_insert_with(Vec::new);
            if !held.contains(&rule_type) {
                held.push(rule_type.clone());
            }
            table.update_time = rule.update_time;
        }
        self.intermediate_table_analysis_rules
            .insert((intermediate_table_id, rule_type), rule);
    }

    /// Replace the policy of the analysis rule `analysis_rule_type` of intermediate table
    /// `intermediate_table_id`, and move the rule's `updateTime` to `at`.
    ///
    /// Answers `None` when the pair holds no rule, so a caller refuses the update rather than
    /// minting one: `UpdateIntermediateTableAnalysisRule` updates an analysis rule, and
    /// `CreateIntermediateTableAnalysisRule` is what mints one. The rule's `createTime` and the
    /// table's `analysisRuleTypes` are untouched — the set of types the table holds a rule for
    /// has not changed.
    pub fn update_intermediate_table_analysis_rule_policy(
        &mut self,
        intermediate_table_id: &str,
        analysis_rule_type: &str,
        policy: IntermediateTableAnalysisRulePolicy,
        at: ::aws_smithy_types::DateTime,
    ) -> Option<&IntermediateTableAnalysisRule> {
        let rule = self.intermediate_table_analysis_rules.get_mut(&(
            intermediate_table_id.to_string(),
            analysis_rule_type.to_string(),
        ))?;
        rule.analysis_rule_policy = policy;
        rule.update_time = at;
        Some(rule)
    }

    /// Drop the analysis rule `analysis_rule_type` of intermediate table
    /// `intermediate_table_id`, and stop reporting that type on the table.
    ///
    /// The mirror of [`Self::insert_intermediate_table_analysis_rule`]: the type leaves
    /// `IntermediateTable$analysisRuleTypes` with the rule, and the table's `updateTime` moves to
    /// `at` because that member of it has changed. `None` means the pair held no rule, so
    /// nothing was dropped.
    pub fn remove_intermediate_table_analysis_rule(
        &mut self,
        intermediate_table_id: &str,
        analysis_rule_type: &str,
        at: ::aws_smithy_types::DateTime,
    ) -> Option<IntermediateTableAnalysisRule> {
        let removed = self.intermediate_table_analysis_rules.remove(&(
            intermediate_table_id.to_string(),
            analysis_rule_type.to_string(),
        ))?;
        if let Some(table) = self.intermediate_tables.get_mut(intermediate_table_id) {
            if let Some(held) = table.analysis_rule_types.as_mut() {
                held.retain(|held| held != analysis_rule_type);
            }
            table.update_time = at;
        }
        Some(removed)
    }

    /// Drop every analysis rule of intermediate table `intermediate_table_id`.
    ///
    /// A rule is a sub-resource of ONE intermediate table (every operation that addresses one
    /// does so under that table), so it is not reachable once the table is gone: it goes with it
    /// rather than staying behind and being answered for a table nothing is stored at.
    pub fn remove_intermediate_table_analysis_rules_of(&mut self, intermediate_table_id: &str) {
        self.intermediate_table_analysis_rules
            .retain(|(table_id, _), _| table_id != intermediate_table_id);
    }
}
