// SPDX-License-Identifier: CC0-1.0

//! Which members of this model a request-validation refusal states NO value for.
//!
//! # The rule
//!
//! A constraint clause of this API names the member it refused and, for most members, quotes
//! the value the request carried — that echo is the one place the refusal reports the
//! offending input back. A member whose value the model marks `@sensitive` is the exception:
//! its clause names the member and the requirement and quotes nothing, so a caller that logs
//! or surfaces the refusal has not been handed the value with it.
//!
//! # Why the model and not the runtime schemas
//!
//! The framework's validating walk drops the value of a violation it recorded on a member
//! that is ITSELF marked (`vendor/smithy-schema-server/src/constraints.rs`, read-only from
//! here), and nothing more: a member reached THROUGH a marked shape — this model marks whole
//! structures (`AnalysisParameter`, `PopulationAnalysisSqlParameters`,
//! `ProtectedQuerySQLParameters`), and everything inside such a structure is part of that
//! member's value — keeps its echo, because the runtime schemas that walk carries hold the
//! CONSTRAINT traits and not `@sensitive` on the shape a member was reached through.
//!
//! So the decision is read off this service's own model, through the shared reading of it
//! ([`::service_common::sensitive_members::WithheldMembers`], whose module states the rule
//! per member NAME and why): nothing here is keyed to an operation, a member name or a
//! value, so the rule holds for every marked member of every operation at whatever depth a
//! refusal found one.
//!
//! The CLAUSE is not this module's: a violation this module answers for is stated with the
//! framework's own withheld form, by [`super::modelled_refusals`] marking the violation and
//! the framework writing `Value at '<member path>' failed to satisfy constraint: …` for it.

use ::std::sync::LazyLock;

use ::service_common::sensitive_members::WithheldMembers;

/// This service's Smithy model: the one source for which of its members carry `@sensitive`,
/// and so for which values a refusal states none.
///
/// Embedded from the copy this crate's build script writes out of that file: the model's
/// WIRE FACTS, without the entries nothing here reads, carried as one DEFLATE stream and
/// inflated on the first read rather than held expanded in this binary's read-only data.
static MODEL_JSON: ::smithy_model_embed::CompressedModel =
    ::smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda.json.deflate"
    )));

/// The members of this model whose value a refusal WITHHOLDS, read off [`MODEL_JSON`] rather
/// than listed here.
///
/// Built once, on the first refusal that needs it, and asked per clause
/// ([`withholds_value`]).
static WITHHELD_MEMBERS: LazyLock<WithheldMembers> =
    LazyLock::new(|| WithheldMembers::from_model(MODEL_JSON.as_str()));

/// Whether a clause reported at `member_path` states NO value: the ONE place this service
/// makes that decision, so the modelled envelope and the framework's own refusal seam cannot
/// disagree about a member.
pub(super) fn withholds_value(member_path: &str) -> bool {
    WITHHELD_MEMBERS.withholds_value(member_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a clause states no value where the member, or a shape it was reached through,
    /// carries `@sensitive`; every other member keeps the value half.
    ///
    /// The rows span the positions this model marks a value at, and the ones it does not: a
    /// member of a `@sensitive` STRUCTURE reached as a list element, a member of a
    /// `@sensitive` structure reached through a union, the marked member itself, a marked
    /// member reached through a union, a name the model marks on one input member and not on
    /// another — which no member path can tell apart, so neither is withheld — and three
    /// members no shape on their path marks: a top-level identifier, a list of unmarked
    /// elements, and a member of an unmarked nested structure.
    #[test]
    fn a_marked_member_is_stated_with_no_value() {
        // (case, the member path a clause is stated at, states no value?)
        let rows: [(&str, &str, bool); 8] = [
            (
                "a member of the sensitive analysis-parameter structure",
                "analysisParameters.1.member.name",
                true,
            ),
            (
                "a member of the sensitive sql-parameter structure, through a union",
                "populationAnalysisConfiguration.sqlParameters.analysisTemplateArn",
                true,
            ),
            ("the marked member itself", "sqlParameters", true),
            ("a marked member reached through a union", "source.text", true),
            // `parameters` is marked on the protected-query and protected-job parameter
            // structures and not on every input member of that name, and a member path does
            // not say which member it was reached as.
            ("a name marked on some members only", "parameters", false),
            ("a membership identifier", "membershipIdentifier", false),
            ("a list of table aliases", "names.1.member", false),
            (
                "a member of an unmarked nested structure",
                "tableReference.snowflake.tableName",
                false,
            ),
        ];
        for (case, path, expected) in rows {
            let withheld = withholds_value(path);
            assert_eq!(
                withheld, expected,
                "case {case:?}: expected withholds_value({path:?}) to be {expected}, got \
                 {withheld} over the withheld set {:?}",
                WITHHELD_MEMBERS.names()
            );
        }
    }
}
