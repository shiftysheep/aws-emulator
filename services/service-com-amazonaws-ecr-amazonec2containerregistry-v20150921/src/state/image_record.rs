// SPDX-License-Identifier: CC0-1.0

//! What one stored image of a repository answers about itself: the record a push writes and
//! everything every read of that image is composed from — its identifiers, the size of the
//! content it addresses, and the storage class it is held in.
//!
//! Moved out of `state.rs` unchanged, so one file holds one concern.

use super::*;

impl ImageRecord {
    /// A freshly pushed image: in standard storage, never archived, and sized by
    /// [`Repo::refresh_image_sizes`] once it is in the repository.
    pub fn pushed(
        digest: String,
        manifest: String,
        manifest_media_type: Option<String>,
        pushed_at: SystemTime,
    ) -> Self {
        Self {
            digest,
            tags: BTreeSet::new(),
            artifact_media_type: manifest_artifact_media_type(&manifest),
            references: manifest_content(&manifest),
            manifest,
            manifest_media_type,
            size_in_bytes: None,
            pushed_at,
            status: ACTIVE_IMAGE_STATUS.to_string(),
            last_archived_at: None,
            last_activated_at: None,
            activate_due_at: None,
            // A pull is what records a pull time; a freshly pushed image has had none.
            last_recorded_pull_time: None,
            // ... and so has no refresh of that member owed to it either (see
            // `state/registry_v2.rs`).
            recorded_pull: None,
            // The copies a push starts are decided by the registry's replication
            // configuration, which this record knows nothing about: `PutImage` reads the
            // rules and sets them (see
            // [`ComAmazonawsEcrAmazonec2containerregistryV20150921State::planned_replications`]).
            replications: Vec::new(),
            // The signing jobs a push starts are decided by the registry's signing
            // configuration and by AWS Signer's own profiles, neither of which this record
            // knows anything about: `PutImage` reads them and sets the jobs (see
            // [`signing::planned_signings`]).
            signings: Vec::new(),
            // A scan is started by `StartImageScan`, or by the push itself where the
            // repository is configured to scan images on push (see
            // [`ComAmazonawsEcrAmazonec2containerregistryV20150921State::start_scan_on_push`],
            // which the push calls once this record is in the repository): the record
            // itself carries none, which is what `DescribeImageScanFindings` reports
            // `ScanNotFoundException` for.
            scan: None,
        }
    }

    /// The `ImageDetail` `DescribeImages` reports for this image.
    ///
    /// `imageScanStatus` and `imageScanFindingsSummary` are deliberately NOT reported:
    /// "The new version of Amazon ECR Basic Scanning doesn't use the
    /// ImageDetail$imageScanFindingsSummary and ImageDetail$imageScanStatus attributes
    /// from the API response to return scan results. Use the DescribeImageScanFindings
    /// API instead." (`DescribeImages`), and this registry is on that new version —
    /// `BASIC_SCAN_TYPE_VERSION`'s only settable value and its default are `AWS_NATIVE`
    /// (see [`ACCOUNT_SETTINGS`]). A scan is therefore read through
    /// `DescribeImageScanFindings`, which reports the record [`ImageScan`] holds.
    pub fn to_detail(&self, registry_id: &str, repository_name: &str) -> ImageDetail {
        ImageDetail {
            registry_id: Some(registry_id.to_string()),
            repository_name: Some(repository_name.to_string()),
            image_digest: Some(self.digest.clone()),
            // ECR omits `imageTags` for an untagged image rather than reporting [].
            image_tags: if self.tags.is_empty() {
                None
            } else {
                Some(self.tags.iter().cloned().collect())
            },
            image_size_in_bytes: self.size_in_bytes,
            image_pushed_at: Some(reported_instant(self.pushed_at)),
            image_manifest_media_type: self.manifest_media_type.clone(),
            artifact_media_type: self.artifact_media_type.clone(),
            image_status: Some(self.status.clone()),
            last_archived_at: self.last_archived_at.map(reported_instant),
            last_activated_at: self.last_activated_at.map(reported_instant),
            last_recorded_pull_time: self.last_recorded_pull_time.map(reported_instant),
            ..ImageDetail::default()
        }
    }

    /// This image's place in the order a paginated read of a repository's images reports
    /// them in: ascending push instant, and the digest where two images were pushed in
    /// the same instant, so the order is total and the same on every call.
    ///
    /// Rendered as a key [`paginate`] can compare ([`chronological_key`]).
    pub fn push_order_key(&self) -> String {
        chronological_key(self.pushed_at, &self.digest)
    }

    /// The byte length of the stored manifest document — `imageManifestSize`, the size of
    /// the manifest a read returns, as distinct from [`Self::size_in_bytes`], the size of
    /// the image content that manifest references. An answer that serves the manifest in
    /// another schema reports ITS length through the same function
    /// ([`manifest_document_size`]).
    pub fn manifest_size(&self) -> i64 {
        manifest_document_size(&self.manifest)
    }

    /// Whether this image's storage class is Amazon ECR archive — including while a
    /// restore of it is in flight, which is a transition out of archive that has not
    /// completed.
    pub fn is_archived(&self) -> bool {
        self.status != ACTIVE_IMAGE_STATUS
    }

    /// Whether a restore of this image is in flight.
    pub fn is_activating(&self) -> bool {
        self.status == ACTIVATING_IMAGE_STATUS
    }

    /// Transition this image to Amazon ECR archive at `now`, recording the instant of the
    /// transition as its `lastArchivedAt`. A restore in flight is abandoned: the image is
    /// in archive again, so there is no activation left to fall due.
    pub fn archive(&mut self, now: SystemTime) {
        self.status = ARCHIVED_IMAGE_STATUS.to_string();
        self.last_archived_at = Some(now);
        self.activate_due_at = None;
    }

    /// Start restoring this image from Amazon ECR archive to Amazon ECR standard at
    /// `now`.
    ///
    /// The image enters `ACTIVATING` and the completion the clock owes falls due
    /// [`IMAGE_RESTORE_DELAY`] later ([`Self::settle_storage_class`] materialises it).
    /// `lastActivatedAt` is the instant the image was restored, which is what a caller
    /// reading it while it activates sees.
    pub fn activate(&mut self, now: SystemTime) {
        self.status = ACTIVATING_IMAGE_STATUS.to_string();
        self.last_activated_at = Some(now);
        self.activate_due_at = Some(now + IMAGE_RESTORE_DELAY);
    }

    /// Materialise the `ACTIVATING` -> `ACTIVE` transition the clock has already made due
    /// at `now`.
    ///
    /// The transition is owed by the clock, not by a call: it falls due whether or not
    /// anybody asks, so every operation that looks at an image writes down what was
    /// already due before reporting it.
    pub fn settle_storage_class(&mut self, now: SystemTime) {
        let Some(due) = self.activate_due_at else {
            return;
        };
        if due <= now {
            self.status = ACTIVE_IMAGE_STATUS.to_string();
            self.activate_due_at = None;
        }
    }

    /// The identifier that addresses this image for a request that named `tag`.
    ///
    /// The digest is this image's own — the stored one, never the one a request guessed
    /// — and the tag is reported only when it really points at this image.
    pub fn identifier(&self, tag: Option<&str>) -> ImageIdentifier {
        ImageIdentifier {
            image_digest: Some(self.digest.clone()),
            image_tag: tag
                .filter(|tag| self.tags.contains(*tag))
                .map(ToString::to_string),
        }
    }

    /// The manifest as a JSON document, for the members a registry reads out of it
    /// (an OCI artifact's `subject`, `artifactType` and `annotations`).
    ///
    /// `None` when the stored manifest is not JSON at all, which is what a caller who
    /// pushed something else gets: no member can be read out of it.
    pub fn manifest_document(&self) -> Option<serde_json::Value> {
        serde_json::from_str(&self.manifest).ok()
    }

    /// The `(digest, tag)` pairs this image is addressable by: one per tag, or a single
    /// tagless identifier when nothing points at it.
    pub fn identifiers(&self) -> Vec<ImageIdentifier> {
        if self.tags.is_empty() {
            return vec![ImageIdentifier {
                image_digest: Some(self.digest.clone()),
                image_tag: None,
            }];
        }
        self.tags
            .iter()
            .map(|tag| ImageIdentifier {
                image_digest: Some(self.digest.clone()),
                image_tag: Some(tag.clone()),
            })
            .collect()
    }
}
