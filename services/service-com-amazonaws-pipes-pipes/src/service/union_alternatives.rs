// SPDX-License-Identifier: CC0-1.0

//! What this service's front door says about a value carried at a member the model types as a
//! UNION, when that value is none of the alternatives the union declares.
//!
//! A union is validated as a CHOICE: the value has to be exactly one of the alternatives the
//! model declares, and an alternative is satisfied only when the member it names carries a
//! value its own shape admits. A value that satisfies none of them is reported by the clause
//! the body-schema validator states for a choice — the count of alternatives it was matched
//! against and how many of them it matched ([`no_alternative_matched`]) — and by NO clause about
//! the member inside it: the finding is about the CHOICE, so which alternative the caller
//! half-filled is not what the validator reports.
//!
//! The framework's constraint walk reaches no value inside a union — it walks the built input,
//! whose union value carries its member's value as a variant rather than as a member position —
//! so this is where such a value is judged, from the DOCUMENT the caller sent
//! ([`super::submitted_document`]), which is the document a schema validator walks anyway.
//!
//! Reference data about the model, kept apart from the layer that applies it
//! ([`super::FrontDoor`]): WHICH positions of this service's requests carry a union, and what
//! each union's alternatives ask of a value.

use ::service_common::ordered_json::Document;

/// One position of a pipes request that carries a union.
struct UnionPosition {
    /// The members that lead to it, outermost first, as the model names them — which is how
    /// the wire body names them too.
    at: &'static [&'static str],
    /// The alternatives the union declares, as the model names them.
    alternatives: &'static [&'static str],
}

/// Every position of a request of this service whose member the model types as a UNION, with
/// the alternatives that union declares.
///
/// Source: the members of `PipeSourceParameters` and `UpdatePipeSourceParameters` in
/// `smithy-model/com-amazonaws-pipes-pipes.json`, which name the same members
/// (`smithy_query(query="shape",shape="MQBrokerAccessCredentials,MSKAccessCredentials,SelfManagedKafkaAccessConfigurationCredentials")`)
/// — an Amazon MQ broker's credentials are the one-alternative `MQBrokerAccessCredentials`, an
/// Amazon MSK cluster's the two-alternative `MSKAccessCredentials`, and a self-managed Kafka
/// cluster's the four-alternative `SelfManagedKafkaAccessConfigurationCredentials`. No other
/// member of either write's input, at any depth, is typed as a union.
const UNION_POSITIONS: &[UnionPosition] = &[
    UnionPosition {
        at: &["SourceParameters", "ActiveMQBrokerParameters", "Credentials"],
        alternatives: &["BasicAuth"],
    },
    UnionPosition {
        at: &["SourceParameters", "RabbitMQBrokerParameters", "Credentials"],
        alternatives: &["BasicAuth"],
    },
    UnionPosition {
        at: &[
            "SourceParameters",
            "ManagedStreamingKafkaParameters",
            "Credentials",
        ],
        alternatives: &["SaslScram512Auth", "ClientCertificateTlsAuth"],
    },
    UnionPosition {
        at: &[
            "SourceParameters",
            "SelfManagedKafkaParameters",
            "Credentials",
        ],
        alternatives: &[
            "BasicAuth",
            "SaslScram512Auth",
            "SaslScram256Auth",
            "ClientCertificateTlsAuth",
        ],
    },
];

/// What every alternative of those unions asks of a value: each names a member targeting
/// `SecretManagerArn`, so an alternative is satisfied by the ARN of a Secrets Manager secret
/// and by nothing else.
///
/// Source: that shape's own `@pattern` and `@length(min: 1, max: 1600)` in the same model. The
/// expression is applied the one way every modelled expression in this tree is
/// (`service_common::unapplied_patterns`), so a value an alternative admits here is one the
/// boundary would admit at a member declaring that shape.
const SECRET_ARN_PATTERN: &str = r"^(^arn:aws([a-z]|\-)*:secretsmanager:([a-z]{2,4}((-gov)|(-de)|(-iso([a-z]?)))?-[a-z]+(-\d{1})?):(\d{12}):secret:.+)$";
const SECRET_ARN_LENGTH: ::std::ops::RangeInclusive<usize> = 1..=1600;

/// The clause the body-schema validator states for a value that is none of the alternatives a
/// union declares: the fixed sentence of the class, with the count of alternatives the value
/// was matched against — the union's own, from the model — as its one variable part.
///
/// Nothing of the request is echoed: a choice that matched none of its alternatives is reported
/// as the choice it failed, not as the value that failed it.
fn no_alternative_matched(alternatives: usize) -> String {
    format!("instance failed to match exactly one schema (matched 0 out of {alternatives})")
}

/// One clause per union-valued position of `submitted` whose value matches none of that union's
/// alternatives, each beside the PATH of that value as the validating walk spells one, so the
/// clause can be stated where the other findings about that request place it. Empty for a
/// request carrying no union value and for one whose union values are each exactly one
/// alternative.
///
/// A position the body does not state carries no value to judge, and neither does one that is
/// not an object: a union arrives as the object naming its alternative, and a body that spells
/// something else there is refused by the codec that reads it before this layer is asked.
pub(super) fn unmatched_alternatives(submitted: Option<&Document>) -> Vec<(String, String)> {
    let Some(body) = submitted else {
        return Vec::new();
    };
    UNION_POSITIONS
        .iter()
        .filter_map(|position| {
            let value = stated_at(body, position.at)?;
            let object = value.members()?;
            (!matches_one_alternative(object, position.alternatives)).then(|| {
                (
                    walked_path(position.at),
                    no_alternative_matched(position.alternatives.len()),
                )
            })
        })
        .collect()
}

/// The path of the position `at`, as the validating walk spells a path: the members that lead
/// to it joined by `.`, each with its first character lowered
/// (`aws_smithy_schema_server::constraints::path`), so a position of this table is ordered
/// among the violations that walk recorded by the one reading of a path.
fn walked_path(at: &[&str]) -> String {
    at.iter()
        .map(|member| ::aws_smithy_schema_server::constraints::path::member(member))
        .collect::<Vec<String>>()
        .join(".")
}

/// The value the submitted document states at the member path `at`, for a document that states
/// one.
fn stated_at<'a>(body: &'a Document, at: &[&str]) -> Option<&'a Document> {
    let mut value = body;
    for member in at {
        value = value.get(member)?;
    }
    Some(value)
}

/// Whether the object `stated` is exactly ONE of `alternatives`: it names a single member, that
/// member is one of them, and the value it carries is one that alternative admits.
///
/// Every alternative of this model's unions carries a Secrets Manager secret ARN, so what it
/// admits is that shape's own bounds and expression.
fn matches_one_alternative(stated: &[(String, Document)], alternatives: &[&str]) -> bool {
    let [(named, value)] = stated else {
        return false;
    };
    if !alternatives.contains(&named.as_str()) {
        return false;
    }
    value.text().is_some_and(|secret| {
        SECRET_ARN_LENGTH.contains(&secret.chars().count())
            && ::service_common::unapplied_patterns::modelled_pattern_admits(
                SECRET_ARN_PATTERN,
                secret,
            )
    })
}

#[cfg(test)]
mod tests {
    //! Which union values the front door reports a choice failure for, over a SET of them. The
    //! rule is driven through real requests in `tests/all/union_credentials.rs`.

    use super::*;

    /// A secret ARN every alternative admits.
    const SECRET: &str = "arn:aws:secretsmanager:us-west-2:000000000000:secret:broker";

    /// A body carrying `credentials` at the self-managed Kafka source's credentials position.
    fn body(credentials: &str) -> Document {
        Document::read(&format!(
            r#"{{"SourceParameters":{{"SelfManagedKafkaParameters":
                {{"TopicName":"orders","Credentials":{credentials}}}}}}}"#
        ))
        .expect("the test body is JSON")
    }

    /// RULE: a union value that is exactly one alternative is reported by no clause, and one
    /// that is none of them by the choice clause naming how many alternatives it was matched
    /// against.
    #[test]
    fn a_union_value_matching_no_alternative_states_the_choice_clause() {
        // (case, the credentials the body states, the clauses the front door states)
        let rows: Vec<(&str, String, Vec<String>)> = vec![
            (
                "one-alternative-carrying-a-secret-arn",
                format!(r#"{{"BasicAuth":"{SECRET}"}}"#),
                Vec::new(),
            ),
            (
                "another-alternative-carrying-a-secret-arn",
                format!(r#"{{"SaslScram256Auth":"{SECRET}"}}"#),
                Vec::new(),
            ),
            (
                "an-alternative-carrying-text-that-is-no-arn",
                r#"{"SaslScram256Auth":"not-an-arn"}"#.to_string(),
                vec![no_alternative_matched(4)],
            ),
            (
                "an-alternative-carrying-an-empty-value",
                r#"{"SaslScram512Auth":""}"#.to_string(),
                vec![no_alternative_matched(4)],
            ),
            (
                "an-alternative-carrying-a-value-past-the-length-maximum",
                format!(
                    r#"{{"BasicAuth":"{SECRET}{}"}}"#,
                    "s".repeat(1601 - SECRET.len())
                ),
                vec![no_alternative_matched(4)],
            ),
            (
                "no-alternative-at-all",
                "{}".to_string(),
                vec![no_alternative_matched(4)],
            ),
            (
                "two-alternatives-at-once",
                format!(r#"{{"BasicAuth":"{SECRET}","SaslScram256Auth":"{SECRET}"}}"#),
                vec![no_alternative_matched(4)],
            ),
            (
                "a-member-the-union-does-not-declare",
                format!(r#"{{"NoSuchAuth":"{SECRET}"}}"#),
                vec![no_alternative_matched(4)],
            ),
        ];

        for (case, credentials, expected) in rows {
            let stated: Vec<String> = unmatched_alternatives(Some(&body(&credentials)))
                .into_iter()
                .map(|(_, clause)| clause)
                .collect();
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the clauses {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the count the clause names is the union's OWN number of alternatives, so the same
    /// value reported at a position carrying another union states another count.
    ///
    /// The rows span every union-valued position of this service's requests
    /// ([`UNION_POSITIONS`]), including the ones no recording covers.
    #[test]
    fn the_clause_names_the_alternatives_of_the_union_at_that_position() {
        for position in UNION_POSITIONS {
            let path = position.at.join(".");
            let mut document = r#"{"BasicAuth":"not-an-arn"}"#.to_string();
            for member in position.at.iter().rev() {
                document = format!(r#"{{"{member}":{document}}}"#);
            }
            let stated: Vec<String> = unmatched_alternatives(Some(
                &Document::read(&document).expect("the test body is JSON"),
            ))
            .into_iter()
            .map(|(_, clause)| clause)
            .collect();
            let expected = vec![no_alternative_matched(position.alternatives.len())];
            assert_eq!(
                stated, expected,
                "case {path:?}: expected the clauses {expected:?}, got {stated:?}"
            );
        }
    }
}
