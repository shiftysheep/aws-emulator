// SPDX-License-Identifier: CC0-1.0

//! The UNIVERSAL PREFIX on the way IN: a container reference a client wrote on a
//! public-registry authority still resolves to this gallery, driven end to end over the wire.
//!
//! The parent suite asserts what this registry PUBLISHES — the address this emulator answers the
//! gallery's registry API at. This child asserts the other direction, which is wider
//! than what is published: the authority `Registry$registryUri` documents as "a universal prefix"
//! — the fixed `public`.`ecr` labels, over AWS's own gallery domain or over any other zone — is
//! READ as naming a public registry, so a container definition written by hand for AWS, or a
//! reference a client has been holding, resolves against this registry's own store. The alias
//! segment behind the authority says WHICH public registry the reference names, and only this
//! registry's own alias is answered.
//!
//! The rows span the authority forms such a reference carries (the gallery AWS serves, the
//! fixed labels over the loopback zone and over a zone of an operator's own, the socket a client
//! dialled this emulator at, and the authority this registry published the repository at)
//! crossed with the reference forms a container runtime writes (an explicit tag, the implicit
//! one, and a digest), over a namespaced repository name. A registry of somebody else's is not
//! this gallery's to answer and is refused, whatever this service publishes.

use serde_json::json;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::gallery_pull;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::registry_address;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::GALLERY_HOST;

use super::{call_at, emulator_with_engine, endpoints, string_at, SERVED_ENDPOINT, SIGNED_REGION};
use crate::repository_image_lifecycle::{registry_alias, REGISTRY_ID};

/// The repository the references below name: a namespaced name, because the namespace segments
/// are part of the path a reference carries behind the alias.
const REPOSITORY_NAME: &str = "team/app";

#[tokio::test]
async fn a_reference_a_client_wrote_on_a_public_registry_authority_pulls_from_this_gallery() {
    // RULE (the reading side): a reference whose authority names a public registry — the fixed
    // labels over any zone — or names an address this emulator answers on resolves to this
    // gallery, and the image it names is answered out of what this registry holds.
    let (router, engine) = emulator_with_engine();
    let endpoints = endpoints();
    let endpoint = &endpoints[0];
    let case = endpoint.case;
    let created = call_at(
        &router,
        endpoint,
        "CreateRepository",
        json!({"repositoryName": REPOSITORY_NAME}),
    )
    .await;
    let published = string_at(
        case,
        &created["repository"]["repositoryUri"],
        "repository.repositoryUri",
    );
    let pushed = call_at(
        &router,
        endpoint,
        "PutImage",
        json!({
            "repositoryName": REPOSITORY_NAME,
            "imageManifest": json!({"schemaVersion": 2, "layers": []}).to_string(),
            "imageTag": "latest",
        }),
    )
    .await;
    let digest = string_at(
        case,
        &pushed["image"]["imageId"]["imageDigest"],
        "image.imageId.imageDigest",
    );

    // (case, the authority the reference is written on)
    let authorities: [(&str, String); 5] = [
        ("the gallery AWS serves", GALLERY_HOST.to_string()),
        (
            "the fixed labels over the zone reserved for the loopback interface",
            registry_address::gallery_host_in_zone(
                service_common::data_plane_addressing::LOOPBACK_ZONE,
            ),
        ),
        (
            "the fixed labels over a zone of an operator's own",
            registry_address::gallery_host_in_zone("gallery.example.test"),
        ),
        (
            "the socket a client dialled this emulator at",
            SERVED_ENDPOINT.to_string(),
        ),
        (
            "the authority this registry published the repository at",
            published
                .split_once('/')
                .map(|(authority, _path)| authority.to_string())
                .unwrap_or_else(|| panic!("case {case:?}: {published:?} names no path")),
        ),
    ];
    for (authority, written_on) in authorities {
        assert!(
            registry_address::names_the_public_gallery(&written_on)
                || registry_address::names_this_emulator(&written_on),
            "case {authority:?}: expected {written_on:?} to be read as this gallery's"
        );
        let reference = format!("{written_on}/{}/{REPOSITORY_NAME}", registry_alias());
        // The reference forms a container runtime writes on such a value.
        for written in [
            format!("{reference}:latest"),
            reference.clone(),
            format!("{reference}@{digest}"),
        ] {
            let parsed = gallery_pull::parse_gallery_reference(&written).unwrap_or_else(|| {
                panic!("case {authority:?}: expected {written:?} to name this gallery")
            });
            assert_eq!(
                (
                    parsed.registry_alias.as_str(),
                    parsed.repository_name.as_str()
                ),
                (registry_alias().as_str(), REPOSITORY_NAME),
                "case {authority:?}: expected the alias and repository {written:?} names, got \
                 {parsed:?}"
            );
            assert!(
                gallery_pull::serves_registry_alias(&*engine, &parsed.registry_alias),
                "case {authority:?}: expected this registry to serve the alias {written:?} names"
            );
            let served = gallery_pull::serve_pull(&*engine, &parsed);
            assert_eq!(
                served,
                Ok(Some(digest.clone())),
                "case {authority:?}: expected {written:?} to be answered with the pushed \
                 manifest digest, got {served:?}"
            );
        }
    }

    // A repository this registry does not hold is refused by that same in-process reading
    // rather than looked for anywhere else.
    let absent = format!(
        "{SERVED_ENDPOINT}/{}/held/nowhere:latest",
        registry_alias()
    );
    let absent_reference = gallery_pull::parse_gallery_reference(&absent)
        .unwrap_or_else(|| panic!("case {absent:?}: expected it to name this gallery"));
    assert!(
        gallery_pull::serve_pull(&*engine, &absent_reference).is_err(),
        "case {absent:?}: expected this registry to refuse it rather than look anywhere else"
    );

    // A registry of somebody else's is not this gallery's to answer.
    for foreign in [
        format!("quay.io/{}/{REPOSITORY_NAME}:latest", registry_alias()),
        format!("{REGISTRY_ID}.dkr.ecr.{SIGNED_REGION}.amazonaws.com/{REPOSITORY_NAME}:latest"),
    ] {
        assert!(
            gallery_pull::parse_gallery_reference(&foreign).is_none(),
            "case {foreign:?}: expected no reference into this gallery"
        );
    }
}
