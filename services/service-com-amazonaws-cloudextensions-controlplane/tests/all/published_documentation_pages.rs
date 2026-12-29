// SPDX-License-Identifier: CC0-1.0

//! WHICH document the catalog's published prose points at and describes.
//!
//! The suite beside this one ([`crate::published_catalog_addresses`]) asserts that a
//! documentation link is catalog data rather than an address composed from the endpoint a
//! request reached. This one asserts the other half: the published text of a catalog entry is
//! about THAT extension — the link names the extension's own cloud-extension document, and the
//! description states what the extension does — not the documentation or the product prose of
//! some other feature of the AWS service that owns it.
//!
//! Both rules are driven from the catalog itself (`ListExtensions` for the entries,
//! `ListExtensionVersions` for each release of one, `GetExtension` for the record), so every
//! extension the service publishes is a case, including the ones no issue cited and the one
//! that publishes no documentation at all.

use crate::harness::{
    call, emulator, extension_name, published_extension_ids, released_versions, uri_label,
};

/// The host every published AWS document is served from, as the links the catalog holds spell
/// it.
const DOCUMENTATION_HOST: &str = "docs.aws.amazon.com";

/// The path segments of the user guide this feature's documentation is published under: every
/// `cloud-extensions-…` page of it, whichever extension it is about, is served there.
const DOCUMENTATION_GUIDE: [&str; 3] = ["systems-manager", "latest", "userguide"];

/// The path segments of a published documentation link: the user guide it is published under,
/// and the document inside it.
struct DocumentPath<'a> {
    /// The segments between the host and the document, e.g. `["appconfig", "latest",
    /// "userguide"]`.
    user_guide: Vec<&'a str>,
    /// The last segment, the document's own file name.
    document: &'a str,
}

/// `link` split into the host it names and the path under it, or `None` when it is not an
/// `https` URL at all.
fn document_path(link: &str) -> Option<(&str, DocumentPath<'_>)> {
    let rest = link.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    let mut segments: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    let document = segments.pop()?;
    Some((
        host,
        DocumentPath {
            user_guide: segments,
            document,
        },
    ))
}

/// The documentation link of every release of `extension`, as `(version, link)`.
async fn released_links(
    router: &::smithy_server_runtime::MultiServiceRouter,
    extension: &str,
) -> Vec<(String, Option<String>)> {
    released_versions(router, extension)
        .await
        .iter()
        .map(|item| {
            (
                item["version"].as_str().unwrap_or_default().to_string(),
                item["documentationLink"].as_str().map(str::to_string),
            )
        })
        .collect()
}

/// RULE: a documentation link the catalog publishes names the extension's OWN page in this
/// feature's published documentation — the `cloud-extensions-ext-<extension>` document under
/// the one user guide every extension of the catalog is documented in — so it never names the
/// documentation of another feature of the service an extension reads from, and the document
/// it names spells the extension's own name.
///
/// The user guide and the document naming are the ones the published documentation of this
/// feature follows (the pages the corpus cites for these extensions, e.g.
/// `cloud-extensions-ext-appconfig-errors` and `cloud-extensions-profiles`, are published
/// under that one guide). The document's name is held against the extension's own id rather
/// than against a list written here, so a link moved onto another extension's page fails too.
/// One case per release of every published extension, so the rows span an extension whose
/// document spells its name as one word and ones whose documents hyphenate it, and the entry
/// the issue cited is one row among them.
#[tokio::test]
async fn a_published_documentation_link_names_the_extensions_own_cloud_extension_document() {
    let router = emulator();
    let mut documented: Vec<String> = Vec::new();
    for extension in published_extension_ids(&router).await {
        for (version, link) in released_links(&router, &extension).await {
            let Some(link) = link else {
                continue;
            };
            let case = format!("{extension} {version}");
            let (host, path) = document_path(&link)
                .unwrap_or_else(|| panic!("case {case:?}: not an https URL, got {link:?}"));
            assert_eq!(
                host, DOCUMENTATION_HOST,
                "case {case:?}: a published document is served from the AWS documentation \
                 host, got {link:?}"
            );
            let name = extension_name(&extension);
            // The document the catalog publishes for an extension: `cloud-extensions-ext-`
            // followed by the extension's own name, hyphenated where the name joins words.
            let document = path
                .document
                .strip_prefix("cloud-extensions-ext-")
                .and_then(|document| document.strip_suffix(".html"))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the link names the extension's cloud-extension \
                         document, got {link:?}"
                    )
                });
            assert_eq!(
                document.replace('-', ""),
                name,
                "case {case:?}: the document names this extension, got {link:?}"
            );
            assert_eq!(
                path.user_guide, DOCUMENTATION_GUIDE,
                "case {case:?}: the document is published under the user guide this feature \
                 is documented in, got {link:?}"
            );
            if !documented.contains(&extension) {
                documented.push(extension.clone());
            }
        }
    }
    assert!(
        documented.len() > 2,
        "the catalog publishes a documentation link for more than two extensions, it did for \
         {documented:?}"
    );
}

/// RULE: the documentation link is a property of the extension's published document, so every
/// release of one extension carries the same link, and an extension that publishes no document
/// carries none for any of its releases rather than one invented for a release.
///
/// (That the catalog holds an extension publishing no document at all is asserted by
/// `published_catalog_addresses`; what is asserted here is that the answer is the same for
/// every release of one extension.)
#[tokio::test]
async fn every_release_of_an_extension_names_one_published_document() {
    let router = emulator();
    for extension in published_extension_ids(&router).await {
        let releases = released_links(&router, &extension).await;
        let (first_version, first_link) = releases
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {extension:?}: the extension published a release"));
        for (version, link) in &releases {
            assert_eq!(
                link, &first_link,
                "case {extension:?} {version:?}: the release names the document release \
                 {first_version:?} names, got {link:?}"
            );
        }
    }
}

/// The first sentence of `description`, i.e. its text up to and including the first full stop.
fn first_sentence(description: &str) -> &str {
    match description.find(". ") {
        Some(at) => &description[..=at],
        None => description,
    }
}

/// RULE: the description the catalog publishes for an extension states what THAT EXTENSION
/// does — it is the publisher's prose about the extension, not the product prose of the AWS
/// service the extension reads from — so its opening sentence is about the extension rather
/// than about that service's capability.
///
/// One case per published extension, read back through `GetExtension`, which is the reader the
/// member is reported by (a catalog listing reports a release's `overview` instead).
#[tokio::test]
async fn a_published_description_states_what_the_extension_does() {
    let router = emulator();
    let ids = published_extension_ids(&router).await;
    assert!(
        ids.len() > 1,
        "the seeded catalog publishes more than one extension, got {ids:?}"
    );
    for extension in ids {
        let (status, read) = call(
            &router,
            "GET",
            &format!("/extensions/{}", uri_label(&extension)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {extension:?}: read the published extension, got {status} {read}"
        );
        let description = read["description"].as_str().unwrap_or_else(|| {
            panic!("case {extension:?}: the catalog publishes a description, got {read}")
        });
        let opening = first_sentence(description).to_lowercase();
        assert!(
            opening.contains("extension"),
            "case {extension:?}: the description opens on what the extension does, got \
             {description:?}"
        );
    }
}
