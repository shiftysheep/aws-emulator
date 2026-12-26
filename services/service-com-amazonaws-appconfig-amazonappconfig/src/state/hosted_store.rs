// SPDX-License-Identifier: CC0-1.0

//! The rules AppConfig's OWN hosted configuration store holds a write to, and how each of
//! them is refused.
//!
//! One concern, in one file: which store a configuration profile's `LocationUri` selects
//! ([`invalid_location_uri`], [`location_uri_refusal_for_type`]), and which of the two handles
//! a hosted version answers to — its number or its label — with the uniqueness that makes a
//! label a handle at all
//! ([`duplicate_version_label`], [`names_a_version_number`]). A version label that resolved
//! to two versions would not be a handle, and a refusal that named the wrong handle would
//! misdirect the caller to the other one, so both sides of that question live together.

use super::*;

/// `Message` for a hosted configuration version written against a configuration profile
/// whose configuration does NOT live in AppConfig's hosted store.
///
/// The service's own clause: it states the URI the profile holds and the one value this
/// store is selected by ([`HOSTED_LOCATION_URI`]), and names nothing else of the request —
/// not the profile, not the application and not the content.
pub fn invalid_location_uri(location_uri: &str) -> String {
    format!("Invalid location URI (must be '{HOSTED_LOCATION_URI}'): {location_uri}")
}

/// Why a configuration profile declaring the type `profile_type` may not be created at
/// `location_uri`, or `None` for every pair AppConfig admits.
///
/// A feature-flags profile's configuration is AUTHORED through AppConfig: its content is a
/// flag document this service validates and resolves ([`super::feature_flags`]), and the only
/// store it writes such a document into is its own — "for the AppConfig hosted configuration
/// store and for feature flags, specify `hosted`"
/// (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="LocationUri")`).
/// So declaring that type over a `LocationUri` naming any other store asks for a profile
/// whose bytes live where the flags machinery can neither author nor validate them, and the
/// create is refused.
///
/// The clause states the profile type the rule is about and the one `LocationUri` such a
/// profile may carry ([`HOSTED_LOCATION_URI`]), both read from the names this service holds
/// them under, and nothing else of the request.
pub fn location_uri_refusal_for_type(profile_type: &str, location_uri: &str) -> Option<String> {
    (profile_type == FEATURE_FLAGS_PROFILE_TYPE && location_uri != HOSTED_LOCATION_URI).then(|| {
        format!(
            "ConfigurationProfiles of type '{FEATURE_FLAGS_PROFILE_TYPE}' can only have a \
             locationUri of '{HOSTED_LOCATION_URI}'"
        )
    })
}

/// Which of the two spellings of a hosted configuration version `configuration_version` is
/// written in: a VERSION NUMBER when every character is a digit, and a VERSION LABEL
/// otherwise.
///
/// A label can never be mistaken for a number: `VersionLabel` is `pattern [^0-9]`
/// (`smithy_query(query="shape",shape="VersionLabel")`), so every label carries at least
/// one character a number cannot. What this decides is how a refusal of an identifier
/// nothing resolved NAMES it ([`configuration_version_not_found`]) — a caller that deployed
/// by label is told the LABEL could not be found rather than being sent to look for a
/// version number.
pub fn names_a_version_number(configuration_version: &str) -> bool {
    !configuration_version.is_empty()
        && configuration_version
            .chars()
            .all(|character| character.is_ascii_digit())
}

/// Why `label` is not a version label this profile's next hosted version may carry, or
/// `None` when no version of it holds that label yet.
///
/// A version label is a HANDLE on one version: `StartDeployment`'s `ConfigurationVersion`
/// takes "either the version number or version label" of a hosted version
/// (`smithy_query(query="doc",shape="StartDeploymentRequest",member="ConfigurationVersion")`),
/// and `ListHostedConfigurationVersions` selects by it, so a label two versions of one
/// profile carried would resolve to either of them. The write that would duplicate it is
/// refused instead, and the refusal names the label and the version already holding it so
/// the caller can read that version back.
///
/// `content` is what the write would STORE, because a write whose bytes are those of the
/// profile's newest version is answered with THAT version and creates none: a label the
/// reused version itself carries is not a duplicate of anything, so re-posting a version
/// exactly as it stands stays the idempotent answer it is.
///
/// The sentence is AppConfig's own for this rule: fixed text around the label the request
/// sent — single-quoted — and the number of the version in this profile already holding it,
/// then the remediation clause telling the caller to choose another label. Nothing else of
/// the request appears, and the refusal is a BAD REQUEST: the call stays invalid until a
/// different label is chosen, so it is not the contention a conflict reports.
pub fn duplicate_version_label(
    profile: &ConfigurationProfile,
    label: &str,
    content: &[u8],
) -> Option<String> {
    let reused = profile
        .latest_hosted_version()
        .filter(|latest| latest.content == content)
        .map(|latest| latest.version_number);
    profile
        .hosted_versions
        .values()
        .find(|version| {
            version.version_label.as_deref() == Some(label) && Some(version.version_number) != reused
        })
        .map(|version| {
            format!(
                "The version label '{label}' has already been assigned to hosted configuration \
                 version {}. Please provide a different version label to create your hosted \
                 configuration version.",
                version.version_number
            )
        })
}
