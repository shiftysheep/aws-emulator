// SPDX-License-Identifier: CC0-1.0

//! `HealthEventsConfig`, the health-event configuration a monitor holds, with its schema
//! and codec written out instead of derived.
//!
//! WHY IT IS NOT DERIVED: `AvailabilityScoreThreshold` and `PerformanceScoreThreshold`
//! target `Percentage` and carry `@default 0`
//! (`smithy_query(query="shape",shape="HealthEventsConfig")`), and
//! `#[smithy_macros::smithy(shape = ..)]` requires a `@default` member to be a bare,
//! non-`Option` field whose value it then writes on EVERY response — so a monitor
//! configured with neither threshold would report both as `0.0`, which is a configuration
//! (a threshold of zero percent) and not the absence of one. A threshold is a per-member
//! setting, so the only way to report "this monitor carries no value for it" is to leave
//! the member out, and that needs an `Option` field the derive will not accept. Everything
//! below is what the derive emits — one `M_<MEMBER>` schema per member at the model's own
//! index, a `SCHEMA` naming them in the model's order, the `<SHAPE>_SCHEMA` static and the
//! `SerializableStruct` / `DeserializableStruct` pair — with the two thresholds carried as
//! `Option<f64>` and written only when the configuration holds one.
//!
//! The `@range` of `Percentage` stays on each threshold's member schema, because that is
//! where the framework's validating walk reads the published bounds from: a request
//! carrying a value outside them is refused at the boundary exactly as before, and a value
//! inside them that this service will not store is refused by
//! [`crate::state::health_events_percentage_violation`].
//!
//! The two local configurations under it keep the derive: `LocalHealthEventsConfig` is a
//! block a request supplies or omits as a whole, and nothing in the recorded responses
//! shows a member of a supplied block being left out of one.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-internetmonitor-internetmonitor20210603.json");

/// The constraint traits of a `Percentage` member: the `@range` that shape publishes,
/// which [`crate::state::PERCENTAGE_MIN`] and [`crate::state::PERCENTAGE_MAX`] state once
/// for this service. Both thresholds target the same shape, so both schemas carry this map.
#[allow(non_upper_case_globals)]
static HEALTH_EVENTS_CONFIG_M_PERCENTAGE_TRAITS: ::std::sync::LazyLock<
    ::aws_smithy_schema::TraitMap,
> = ::std::sync::LazyLock::new(|| {
    let mut m = ::aws_smithy_schema::TraitMap::new();
    m.insert(::std::boxed::Box::new(
        ::aws_smithy_schema_server::constraints::RangeTrait::new(
            ::std::option::Option::Some(crate::state::PERCENTAGE_MIN),
            ::std::option::Option::Some(crate::state::PERCENTAGE_MAX),
        ),
    ));
    m
});

/// A monitor's health-event configuration, exactly as the request that stored it carried
/// it: a threshold the configuration does not carry is `None` and is reported by leaving
/// the member out, while one it carries — `0.0` included — is reported as stored.
#[derive(Debug, Clone, Default)]
pub struct HealthEventsConfig {
    pub availability_score_threshold: Option<f64>,
    pub performance_score_threshold: Option<f64>,
    pub availability_local_health_events_config: Option<LocalHealthEventsConfig>,
    pub performance_local_health_events_config: Option<LocalHealthEventsConfig>,
}

#[allow(non_upper_case_globals)]
impl HealthEventsConfig {
    const NAMESPACE: &'static str = "com.amazonaws.internetmonitor";

    pub const M_AVAILABILITY_SCORE_THRESHOLD: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.internetmonitor#HealthEventsConfig$AvailabilityScoreThreshold",
                Self::NAMESPACE,
                "AvailabilityScoreThreshold",
            ),
            ::aws_smithy_schema::ShapeType::Double,
            "AvailabilityScoreThreshold",
            0,
        )
        .with_traits(&HEALTH_EVENTS_CONFIG_M_PERCENTAGE_TRAITS);

    pub const M_PERFORMANCE_SCORE_THRESHOLD: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.internetmonitor#HealthEventsConfig$PerformanceScoreThreshold",
                Self::NAMESPACE,
                "PerformanceScoreThreshold",
            ),
            ::aws_smithy_schema::ShapeType::Double,
            "PerformanceScoreThreshold",
            1,
        )
        .with_traits(&HEALTH_EVENTS_CONFIG_M_PERCENTAGE_TRAITS);

    pub const M_AVAILABILITY_LOCAL_HEALTH_EVENTS_CONFIG: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.internetmonitor#HealthEventsConfig$AvailabilityLocalHealthEventsConfig",
                Self::NAMESPACE,
                "AvailabilityLocalHealthEventsConfig",
            ),
            ::aws_smithy_schema::ShapeType::Structure,
            "AvailabilityLocalHealthEventsConfig",
            2,
        );

    pub const M_PERFORMANCE_LOCAL_HEALTH_EVENTS_CONFIG: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.internetmonitor#HealthEventsConfig$PerformanceLocalHealthEventsConfig",
                Self::NAMESPACE,
                "PerformanceLocalHealthEventsConfig",
            ),
            ::aws_smithy_schema::ShapeType::Structure,
            "PerformanceLocalHealthEventsConfig",
            3,
        );

    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.internetmonitor#HealthEventsConfig",
            Self::NAMESPACE,
            "HealthEventsConfig",
        ),
        ::aws_smithy_schema::ShapeType::Structure,
        &[
            &Self::M_AVAILABILITY_SCORE_THRESHOLD,
            &Self::M_PERFORMANCE_SCORE_THRESHOLD,
            &Self::M_AVAILABILITY_LOCAL_HEALTH_EVENTS_CONFIG,
            &Self::M_PERFORMANCE_LOCAL_HEALTH_EVENTS_CONFIG,
        ],
    );
}

pub static HEALTH_EVENTS_CONFIG_SCHEMA: &::aws_smithy_schema::Schema =
    &HealthEventsConfig::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for HealthEventsConfig {
    /// Each member is written only when the configuration carries it — the derive's
    /// `is_option` split, which is what keeps an unset threshold off the wire instead of
    /// materialising the model's default.
    fn serialize_members(
        &self,
        serializer: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        if let Some(value) = self.availability_score_threshold {
            serializer.write_double(&Self::M_AVAILABILITY_SCORE_THRESHOLD, value)?;
        }
        if let Some(value) = self.performance_score_threshold {
            serializer.write_double(&Self::M_PERFORMANCE_SCORE_THRESHOLD, value)?;
        }
        if let Some(value) = self.availability_local_health_events_config.as_ref() {
            serializer.write_struct(&Self::M_AVAILABILITY_LOCAL_HEALTH_EVENTS_CONFIG, value)?;
        }
        if let Some(value) = self.performance_local_health_events_config.as_ref() {
            serializer.write_struct(&Self::M_PERFORMANCE_LOCAL_HEALTH_EVENTS_CONFIG, value)?;
        }
        Ok(())
    }
}

impl ::aws_smithy_schema_server::DeserializableStruct for HealthEventsConfig {
    /// A member absent from the request stays `None`: the model's `@default` is not
    /// materialised here, so what the handler stores is the configuration the request
    /// carried and nothing more.
    fn deserialize(
        deserializer: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
    ) -> ::std::result::Result<Self, ::aws_smithy_schema::serde::SerdeError> {
        let mut out = Self::default();
        deserializer.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => {
                    out.availability_score_threshold =
                        Some(d.read_double(&Self::M_AVAILABILITY_SCORE_THRESHOLD)?);
                }
                Some(1) => {
                    out.performance_score_threshold =
                        Some(d.read_double(&Self::M_PERFORMANCE_SCORE_THRESHOLD)?);
                }
                Some(2) => {
                    out.availability_local_health_events_config = Some(
                        <LocalHealthEventsConfig as ::aws_smithy_schema_server::DeserializableStruct>
                            ::deserialize(d)
                            .map_err(|error| {
                                ::aws_smithy_schema_server::within_member(
                                    error,
                                    "AvailabilityLocalHealthEventsConfig",
                                )
                            })?,
                    );
                }
                Some(3) => {
                    out.performance_local_health_events_config = Some(
                        <LocalHealthEventsConfig as ::aws_smithy_schema_server::DeserializableStruct>
                            ::deserialize(d)
                            .map_err(|error| {
                                ::aws_smithy_schema_server::within_member(
                                    error,
                                    "PerformanceLocalHealthEventsConfig",
                                )
                            })?,
                    );
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(out)
    }
}
