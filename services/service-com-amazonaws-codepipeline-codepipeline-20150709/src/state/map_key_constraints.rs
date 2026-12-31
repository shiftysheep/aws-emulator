// SPDX-License-Identifier: CC0-1.0

//! The constraints a MAP's key shape declares, applied to the keys a request carries.
//!
//! A `@pattern` or `@length` on a map's KEY shape is a requirement of every entry's key,
//! exactly as a constraint on the value shape is a requirement of every entry's value. The
//! framework's constraint walk reaches neither the key nor its traits — it captures an
//! entry's key only as the PATH segment it reports the value under
//! (`vendor/smithy-schema-server/src/constraints.rs`: "Map *keys* are not covered") — so a
//! service whose input surface carries a constrained-key map applies that constraint
//! itself, at the boundary the walk would have applied it at: before the request is served,
//! with nothing of the request's own work done.
//!
//! WHAT a violation is reported as is the map MEMBER's own failure, not the entry's: the
//! constraint belongs to the key shape, which every entry of that member shares, so one
//! clause states the key shape's whole constraint set at the member's path however many
//! keys broke it, and no key of the caller's is quoted back. The expression is quoted the
//! way every other `@pattern` clause of this service quotes one
//! ([`crate::service::pattern_requirement`]), so one member's own clause and the set stated
//! at a map's keys cannot disagree about the form an expression is published in.

/// The `@pattern` `OutputVariablesKey` declares — the key shape of `OutputVariablesMap`,
/// the map a job worker reports its output variables in
/// (`smithy_query query="shape" shape="OutputVariablesKey,OutputVariablesMap"` reports
/// `key OutputVariablesKey`, pattern `^[A-Za-z0-9@\-_]+$`).
pub const OUTPUT_VARIABLES_KEY_PATTERN: &str = r"^[A-Za-z0-9@\-_]+$";

/// The member name a job result carries that map under, which is the path its clause
/// states (`PutJobSuccessResult$outputVariables`).
pub const OUTPUT_VARIABLES_MEMBER: &str = "outputVariables";

/// The clause a constraint set stated at a map's KEYS is worded as: the map member's path
/// and the key shape's requirement, bracketed as the set it is.
///
/// The frame is the one every entry-shape constraint of this service is stated in (a map's
/// VALUE shape states `Map value must satisfy constraint: [...]`, worded in
/// `crate::service`), with the subject the keys rather than the values.
pub fn map_key_clause(member: &str, requirement: &str) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Map keys must satisfy constraint: \
         [{requirement}]"
    )
}

/// The refusal message for the keys of `member` held to the `@pattern` `pattern`, or
/// `None` when every key satisfies it.
///
/// The expression is a MODEL CONSTANT and is applied as every `@pattern` of this tree is
/// applied — as a find over the value, by the engine the framework's own boundary validates
/// with (`service_common::unapplied_patterns::modelled_pattern_admits`) — so a key is held
/// to exactly what the model states and the anchors that make the match total are the
/// model's own.
///
/// ONE clause whatever the number of offending keys: the requirement reported is the key
/// shape's, which the member declares once.
pub fn map_key_pattern_refusal<'a>(
    member: &str,
    pattern: &'static str,
    keys: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let off_pattern = keys
        .into_iter()
        .any(|key| !::service_common::unapplied_patterns::modelled_pattern_admits(pattern, key));
    off_pattern.then(|| {
        format!(
            "1 validation error detected: {}",
            map_key_clause(member, &crate::service::pattern_requirement(pattern))
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a key the key shape's expression admits states nothing, and one it does not
    /// states the member's own clause with that expression quoted as the service publishes
    /// it — whatever the key's shape, and however many of the keys broke it.
    #[test]
    fn only_a_key_outside_the_expression_is_refused() {
        // The rows differ along what the rule generalises over: which character class the
        // key is built from, where the offending character sits, and how many keys the map
        // carries. Each admitted key is one `OutputVariablesKey`'s own class
        // (`^[A-Za-z0-9@\-_]+$`) allows.
        let rows: [(&str, &[&str], bool); 9] = [
            ("no keys at all", &[], false),
            ("a plain name", &["buildid"], false),
            ("every admitted class", &["build-id_1@a"], false),
            ("upper case and digits", &["BUILD9"], false),
            ("several admitted keys", &["a", "Z_9", "x@y"], false),
            ("a space inside", &["build id"], true),
            ("a leading space", &[" buildid"], true),
            ("an empty key", &[""], true),
            ("one of several off pattern", &["ok", "not ok", "fine"], true),
        ];
        let expected = format!(
            "1 validation error detected: Value at '{OUTPUT_VARIABLES_MEMBER}' failed to \
             satisfy constraint: Map keys must satisfy constraint: [Member must satisfy \
             regular expression pattern: [A-Za-z0-9@\\-_]+]"
        );
        for (case, keys, refused) in rows {
            let answer = map_key_pattern_refusal(
                OUTPUT_VARIABLES_MEMBER,
                OUTPUT_VARIABLES_KEY_PATTERN,
                keys.iter().copied(),
            );
            match refused {
                true => assert_eq!(
                    answer.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected the keys clause, got {answer:?}"
                ),
                false => assert!(
                    answer.is_none(),
                    "case {case:?}: expected no refusal, got {answer:?}"
                ),
            }
        }
    }
}
