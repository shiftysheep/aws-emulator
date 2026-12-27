// SPDX-License-Identifier: CC0-1.0

//! The container registry map a workflow create carries, and the one thing about it that is
//! settled before anything is created: WHERE each image mapping's destination image lives.
//!
//! An image mapping says "a task that asks for this upstream image is served that image
//! instead" (`ImageMapping$sourceImage` / `ImageMapping$destinationImage`), and the image it
//! is served must be one of the account's OWN private Amazon ECR images —
//! `destinationImage` is documented as "the URI of the corresponding image in the private ECR
//! registry". A destination written on any other registry names an image this service would
//! never pull, so a create carrying one is refused before a workflow or a version exists,
//! rather than stored and left to surface when a run asks for the image.
//!
//! What makes a URI a private-registry one is the REGISTRY it addresses, followed by a
//! repository of that registry. A registry is addressed in either of the two ways a client
//! can hold one:
//!
//! * by the LABELS that name it — the owning account's 12-digit id, the two fixed `dkr.ecr`
//!   labels and the registry's Region — whatever zone those labels are served in, which is
//!   left open deliberately: AWS publishes a registry under `amazonaws.com` (its own
//!   partition's suffix) and this emulator serves the very same labels over a zone a client
//!   can reach;
//! * by an ADDRESS this emulator PUBLISHED one of its own private registries at
//!   ([`emulator_registry_authorities`]). `Repository$repositoryUri` is "The URI for the
//!   repository. You can use this URI for container image `push` and `pull` operations", and
//!   what Amazon ECR publishes there is an address a container client of this emulator dials;
//!   a caller doing the documented thing composes its destination on that very value, so a
//!   destination carrying it addresses a repository of the account's own private registry
//!   exactly as one carrying the labels does.
//!
//! A destination written on any registry that is NEITHER is refused, which is the one class
//! the service refuses here.
//!
//! The other question a stored map answers is the converse one: whether a task asking for a
//! particular image is served one at all ([`ContainerImageSources::maps`]). An image of the
//! account's own private registry is pulled from there; any other is pulled only where the map
//! maps it — by the image itself, or by the upstream registry it is written on — and an image
//! neither covers is one the workflow reports a diagnostic about
//! ([`super::workflow_ingest`]) rather than one it silently fails to pull.

use ::std::sync::LazyLock;

use crate::ops::types::ContainerRegistryMap;

/// The two fixed labels every private Amazon ECR registry host carries between the owning
/// account's id and the registry's Region, as the registry URL format Amazon ECR documents
/// spells them (`aws_account_id.dkr.ecr.region.amazonaws.com`).
const PRIVATE_REGISTRY_LABELS: &str = "dkr.ecr.";

/// The form a destination image is written in, as the refusal states it.
///
/// Literal placeholder text, not values read off a request: it is the TEMPLATE a caller is
/// told to write its destination in.
pub const DESTINATION_IMAGE_FORMAT: &str =
    "<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>][@<digest-algorithm>:<digest>]";

/// The name a repository of a private registry may carry, as Amazon ECR itself models it
/// (`RepositoryName`, `@length(min: 2, max: 256)`):
///
/// ```text
/// smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
/// ```
const REPOSITORY_NAME_PATTERN: &str =
    r"^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$";

/// The bounds that same shape publishes for a repository name.
const REPOSITORY_NAME_LENGTH: (usize, usize) = (2, 256);

/// The bounds Amazon ECR publishes for an image tag (`ImageTag`, `@length(min: 1, max: 300)`),
/// read from the same model as the repository name above.
const IMAGE_TAG_LENGTH: (usize, usize) = (1, 300);

/// The repository-name form, compiled once.
static REPOSITORY_NAME: LazyLock<::regex::Regex> = LazyLock::new(|| {
    ::regex::Regex::new(REPOSITORY_NAME_PATTERN)
        .expect("the modelled repository name form is a valid expression")
});

/// Every address this emulator PUBLISHES one of this account's own private Amazon ECR
/// registries at, read out of the registry's own store on the shared engine.
///
/// Amazon ECR is what says which addresses those are: it publishes each repository of a
/// registry at the address it serves that registry on (`Repository$repositoryUri`), and a
/// caller composes a destination image on the value it was handed. Read through that
/// service's own accessor, so this reading cannot drift from what was published; an engine
/// carrying no registry store answers the empty list, which names no address at all.
#[must_use]
pub fn emulator_registry_authorities<Eng: Send + Sync + 'static>(engine: &Eng) -> Vec<String> {
    ::service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state::published_registry_authorities(engine)
}

/// Why the container registry map a request carries is unacceptable, or `None` when every
/// mapping in it names a destination in a private Amazon ECR registry.
///
/// `registry_authorities` are the addresses this emulator publishes its own private registries
/// at ([`emulator_registry_authorities`]), beside the registry hosts AWS's own layout names.
///
/// The FIRST mapping whose destination is written on anything else is the one reported, with
/// that mapping's own `sourceImage` and the destination it carried as the variable parts of
/// the refusal.
#[must_use]
pub fn container_registry_map_rejection(
    map: Option<&ContainerRegistryMap>,
    registry_authorities: &[String],
) -> Option<String> {
    let mappings = map?.image_mappings.as_ref()?;
    mappings.iter().find_map(|mapping| {
        let destination = mapping.destination_image.as_deref()?;
        (!is_private_ecr_image_uri(destination, registry_authorities)).then(|| {
            format!(
                "Invalid ECR URI format for destination image in {source} mapping: \
                 '{destination}'. Destination image must be in the format: \
                 '{DESTINATION_IMAGE_FORMAT}'",
                source = mapping.source_image.as_deref().unwrap_or_default(),
            )
        })
    })
}

/// Where the container images a workflow's tasks ask for are pulled from, as the request
/// settled it: the container registry map it carried, and the addresses this emulator
/// publishes this account's own private registries at
/// ([`emulator_registry_authorities`]).
#[derive(Debug, Clone, Copy)]
pub struct ContainerImageSources<'a> {
    /// The map the create carried, or `None` for one that carried none.
    pub map: Option<&'a ContainerRegistryMap>,
    /// The addresses this emulator published this account's own private registries at.
    pub registry_authorities: &'a [String],
}

impl ContainerImageSources<'_> {
    /// Whether a task asking for `image` is served one: an image of the account's OWN private
    /// registry, which is pulled from there and needs nothing mapped, or one the container
    /// registry map maps.
    ///
    /// A map maps an image either way it states a mapping: by the image itself
    /// (`ImageMapping$sourceImage`, "the URI of the source image in the upstream registry"),
    /// or by the upstream REGISTRY the image is written on
    /// (`RegistryMapping$upstreamRegistryUrl`, "The URI of the upstream registry"), narrowed
    /// to the repositories under `upstreamRepositoryPrefix` where the mapping states one.
    #[must_use]
    pub fn maps(&self, image: &str) -> bool {
        if is_private_ecr_image_uri(image, self.registry_authorities) {
            return true;
        }
        let Some(map) = self.map else {
            return false;
        };
        let mapped_by_image = map
            .image_mappings
            .iter()
            .flatten()
            .any(|mapping| mapping.source_image.as_deref() == Some(image));
        if mapped_by_image {
            return true;
        }
        let (registry, repository) = image_parts(image);
        map.registry_mappings
            .iter()
            .flatten()
            .any(|mapping| registry_mapping_covers(mapping, registry, repository))
    }
}

/// Whether one upstream-registry mapping covers an image written on `registry` under
/// `repository`.
///
/// The mapping is of a whole upstream registry, so it covers every repository of that registry
/// unless it names an `upstreamRepositoryPrefix` — "The repository prefix of the corresponding
/// repository in the upstream registry" — in which case it covers the repositories under that
/// prefix. An image naming no registry at all is on none this mapping states.
fn registry_mapping_covers(
    mapping: &crate::ops::types::RegistryMapping,
    registry: Option<&str>,
    repository: &str,
) -> bool {
    let Some(registry) = registry else {
        return false;
    };
    if !names_the_same_registry(&mapping.upstream_registry_url, registry) {
        return false;
    }
    mapping
        .upstream_repository_prefix
        .as_deref()
        .is_none_or(|prefix| repository.starts_with(prefix.trim_end_matches('/')))
}

/// Whether `upstream` — an upstream registry as a mapping writes it — names the registry
/// `registry` an image is written on.
///
/// A registry URL may be written with the scheme a browser needs or with a trailing separator,
/// neither of which is part of the host a client dials, and a host is compared without regard
/// to case.
fn names_the_same_registry(upstream: &str, registry: &str) -> bool {
    let upstream = upstream
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/');
    upstream.eq_ignore_ascii_case(registry)
}

/// How an image reference divides: the registry it is written on and the repository path under
/// it, or no registry and the whole reference for one that names none.
fn image_parts(image: &str) -> (Option<&str>, &str) {
    match image.split_once('/') {
        // A reference's first component addresses a registry only when it carries what a host
        // carries — a dot or a port — or names the local one; otherwise it is the first
        // component of the repository path, and the registry the reference is pulled from is
        // left implicit.
        Some((first, path))
            if first.contains('.') || first.contains(':') || first == "localhost" =>
        {
            (Some(first), path)
        }
        _ => (None, image),
    }
}

/// Whether `image` addresses an image in a PRIVATE Amazon ECR registry: a registry host whose
/// labels name an account's registry in a Region, or an address this emulator publishes one of
/// its own registries at (`registry_authorities`, [`emulator_registry_authorities`]), then a
/// repository of that registry, optionally qualified by a tag, a digest, or both.
#[must_use]
pub fn is_private_ecr_image_uri(image: &str, registry_authorities: &[String]) -> bool {
    let Some((authority, path)) = image.split_once('/') else {
        return false;
    };
    let addresses_a_registry = names_a_private_registry(authority)
        || addresses_a_published_registry(authority, registry_authorities);
    addresses_a_registry && names_a_repository(path)
}

/// Whether `authority` is one of the addresses this emulator published a private registry of
/// this account at — compared as the value stands, because a published authority is DIALLED as
/// it stands and a client composes its destination on exactly the value it was handed.
fn addresses_a_published_registry(authority: &str, registry_authorities: &[String]) -> bool {
    registry_authorities
        .iter()
        .any(|published| published == authority)
}

/// Whether `authority` names a private Amazon ECR registry: `<account-id>.dkr.ecr.<region>.`
/// followed by the zone the registry is served in, whichever that is.
fn names_a_private_registry(authority: &str) -> bool {
    let Some((account_id, served_as)) = authority.split_once('.') else {
        return false;
    };
    // The account label is read by the tree's own reading of an account id
    // (`service_common::arn::is_account_id`, "for a member that carries an account id on its
    // own — … a registry or owner id"), so this reading and every other reader of one cannot
    // disagree.
    if !::service_common::arn::is_account_id(account_id) {
        return false;
    }
    let Some(region_and_zone) = served_as.strip_prefix(PRIVATE_REGISTRY_LABELS) else {
        return false;
    };
    let Some((region, zone)) = region_and_zone.split_once('.') else {
        return false;
    };
    !region.is_empty()
        && region
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !zone.is_empty()
}

/// Whether `path` names a repository of a registry, with the tag and digest a reference may
/// carry after it.
fn names_a_repository(path: &str) -> bool {
    let (named, digest) = match path.split_once('@') {
        Some((named, digest)) => (named, Some(digest)),
        None => (path, None),
    };
    if digest.is_some_and(|digest| !names_a_digest(digest)) {
        return false;
    }
    // A tag cannot carry a path separator, so the LAST colon of the named part is the one
    // that introduces it; a repository name carries no colon at all.
    let (repository, tag) = match named.rsplit_once(':') {
        Some((repository, tag)) => (repository, Some(tag)),
        None => (named, None),
    };
    if tag.is_some_and(|tag| !names_a_tag(tag)) {
        return false;
    }
    (REPOSITORY_NAME_LENGTH.0..=REPOSITORY_NAME_LENGTH.1).contains(&repository.len())
        && REPOSITORY_NAME.is_match(repository)
}

/// Whether `tag` is an image tag: within the bounds the shape publishes, and carrying no path
/// separator, which only the repository half of a reference may.
fn names_a_tag(tag: &str) -> bool {
    (IMAGE_TAG_LENGTH.0..=IMAGE_TAG_LENGTH.1).contains(&tag.len()) && !tag.contains('/')
}

/// Whether `digest` is the `<digest-algorithm>:<digest>` the format states: an algorithm, then
/// the digest itself written in hexadecimal.
fn names_a_digest(digest: &str) -> bool {
    let Some((algorithm, value)) = digest.split_once(':') else {
        return false;
    };
    !algorithm.is_empty()
        && algorithm
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && !value.is_empty()
        && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::ImageMapping;

    /// One destination image and whether it addresses a private registry's image.
    struct Row {
        case: &'static str,
        destination: &'static str,
        private: bool,
    }

    /// The addresses this emulator published its own private registries at, for the rows
    /// written on one: a bare `host:port` of a socket this emulator serves a registry on, as
    /// Amazon ECR publishes a repository of that registry at (`Repository$repositoryUri`), and
    /// the same registry's own AWS-shaped name over that socket.
    const PUBLISHED: &[&str] = &[
        "127.0.0.1:44201",
        "[::1]:44201",
        "000000000000.dkr.ecr.us-west-2.localhost:44201",
    ];

    /// [`PUBLISHED`] as the reading takes it.
    fn published() -> Vec<String> {
        PUBLISHED
            .iter()
            .map(|&address| address.to_string())
            .collect()
    }

    /// The table: the forms the private-registry URI admits, and the forms that are something
    /// else. The rule generalises over the registry a destination is written on and over the
    /// way the image is qualified, so the rows differ along both.
    const ROWS: &[Row] = &[
        Row {
            case: "a repository of a private registry, untagged",
            destination: "000000000000.dkr.ecr.us-east-1.amazonaws.com/genomics",
            private: true,
        },
        Row {
            case: "a tagged image",
            destination: "123456789012.dkr.ecr.eu-west-1.amazonaws.com/genomics:2023-minimal",
            private: true,
        },
        Row {
            case: "a namespaced repository",
            destination: "123456789012.dkr.ecr.ap-southeast-2.amazonaws.com/team/aligner:v1",
            private: true,
        },
        Row {
            case: "an image addressed by digest",
            destination: "123456789012.dkr.ecr.us-west-2.amazonaws.com/aligner@sha256:9b2a",
            private: true,
        },
        Row {
            case: "an image addressed by tag and digest",
            destination: "123456789012.dkr.ecr.us-west-2.amazonaws.com/aligner:v1@sha256:9b2a",
            private: true,
        },
        Row {
            case: "a registry of another partition's zone",
            destination: "123456789012.dkr.ecr.cn-north-1.amazonaws.com.cn/aligner:v1",
            private: true,
        },
        Row {
            case: "a registry served in a zone a client can reach",
            destination: "123456789012.dkr.ecr.us-west-2.localhost:9297/aligner:v1",
            private: true,
        },
        Row {
            case: "a repository at an address this emulator published a registry at",
            destination: "127.0.0.1:44201/genomics:task",
            private: true,
        },
        Row {
            case: "a repository at a published address written for another interface",
            destination: "[::1]:44201/genomics@sha256:9b2a",
            private: true,
        },
        Row {
            case: "a published registry name carrying the socket's port",
            destination: "000000000000.dkr.ecr.us-west-2.localhost:44201/genomics:task",
            private: true,
        },
        Row {
            case: "an address of this emulator no registry is published at",
            destination: "127.0.0.1:9297/genomics:task",
            private: false,
        },
        Row {
            case: "a published address with no repository after it",
            destination: "127.0.0.1:44201/",
            private: false,
        },
        Row {
            case: "the public registry",
            destination: "public.ecr.aws/amazonlinux/amazonlinux:2023-minimal",
            private: false,
        },
        Row {
            case: "an unqualified upstream image",
            destination: "amazonlinux:2023-minimal",
            private: false,
        },
        Row {
            case: "another registry entirely",
            destination: "quay.io/biocontainers/samtools:1.19",
            private: false,
        },
        Row {
            case: "a host whose first label is not an account id",
            destination: "registry.dkr.ecr.us-east-1.amazonaws.com/aligner",
            private: false,
        },
        Row {
            case: "an account id one digit short",
            destination: "00000000000.dkr.ecr.us-east-1.amazonaws.com/aligner",
            private: false,
        },
        Row {
            case: "a registry host with neither Region nor zone",
            destination: "000000000000.dkr.ecr/aligner",
            private: false,
        },
        Row {
            case: "a registry host with no zone",
            destination: "000000000000.dkr.ecr.us-east-1/aligner",
            private: false,
        },
        Row {
            case: "a registry host and no repository",
            destination: "000000000000.dkr.ecr.us-east-1.amazonaws.com/",
            private: false,
        },
        Row {
            case: "a repository name shorter than the bound",
            destination: "000000000000.dkr.ecr.us-east-1.amazonaws.com/a",
            private: false,
        },
        Row {
            case: "a repository name at the bound",
            destination: "000000000000.dkr.ecr.us-east-1.amazonaws.com/ab",
            private: true,
        },
        Row {
            case: "a repository name no private registry admits",
            destination: "000000000000.dkr.ecr.us-east-1.amazonaws.com/Aligner",
            private: false,
        },
        Row {
            case: "an empty tag",
            destination: "000000000000.dkr.ecr.us-east-1.amazonaws.com/aligner:",
            private: false,
        },
        Row {
            case: "a digest with no algorithm",
            destination: "000000000000.dkr.ecr.us-east-1.amazonaws.com/aligner@:9b2a",
            private: false,
        },
        Row {
            case: "a digest that is not written in hexadecimal",
            destination: "000000000000.dkr.ecr.us-east-1.amazonaws.com/aligner@sha256:not-hex",
            private: false,
        },
    ];

    #[test]
    fn a_destination_is_private_only_when_it_addresses_a_private_registry() {
        for row in ROWS {
            let reading = is_private_ecr_image_uri(row.destination, &published());
            assert_eq!(
                reading, row.private,
                "case {:?}: expected {} for {:?}, got {reading}",
                row.case, row.private, row.destination
            );
        }
    }

    /// Nothing published: a destination written on an ADDRESS is then on no registry of this
    /// emulator at all, while the ones AWS's own labels name read exactly as before.
    #[test]
    fn an_address_names_a_registry_only_while_one_is_published_there() {
        for row in ROWS {
            let authority = row
                .destination
                .split_once('/')
                .map_or("", |(authority, _path)| authority);
            let expected = row.private && names_a_private_registry(authority);
            let reading = is_private_ecr_image_uri(row.destination, &[]);
            assert_eq!(
                reading, expected,
                "case {:?}: expected {expected} for {:?} with nothing published, got {reading}",
                row.case, row.destination
            );
        }
    }

    #[test]
    fn a_map_is_refused_for_the_first_destination_outside_a_private_registry() {
        for row in ROWS {
            let map = ContainerRegistryMap {
                registry_mappings: None,
                image_mappings: Some(vec![ImageMapping {
                    source_image: Some("public.ecr.aws/amazonlinux/amazonlinux:2023".to_string()),
                    destination_image: Some(row.destination.to_string()),
                }]),
            };
            let refusal = container_registry_map_rejection(Some(&map), &published());
            assert_eq!(
                refusal.is_none(),
                row.private,
                "case {:?}: expected a refusal of {:?} only when it is not private, got \
                 {refusal:?}",
                row.case,
                row.destination
            );
            if let Some(refusal) = refusal {
                assert_eq!(
                    refusal,
                    format!(
                        "Invalid ECR URI format for destination image in \
                         public.ecr.aws/amazonlinux/amazonlinux:2023 mapping: '{}'. Destination \
                         image must be in the format: '{DESTINATION_IMAGE_FORMAT}'",
                        row.destination
                    ),
                    "case {:?}: the refusal must name the mapping and the destination",
                    row.case
                );
            }
        }
    }

    #[test]
    fn a_map_with_nothing_to_check_is_accepted() {
        assert!(
            container_registry_map_rejection(None, &published()).is_none(),
            "case \"no map at all\": a request carrying no map has no mapping to refuse"
        );
        for (case, map) in [
            (
                "a map with no image mappings",
                ContainerRegistryMap {
                    registry_mappings: None,
                    image_mappings: None,
                },
            ),
            (
                "a map whose image mappings are empty",
                ContainerRegistryMap {
                    registry_mappings: None,
                    image_mappings: Some(Vec::new()),
                },
            ),
            (
                "a mapping that names no destination",
                ContainerRegistryMap {
                    registry_mappings: None,
                    image_mappings: Some(vec![ImageMapping {
                        source_image: Some("quay.io/biocontainers/samtools:1.19".to_string()),
                        destination_image: None,
                    }]),
                },
            ),
        ] {
            let refusal = container_registry_map_rejection(Some(&map), &published());
            assert!(
                refusal.is_none(),
                "case {case:?}: there is no destination to refuse, got {refusal:?}"
            );
        }
    }
}
