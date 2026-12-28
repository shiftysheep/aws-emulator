// SPDX-License-Identifier: CC0-1.0

//! Amazon Translate's two rows — the parallel data resource an `AWS::Translate::ParallelData`
//! declares and the custom terminology an `AWS::Translate::Terminology` declares — carried in a
//! file of their own so that family's rows live together and [`super::rows`] stays inside the
//! line bound this project holds a file to.

use super::*;

use crate::state::provisioner::translate_resources::{self, Resource};

/// What `Ref` returns for one of the two resources this family declares, and what `Fn::GetAtt`
/// reads off it.
///
/// "Ref returns the ARN" for both of them, which is the handle every tagging call of that
/// service takes for one — so the identity here is that ARN rather than the resource's name:
///
/// * a parallel data resource's is `…:parallel-data/<name>`, a function of the declared name
///   alone, so it is built here exactly as Amazon Translate builds one
///   ([`translate_resources::parallel_data_arn`]) and nothing re-points it;
/// * a custom terminology's carries a REVISION beside the name, which that service derives from
///   the imported FILE — so the value here is a STAND-IN of that form, built from digits derived
///   from the declaration, which `super::super::super::provisioning` re-points at the ARN the
///   import really answered ([`crate::state::provisioner::Provisioner::TranslateResource`]).
///
/// The values a type publishes beside it are the languages Amazon Translate read off that file,
/// the format it was in and the status it reports the import in: none of them is a value a
/// naming rule could compute, so each row's own entry is the EMPTY stand-in a declaration has
/// before anything is created, which the create's answer and the read that releases the
/// resource's readiness then fill in
/// ([`translate_resources::translate_ready_attributes`]).
pub(super) fn translate_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let Some(resource) = translate_resources::resource_of(resource_type) else {
        return (name.to_string(), attributes);
    };
    let identity = match resource {
        Resource::ParallelData => translate_resources::parallel_data_arn(region, name),
        Resource::Terminology => translate_resources::terminology_arn(
            region,
            name,
            &derived_digits(
                resource_type,
                name,
                translate_resources::TERMINOLOGY_REVISION_DIGITS,
                Alphabet::Lower,
            ),
        ),
    };
    for published in translate_resources::published_attributes(resource) {
        attributes.insert((*published).to_string(), String::new());
    }
    (identity, attributes)
}
