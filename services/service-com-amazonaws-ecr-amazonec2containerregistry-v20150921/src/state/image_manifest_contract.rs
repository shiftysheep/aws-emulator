// SPDX-License-Identifier: CC0-1.0

//! What this registry requires of the DOCUMENT a push hands it as an `imageManifest`, before
//! anything of it is stored.
//!
//! A push stores an IMAGE, and an image is made of layers: an image manifest declares them as
//! `layers` (the older V2 schema 1 as `fsLayers`), and a manifest list or OCI image index
//! declares the manifests it references instead, each of which carries layers of its own. So a
//! document that declares no layer and no child manifest describes no image at all — nothing
//! could be pulled from it — and the push is refused as the invalid parameter it is, with
//! nothing stored.
//!
//! The requirement cannot be read off the model: `imageManifest` is `@required` targeting
//! `ImageManifest @length(min: 1, max: 4194304)`
//! (`smithy_query(query="operation", operation="PutImage")`), and a length bound says how long
//! the document may be, never what it has to state — a one-character body satisfies it. ECR
//! states both halves of what it reads instead, each as a constraint on the parameter: a
//! document that is no JSON object states invalid syntax, and a readable one that declares no
//! layer states that an image has to have a layer.
//!
//! What a manifest that DOES declare layers references is read elsewhere
//! ([`super::manifest_content`], [`super::Repo::missing_layers`]): a manifest naming a blob the
//! repository does not hold is the layer refusal `PutImage` models for it. This module decides
//! only whether the document declares an image at all.

use super::Fault;

/// The parameter a refusal of the pushed document names, as the API reference labels it —
/// `ImageManifest`, the shape the member carries, not the lower-camel wire member — which is
/// how ECR states this class of refusal.
const IMAGE_MANIFEST_PARAMETER: &str = "ImageManifest";

/// What a document that is no JSON object failed: the registry could not read it as a manifest
/// document at all. Entirely fixed text — nothing of the document reaches it, not the position
/// it stopped reading at either.
const INVALID_JSON_CONSTRAINT: &str = "Invalid JSON syntax";

/// What a readable document declaring no layer and no child manifest failed: an image is made
/// of layers, and this one declares none. Entirely fixed text.
const WITHOUT_LAYER_CONSTRAINT: &str = "Image has to have at least 1 layer";

/// The members an image manifest declares its filesystem layers in: `layers` for a Docker image
/// manifest V2 schema 2 or an OCI image manifest, `fsLayers` for a V2 schema 1 manifest — the
/// same two [`super::manifest_layer_descriptors`] reads a stored manifest's layers out of.
const LAYER_MEMBERS: [&str; 2] = ["layers", "fsLayers"];

/// The member a manifest list or OCI image index declares its CHILD manifests in, which carry
/// the layers of the images it stands for — the same one [`super::manifest_content`] reads such
/// a document by.
const CHILD_MANIFEST_MEMBER: &str = "manifests";

/// Whether `document` declares at least one entry in any of `members`.
fn declares_an_entry(
    document: &::serde_json::Map<String, ::serde_json::Value>,
    members: &[&str],
) -> bool {
    members.iter().any(|member| {
        document
            .get(*member)
            .and_then(::serde_json::Value::as_array)
            .is_some_and(|entries| !entries.is_empty())
    })
}

/// What this registry refuses about the document a push hands it: a text that is no JSON
/// object, and one that declares neither a layer of its own nor a child manifest carrying
/// layers.
///
/// The clause is the one every refused parameter of this service is stated in
/// ([`super::invalid_parameter_at`]), so a document refused here cannot be worded differently
/// from a parameter the boundary refuses.
pub fn check_image_manifest(manifest: &str) -> Result<(), Fault> {
    let document = ::serde_json::from_str::<::serde_json::Value>(manifest)
        .ok()
        .and_then(|document| match document {
            ::serde_json::Value::Object(object) => Some(object),
            _ => None,
        });
    let Some(document) = document else {
        return Err(super::invalid_parameter_at(
            IMAGE_MANIFEST_PARAMETER,
            INVALID_JSON_CONSTRAINT,
        ));
    };
    if declares_an_entry(&document, &LAYER_MEMBERS)
        || declares_an_entry(&document, &[CHILD_MANIFEST_MEMBER])
    {
        return Ok(());
    }
    Err(super::invalid_parameter_at(
        IMAGE_MANIFEST_PARAMETER,
        WITHOUT_LAYER_CONSTRAINT,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clause a refused document is stated in, for the assertions below.
    fn clause(constraint: &str) -> String {
        super::super::parameter_constraint(IMAGE_MANIFEST_PARAMETER, constraint)
    }

    /// A document declaring a layer of its own, or a child manifest that carries layers, is a
    /// manifest this registry stores; one declaring neither describes no image, and a text
    /// that is no JSON object is not a manifest document at all.
    #[test]
    fn a_document_declaring_no_layer_is_refused() {
        // (case, the document, the constraint it failed — none where it states an image)
        let cases: [(&str, &str, Option<&str>); 14] = [
            (
                "an image manifest declaring one layer",
                r#"{"schemaVersion":2,"config":{"digest":"sha256:c"},"layers":[{"digest":"sha256:a"}]}"#,
                None,
            ),
            (
                "an image manifest declaring three layers",
                r#"{"layers":[{"digest":"sha256:a"},{"digest":"sha256:b"},{"digest":"sha256:c"}]}"#,
                None,
            ),
            (
                "a V2 schema 1 manifest, whose layers are fsLayers",
                r#"{"schemaVersion":1,"fsLayers":[{"blobSum":"sha256:a"}]}"#,
                None,
            ),
            (
                "a manifest list, whose children carry the layers",
                r#"{"schemaVersion":2,"manifests":[{"digest":"sha256:a"}]}"#,
                None,
            ),
            (
                "an image manifest whose layers list is empty",
                r#"{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","layers":[]}"#,
                Some(WITHOUT_LAYER_CONSTRAINT),
            ),
            (
                "a configuration descriptor and no layer",
                r#"{"schemaVersion":2,"config":{"digest":"sha256:c"},"layers":[]}"#,
                Some(WITHOUT_LAYER_CONSTRAINT),
            ),
            (
                "an empty fsLayers list",
                r#"{"schemaVersion":1,"fsLayers":[]}"#,
                Some(WITHOUT_LAYER_CONSTRAINT),
            ),
            (
                "a manifest list referencing no manifest",
                r#"{"schemaVersion":2,"manifests":[]}"#,
                Some(WITHOUT_LAYER_CONSTRAINT),
            ),
            (
                "a JSON object stating a version and nothing else",
                r#"{"schemaVersion":2}"#,
                Some(WITHOUT_LAYER_CONSTRAINT),
            ),
            ("an empty JSON object", "{}", Some(WITHOUT_LAYER_CONSTRAINT)),
            (
                "a layers member that is no array",
                r#"{"layers":"sha256:a"}"#,
                Some(WITHOUT_LAYER_CONSTRAINT),
            ),
            (
                "one character, the shortest the model admits",
                "{",
                Some(INVALID_JSON_CONSTRAINT),
            ),
            (
                "a JSON array rather than an object",
                r#"[{"layers":[{"digest":"sha256:a"}]}]"#,
                Some(INVALID_JSON_CONSTRAINT),
            ),
            (
                "a text that is no JSON at all",
                "not a manifest",
                Some(INVALID_JSON_CONSTRAINT),
            ),
        ];

        for (case, manifest, expected) in cases {
            let checked = check_image_manifest(manifest);
            match expected {
                None => assert!(
                    checked.is_ok(),
                    "case {case:?}: the document states an image, got {checked:?}"
                ),
                Some(constraint) => {
                    let message = checked
                        .as_ref()
                        .err()
                        .map(|fault| fault.message().to_string())
                        .unwrap_or_default();
                    assert_eq!(
                        message,
                        clause(constraint),
                        "case {case:?}: expected {:?}, got {message:?}",
                        clause(constraint)
                    );
                }
            }
        }
    }
}
