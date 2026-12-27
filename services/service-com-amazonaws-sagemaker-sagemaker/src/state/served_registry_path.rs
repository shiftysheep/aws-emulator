// SPDX-License-Identifier: CC0-1.0

//! The registry path this service REPORTS for a container image a client is meant to PULL,
//! written on an address this emulator answers the registry holding it at.
//!
//! `DescribeImageVersionResponse$ContainerImage` is "The registry path of the container image
//! that contains this image version"
//! (`smithy_query(query="doc",shape="DescribeImageVersionResponse",member="ContainerImage")`,
//! target `ImageContainerImage`, `@length 1..255`, no constraint on the authority). A registry
//! path is not a label: a container client splits it on the first `/`, DIALS what precedes
//! that `/` and asks it for the repository the rest of the path names. So the value has to
//! carry an authority that really serves the image to whoever is handed it.
//!
//! Nothing on the machine this emulator runs on resolves the host AWS publishes a registry
//! under (`<account>.dkr.ecr.<region>.<dnsSuffix>`): a resolver answers the zone AWS publishes
//! with genuine Amazon ECR, which holds none of the images pushed here, and answers any other
//! zone with nothing at all. The registry holding an image pushed to this emulator is Amazon
//! ECR of this emulator, and the address a client reaches it at is the authority that service
//! PUBLISHES its repositories at — `Repository$repositoryUri`'s own authority, "The URI for
//! the repository. You can use this URI for container image `push` and `pull` operations"
//! (`::service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state::published_registry_authority`,
//! the socket the core opened for that registry). That is what a reported path carries, in
//! exactly the layout that member takes: the authority, one `/`, the repository's own name,
//! and the digest the path pins.
//!
//! A path addressing a registry this emulator does NOT serve — another account's, a registry
//! of the caller's own, or a bare repository naming none — is reported as the caller wrote it:
//! there is no address of this emulator that serves that registry, and substituting one would
//! announce this emulator's registry as the holder of an image it holds nothing of.
//!
//! WHICH registry a path addresses is read by the one resolution of a container image
//! reference this service already takes ([`super::image_digest`]), the very reading the pull
//! follows, so the path reported for an image and the path resolved for a pull address the
//! same registry.
//!
//! Resolved on the WRITE path that records the reference, so every reader replays one
//! resolution and no read composes an address of its own.

use ::service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state as ecr_store;

/// The registry path the image `image` is REPORTED at, once it has resolved to the content
/// digest `digest`: the `registry/repository[@digest]` form of the reference
/// ([`super::image_at_digest`]), with the registry component replaced by the address this
/// emulator answers that registry at where it serves it at all.
///
/// Three outcomes, in this order:
///
/// 1. the path addresses a repository of this emulator's own Amazon ECR registry — the host
///    AWS publishes that registry under, or an address this emulator already answers it at
///    ([`super::image_digest`]'s reading, which is Amazon ECR's own) — and the reported path
///    is the authority that registry publishes its repositories at, that repository's name and
///    the digest;
/// 2. no registry store is mounted to ask, so nothing here serves any registry and the path
///    stands as written;
/// 3. the path addresses another registry altogether, which this emulator serves no address
///    for, and the path stands as written.
///
/// A READ of the registry's own record, beside the socket it is the address of: the authority
/// is the one Amazon ECR publishes for that registry whether this call or an earlier one was
/// the first to publish it, so two images of one registry are reported at one address.
pub async fn served_image_path<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    image: &str,
    digest: &str,
) -> String {
    let at_digest = super::image_at_digest(image, digest);
    let Some(reference) = super::image_digest::reference_in_this_registry(engine, ctx, image)
    else {
        return at_digest;
    };
    let Some(registry) = ecr_store::service_state(engine) else {
        return at_digest;
    };
    // The address that registry's repositories are published at, which is the socket the core
    // opened for it — recorded once for the registry and read back here, so this reports the
    // same authority `Repository$repositoryUri` does for the same repository.
    let authority =
        ecr_store::published_registry_authority(engine, &registry, ctx, &reference.region).await;
    // `Repository$repositoryUri`'s own layout, by that service's own composer: the authority,
    // one `/` and exactly the repository's name — so a client appends nothing this emulator
    // would read as part of a repository name — with the digest the image resolved to.
    format!(
        "{}@{digest}",
        ecr_store::repository_uri(&authority, &reference.repository_name)
    )
}

/// The registry path this service REPORTS for the repository `repository` in `region` when the
/// path is one IT composes rather than one a caller wrote: the address this emulator answers
/// its own container registry at, one `/`, and that repository's name.
///
/// [`served_image_path`] rewrites the authority of a reference the CALLER supplied, and leaves a
/// reference addressing a registry this emulator serves no address for exactly as it was
/// written, because there is no address of this emulator that serves another registry. A path
/// this service composes itself has no such author: the only registry whose address this
/// emulator can hand a client is its own, so a composed path is written on that address from the
/// start rather than on a host only genuine AWS answers — a client that splits the value on its
/// first `/` and dials what precedes it reaches this emulator, which is the whole of what a
/// registry path is for.
///
/// The authority is the one Amazon ECR of this emulator PUBLISHES its repositories at
/// (`Repository$repositoryUri`'s own authority), so a composed path and a repository's own URI
/// name one registry at one address; an emulator with no registry store mounted to publish one
/// is left with the endpoint the caller reached this emulator on, the one address such a caller
/// is known to reach.
///
/// Called on the WRITE path that records the value, like every other registry path this service
/// reports, so each reader replays one resolution instead of composing an address of its own.
pub async fn served_repository_path<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    repository: &str,
) -> String {
    let authority = match ecr_store::service_state(engine) {
        Some(registry) => {
            ecr_store::published_registry_authority(engine, &registry, ctx, region).await
        }
        None => ::service_common::data_plane_addressing::emulator_endpoint_authority(ctx),
    };
    ecr_store::repository_uri(&authority, repository)
}
