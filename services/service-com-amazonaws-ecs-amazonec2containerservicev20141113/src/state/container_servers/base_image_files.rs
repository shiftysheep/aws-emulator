// SPDX-License-Identifier: CC0-1.0

//! The files a BASE OPERATING-SYSTEM image ships, which a container of such an image reads out
//! of its own root filesystem.
//!
//! # The rule this module implements
//!
//! A container runs over its image's filesystem, so a file the image ships is a file the
//! container's program reads: `ContainerDefinition$image` is "the image used to start a
//! container", and what that image carries is what is under the container's own writable layer
//! ([`super::super::container_filesystem`]). For a base image of a Linux distribution the one
//! file every such image carries, and the one every script inside a container asks the
//! distribution about itself with, is its RELEASE METADATA: the os-release file, "the operating
//! system identification file", whose `NAME`, `ID` and `VERSION_ID` the distribution publishes.
//!
//! WHAT those keys hold for one family and HOW the file is written are the shared reading of
//! that question ([`::service_common::guest_os_release`], which the Amazon EC2 guest publishes
//! the same file out of), so this module holds no second copy of either: what is its own is
//! WHICH container repository publishes which family, and the release the reference's own TAG
//! spells. A reference into a repository outside this catalog ships nothing here — what such an
//! image carries is not known and nothing is invented for it — and neither does a base image of
//! no distribution at all, such as a multi-call-binary image, which really ships no such file.

use ::service_common::guest_os_release::{OsRelease, OS_RELEASE_PATH};

use super::image_repository_path;

/// The VENDOR copy of that same file: "`/usr/lib/os-release`", which the os-release
/// specification states as the copy the distribution ships and `/etc/os-release` is the
/// symbolic link to. A container reading either reads one file's contents, so both carry it.
const VENDOR_OS_RELEASE_PATH: &str = "/usr/lib/os-release";

/// One base operating-system image whose release metadata this emulator knows: where it is
/// published, and the identity its distribution's own os-release file carries.
#[derive(Debug, Clone, Copy)]
pub struct BaseImage {
    /// The REPOSITORIES the image is published under, as the path of a reference naming it
    /// carries past the registry host ([`image_repository_path`]) — the same spelling the
    /// catalog of declared entry points keys on
    /// ([`super::super::container_image_entry_points`]).
    pub repositories: &'static [&'static str],
    /// `ID`: "a lower-case string identifying the operating system".
    pub id: &'static str,
    /// `NAME`: the operating system's name without a version.
    pub name: &'static str,
}

/// The base images whose release metadata this emulator knows, each published by its own
/// distribution.
///
/// Amazon Linux is published in the public gallery under its own `amazonlinux` namespace, and
/// the distributions beside it under the library namespace a reference naming no host resolves
/// against — which the gallery mirrors under `docker/library`. Every spelling of one repository
/// names the one image, so each carries that distribution's identity.
pub const BASE_IMAGES: &[BaseImage] = &[
    BaseImage {
        repositories: &[
            "amazonlinux/amazonlinux",
            "docker/library/amazonlinux",
            "library/amazonlinux",
            "amazonlinux",
        ],
        id: "amzn",
        name: "Amazon Linux",
    },
    BaseImage {
        repositories: &["docker/library/ubuntu", "library/ubuntu", "ubuntu"],
        id: "ubuntu",
        name: "Ubuntu",
    },
    BaseImage {
        repositories: &["docker/library/debian", "library/debian", "debian"],
        id: "debian",
        name: "Debian GNU/Linux",
    },
    BaseImage {
        repositories: &["docker/library/alpine", "library/alpine", "alpine"],
        id: "alpine",
        name: "Alpine Linux",
    },
];

/// The release metadata the image `image` publishes about itself, and `None` for a reference
/// into a repository this catalog holds no distribution of.
///
/// The release is the one the reference's own TAG spells, because that is where a container
/// image states which release of its family to run (`amazonlinux:2023`, `ubuntu:24.04`); a tag
/// that spells no release — a moving tag, or no tag at all — leaves the family's identity
/// without a version, exactly as a machine image whose name spells none does
/// ([`::service_common::guest_os_release::linux_os_release`]).
#[must_use]
pub fn image_os_release(image: &str) -> Option<OsRelease> {
    let repository = image_repository_path(image);
    let family = BASE_IMAGES
        .iter()
        .find(|base| base.repositories.contains(&repository))?;
    Some(OsRelease {
        id: family.id.to_string(),
        name: family.name.to_string(),
        version_id: release_in_tag(image_tag(image)),
    })
}

/// The files such an image ships, by absolute path: its release metadata, in both the place a
/// distribution writes it and the vendor copy beside it ([`VENDOR_OS_RELEASE_PATH`]).
///
/// Empty for every reference outside the catalog, which ships nothing this emulator knows.
#[must_use]
pub fn image_release_files(image: &str) -> Vec<(String, String)> {
    let Some(release) = image_os_release(image) else {
        return Vec::new();
    };
    let contents = release.file_contents();
    [OS_RELEASE_PATH, VENDOR_OS_RELEASE_PATH]
        .iter()
        .map(|path| ((*path).to_string(), contents.clone()))
        .collect()
}

/// The TAG a reference selects an image of its repository by, and `None` for one that names
/// none or selects by digest instead.
///
/// The tag is what follows a `:` in the LAST segment of the reference: a `:` anywhere else
/// belongs to the registry's port, and a reference carrying a `@` selects a digest rather than
/// a tag.
fn image_tag(image: &str) -> Option<&str> {
    let image = image.trim();
    if image.contains('@') {
        return None;
    }
    match image.rsplit_once(':') {
        Some((_, tag)) if !tag.contains('/') && !tag.is_empty() => Some(tag),
        _ => None,
    }
}

/// The RELEASE a tag spells, and `None` for a tag that spells none.
///
/// A release is written as the digits and dots of the family's own version (`2023`, `2`,
/// `24.04`, `12.7`), optionally with the variant the build is of after it (`24.04-slim`), so
/// what is read is the first segment of the tag and only when every character of it is a digit
/// or a dot — a moving tag (`latest`) and a code name (`noble`) spell no release.
fn release_in_tag(tag: Option<&str>) -> Option<String> {
    let release = tag?.split('-').next()?;
    let numbered = !release.is_empty()
        && release
            .chars()
            .all(|character| character.is_ascii_digit() || character == '.');
    numbered.then(|| release.trim_matches('.').to_string())
}

#[cfg(test)]
mod tests {
    use super::{image_os_release, image_release_files, BASE_IMAGES};

    /// One row of the catalog table: what the case is, the reference it reads, and the `NAME` and
    /// `VERSION_ID` the file that reference's image ships carries — `None` for a reference of no
    /// distribution this catalog holds.
    type ReleaseRow = (&'static str, &'static str, Option<(&'static str, Option<&'static str>)>);

    /// RULE: a base operating-system image ships its distribution's own release metadata, with
    /// the release its TAG spells, and an image of no distribution this catalog holds ships
    /// nothing.
    ///
    /// The rows differ along what the rule generalises over: which distribution the repository
    /// publishes, which registry the reference addresses, how it selects an image of the
    /// repository (a release tag, a release tag carrying a variant, a moving tag, no tag at all,
    /// a digest), and whether the repository is one of the catalog's at all — including the
    /// multi-call-binary image, which really ships no such file.
    #[test]
    fn a_base_image_ships_the_release_metadata_of_its_own_distribution() {
        // (case, the reference, the `NAME` and `VERSION_ID` the file carries)
        let rows: &[ReleaseRow] = &[
            (
                "the gallery's own Amazon Linux namespace, on a release tag",
                "public.ecr.aws/amazonlinux/amazonlinux:2023",
                Some(("Amazon Linux", Some("2023"))),
            ),
            (
                "the same repository naming no tag at all",
                "public.ecr.aws/amazonlinux/amazonlinux",
                Some(("Amazon Linux", None)),
            ),
            (
                "the same repository on its moving tag",
                "public.ecr.aws/amazonlinux/amazonlinux:latest",
                Some(("Amazon Linux", None)),
            ),
            (
                "the same repository addressed by digest",
                "public.ecr.aws/amazonlinux/amazonlinux@sha256:\
                 0000000000000000000000000000000000000000000000000000000000000000",
                Some(("Amazon Linux", None)),
            ),
            (
                "another distribution, on a release tag of two components",
                "public.ecr.aws/docker/library/ubuntu:24.04",
                Some(("Ubuntu", Some("24.04"))),
            ),
            (
                "a release tag carrying the variant the build is of",
                "public.ecr.aws/docker/library/debian:12-slim",
                Some(("Debian GNU/Linux", Some("12"))),
            ),
            (
                "a tag that spells a code name rather than a release",
                "public.ecr.aws/docker/library/ubuntu:noble",
                Some(("Ubuntu", None)),
            ),
            (
                "the library spelling, which names no host",
                "alpine:3.20",
                Some(("Alpine Linux", Some("3.20"))),
            ),
            (
                "the multi-call-binary image, which ships no release metadata",
                "public.ecr.aws/docker/library/busybox:1.36",
                None,
            ),
            (
                "a repository of somebody else's ending in the same word",
                "registry.example.com/simparity/amazonlinux:2023",
                None,
            ),
        ];
        for (case, reference, expected) in rows {
            let read = image_os_release(reference);
            let reported = read
                .as_ref()
                .map(|release| (release.name.as_str(), release.version_id.as_deref()));
            assert_eq!(
                reported, *expected,
                "case {case:?}: expected {expected:?} for {reference:?}, got {reported:?}"
            );
        }
    }

    /// RULE: the files such an image ships are its release metadata at the path a distribution
    /// writes it and at the vendor copy beside it, in the os-release format — so a container
    /// that reads either reads the `NAME` line its distribution publishes.
    #[test]
    fn the_shipped_files_are_the_os_release_file_and_its_vendor_copy() {
        let shipped = image_release_files("public.ecr.aws/amazonlinux/amazonlinux:2023");
        let paths: Vec<&str> = shipped.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(
            paths,
            vec!["/etc/os-release", "/usr/lib/os-release"],
            "case \"a base image of the catalog\": got {paths:?}"
        );
        for (path, contents) in &shipped {
            assert!(
                contents.starts_with("NAME=\"Amazon Linux\"\n"),
                "case {path:?}: expected the distribution's own NAME line first, got {contents:?}"
            );
        }
        assert!(
            image_release_files("public.ecr.aws/docker/library/busybox:1.36").is_empty(),
            "case \"an image of no distribution\": such an image ships nothing here"
        );
    }

    /// RULE: every entry of the catalog names at least one repository and states both keys its
    /// distribution's file carries, so no entry can ship a file that identifies nothing.
    #[test]
    fn every_catalog_entry_names_a_repository_and_a_distribution() {
        for base in BASE_IMAGES {
            assert!(
                !base.repositories.is_empty() && base.repositories.iter().all(|at| !at.is_empty()),
                "case {base:?}: an entry has to name where its image is published"
            );
            assert!(
                !base.id.is_empty() && !base.name.is_empty(),
                "case {base:?}: an entry has to state the distribution it publishes"
            );
        }
    }
}
