// SPDX-License-Identifier: CC0-1.0

//! This view's projection of the PARAMETER catalogues the shared `rds` front door publishes
//! for this engine, at both of the levels a DB parameter group family has.
//!
//! The catalogues themselves — which parameters each level publishes and every column of each
//! entry — live once in [`service_common::rds_cluster_parameters`] beside the other engines'
//! of this one front door, because Amazon RDS and Amazon Neptune are two views of that door
//! and a client enumerating a family's tunables through either of them must read one set. What
//! lives here is the projection onto THIS view's `Parameter` shape and the resolution of the
//! family a request names, which each view owns.
//!
//! `DescribeEngineDefaultClusterParameters` and `DescribeEngineDefaultParameters` report the
//! engine defaults of a family out of those tables, each in `ParameterName` order, and the same
//! tables are what any later gate over a parameter NAME resolves against, so the report and the
//! gate cannot disagree about what a family publishes.

use ::service_common::rds_cluster_parameters::{
    ClusterParameterSpec, NEPTUNE_CLUSTER_PARAMETERS, NEPTUNE_DB_PARAMETERS,
    PARAMETER_SOURCE_ENGINE_DEFAULT,
};

use crate::ops::types::Parameter;

/// Which LEVEL of a family's parameters a report is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterLevel {
    /// The parameters a DB CLUSTER parameter group of the family carries.
    Cluster,
    /// The parameters a DB parameter group of the family carries, which configure one DB
    /// instance of a cluster.
    Instance,
}

impl ParameterLevel {
    /// The parameters this level publishes, whichever family of this engine is asked: a family
    /// is a release line of ONE engine, and the engine's settings are the engine's rather than
    /// the line's.
    pub fn published(self) -> &'static [ClusterParameterSpec] {
        match self {
            Self::Cluster => NEPTUNE_CLUSTER_PARAMETERS,
            Self::Instance => NEPTUNE_DB_PARAMETERS,
        }
    }
}

/// The parameters `family` publishes at `level`, or the message to refuse the request with
/// when the value names no DB parameter group family this control plane publishes.
///
/// A family is published reference data: this service publishes the families its engine-version
/// catalogue names ([`super::publishes_parameter_group_family`]) and refuses every other value,
/// whatever its shape — a value naming this engine followed by a release line it has never had
/// names no family at all, so answering it with defaults would tell a caller probing a family
/// name that the name exists.
pub fn family_parameters(
    family: &str,
    level: ParameterLevel,
) -> Result<&'static [ClusterParameterSpec], String> {
    if !super::publishes_parameter_group_family(family) {
        return Err(not_a_valid_parameter_group_family(family));
    }
    Ok(level.published())
}

/// The spec `family` publishes for the parameter named `name` at `level`, if any.
///
/// Parameter names are matched exactly: the engine's parameter names are lowercase and
/// `Filter$Name`'s "filter names are case sensitive" is this API's habit throughout.
pub fn family_parameter(
    family: &str,
    level: ParameterLevel,
    name: &str,
) -> Option<&'static ClusterParameterSpec> {
    let published = family_parameters(family, level).ok()?;
    ::service_common::rds_cluster_parameters::spec_in_catalog(Some(published), name)
}

/// How this front door refuses a `DBParameterGroupFamily` it does not publish: the one sentence
/// the service answers for such a value, carrying the family the request named and nothing else.
///
/// Stated once here because every operation that RESOLVES a family against the published list
/// answers the same text — the cluster-level engine-default report and the instance-level one —
/// so a caller reads one refusal whichever level it asked about.
pub fn not_a_valid_parameter_group_family(family: &str) -> String {
    format!("ParameterGroupFamily {family} is not a valid parameter group family")
}

/// One published parameter as the modelled `Parameter`, as the ENGINE DEFAULTS of a family
/// report it.
///
/// Every member is the entry's own column, with a column the engine publishes nothing for
/// reported as an ABSENT member rather than an empty one ([`published_column`]): inventing a
/// domain for a setting the engine bounds by none would refuse values it admits.
///
/// `ParameterValue` is "the value of the parameter", and this engine's published list pins one
/// for every parameter it carries ([`ClusterParameterSpec::published_default`]), so the member
/// is reported for every entry — carrying the EMPTY value for a setting the engine runs without
/// a value until a caller writes one (its autoscaling configuration, its lab-mode feature
/// selection, its machine-learning endpoint and role). A caller reading the member to learn a
/// default then never has to tell an absent member from an empty default. Only a parameter the
/// published list pins NO value for at all reports none, which is a different fact and one the
/// entry itself states.
///
/// `Source` is "the source of the parameter value", and the value an engine-default report
/// carries is the one the engine's own build settles, so every row carries
/// [`PARAMETER_SOURCE_ENGINE_DEFAULT`]; a value a CALLER set is a different source, reported by
/// the group that carries it. `ApplyMethod` is a property of a change inside a GROUP and this
/// report is about no group at all, so it is absent.
pub fn engine_default_parameter_to_shape(spec: &ClusterParameterSpec) -> Parameter {
    Parameter {
        parameter_name: Some(spec.name.to_string()),
        parameter_value: spec.published_default().map(str::to_string),
        description: Some(spec.description.to_string()),
        source: Some(PARAMETER_SOURCE_ENGINE_DEFAULT.to_string()),
        apply_type: Some(spec.apply_type.to_string()),
        data_type: Some(spec.data_type.to_string()),
        allowed_values: published_column(spec.allowed_values),
        is_modifiable: Some(spec.is_modifiable),
        minimum_engine_version: published_column(spec.minimum_engine_version),
        apply_method: None,
    }
}

/// One column of a catalogue entry as the matching `Parameter` member reports it: the value
/// where the catalogue publishes one, and NOTHING where the column is empty, which is how these
/// tables write "the engine publishes none".
fn published_column(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both levels publish parameters of their own, and a family this control plane publishes
    /// is answered at each level while every other value is refused in the one sentence.
    #[test]
    fn each_level_answers_for_a_published_family_and_nothing_else() {
        for family in super::super::published_parameter_group_families() {
            for level in [ParameterLevel::Cluster, ParameterLevel::Instance] {
                let published = family_parameters(family, level);
                assert_eq!(
                    published.map(<[ClusterParameterSpec]>::len),
                    Ok(level.published().len()),
                    "case {family:?}/{level:?}: a published family reports its level's whole \
                     catalogue"
                );
            }
        }
        for absent in ["neptune", "neptune1.1", "neptune9", "docdb5.0", ""] {
            let refused = family_parameters(absent, ParameterLevel::Cluster);
            assert_eq!(
                refused.err(),
                Some(not_a_valid_parameter_group_family(absent)),
                "case {absent:?}: a value naming no published family is refused by name"
            );
        }
    }

    /// A column the engine publishes nothing for is reported as an absent member, a column it
    /// publishes is reported verbatim, and the value the published list pins is reported even
    /// where that value is the empty one.
    #[test]
    fn a_column_the_engine_publishes_none_of_is_reported_as_absent() {
        for spec in NEPTUNE_CLUSTER_PARAMETERS.iter().chain(NEPTUNE_DB_PARAMETERS) {
            let reported = engine_default_parameter_to_shape(spec);
            assert_eq!(
                reported.parameter_value.as_deref(),
                Some(spec.default_value),
                "case {:?}: the reported value is the published column, empty or not",
                spec.name
            );
            assert_eq!(
                reported.allowed_values.as_deref().unwrap_or_default(),
                spec.allowed_values,
                "case {:?}: the reported domain is the published column",
                spec.name
            );
            assert_eq!(
                reported.minimum_engine_version, None,
                "case {:?}: the engine publishes no minimum engine version for a parameter",
                spec.name
            );
            assert_eq!(
                reported.source.as_deref(),
                Some(PARAMETER_SOURCE_ENGINE_DEFAULT),
                "case {:?}: an engine-default report carries the engine's own source",
                spec.name
            );
            assert_eq!(
                reported.apply_method, None,
                "case {:?}: an engine-default report is about no group, so it carries no apply \
                 method",
                spec.name
            );
        }
    }
}
