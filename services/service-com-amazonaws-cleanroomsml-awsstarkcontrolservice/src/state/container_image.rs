// SPDX-License-Identifier: CC0-1.0

//! Whether the container image a configured model algorithm names is one the emulated
//! registry holds.
//!
//! ## No connection is made anywhere here
//!
//! Nothing in this module opens a socket, dials a host, resolves a name or issues a request.
//! The "registry" every sentence below names is the Amazon ECR EMULATOR's own in-memory store
//! in THIS process, reached through that service's state accessor on the SAME shared engine
//! this service's store lives in ([`ecr::service_state`]), and the image is looked up by
//! calling that store's own reader in-process. The authority a submitted path carries is read
//! as TEXT and nothing else — by that registry's own reading of a pull reference
//! ([`ecr::registry_pull::parse_registry_reference`]), which compares the labels with what the
//! registry recorded for itself — so a path whose authority is not one of those is simply not
//! a path into this registry, and nothing a path says can reach the host's network, its
//! loopback services or any metadata endpoint.
//!
//! ## The rule this module implements
//!
//! `ContainerConfig$imageUri` is "the registry path of the docker image that contains the
//! algorithm", in the `registry/repository[:tag]` format Clean Rooms ML admits
//! (`smithy_query(query="doc", shape="ContainerConfig", member="imageUri")`). Clean Rooms ML
//! resolves that path when the algorithm is created, and a path naming an image the repository
//! does not hold is refused with the modelled `ValidationException` (HTTP 400): nothing is
//! created, so the algorithm never appears in a later read, and the identical create succeeds
//! once the image is pushed.
//!
//! The refusal is the sentence AWS words for that outcome, and the registry's ANSWER fills its
//! variable parts: the per-entry failure code and reason the emulated registry gives for the
//! identifier, then the registry the submitted path addressed and the repository inside it.
//! Both halves of the failure are that registry's own words for the class (the `code` and
//! `reason` of [`ecr::ImageLookupFailure`]), so the sentence states what the in-process lookup
//! answered rather than a second copy of it. Nothing else of the request reaches the message,
//! and nothing of any connection does, there being none.
//!
//! Nothing is refused on evidence this emulator does not have. A path that addresses no
//! registry of this emulator at all, a registry belonging to another account, an engine
//! carrying no registry store, and a repository that registry does not hold show nothing about
//! the IMAGE — the last of these is a different failure of the same lookup, whose own wording
//! this emulator has no recording of — so each of them leaves the create to proceed.

use ::service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state as ecr;

use crate::ops::types::ValidationException;

/// The registry store an image path is resolved against: Amazon ECR's OWN state struct, in the
/// shared engine.
type EcrState = ::service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::ComAmazonawsEcrAmazonec2containerregistryV20150921State;

/// The modelled refusal for `image_uri`, or `None` when this emulator has nothing to say about
/// the image it names (see this module's own docs).
///
/// An in-process READ of the emulated registry's store, through that service's own state
/// accessor and its own readers: it opens no connection, decides from what a push persisted,
/// and changes nothing there.
#[must_use]
pub fn unresolved_image<Eng: Send + Sync + 'static>(
    engine: &Eng,
    image_uri: &str,
) -> Option<ValidationException> {
    let addressed = reference_into_this_registry(engine, image_uri);
    // Which registry the path addresses and which repository and image of it, read by Amazon
    // ECR's OWN reading of a pull reference — the reading every other service that resolves an
    // image against this emulated registry takes — so this service cannot read a reference
    // differently from the registry that holds it.
    let (registry_id, reference) = ecr::registry_pull::parse_registry_reference(&addressed)?;
    // A registry of another account is one this emulator holds nothing for.
    if registry_id != ::engine::emulator_account_id() {
        return None;
    }
    let state: ::engine::ServiceState<EcrState> = ecr::service_state(engine)?;
    let registry = state.lock();
    // An Amazon ECR registry is one account's in one Region, and the reference says which: the
    // image is looked for in the registry the path addressed, not in the one the create's own
    // endpoint serves.
    let Ok(repository) = registry.repository(&reference.region, &reference.repository_name) else {
        return None;
    };
    let failure = repository.lookup_image(&reference.identifier()).err()?;
    Some(ValidationException {
        message: image_lookup_refusal(
            failure.code(),
            failure.reason(),
            &registry_id,
            &reference.repository_name,
        ),
    })
}

/// `image_uri` as a reference in the spelling Amazon ECR's own reading takes, for a path
/// carrying nothing but an ADDRESS this emulator answers a registry at.
///
/// A registry is addressed by more than one spelling here, and that reading follows two of them
/// as they stand: AWS's own registry host, and the value this registry PUBLISHES, which carries
/// the same labels in the first segment of its path over an address this emulator answers that
/// registry at. What it cannot follow is a path carrying such an address and NO labels, because
/// an address names no account and no Region on its own — so that one is rewritten here into
/// the AWS-hosted spelling for the Region that registry's own store says it serves there
/// (`ecr::registry_region_served_at`), exactly as the other services that resolve an image
/// against this registry do, and parsed once. Every other path is handed on untouched.
fn reference_into_this_registry<Eng: Send + Sync + 'static>(
    engine: &Eng,
    image_uri: &str,
) -> String {
    let Some((authority, path)) = image_uri.trim().split_once('/') else {
        return image_uri.to_string();
    };
    // A path the registry's own reading already follows is one to leave exactly as it is:
    // rewriting it would make a registry's own labels part of a repository name.
    if ecr::registry_pull::parse_registry_reference(image_uri).is_some() {
        return image_uri.to_string();
    }
    // A host is case-insensitive, so the address a client was handed is recognised however it
    // was written back; which Region it serves is that registry's own record of it.
    let Some(region) = ecr::registry_region_served_at(engine, &authority.to_ascii_lowercase())
    else {
        return image_uri.to_string();
    };
    format!(
        "{}.dkr.ecr.{region}.amazonaws.com/{path}",
        ::engine::emulator_account_id()
    )
}

/// The sentence a create is refused with when the in-process lookup answered a failure: the
/// call AWS words that outcome for, the code and reason the emulated registry answered, then
/// the registry and the repository the submitted path addressed.
///
/// Fixed text around those four, each read off the failure or off the reference the registry's
/// own reading took — nothing else of the request appears in it, and nothing of any connection,
/// there being none.
#[must_use]
pub fn image_lookup_refusal(
    code: &str,
    reason: &str,
    registry_id: &str,
    repository: &str,
) -> String {
    format!(
        "Failed to call ecr:BatchGetImage with reason : {code}-{reason}, on registry ID: \
         {registry_id}, repository name: {repository}. Please provide a valid Image URI."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The refusal is fixed text around the failure the emulated registry answered and the
    /// registry and repository the path addressed.
    #[test]
    fn the_refusal_states_the_call_and_what_it_answered() {
        let stated = image_lookup_refusal(
            "ImageNotFound",
            "Requested image not found",
            "000000000000",
            "team/trainer",
        );
        let expected = "Failed to call ecr:BatchGetImage with reason : ImageNotFound-Requested \
                        image not found, on registry ID: 000000000000, repository name: \
                        team/trainer. Please provide a valid Image URI.";
        assert_eq!(
            stated, expected,
            "case \"an absent image\": expected {expected:?}, got {stated:?}"
        );
    }

    /// The failure class this refusal is stated for is the registry's own, and its two halves
    /// are read off it rather than written here.
    #[test]
    fn the_failure_halves_are_the_registrys_own() {
        let failure = ecr::ImageLookupFailure::ImageNotFound;
        assert_eq!(
            (failure.code(), failure.reason()),
            ("ImageNotFound", "Requested image not found"),
            "case \"an absent image\": the registry's own words for the class moved"
        );
    }
}
