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
//! So the operations that can answer with `ValidationException`
//! ([`crate::ops::get_tile`], [`crate::ops::get_static_map`] and
//! [`crate::ops::get_style_descriptor`], which widens the shape in through
//! `extra_errors` because the SERVICE models it) are mounted through
//! [`ConstraintChecked`], which runs the SAME model-derived walk ahead of the
//! operation and answers a violation with that operation's own modeled
//! exception. An operation that cannot carry the shape at all is not wrapped, so
//! this layer never invents an exception shape for one.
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

/// A [`FieldFault`](crate::state::assets::FieldFault) naming `member` and
/// stating `requirement`, under the reason a value that failed a rule is
/// reported with.
///
/// The one place a handler of this service turns a sentence from this module
/// into the refusal it returns, so every refusal carries the same reason.
pub fn field_validation_failed(
    member: &str,
    requirement: String,
) -> crate::state::assets::FieldFault {
    crate::state::assets::FieldFault::new(member, FIELD_VALIDATION_FAILED, requirement)
}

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

/// The `@pattern` arm, reachable by a handler that matches a modeled pattern
/// itself (a path label it also reads a value out of).
pub fn pattern(member: &str, expression: &str) -> String {
    sentence(member, &format!("must match regex {expression}"))
}

/// The enum arm, for a handler that resolves a member's value against the
/// model's own value list before the boundary walk would.
pub fn enumerated_value(member: &str, enum_shape: &str) -> String {
    sentence(
        member,
        &format!("must contain an enumerated value from {enum_shape}"),
    )
}

/// The `@range` minimum arm, for a bound a handler enforces itself.
pub fn at_least(member: &str, minimum: impl std::fmt::Display) -> String {
    sentence(member, &format!("must not be less than {minimum}"))
}

/// The `@range` maximum arm, for a bound a handler enforces itself.
pub fn at_most(member: &str, maximum: impl std::fmt::Display) -> String {
    sentence(member, &format!("must not be greater than {maximum}"))
}

/// Both ends of a closed interval the SERVICE serves, for a member whose
/// admissible values are narrowed by the resource the request addressed rather
/// than by a bound the model declares: what the caller has to learn is the
/// interval the value must land in, so the sentence states it.
pub fn between(
    member: &str,
    minimum: impl std::fmt::Display,
    maximum: impl std::fmt::Display,
) -> String {
    sentence(member, &format!("must be between {minimum} and {maximum}."))
}

// ---------------------------------------------------------------------------
// The clauses no CONSTRAINT TRAIT states: a rule this service enforces that its
// model cannot express. Each is the sentence the service itself states for it,
// in the same `'<Member>' <clause>` shape where the subject is a member, and in
// the service's own words where it is not.
// ---------------------------------------------------------------------------

/// A comma-separated position list whose entry count is not the one its member
/// documents.
///
/// AWS counts the ENTRIES of the string — every comma-separated number, not
/// every longitude,latitude pair — so a bounding box, which the member
/// documents as "two pairs of coordinates", is four entries.
pub fn exactly_entries(member: &str, entries: usize) -> String {
    sentence(member, &format!("must have exactly {entries} entries."))
}

/// The same count, where the member documents a minimum rather than an exact
/// number ("two or more pair of coordinates").
pub fn at_least_entries(member: &str, entries: usize) -> String {
    sentence(member, &format!("must have at least {entries} entries."))
}

/// The same count, where the member documents a maximum.
pub fn at_most_entries(member: &str, entries: usize) -> String {
    sentence(member, &format!("must have at most {entries} entries."))
}

/// A member whose value is outside a closed set the SERVICE publishes rather
/// than one the model enumerates: the sentence lists the names that exist,
/// because reading them off the refusal is the only way a caller learns them.
pub fn one_of(member: &str, values: &[String]) -> String {
    sentence(member, &format!("must be one of {}.", values.join(", ")))
}

/// A numeric member the service requires to be strictly positive, where the
/// modeled `@range` admits zero.
pub fn greater_than_zero(member: &str) -> String {
    sentence(member, "must be greater than 0.")
}

/// A tile axis coordinate outside the pyramid the requested zoom addresses.
///
/// A zoom level is a `2^Zoom` by `2^Zoom` grid, so the highest addressable
/// coordinate on either axis is `2^Zoom - 1`, which the sentence states both as
/// the formula and as the number it works out to for this request's zoom. The
/// axis is named bare: the subject is the coordinate, not the member's value.
pub fn tile_axis_out_of_range(axis: &str, highest: u64) -> String {
    format!("{axis} must be an integer in the range 0..2^Zoom-1 (0..{highest}).")
}

/// The documentation page the map-style refusal sends a caller to.
const MAP_STYLES_GUIDE: &str =
    "https://docs.aws.amazon.com/location/latest/developerguide/map-styles.html";

/// A style token that names none of the published map styles.
///
/// One of the few refusals of this service that quotes the rejected token: a
/// style, a colour scheme and a variant are labels naming a published asset
/// family, not values of a `@sensitive` shape, and the sentence is only useful
/// if it says which spelling was refused — the published names are
/// case-sensitive.
pub fn unsupported_map_style(value: &str) -> String {
    format!(
        "{value} is not a supported map style. For more information about the list of \
         supported map styles, see {MAP_STYLES_GUIDE}."
    )
}

/// A colour-scheme token no published asset family of `style` is drawn in.
///
/// Stated against the STYLE, because a colour scheme is published per style:
/// which schemes exist is a property of the style that was asked for.
pub fn unsupported_color_scheme(value: &str, style: &str) -> String {
    format!("{value} is not a supported color scheme for style {style}.")
}

/// An option a request combined with a style that does not support it, or an
/// option VALUE no style supports.
///
/// Which styles support which option is the model's own member documentation
/// (`smithy_query(query="doc", shape="GetStyleDescriptorRequest",
/// member="<Member>")`). The value is named when the VALUE is what no style has,
/// and left out when the value is one the model declares and the STYLE is what
/// does not support it.
pub fn not_supported_for_style(member: &str, value: Option<&str>) -> String {
    match value {
        Some(value) => format!("{member} '{value}' is not supported for style."),
        None => format!("{member} is not supported for style."),
    }
}

/// Where the country codes themselves are published: the standard's own
/// register, which is the list a caller checks a code against.
const ISO_COUNTRY_CODES: &str = "https://www.iso.org/iso-3166-country-codes.html";

/// The documentation page that lists the political views the service publishes.
const POLITICAL_VIEWS_GUIDE: &str = "https://docs.aws.amazon.com/location/latest/developerguide/\
     maps-localization-internationalization.html";

/// A country-code member whose value is not an ISO 3166 country code.
///
/// The member carries a country code — two or three capitals, which is what its
/// `@length` and `@pattern` together say — so the refusal states the standards
/// the code has to comply with, names the token that does not, and points at
/// the register those standards publish the codes in: it is the CODE that was
/// not recognised, so the citation is the code list rather than this service's
/// own documentation.
pub fn invalid_country_code(member: &str, value: &str) -> String {
    sentence(
        member,
        &format!(
            "must contain a valid country code in compliance with ISO-3166-1-Alpha-2 or \
             ISO-3166-1-Alpha-3 standards. {value} is not a valid country code. For more \
             information on the supported country codes, see {ISO_COUNTRY_CODES}."
        ),
    )
}

/// A country code that names none of the political views published for `style`.
///
/// A second, independent rule on the same member: a value may be a well-formed
/// country code and still not be a view the service draws, and a value that
/// breaks both rules earns both sentences. Stated against the STYLE, like a
/// colour scheme, because which views are published is a property of the style
/// that was asked for, and it quotes the token as it was sent, because the
/// published codes are case-sensitive.
pub fn unsupported_political_view(value: &str, style: &str) -> String {
    format!(
        "{value} is not a supported political view for style {style}. For more information \
         about the list of supported political views, see {POLITICAL_VIEWS_GUIDE}."
    )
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

impl<Eng: Send + Sync + 'static> RefusesInvalidInput
    for crate::ops::get_style_descriptor::GetStyleDescriptor<Eng>
{
    /// Answered as an ASSET-ROUTE refusal: a style descriptor is a published
    /// static-asset address, so its refusal carries the store's cache directive
    /// — see [`crate::service::wire`].
    fn validation_exception(exception: ValidationException) -> Self::Error {
        crate::ops::get_style_descriptor::asset_refusal(
            exception.message,
            exception.reason,
            exception
                .field_list
                .into_iter()
                .map(|field| {
                    crate::state::assets::FieldFault::new(
                        &field.name,
                        FIELD_VALIDATION_FAILED,
                        field.message,
                    )
                })
                .collect(),
        )
    }
}

/// The enumerated shapes `GetStyleDescriptor`'s members target, for the members
/// this layer checks.
///
/// From `smithy_query(query="operation",operation="GetStyleDescriptor")`. Its
/// `Style`, `ColorScheme`, `PoliticalView` and `PoiDensity` are not listed: each
/// has a recorded sentence of its own, which that operation states, so they are
/// kept off the boundary walk entirely.
pub const GET_STYLE_DESCRIPTOR_ENUM_SHAPES: &[(&str, &str)] = &[
    ("Terrain", "Terrain"),
    ("ContourDensity", "ContourDensity"),
    ("Traffic", "Traffic"),
    ("TravelModes", "TravelMode"),
    ("Buildings", "Buildings"),
    ("PoiCategories", "PoiCategory"),
];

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
