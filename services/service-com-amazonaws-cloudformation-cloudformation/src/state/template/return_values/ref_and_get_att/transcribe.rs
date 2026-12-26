// SPDX-License-Identifier: CC0-1.0

//! The four Amazon Transcribe CUSTOM-INPUT rows — the custom vocabulary, the medical custom
//! vocabulary, the vocabulary filter and the Call Analytics category — carried in a file of
//! their own so that family's rows live together and [`super::rows`] stays inside the line
//! bound this project holds a file to.

use super::*;

use crate::state::provisioner::transcribe_resources;

/// What `Ref` returns for one of the four resources this family declares, and what
/// `Fn::GetAtt` reads off it.
///
/// "Ref returns the ARN" for every one of them, and `Fn::GetAtt Arn` reads that same ARN:
/// Amazon Transcribe mints NEITHER identifier. Each resource is created under the name its own
/// declaration states and is addressed by that name alone — `CreateVocabulary` and
/// `GetVocabulary` take a `VocabularyName`, `CreateVocabularyFilter` a
/// `VocabularyFilterName`, `CreateCallAnalyticsCategory` a `CategoryName` — so the ARN is
/// built around that name here, exactly as that service builds the `<type>/<name>` resource
/// path it names one by ([`transcribe_resources::transcribe_arn`]), and
/// `super::super::super::provisioning` re-points nothing.
///
/// The two VOCABULARY types publish one value beside it: the `VocabularyState` that service
/// reports the build in. A create answers one `PENDING`, so the value a resource carries is
/// what the owning service reported — this row's own entry is the EMPTY stand-in a declaration
/// has before anything is created, which the create's answer and the read that releases the
/// resource's readiness wait then fill in
/// ([`transcribe_resources::transcribe_ready_attributes`]).
pub(super) fn transcribe_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let Some(resource) = transcribe_resources::resource_of(resource_type) else {
        return (name.to_string(), attributes);
    };
    let arn = transcribe_resources::transcribe_arn(resource, region, name);
    for published in transcribe_resources::published_attributes(resource) {
        let value = if *published == transcribe_resources::TRANSCRIBE_ARN_ATTRIBUTE {
            arn.clone()
        } else {
            String::new()
        };
        attributes.insert((*published).to_string(), value);
    }
    (arn, attributes)
}
