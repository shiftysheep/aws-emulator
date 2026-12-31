// SPDX-License-Identifier: CC0-1.0

//! Removing one stored IMAGE from a repository: what a delete addressed to an image identifier
//! does, whichever plane it arrives on.
//!
//! # The rule this module implements
//!
//! An image identifier addresses an image by its digest, by a tag, or by both, and WHAT a
//! delete of it removes follows from which: "You can remove a tag from an image by specifying
//! the image's tag in your request. When you remove the last tag from an image, the image is
//! deleted from your repository. You can completely delete an image (and all of its tags) by
//! specifying the image's digest in your request." (`BatchDeleteImage`). So a delete naming a
//! digest takes the manifest and every tag that pointed at it, and a delete naming only a tag
//! detaches that tag and leaves the manifest addressable by its digest until the last tag has
//! gone.
//!
//! Both planes delete through here: the control plane's `BatchDeleteImage`, which reports one
//! answer per identifier, and the registry endpoint's `DELETE /v2/<name>/manifests/<reference>`,
//! which deletes the one image its reference addresses — so an image removed either way is
//! removed from the one repository record every reader reports from, and the two cannot differ
//! about what a delete of one identifier does.

use super::*;

impl Repo {
    /// Delete the image `id` names from this repository and answer the `(digest, tag)` pairs
    /// the delete removed, or why `id` names no image of this repository.
    ///
    /// The identifier is resolved by the one resolution every operation handed one uses
    /// ([`Self::lookup_image`]), so a digest outside the grammar, an absent image and an
    /// identifier whose two halves disagree are reported here exactly as they are reported
    /// everywhere else — and nothing is removed for any of them.
    ///
    /// What the answer carries comes from the STORED record rather than from the request: for a
    /// delete by digest the pairs the image was addressable by, so a caller learns every tag it
    /// has lost, and for a delete by tag the pair that tag addressed.
    ///
    /// The sizes the remaining images report are NOT recomputed here: a manifest list's size is
    /// a statement about the images stored beside it, so a caller that deletes several images
    /// refreshes them once when it is done ([`Self::refresh_image_sizes`]).
    pub fn delete_image(
        &mut self,
        id: &ImageIdentifier,
    ) -> Result<Vec<ImageIdentifier>, ImageLookupFailure> {
        let stored = self.lookup_image(id)?;
        let digest = stored.digest.clone();
        let tags = stored.tags.clone();
        let identifiers = stored.identifiers();

        // A tag-only identifier removes the TAG; an identifier carrying the digest removes the
        // image itself, whether or not it also names a tag.
        let Some(tag) = id.image_tag.clone().filter(|_| id.image_digest.is_none()) else {
            for tag in &tags {
                self.tag_index.remove(tag);
                self.forget_tag_origin(tag);
            }
            self.images.remove(&digest);
            return Ok(identifiers);
        };

        self.tag_index.remove(&tag);
        // A tag nothing publishes any more has no origin either.
        self.forget_tag_origin(&tag);
        if let Some(image) = self.images.get_mut(&digest) {
            image.tags.remove(&tag);
            // The last tag is gone, so the image goes with it.
            if image.tags.is_empty() {
                self.images.remove(&digest);
            }
        }
        Ok(vec![ImageIdentifier {
            image_digest: Some(digest),
            image_tag: Some(tag),
        }])
    }
}
