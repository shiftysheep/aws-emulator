// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints a request's UNION members carry, which the centralized walk does
//! not reach.
//!
//! The framework's deserialize -> validate -> handle sequence enforces a member's `@length`,
//! `@range`, `@pattern` and value set by reading the trait map codegen attached to that
//! member's schema. A STRUCTURE member carries one; a UNION member does not — the generated
//! union schema declares each member by name, type and index alone
//! (`vendor/smithy-macros/src/lib.rs`) — so a constraint the model declares on a union member
//! reaches no check at all, and a request breaking it runs the handler as if it were valid.
//!
//! That is a gap in WHEN the refusal happens as much as in whether it happens: input
//! constraints are a property of the request alone, so a request breaking one is invalid
//! whatever its identifiers name and whatever this service holds, and is refused as invalid
//! input before any resource is resolved. Enforcing them at the TOP of a handler, ahead of
//! every lookup that handler makes, is the earliest seam this crate owns and keeps that order.
//!
//! What a refusal SAYS is not decided here: a broken constraint is stated as a
//! [`Violation`] — the same structural form the framework's own walk hands over — and worded
//! by the one home for this service's constraint-violation sentences
//! ([`super::validation`]), so a constraint caught here and the same class of constraint
//! caught by the walk cannot be worded two ways.

use service_common::unapplied_patterns::modelled_pattern_admits;
use service_common::validation::quoted_echo;
use smithy_server_runtime::{Refusal, Violation, ViolationKind};

use crate::ops::types::BatchRunSettings;

/// What one union member of a request carries, in the form its modelled constraints read it.
///
/// A list member is read by its element COUNT, which is what `@length` bounds for a
/// collection; a string member by its text, whose characters `@length` counts and which
/// `@pattern` is searched in. A union member targeting a structure carries neither and
/// declares no constraint of its own in this model, so it has no form here.
#[derive(Debug, Clone, Copy)]
enum Submitted<'v> {
    /// A list member, holding this many elements.
    Elements(usize),
    /// A string member, holding this text.
    Text(&'v str),
}

/// The constraints the model declares for ONE union member.
///
/// Keyed by the member's own Smithy shape id rather than by the operation or the path it was
/// carried at, because a constraint belongs to the MEMBER: the same union reached from two
/// operations, or at two depths, is held to one rule.
#[derive(Debug)]
struct DeclaredMember {
    /// The union member's shape id, as the model spells it.
    id: &'static str,
    /// The inclusive minimum its `@length` declares, if any.
    min_length: Option<i64>,
    /// The inclusive maximum its `@length` declares, if any.
    max_length: Option<i64>,
    /// Its `@pattern`, verbatim as the model declares it.
    pattern: Option<&'static str>,
}

/// The member of `BatchRunSettings` a request lists its runs in.
const INLINE_SETTINGS: &str = "com.amazonaws.omics#BatchRunSettings$inlineSettings";

/// The member of `BatchRunSettings` a request names the file holding its runs in.
const S3_URI_SETTINGS: &str = "com.amazonaws.omics#BatchRunSettings$s3UriSettings";

/// The member of `ReferenceItem`, the only other union of this model a constraint reaches.
const REFERENCE_ARN: &str = "com.amazonaws.omics#ReferenceItem$referenceArn";

/// Every union member this model declares a constraint on.
///
/// Source: the union shapes of this model —
/// `smithy_query(query="shape", shape="BatchRunSettings,ReferenceItem,FormatOptions,StoreOptions,VersionOptions", model_path="services/service-com-amazonaws-omics-omics/smithy-model/com-amazonaws-omics-omics.json")`.
/// `BatchRunSettings$inlineSettings` targets a list declared `@length(min 1, max 100)`,
/// `BatchRunSettings$s3UriSettings` and `ReferenceItem$referenceArn` strings declaring a
/// `@length` and a `@pattern` each; the members of `FormatOptions`, `StoreOptions` and
/// `VersionOptions` target structures and declare none, so they have no entry.
/// [`tests::the_table_is_every_constrained_union_member_of_the_shipped_model`] re-derives this
/// table from the shipped model, so a member the model later constrains fails there rather
/// than going unenforced.
static DECLARED_MEMBERS: &[DeclaredMember] = &[
    DeclaredMember {
        id: INLINE_SETTINGS,
        min_length: Some(1),
        max_length: Some(100),
        pattern: None,
    },
    DeclaredMember {
        id: S3_URI_SETTINGS,
        min_length: Some(1),
        max_length: Some(750),
        pattern: Some("^[\\p{L}||\\p{M}||\\p{Z}||\\p{S}||\\p{N}||\\p{P}]+$"),
    },
    DeclaredMember {
        id: REFERENCE_ARN,
        min_length: Some(1),
        max_length: Some(127),
        pattern: Some("^arn:.+$"),
    },
];

/// The message this service states for the `batchRunSettings` union a `StartRunBatch` request
/// carries at `path`, or `None` when the member it holds breaks no modelled constraint.
///
/// The ONE mapping from this union's Rust form to the member the request set and the value it
/// carried; everything after it — which constraints that member declares, which one it broke
/// and how the refusal is worded — is shared with every other union of this model.
pub(crate) fn batch_run_settings_refusal(
    path: &str,
    settings: &BatchRunSettings,
) -> Option<String> {
    let (member, submitted) = match settings {
        BatchRunSettings::inlineSettings(settings) => {
            (INLINE_SETTINGS, Submitted::Elements(settings.len()))
        }
        BatchRunSettings::s3UriSettings(uri) => (S3_URI_SETTINGS, Submitted::Text(uri)),
    };
    refusal(member, path, submitted)
}

/// The message this service states for the union member `id`, carried at `path` with
/// `submitted`, or `None` when it breaks no modelled constraint.
fn refusal(id: &str, path: &str, submitted: Submitted<'_>) -> Option<String> {
    let violation = violation(id, path, submitted)?;
    super::validation::refused(&Refusal::Invalid(vec![violation])).map(|refused| refused.message)
}

/// The violation `submitted` breaks of the constraints declared for union member `id`, stated
/// at the member's own path under `union_path`, or `None` when it breaks none.
///
/// `@length` is checked before `@pattern`, the order the framework's own walk runs them in, so
/// a value breaking both is reported on the same one either path finds it by. A member no
/// entry names declares no constraint and breaks nothing.
fn violation(id: &str, union_path: &str, submitted: Submitted<'_>) -> Option<Violation> {
    let declared = DECLARED_MEMBERS.iter().find(|member| member.id == id)?;
    let path = format!("{union_path}.{}", member_name(id));
    // What `@length` counts, and what the clause states the value as: a collection has no text
    // rendering, so it is summarised by its size exactly as the framework's walk summarises one
    // (`<n> items`) and the wording layer states it from that summary — the collection itself
    // where the size determines it, the member and the requirement alone where it does not.
    let (length, value) = match submitted {
        Submitted::Elements(count) => (count, format!("{count} items")),
        Submitted::Text(text) => (text.chars().count(), quoted_echo(text).into_owned()),
    };
    let measured = i64::try_from(length).unwrap_or(i64::MAX);
    let kind = match (declared.min_length, declared.max_length) {
        (Some(min), _) if measured < min => ViolationKind::MinLength(min),
        (_, Some(max)) if measured > max => ViolationKind::MaxLength(max),
        _ => match (declared.pattern, submitted) {
            (Some(pattern), Submitted::Text(text)) if !modelled_pattern_admits(pattern, text) => {
                ViolationKind::Pattern(pattern.to_string())
            }
            _ => return None,
        },
    };
    Some(Violation {
        path,
        kind,
        value: Some(value),
        sensitive: false,
    })
}

/// The path segment a union member reports under: the member name its shape id ends with.
///
/// A union member is already named in lowerCamel in every model of this API, so the segment is
/// the name as the model spells it.
fn member_name(id: &str) -> &str {
    id.rsplit('$').next().unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use service_common::restated_refusal::serving;

    /// The whole message this service states for a union member of a request `operation` is
    /// serving — the scope the serving layer opens around every one of this service's runs.
    async fn stated(operation: &str, id: &str, path: &str, submitted: Submitted<'_>) -> String {
        serving(operation, async {
            refusal(id, path, submitted).expect("a broken modelled constraint is refused")
        })
        .await
    }

    /// RULE: a union member's modelled `@length` is enforced on the value the request carried,
    /// at the member's own path under the union, and stated in this service's own
    /// constraint-violation sentence. The rows span both ends of the bound, both shapes a
    /// length bound reaches through a union of this model (a list, counted in elements, and a
    /// string, counted in characters) and both unions the model constrains — including the
    /// member the issue that prompted this did not cite.
    #[tokio::test]
    async fn a_union_members_length_bound_is_enforced_on_what_the_request_carried() {
        // (the member, the path the union sits at, what the request carried, the clause stated)
        let rows: &[(&str, &str, Submitted<'_>, &str)] = &[
            (
                INLINE_SETTINGS,
                "batchRunSettings",
                Submitted::Elements(0),
                "Value '[]' at 'batchRunSettings.inlineSettings' failed to satisfy constraint: \
                 Member must have length greater than or equal to 1",
            ),
            (
                INLINE_SETTINGS,
                "batchRunSettings",
                Submitted::Elements(101),
                "Value at 'batchRunSettings.inlineSettings' failed to satisfy constraint: \
                 Member must have length less than or equal to 100",
            ),
            (
                S3_URI_SETTINGS,
                "batchRunSettings",
                Submitted::Text(""),
                "Value '' at 'batchRunSettings.s3UriSettings' failed to satisfy constraint: \
                 Member must have length greater than or equal to 1",
            ),
            (
                REFERENCE_ARN,
                "reference",
                Submitted::Text(""),
                "Value '' at 'reference.referenceArn' failed to satisfy constraint: Member must \
                 have length greater than or equal to 1",
            ),
        ];
        for (id, path, submitted, clause) in rows {
            let message = stated("StartRunBatch", id, path, *submitted).await;
            let expected = format!("1 validation error detected: {clause}");
            assert_eq!(
                message, expected,
                "case {id:?}/{submitted:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE, its other end: a member whose value satisfies every constraint the model declares
    /// for it — and a member the model declares no constraint on — is refused nothing.
    #[test]
    fn a_value_the_model_admits_is_refused_nothing() {
        // (the member, what the request carried)
        let rows: &[(&str, Submitted<'_>)] = &[
            (INLINE_SETTINGS, Submitted::Elements(1)),
            (INLINE_SETTINGS, Submitted::Elements(100)),
            (
                S3_URI_SETTINGS,
                Submitted::Text("s3://omics-emulator-bucket/batch/settings.json"),
            ),
            (
                REFERENCE_ARN,
                Submitted::Text(
                    "arn:aws:omics:us-east-1:000000000000:referenceStore/1/reference/2",
                ),
            ),
            // A union member the model declares no constraint on at all.
            (
                "com.amazonaws.omics#FormatOptions$tsvOptions",
                Submitted::Elements(0),
            ),
        ];
        for (id, submitted) in rows {
            let found = violation(id, "batchRunSettings", *submitted);
            assert!(
                found.is_none(),
                "case {id:?}/{submitted:?}: expected no violation, got {found:?}"
            );
        }
    }

    /// RULE: a union member's modelled `@pattern` is enforced too, and its requirement is
    /// stated as the expression this service publishes — the model's text without the
    /// whole-value anchors it wraps it in.
    #[tokio::test]
    async fn a_union_members_pattern_is_enforced_on_what_the_request_carried() {
        let message = stated(
            "StartRunBatch",
            REFERENCE_ARN,
            "reference",
            Submitted::Text("not-an-arn"),
        )
        .await;
        let expected = "1 validation error detected: Value 'not-an-arn' at \
                        'reference.referenceArn' failed to satisfy constraint: Member must \
                        satisfy regular expression pattern: arn:.+"
            .to_string();
        assert_eq!(message, expected, "expected {expected:?}, got {message:?}");
    }

    /// Every entry's member name is the segment the clause reports under.
    #[test]
    fn a_members_segment_is_the_name_its_shape_id_ends_with() {
        for member in DECLARED_MEMBERS {
            let segment = member_name(member.id);
            assert!(
                member.id.ends_with(&format!("${segment}")) && !segment.contains('#'),
                "case {:?}: expected the member name, got {segment:?}",
                member.id
            );
        }
    }

    /// RULE: the table is the MODEL's. Every union member of the shipped model declaring a
    /// `@length` or a `@pattern` — on the member itself or on the shape it targets — has an
    /// entry stating exactly those bounds, and every entry names such a member. A member the
    /// model later constrains fails here rather than going unenforced.
    #[test]
    fn the_table_is_every_constrained_union_member_of_the_shipped_model() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/smithy-model/com-amazonaws-omics-omics.json"
        );
        let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("read {path}: {error}"));
        let model: Value =
            serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("parse {path}: {error}"));
        let shapes = model
            .get("shapes")
            .and_then(Value::as_object)
            .expect("the model states its shapes");
        // What a member declares: the trait on the member node, else the one on the shape it
        // targets — the two places a Smithy model states a member's constraint.
        let declared = |node: &Value, name: &str| -> Option<Value> {
            let on_member = node.get("traits").and_then(|traits| traits.get(name)).cloned();
            let on_target = node
                .get("target")
                .and_then(Value::as_str)
                .and_then(|target| shapes.get(target))
                .and_then(|shape| shape.get("traits"))
                .and_then(|traits| traits.get(name))
                .cloned();
            on_member.or(on_target)
        };
        let mut constrained: Vec<String> = Vec::new();
        for (shape_id, shape) in shapes {
            if shape.get("type").and_then(Value::as_str) != Some("union") {
                continue;
            }
            let members = shape.get("members").and_then(Value::as_object);
            for (name, node) in members.into_iter().flatten() {
                let length = declared(node, "smithy.api#length");
                let pattern = declared(node, "smithy.api#pattern");
                let pattern = pattern.as_ref().and_then(Value::as_str);
                if length.is_none() && pattern.is_none() {
                    continue;
                }
                let id = format!("{shape_id}${name}");
                let entry = DECLARED_MEMBERS
                    .iter()
                    .find(|member| member.id == id)
                    .unwrap_or_else(|| {
                        panic!("case {id:?}: the model constrains this member and no entry names it")
                    });
                let bound = |key: &str| {
                    length
                        .as_ref()
                        .and_then(|length| length.get(key))
                        .and_then(Value::as_i64)
                };
                assert_eq!(
                    entry.min_length,
                    bound("min"),
                    "case {id:?}: expected the model's @length min {:?}, got {:?}",
                    bound("min"),
                    entry.min_length
                );
                assert_eq!(
                    entry.max_length,
                    bound("max"),
                    "case {id:?}: expected the model's @length max {:?}, got {:?}",
                    bound("max"),
                    entry.max_length
                );
                assert_eq!(
                    entry.pattern,
                    pattern,
                    "case {id:?}: expected the model's @pattern {pattern:?}, got {:?}",
                    entry.pattern
                );
                constrained.push(id);
            }
        }
        for member in DECLARED_MEMBERS {
            assert!(
                constrained.iter().any(|id| id == member.id),
                "case {:?}: this entry names no constrained union member of the model, which \
                 states {constrained:?}",
                member.id
            );
        }
    }
}
