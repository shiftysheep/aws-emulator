// SPDX-License-Identifier: CC0-1.0

//! Removing a REPOSITORY from this registry: the record and everything scoped to it.
//!
//! # The rule this module implements
//!
//! A repository is the scope its contents live in, so deleting it destroys them — its images and
//! its layer blobs leave with the record, and so does every layer upload session that was opened
//! against it, because an upload belongs to the repository it was initiated in
//! (`UploadLayerPart`'s `UploadNotFoundException`: "the upload could not be found, or the
//! specified upload ID is not valid for this repository"). A session that outlived its
//! repository would be resumable in a later repository of the same name — a push interrupted by
//! a delete would appear to keep making progress and could commit a layer assembled from the
//! bytes of the dead repository's session — so the sessions go when the repository does, and an
//! upload id from before the delete addresses no upload afterwards.
//!
//! One removal for the whole registry, so no caller can take the record out of the store while
//! leaving something that was scoped to it behind.

use super::*;

impl ComAmazonawsEcrAmazonec2containerregistryV20150921State {
    /// Remove the repository `name` of the registry in `region` and answer the record that
    /// left the store, or `None` when that registry holds no repository of that name.
    ///
    /// Every layer upload session opened against that repository is dropped with it: the
    /// sessions are registry-wide (an upload id is what addresses one), and each names the
    /// repository it belongs to, so the ones that belonged to this repository go and every
    /// other registry's and repository's are left exactly as they stood.
    pub fn remove_repository(&mut self, region: &str, name: &str) -> Option<Repo> {
        let removed = self.repositories.remove(&repository_key(region, name))?;
        self.uploads
            .retain(|_, upload| upload.region != region || upload.repository_name != name);
        Some(removed)
    }
}
