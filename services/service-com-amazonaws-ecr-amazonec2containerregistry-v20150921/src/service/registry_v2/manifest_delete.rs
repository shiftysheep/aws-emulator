// SPDX-License-Identifier: CC0-1.0

//! The DELETE of a manifest on the Docker Registry v2 data plane: how a registry client removes
//! one image of a repository.
//!
//! # The rule this module implements
//!
//! `DELETE /v2/<name>/manifests/<reference>` removes the image that reference addresses and
//! nothing else, and is answered `202 Accepted` with an empty body. Afterwards the address
//! holds nothing: a `GET` of it and a repeat `DELETE` are the `404 MANIFEST_UNKNOWN` any
//! reference this repository answers to no image with earns, the control plane's own readers no
//! longer report the image, and every OTHER image of the repository is still pulled exactly as
//! before.
//!
//! It is served from the SAME image state as `BatchDeleteImage` and through the same removal
//! (`crate::state::Repo::delete_image`), so what a delete of one identifier DOES is one rule for
//! both planes: a reference written the way content is addressed takes the manifest and every
//! tag that pointed at it, and a tag reference detaches that tag, taking the manifest with it
//! once it was the last one. What differs is only the envelope — this plane answers the registry
//! API's own documents rather than a modelled error.
//!
//! WHETHER the delete is served at all is the addressed repository's own question, decided
//! before this is reached (`super::EmulatedService::serve_registry_v2`): removing an image is
//! `ecr:BatchDeleteImage` on that repository, so a policy that explicitly denies this principal
//! that call refuses the delete here exactly as it does through the API.
//!
//! Nothing is announced to EventBridge, for the same reason the manifest PUSH on this plane
//! announces nothing: a request authenticated by a registry credential names no caller for such
//! a record.

use super::*;

/// The leg of the registry plane this module serves, as its audit record names it.
const MANIFEST_DELETE_OPERATION: &str = "RegistryManifestDelete";

/// Serve one `DELETE` of the manifest `reference` addresses in `repository`.
pub(super) fn delete_manifest(
    state: &Store,
    repository: &AddressedRepository<'_>,
    reference: &str,
) -> RtResponse {
    // The reference is read the way a pull reads one — a digest when it is written as content
    // is addressed, a tag otherwise — so the delete removes exactly what a `GET` of the same
    // address would have served.
    let identifier = addressed_image(reference);
    let mut store = state.lock();
    let Ok(repo) = store.repository_mut(repository.region, repository.name) else {
        return name_unknown(repository.name);
    };
    let Ok(removed) = repo.delete_image(&identifier) else {
        return registry_error(404, "MANIFEST_UNKNOWN", MANIFEST_UNKNOWN_MESSAGE);
    };
    // The repository's image set changed, and a manifest list's size is a statement about the
    // images stored beside it, so what every remaining image reports is recomputed here.
    repo.refresh_image_sizes();
    drop(store);

    ::tracing::info!(
        target: "emulator::audit",
        audit = true,
        operation = MANIFEST_DELETE_OPERATION,
        outcome = "deleted",
        registry_id = %crate::state::registry_id(),
        region = %repository.region,
        removed = removed.len(),
        "registry manifest deleted"
    );
    // ACCEPTED with no content: the image is gone, and there is nothing of it left to report.
    empty_registry_response(202)
}
