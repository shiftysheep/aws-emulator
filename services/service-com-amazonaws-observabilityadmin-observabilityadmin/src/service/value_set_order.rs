// SPDX-License-Identifier: CC0-1.0

//! Which ORDER an enum-constraint clause of this service lists a value set in.
//!
//! # The rule
//!
//! A clause about a member outside an enumerated type's value set names the set it had to be
//! in — `Member must satisfy enum value set: [<value>, …]` — and this endpoint's recorded
//! answers list those values in neither the order the model declares them nor any ordering of
//! the text: the set reaches the sentence as the values of a HASH TABLE, read bucket by
//! bucket.
//!
//! The tree holds both of the tables such a front door is recorded walking, and a service
//! takes the one its OWN recordings show
//! ([`::service_common::validation_message::in_hashed_enum_order`] — 32 buckets, taken from
//! the 31-based string hash of each value, read in bucket order with a shared bucket's chain
//! read from the head each value was pushed onto — against
//! [`::service_common::validation_message::in_tabled_enum_order`], the sixteen-bucket table
//! read forward). This endpoint's is the FIRST: the status set its recordings name, declared
//! `Initializing, Running, Stopped, Impaired`, is stated `Stopped, Initializing, Impaired,
//! Running`, which is that table's bucket order with the one shared bucket
//! (`Stopped` and `Initializing`) read the way it reads a chain; the other table's width and
//! chain direction do not produce it (the test below pins the first and that it is not the
//! declared order).
//!
//! Nothing of the order is derived here: the hash, the table and the chain direction are the
//! tree's one statement of them, so this module is only which of the two this endpoint shows.
//! It is a property of the enumerated TYPE rather than of one member, one operation or one
//! clause, so every clause of this endpoint that names a value set is ordered by it — the
//! clause the validating walk reports for a modelled `@enum` and any this endpoint words
//! itself — and a type the model later gains needs no row anywhere.

/// `violation` with the value set of its enum requirement stated in the order this endpoint
/// names one in, and every other violation untouched: the tree's own derivation of that
/// order, named for what it is here.
pub(super) use ::service_common::validation_message::in_hashed_enum_order as naming_the_value_set_in_order;

#[cfg(test)]
mod tests {
    use super::naming_the_value_set_in_order;
    use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};

    /// The values as a model declares them, as the framework's walk hands them over.
    fn declared(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    /// A violation refusing a value outside `values`, as the walk reports one.
    fn outside(path: &str, values: &[&str]) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(declared(values)),
            value: None,
            sensitive: false,
        }
    }

    /// RULE: a value set is named in the order of the table this endpoint's refusals are
    /// recorded walking, which is not the order the model declares the values in.
    ///
    /// The rows span what the rule generalises over: the number of values a set holds (one,
    /// three and four), whether two of them share a bucket of that table (the status set's
    /// `Stopped` and `Initializing` do, and the set read for it is the recorded one), and the
    /// enumerated type the set belongs to. The sets are the model's: `smithy_query(\
    /// query="shape",shape="ThirdPartyTelemetryEnrichmentStatus,SetupFormat,TelemetryType,\
    /// AzureTelemetryType")`.
    #[test]
    fn a_value_set_is_named_in_the_recorded_table_order() {
        let rows: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
            (
                "the four values a third-party enrichment's status admits",
                vec!["Initializing", "Running", "Stopped", "Impaired"],
                vec!["Stopped", "Initializing", "Impaired", "Running"],
            ),
            (
                "the one value a setup format admits",
                vec!["BICEP"],
                vec!["BICEP"],
            ),
            (
                "the four kinds of telemetry a rule configures",
                vec!["Logs", "Metrics", "Traces", "Insights"],
                vec!["Metrics", "Traces", "Logs", "Insights"],
            ),
            (
                "the three kinds of telemetry an Azure scope carries",
                vec!["ResourceLogs", "Metrics", "FlowLogs"],
                vec!["Metrics", "FlowLogs", "ResourceLogs"],
            ),
        ];
        for (case, values, expected) in rows {
            let stated = naming_the_value_set_in_order(&outside("status", &values));
            let expected = ViolationKind::EnumValue(declared(&expected));
            assert_eq!(
                stated.kind, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.kind
            );
        }
    }

    /// RULE: the ordering reaches the clause through the violation's own requirement, and no
    /// other requirement is touched by it.
    #[test]
    fn only_an_enum_requirement_is_reordered() {
        let length = naming_the_value_set_in_order(&Violation {
            path: "name".to_string(),
            kind: ViolationKind::MinLength(3),
            value: Some("ab".to_string()),
            sensitive: false,
        });
        assert_eq!(
            length.kind,
            ViolationKind::MinLength(3),
            "case {:?}: expected the requirement untouched, got {:?}",
            "a value shorter than a declared minimum",
            length.kind
        );
        assert_eq!(
            length.value.as_deref(),
            Some("ab"),
            "case {:?}: expected the value half untouched, got {:?}",
            "a value shorter than a declared minimum",
            length.value
        );
    }
}
