// SPDX-License-Identifier: CC0-1.0

//! Where a constraint one of a MAP's VALUES broke is stated, and with what.
//!
//! # The rule
//!
//! A map member's VALUE shape is constrained as any other leaf of an input is, and a value
//! outside those constraints is a bad REQUEST. AWS states that refusal at the MAP MEMBER,
//! carrying the value shape's WHOLE declared requirement set — `Value at '<map member>' failed
//! to satisfy constraint: Map value must satisfy constraint: [ … ]` — exactly as a constraint
//! one ELEMENT of a list broke is stated at the list member
//! ([`super::input_validation`]) and as the one a map's KEY broke is
//! ([`crate::state::map_key_refusal`]). So two offending entries of one map, and two
//! constraints one value broke, are ONE validation error about one member, and the sentence
//! cannot be grown by the request.
//!
//! The framework's own walk reports it at the ENTRY instead (`<map member>.<key>`) with the
//! one constraint that failed, because that walk reads a map's key as a path SEGMENT
//! (`aws_smithy_schema_server::constraints::path`) — a divergence that walk states in its own
//! source and leaves to the service, since telling the two apart needs the wrapper clause this
//! module supplies. The grouping the shared renderer performs for a top-level map member
//! (`service_common::validation_message::map_value_set_clause`) does not reach these maps:
//! every one of them sits INSIDE a structure the body nests, so the member a clause is stated
//! at is a path rather than a top-level member name.
//!
//! WHICH maps: every map this model declares a constrained value shape for, which is every
//! `ParametersMap` of it — the engine configuration's additional configs, its Spark
//! properties, the properties of each of its classifications, and the parameters both
//! data-catalog writes take ([`crate::state::MAP_MEMBERS`] names them, and
//! [`crate::state::map_of_entry`] is the one reading of which member a path's entry sat
//! under). The one other map of this model, a monitoring configuration's log types, declares
//! no constraint on its values at all
//! (`smithy_query(query="shape",shape="LogTypeValue",model_path="services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json")`),
//! so no walk refuses one and there is nothing to state at it.

/// The clause this service states for a violation reported at `path`, when that path names an
/// ENTRY of one of this model's constrained maps — and `None` for every other path, which
/// keeps the clause and the member path the framework's walk gave it.
///
/// The sentence, the bracketed set and the order its requirements are listed in are the shared
/// ones (`service_common::validation_message`), so a clause about a map's values here and the
/// same clause stated for a top-level map of another service cannot be worded differently.
pub(crate) fn map_value_clause(path: &str) -> Option<String> {
    let map = crate::state::map_of_entry(path)?;
    Some(::service_common::validation_message::collection_clause(
        map,
        // No value at all, as every clause of this service states none
        // ([`super::input_validation::withholds_value`]): the map a clause names is not quoted
        // back, which is also what keeps one offending map one validation error.
        None,
        &::service_common::validation_message::map_value_set_requirement(
            &crate::state::map_value_requirements(),
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::map_value_clause;

    /// The clause the value shape of every `ParametersMap` of this model earns, written out
    /// here rather than read off the implementation, so a clause that lost a requirement,
    /// reordered the set or renamed the member fails the row.
    fn expected(member_path: &str) -> String {
        format!(
            "Value at '{member_path}' failed to satisfy constraint: Map value must satisfy \
             constraint: [Member must have length less than or equal to 51200, Member must \
             have length greater than or equal to 0]"
        )
    }

    /// RULE: a constraint one of a map's values broke is stated at the MAP MEMBER with the
    /// value shape's whole declared set, wherever this model nests such a map; a violation
    /// about anything else keeps the clause the walk gave it.
    ///
    /// The rows span every map of the model, both positions a classification's map is reached
    /// through, each member the engine configuration is carried under, a key that itself
    /// carries a dot and one spelled like a map member, and the paths that are no map entry at
    /// all.
    #[test]
    fn a_map_value_is_stated_at_the_map_member_with_the_whole_declared_set() {
        // (case, the violation's path, the member a clause is stated at)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "an additional config of a query submission",
                "engineConfiguration.additionalConfigs.NotebookId",
                Some("engineConfiguration.additionalConfigs"),
            ),
            (
                "a Spark property, whose key carries dots of its own",
                "engineConfiguration.sparkProperties.spark.sql.shuffle.partitions",
                Some("engineConfiguration.sparkProperties"),
            ),
            (
                "the properties of the first classification",
                "engineConfiguration.classifications.1.member.properties.max-dpu-count",
                Some("engineConfiguration.classifications.1.member.properties"),
            ),
            (
                "the properties of a later classification",
                "engineConfiguration.classifications.7.member.properties.min-dpu-count",
                Some("engineConfiguration.classifications.7.member.properties"),
            ),
            (
                "the engine configuration a workgroup create carries",
                "configuration.engineConfiguration.sparkProperties.spark.jars",
                Some("configuration.engineConfiguration.sparkProperties"),
            ),
            (
                "the engine configuration a workgroup update carries",
                "configurationUpdates.engineConfiguration.additionalConfigs.NotebookId",
                Some("configurationUpdates.engineConfiguration.additionalConfigs"),
            ),
            (
                "the parameters a data-catalog write takes",
                "parameters.metadata-function",
                Some("parameters"),
            ),
            (
                // The member is found from the FRONT of the path, so a key spelled like a map
                // member of this model is still read as the key it is.
                "a key spelled like a map member",
                "engineConfiguration.additionalConfigs.parameters",
                Some("engineConfiguration.additionalConfigs"),
            ),
            (
                "the map member itself, with no entry under it",
                "engineConfiguration.sparkProperties",
                None,
            ),
            ("a scalar member of the same request", "queryString", None),
            (
                "a member of a nested structure that is no map",
                "resultConfiguration.outputLocation",
                None,
            ),
            (
                "an element of a list, which keeps its own grouping",
                "executionParameters.1.member",
                None,
            ),
            (
                "an entry of the one map whose values this model does not constrain",
                "engineConfiguration.logTypes.driver",
                None,
            ),
        ];
        for (case, path, member) in rows {
            let stated = map_value_clause(path);
            assert_eq!(
                stated.as_deref(),
                member.map(expected).as_deref(),
                "case {case:?}: expected a clause at {member:?}, got {stated:?}"
            );
        }
    }
}
