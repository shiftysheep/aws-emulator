// SPDX-License-Identifier: CC0-1.0

//! The machinery a MAP's KEY is judged by, and the clause a key outside its shape is refused
//! with — the half every map of this model with a constrained key shape shares.
//!
//! # Why it is shared
//!
//! The framework's constraint walk captures a map entry's key as the path segment for that
//! entry's VALUE and never checks the key against the key shape's own constraints
//! (`vendor/smithy-schema-server/src/constraints.rs`, `write_leaf`: "the key itself is not a
//! constrained leaf"), so every `@length` and `@pattern` the key shape of a map declares has to
//! be applied by the operation that accepts the map. That is one mechanism over two maps of
//! this model — the tag maps ([`super::tag_key_shape`]) and an alias's routing weights
//! ([`super::additional_version_key_shape`]) — so the mechanism lives here and each of those
//! modules states only the facts of ITS shape: the bounds, the expression, the member path a
//! clause names, and how that map is rendered when a clause quotes it.
//!
//! # What the mechanism is
//!
//! The shape's constraints are re-declared as the trait map the framework's own walk reads
//! ([`MapKeyShape::traits`], held by the owning module because a schema borrows its traits for
//! `'static`), so the DECISION is that walk's — the same regular-expression engine and the same
//! character counting a reported member gets ([`admits`]) — and the sentence is
//! `service-common`'s one wording of a map-key clause ([`MapKeyShape::refusal_at`]), with the
//! expression rendered the way every other clause of this service renders one
//! (`service_common::validation::unanchored`).

/// One map key shape of this model: the facts a clause about one of its keys is built from.
///
/// Held as a constant by the module that owns the shape, so the bounds and the expression are
/// read off the model in ONE place per map and this module names none of them.
#[derive(Debug, Clone, Copy)]
pub struct MapKeyShape {
    /// The shape id of the map's KEY member, as the model writes it.
    pub shape_id: &'static str,
    /// The member path a clause about one of these keys is stated at, as a violation path
    /// spells it.
    pub member_path: &'static str,
    /// The `@length` minimum the key shape declares, in characters.
    pub min_len: i64,
    /// The `@length` maximum the key shape declares, in characters.
    pub max_len: i64,
    /// The `@pattern` the key shape declares, exactly as the model writes it.
    pub pattern: &'static str,
}

impl MapKeyShape {
    /// This shape's `@length` and `@pattern` as the framework's constraint walk reads them.
    ///
    /// Built by the owning module behind its own `LazyLock`, because a schema borrows the trait
    /// map it is given for `'static` (`aws_smithy_schema::Schema::with_traits`) — which is why
    /// the two statics stay with the shape and only their CONTENTS are stated here.
    #[must_use]
    pub fn traits(&self) -> ::aws_smithy_schema::TraitMap {
        let mut traits = ::aws_smithy_schema::TraitMap::new();
        traits.insert(Box::new(
            ::aws_smithy_schema_server::constraints::LengthTrait::new(
                Some(self.min_len),
                Some(self.max_len),
            ),
        ));
        traits.insert(Box::new(
            ::aws_smithy_schema_server::constraints::PatternTrait::new(self.pattern),
        ));
        traits
    }

    /// The key leaf of such a map, as the member it arrives on: a string shape carrying
    /// [`MapKeyShape::traits`], which is what [`admits`] runs the framework's walk over.
    #[must_use]
    pub fn schema(
        &self,
        traits: &'static ::std::sync::LazyLock<::aws_smithy_schema::TraitMap>,
    ) -> ::aws_smithy_schema::Schema {
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                self.shape_id,
                "com.amazonaws.lambda",
                self.member_path,
            ),
            ::aws_smithy_schema::ShapeType::String,
            self.member_path,
            0,
        )
        .with_traits(traits)
    }

    /// The refusal a map carrying a key outside this shape gets, stated at the member path the
    /// shape itself names.
    #[must_use]
    pub fn refusal_quoting(&self, value: Option<&str>) -> String {
        self.refusal_at(self.member_path, value)
    }

    /// The same refusal stated at `member_path`, for a map of this key shape that arrives on
    /// ANOTHER member (`PropagateTags$ExplicitTags` carries a map of tag keys).
    ///
    /// One clause for the MAP member, listing the whole set of requirements a key of it has —
    /// which is what a clause about a map key states, whatever a key got wrong and however many
    /// keys got it wrong — and quoting `value`, the map the offending key was held in, for the
    /// map whose recordings quote it.
    #[must_use]
    pub fn refusal_at(&self, member_path: &str, value: Option<&str>) -> String {
        ::service_common::validation_message::map_key_refusal_quoting(
            member_path,
            value,
            self.min_len,
            self.max_len,
            Some(&::service_common::validation::unanchored(self.pattern)),
        )
    }
}

/// Whether `value` is inside the shape `schema` carries, judged by the framework's own
/// constraint walk — the same regular-expression engine and the same character counting a
/// reported member is judged by.
///
/// The ONE place this crate drives that walk over a single string.
#[must_use]
pub fn admits(schema: &::aws_smithy_schema::Schema, value: &str) -> bool {
    use ::aws_smithy_schema::serde::ShapeSerializer as _;

    let mut validator = ::aws_smithy_schema_server::constraints::ValidatingSerializer::new();
    // Infallible: the validator accumulates violations instead of failing.
    let _ = validator.write_string(schema, value);
    validator.into_violations().is_empty()
}
