// SPDX-License-Identifier: CC0-1.0

//! How this service states a request value that breaks a bound its model
//! declares.
//!
//! The framework's centralized walk validates a built input against the
//! constraint traits baked onto its schema and renders a violation in the
//! generic wording of the services it was written against ("1 validation error
//! detected: Value at 'height' failed to satisfy constraint: Member must have
//! value greater than or equal to 64"). Geo Maps states the same refusal
//! member-scoped and terse — `'Height' must not be less than 64` — names the
//! member exactly as the model spells it, and repeats the sentence in the
//! `@required` `ValidationException$FieldList` the generic path cannot carry at
//! all, because the framework's refusal seam chooses only an error code and a
//! message.
//!
//! So the two operations whose model declares `ValidationException`
//! ([`crate::ops::get_tile`] and [`crate::ops::get_static_map`]) are mounted
//! through [`ConstraintChecked`], which runs the SAME model-derived walk ahead
//! of the operation and answers a violation with that operation's own modeled
//! exception. Every other operation of this service models no error at all, so
//! none of them may answer with an exception shape, and none is wrapped.
//!
//! The wording is one grammar, in [`requirement`]: `'<Member>' must <clause>`,
//! with the member spelled as the model spells it, the bound taken from the
//! model, and no request value echoed (every constrained member of these two
//! operations targets a `@sensitive` shape or is one). A violation class this
//! grammar has no clause for keeps the framework's own wording rather than
//! gaining an invented sentence.

use aws_smithy_runtime_api::http::{Request, Response};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{self, Violation, ViolationKind};
use smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedOperation, Operation, OperationContext, OperationError,
    Service,
};

use crate::ops::types::{ValidationException, ValidationExceptionField};

/// The `ValidationExceptionReason` a broken constraint is reported under: the
/// model's own value for a field whose value failed validation
/// (`smithy_query(query="shape",shape="ValidationExceptionReason")` lists
/// `FieldValidationFailed` beside `Missing`, `CannotParse`, `UnknownField`,
/// `UnknownOperation` and `Other`).
const FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";

/// The clause `'<Member>' must …` is completed with, or `None` for a violation
/// class this service has no recorded wording for.
///
/// `member` is the offending member's path as [`member_path`] renders it;
/// `enum_shapes` maps a member of this operation onto the enumerated shape it
/// targets, which a violation itself cannot name.
fn requirement(
    member: &str,
    kind: &ViolationKind,
    enum_shapes: &[(&'static str, &'static str)],
) -> Option<String> {
    Some(match kind {
        ViolationKind::MinLength(min) => format!("must have length at least {min}"),
        ViolationKind::MaxLength(max) => format!("must have length at most {max}"),
        ViolationKind::MinValue(min) => format!("must not be less than {min}"),
        ViolationKind::MaxValue(max) => format!("must not be greater than {max}"),
        ViolationKind::Pattern(pattern) => format!("must match regex {pattern}"),
        ViolationKind::EnumValue(_) => {
            // The value set is NOT listed: the sentence names the shape the
            // value had to come from, which the violation does not carry.
            let shape = enum_shapes
                .iter()
                .find(|(name, _)| *name == member)
                .map(|(_, shape)| *shape)?;
            format!("must contain an enumerated value from {shape}")
        }
        // `@uniqueItems`, an absent `@required` member, and any class added
        // later: no refusal of this service was recorded for them, so they keep
        // the framework's wording instead of a sentence invented here.
        _ => return None,
    })
}

/// The sentence this service states for a value longer than the maximum its
/// member models — the `@length` arm of [`requirement`], reachable by a handler
/// that enforces a bound of its own member for the reason
/// [`crate::ops::get_static_map`] documents, so one grammar words both.
pub fn length_at_most(member: &str, max: usize) -> String {
    sentence(member, &format!("must have length at most {max}"))
}

/// `'<Member>' <clause>`: the shape of every refusal this module words.
fn sentence(member: &str, requirement: &str) -> String {
    format!("'{member}' {requirement}")
}

/// The offending member, spelled as the model spells it, with a list element's
/// ZERO-based position in brackets: `BoundedPositions`, `AdditionalFeatures[0]`.
///
/// The walk reports a dotted, lowerCamel path whose list steps are
/// `<1-based index>.member` (`additionalFeatures.1.member`). The modeled casing
/// is recovered from the input schema's own members rather than by re-casing the
/// segment, so the name is the model's and not a guess; a path this rendering
/// has no recorded form for (a member of a nested structure) answers `None` and
/// keeps the framework's wording.
fn member_path(input_schema: &Schema, path: &str) -> Option<(String, String)> {
    let mut segments = path.split('.');
    let first = segments.next()?;
    let member = input_schema.members().iter().copied().find_map(|schema| {
        let name = schema.member_name()?;
        (constraints::path::member(name) == first).then(|| name.to_string())
    })?;
    let steps: Vec<&str> = segments.collect();
    let mut rendered = member.clone();
    let mut step = 0;
    while step < steps.len() {
        let position = steps[step].parse::<usize>().ok()?;
        if steps.get(step + 1) != Some(&"member") || position == 0 {
            return None;
        }
        rendered.push_str(&format!("[{}]", position - 1));
        step += 2;
    }
    Some((member, rendered))
}

/// An operation that answers a broken input constraint with its own modeled
/// `ValidationException`.
///
/// Implemented for the two operations whose model declares that error; an
/// operation whose model declares none cannot be wrapped, which is what keeps
/// this layer from inventing an exception shape for one.
pub trait RefusesInvalidInput: Operation {
    /// This operation's error channel, carrying `exception`.
    fn validation_exception(exception: ValidationException) -> Self::Error;
}

impl<Eng: Send + Sync + 'static> RefusesInvalidInput for crate::ops::get_tile::GetTile<Eng> {
    fn validation_exception(exception: ValidationException) -> Self::Error {
        crate::ops::get_tile::GetTileErrorModeled::ValidationException(exception).into()
    }
}

impl<Eng: Send + Sync + 'static> RefusesInvalidInput
    for crate::ops::get_static_map::GetStaticMap<Eng>
{
    fn validation_exception(exception: ValidationException) -> Self::Error {
        crate::ops::get_static_map::GetStaticMapErrorModeled::ValidationException(exception).into()
    }
}

/// One operation, with the modeled constraints on its input checked ahead of it
/// and a violation stated the way this service states it.
///
/// Holds the operation itself (built from the same shared engine as the one in
/// the generated routing table) rather than borrowing it, because
/// [`Service::override_operation`] hands back a borrow of a value the service
/// owns.
pub struct ConstraintChecked<Op> {
    inner: Op,
    /// The enumerated shape each enum-typed member of this operation targets,
    /// which no violation carries. Model-derived, from
    /// `smithy_query(query="operation",operation="GetTile,GetStaticMap")`.
    enum_shapes: &'static [(&'static str, &'static str)],
}

impl<Op> ConstraintChecked<Op> {
    /// Wrap `inner`, whose enum-typed members target `enum_shapes`.
    pub fn new(inner: Op, enum_shapes: &'static [(&'static str, &'static str)]) -> Self {
        Self { inner, enum_shapes }
    }
}

impl<Op: RefusesInvalidInput> ConstraintChecked<Op> {
    /// The refusal this request earns, or `None` when its input breaks no bound
    /// this layer words — in which case the operation runs and the framework's
    /// own walk sees the same input.
    ///
    /// The input is read with the codec the request is served in, exactly as the
    /// operation's own sequence reads it; a request this codec cannot read at
    /// all is left to that sequence, which reports an absent `@required` member
    /// as it always has.
    fn refusal(&self, svc: &dyn Service, req: &Request) -> Option<Response> {
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
        let mut deser = protocol.deserialize_input(req, Op::INPUT_SCHEMA).ok()?;
        let input = <Op::Input as DeserializableStruct>::deserialize(&mut *deser).ok()?;
        drop(deser);

        let violations = constraints::validate(&input, Op::INPUT_SCHEMA);
        let exception = self.exception(&violations)?;
        let error = Op::validation_exception(exception);
        protocol
            .serialize_error(
                error.as_serializable(),
                error.variant_schema(),
                error.shape_name(),
                error.http_status(),
            )
            .ok()
    }

    /// `violations` as this service's modeled exception: the first one is the
    /// message, and every one of them is a field-list entry naming the member it
    /// is about. `None` when there is nothing to refuse, or when any violation
    /// has no clause in this grammar.
    fn exception(&self, violations: &[Violation]) -> Option<ValidationException> {
        if violations.is_empty() {
            return None;
        }
        let mut field_list = Vec::with_capacity(violations.len());
        for violation in violations {
            let (member, rendered) = member_path(Op::INPUT_SCHEMA, &violation.path)?;
            let requirement = requirement(&member, &violation.kind, self.enum_shapes)?;
            field_list.push(ValidationExceptionField {
                message: sentence(&rendered, &requirement),
                name: rendered,
            });
        }
        Some(ValidationException {
            message: field_list.first()?.message.clone(),
            reason: FIELD_VALIDATION_FAILED.to_string(),
            field_list,
        })
    }
}

impl<Op: RefusesInvalidInput + ErasedOperation> ErasedOperation for ConstraintChecked<Op> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, Response> {
        Box::pin(async move {
            match self.refusal(svc, req) {
                Some(response) => response,
                None => self.inner.run(svc, req, ctx).await,
            }
        })
    }

    /// The wrapped operation's own modeled auth schemes: wrapping an operation
    /// must not change how its requests are signed.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.inner.auth_schemes()
    }
}

/// The enumerated shapes `GetTile`'s members target.
///
/// From `smithy_query(query="operation",operation="GetTile")`:
/// `AdditionalFeatures` is a `TileAdditionalFeatureList` whose member targets
/// the enum `TileAdditionalFeature`; no other member of that input is
/// enum-typed.
pub const GET_TILE_ENUM_SHAPES: &[(&str, &str)] =
    &[("AdditionalFeatures", "TileAdditionalFeature")];

/// The enumerated shapes `GetStaticMap`'s members target.
///
/// From `smithy_query(query="operation",operation="GetStaticMap")`, which
/// reports each member's `target` beside `"type": "enum"`.
pub const GET_STATIC_MAP_ENUM_SHAPES: &[(&str, &str)] = &[
    ("ColorScheme", "ColorScheme"),
    ("LabelSize", "LabelSize"),
    ("PointsOfInterests", "MapFeatureMode"),
    ("ScaleBarUnit", "ScaleBarUnit"),
    ("Style", "StaticMapStyle"),
];

#[cfg(test)]
mod tests {
    //! The rendering of one violation into the sentence and field name this
    //! service states, over the classes a recorded refusal shows. The
    //! end-to-end behaviour — that a request breaking a bound is answered with
    //! this exception at all — is pinned by the crate's
    //! `tests/all/boundary_validation.rs` suite, which drives real requests.

    use super::*;

    /// A violation as the framework's walk reports one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: None,
            sensitive: true,
        }
    }

    #[test]
    fn a_violation_is_worded_member_scoped_with_the_modeled_bound() {
        let rows = [
            (
                violation("x", ViolationKind::Pattern("\\d+".to_string())),
                "'X' must match regex \\d+",
            ),
            (
                violation("x", ViolationKind::MaxLength(7)),
                "'X' must have length at most 7",
            ),
            (
                violation("tileset", ViolationKind::MinLength(1)),
                "'Tileset' must have length at least 1",
            ),
            (
                violation(
                    "additionalFeatures.1.member",
                    ViolationKind::EnumValue(vec!["Transit".to_string()]),
                ),
                "'AdditionalFeatures[0]' must contain an enumerated value from \
                 TileAdditionalFeature",
            ),
            (
                violation(
                    "additionalFeatures.3.member",
                    ViolationKind::EnumValue(vec!["Transit".to_string()]),
                ),
                "'AdditionalFeatures[2]' must contain an enumerated value from \
                 TileAdditionalFeature",
            ),
        ];
        let checked = ConstraintChecked::new(
            crate::ops::get_tile::GetTile::new(std::sync::Arc::new(())),
            GET_TILE_ENUM_SHAPES,
        );
        for (violation, expected) in rows {
            let exception = checked
                .exception(std::slice::from_ref(&violation))
                .unwrap_or_else(|| panic!("case {violation:?}: must be worded by this grammar"));
            assert_eq!(
                exception.message, expected,
                "case {violation:?}: expected {expected:?}, got {:?}",
                exception.message
            );
            assert_eq!(
                exception
                    .field_list
                    .iter()
                    .map(|field| (field.name.as_str(), field.message.as_str()))
                    .collect::<Vec<_>>(),
                vec![(
                    expected
                        .trim_start_matches('\'')
                        .split('\'')
                        .next()
                        .expect("the sentence names its member first"),
                    expected
                )],
                "case {violation:?}: the field list must repeat the sentence under the \
                 member it is about, got {:?}",
                exception.field_list
            );
            assert_eq!(
                exception.reason, FIELD_VALIDATION_FAILED,
                "case {violation:?}: a broken bound is a field-validation failure"
            );
        }
    }

    /// A range violation of the other operation, worded off that operation's own
    /// schema and enum table.
    #[test]
    fn a_range_violation_names_the_bound_it_crossed() {
        let checked = ConstraintChecked::new(
            crate::ops::get_static_map::GetStaticMap::new(std::sync::Arc::new(())),
            GET_STATIC_MAP_ENUM_SHAPES,
        );
        let rows = [
            (
                violation("height", ViolationKind::MinValue("64".to_string())),
                "'Height' must not be less than 64",
            ),
            (
                violation("width", ViolationKind::MaxValue("1400".to_string())),
                "'Width' must not be greater than 1400",
            ),
            (
                violation(
                    "style",
                    ViolationKind::EnumValue(vec!["Standard".to_string()]),
                ),
                "'Style' must contain an enumerated value from StaticMapStyle",
            ),
            (
                violation(
                    "pointsOfInterests",
                    ViolationKind::EnumValue(vec!["Enabled".to_string()]),
                ),
                "'PointsOfInterests' must contain an enumerated value from MapFeatureMode",
            ),
        ];
        for (violation, expected) in rows {
            let exception = checked
                .exception(std::slice::from_ref(&violation))
                .unwrap_or_else(|| panic!("case {violation:?}: must be worded by this grammar"));
            assert_eq!(
                exception.message, expected,
                "case {violation:?}: expected {expected:?}, got {:?}",
                exception.message
            );
        }
    }

    /// Several broken bounds are one refusal: the first states the message and
    /// every one of them is a field-list entry.
    #[test]
    fn every_broken_bound_is_a_field_list_entry() {
        let checked = ConstraintChecked::new(
            crate::ops::get_tile::GetTile::new(std::sync::Arc::new(())),
            GET_TILE_ENUM_SHAPES,
        );
        let violations = vec![
            violation("x", ViolationKind::MaxLength(7)),
            violation("y", ViolationKind::Pattern("\\d+".to_string())),
        ];
        let exception = checked
            .exception(&violations)
            .expect("both classes are worded by this grammar");
        assert_eq!(
            exception.message, "'X' must have length at most 7",
            "the message is the first violation's, got {:?}",
            exception.message
        );
        assert_eq!(
            exception
                .field_list
                .iter()
                .map(|field| field.name.clone())
                .collect::<Vec<_>>(),
            vec!["X".to_string(), "Y".to_string()],
            "every broken bound must be named in the field list, got {:?}",
            exception.field_list
        );
    }

    /// A class with no recorded wording is left to the framework, rather than
    /// answered with a sentence invented here.
    #[test]
    fn an_unworded_class_keeps_the_frameworks_refusal() {
        let checked = ConstraintChecked::new(
            crate::ops::get_tile::GetTile::new(std::sync::Arc::new(())),
            GET_TILE_ENUM_SHAPES,
        );
        for kind in [ViolationKind::UniqueItems, ViolationKind::MissingRequiredMember] {
            let violations = vec![violation("additionalFeatures", kind.clone())];
            assert!(
                checked.exception(&violations).is_none(),
                "case {kind:?}: this class has no recorded Geo Maps sentence, so it must \
                 not be worded here"
            );
        }
    }

    /// The enum tables name a shape for every enum-typed member of their
    /// operation, so an enum violation is never left unworded for want of a
    /// shape name.
    #[test]
    fn the_enum_tables_name_the_modeled_shapes() {
        for (member, shape) in GET_STATIC_MAP_ENUM_SHAPES
            .iter()
            .chain(GET_TILE_ENUM_SHAPES.iter())
        {
            assert!(
                !member.is_empty() && !shape.is_empty(),
                "case {member:?}: a member must name the shape it targets, got {shape:?}"
            );
        }
        assert_eq!(
            GET_STATIC_MAP_ENUM_SHAPES.len(),
            5,
            "GetStaticMap models five enum-typed members, got {}",
            GET_STATIC_MAP_ENUM_SHAPES.len()
        );
    }
}
