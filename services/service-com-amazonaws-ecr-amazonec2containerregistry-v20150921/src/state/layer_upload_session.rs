// SPDX-License-Identifier: CC0-1.0

//! The two steps a layer PUSH takes against this registry, whichever plane it arrives on:
//! OPENING an upload session, and REGISTERING the layer that session assembled on the
//! repository it was opened against.
//!
//! A layer reaches this registry two ways — the control-plane sequence
//! (`InitiateLayerUpload`, `UploadLayerPart`, `CompleteLayerUpload`) and the Docker/OCI
//! registry endpoint's own blob upload (`crate::service` serves it) — and both are the SAME
//! push: one store of in-flight uploads
//! ([`ComAmazonawsEcrAmazonec2containerregistryV20150921State::uploads`]) and one record of
//! the blobs a repository holds ([`Repo::layer_blobs`]), so a layer pushed either way is the
//! layer `BatchCheckLayerAvailability`, `GetDownloadUrlForLayer` and a registry blob read
//! all answer for. What differs between the planes is only how a request and a refusal are
//! WORDED, which belongs to the operation and to the registry's own envelope; what the push
//! DOES is here, once.

use super::*;

/// The bytes a minted upload id carries: 16, whose hex rendering is the 32 digits the
/// `UploadId` layout spells out.
const UPLOAD_ID_BYTES: usize = 16;

/// A fresh upload id: 32 hex digits in the `8-4-4-4-12` layout the model's `UploadId`
/// pattern requires
/// (`^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`), which
/// is also the lower-case UUID a registry client reads as the `Docker-Upload-UUID` of the
/// session it opened.
///
/// The digits are the service's one mint, [`mint_hex`] — nothing in them is derived from the
/// request — laid out in the five groups that pattern requires. A hex id of 16 bytes is 32
/// digits, which is exactly what the layout consumes, so the slices below cannot be short.
fn new_upload_id() -> String {
    let hex = mint_hex(UPLOAD_ID_BYTES);
    let group = |from: usize, to: usize| hex.get(from..to).unwrap_or_default();

    format!(
        "{}-{}-{}-{}-{}",
        group(0, 8),
        group(8, 12),
        group(12, 16),
        group(16, 20),
        group(20, 32)
    )
}

/// What registering an assembled layer on a repository did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlobRegistration {
    /// The blob joined the repository, addressed by the digest the registry computed over
    /// the bytes it assembled.
    Registered,
    /// The repository already holds a blob under that digest, so there was nothing to
    /// register: a layer is content-addressed, so the bytes it already holds are these
    /// bytes.
    AlreadyHeld,
    /// The repository already holds [`MAX_LAYERS_PER_REPOSITORY`] blobs, so this registry
    /// has no room to record another. Nothing was written.
    RepositoryFull,
}

/// What a layer part whose declared range does not describe the blob it carried is refused
/// with: the size the range CLAIMS the part is, and the size of the blob the request
/// actually carried.
///
/// Both numbers come from the request — the claim is `partLastByte - partFirstByte + 1`,
/// how many bytes that closed range spans, and the blob size is the payload's own length —
/// so nothing of the upload reaches the sentence and a client reads back exactly the two
/// figures that disagree. A range that ends before it begins spans no bytes at all, which
/// is the claim of zero bytes this states for it.
///
/// Worded here, beside the push this registry performs, rather than inside the handler, so
/// the sentence sits with the rule it reports on.
pub fn layer_part_size_mismatch_message(
    part_first_byte: i64,
    part_last_byte: i64,
    blob_len: usize,
) -> String {
    let claimed = part_last_byte
        .checked_sub(part_first_byte)
        .and_then(|span| span.checked_add(1))
        .unwrap_or(0)
        .max(0);
    let carried = i64::try_from(blob_len).unwrap_or(i64::MAX);
    format!("Provided layer part size {claimed} does not match the blob size {carried}")
}

/// What a layer part that does not carry on from where the upload stands is refused with:
/// the byte the part DID begin at and the byte it had to begin at, which is where the
/// upload's received bytes end — the offset a resuming client continues from.
///
/// Both numbers come from the request and the upload's own record, so a client reads back
/// exactly the two offsets that disagree. Worded here, beside the push this registry
/// performs, so the one sentence answers a part refused on either plane: the API's
/// `UploadLayerPart` and the registry endpoint's `PATCH` of an upload session.
pub fn layer_part_not_consecutive_message(part_first_byte: i64, expected_first_byte: i64) -> String {
    format!("First byte of the layer part is {part_first_byte} instead of {expected_first_byte}")
}

/// What a push whose CLAIMED digest is not the digest the registry computed over the bytes
/// it assembled is refused with.
///
/// ECR states the verdict and nothing else: not one of the digests the request offered is the
/// digest it calculated. It echoes neither the offered digests, nor the digest it calculated,
/// nor the byte count — a client learns only that its claim did not hold. Worded here, beside
/// the push this registry performs, so the one sentence answers a claim refused on either
/// plane: the API's `CompleteLayerUpload` and the registry endpoint's `PUT` that closes an
/// upload session.
pub const LAYER_DIGEST_MISMATCH_MESSAGE: &str =
    "None of the provided layer digests match the calculated layer digest";

/// What the close of an upload whose non-final parts are smaller than
/// [`MIN_NON_FINAL_LAYER_PART_BYTES`] is refused with.
///
/// Fixed text with no variable parts: ECR states the rule and names neither the part, nor
/// its size, nor the upload. Worded here, beside the push this registry performs, so the one
/// sentence answers a close refused on either plane: the API's `CompleteLayerUpload` — whose
/// `LayerPartTooSmallException` is the error for exactly this — and the registry endpoint's
/// `PUT` that closes an upload session.
pub const LAYER_PART_TOO_SMALL_MESSAGE: &str =
    "All layer parts except the last part should be at least 5MB";

/// The list of layer digests as ECR PUBLISHES it, which is what a refusal of that list's
/// own CONTENT names — `CompleteLayerUpload`'s `layerDigests` targets `LayerDigestList`
/// (`smithy_query(query="shape", shape="LayerDigestList")`), and a refusal of the list is
/// stated against the list itself rather than against the member a request spells it in,
/// the way every other list-valued refusal of this service is
/// ([`REPOSITORY_NAME_LIST_PARAMETER`]).
pub const LAYER_DIGEST_LIST_PARAMETER: &str = "LayerDigestList";

/// What a `layerDigests` list naming more than one digest failed: the digests it carries
/// are not ONE digest. Fixed text — the digests are the caller's own values, so none of
/// them is stated back.
pub const NON_UNIQUE_DIGESTS_CONSTRAINT: &str = "Contains non-unique digests";

/// Refuse a completion whose asserted digests are not all the same digest.
///
/// A completion asserts THE digest of the layer it closes — "You can optionally provide a
/// sha256 digest of the image layer for data validation purposes" (`CompleteLayerUpload`),
/// one layer per completion and therefore one digest — so the list is that one assertion,
/// however many times it is written: a list that names two or more DIFFERENT digests
/// identifies no single layer digest and is refused, while a list repeating one digest
/// asserts the same thing each time and is accepted.
///
/// The refusal is this service's parameter refusal ([`invalid_parameter_at`]), naming the
/// list ECR publishes and the constraint for the class, and it is decided before the upload
/// is resolved — nothing is committed and nothing is closed, so the client can send the
/// corrected assertion against the same upload id.
///
/// Digests are compared byte for byte as the request spells them: a digest is a content
/// address, so the same hex under another algorithm label or in another case is another
/// digest, and a list carrying both of them names two.
pub fn check_asserted_layer_digests(digests: &[String]) -> Result<(), Fault> {
    let distinct: BTreeSet<&str> = digests.iter().map(String::as_str).collect();
    if distinct.len() > 1 {
        return Err(invalid_parameter_at(
            LAYER_DIGEST_LIST_PARAMETER,
            NON_UNIQUE_DIGESTS_CONSTRAINT,
        ));
    }
    Ok(())
}

/// The pair of parameters a layer part's byte range is declared in, as a refusal of that
/// RANGE names them: the range is one value made of two members
/// (`UploadLayerPartRequest$partFirstByte` and `$partLastByte`), so the clause names both
/// rather than picking one of them.
pub const PART_BYTE_RANGE_PARAMETER: &str = "FirstByte and LastByte";

/// What a layer part range that does not run forwards failed. Fixed text, with neither byte
/// position in it.
pub const PART_BYTE_RANGE_CONSTRAINT: &str = "FirstByte smaller than LastByte";

/// Refuse a layer part whose declared first byte is not BEFORE its declared last byte.
///
/// `UploadLayerPart` declares a part's position as `partFirstByte` and `partLastByte`, and
/// ECR requires the first to be smaller than the last ([`PART_BYTE_RANGE_CONSTRAINT`]): a
/// first position past the last describes no part at all, and a first position EQUAL to the
/// last does not satisfy the requirement either. What the two positions say about the SIZE
/// of the part is a separate question, answered against the blob the request carried
/// ([`LayerPartRejection::PartSizeMismatch`]).
///
/// The refusal is this service's parameter refusal ([`invalid_parameter_at`]) and is
/// decided before the upload is resolved, so no byte is recorded and the upload's offset
/// stays where the last accepted part left it.
pub fn check_part_byte_range(part_first_byte: i64, part_last_byte: i64) -> Result<(), Fault> {
    if part_first_byte >= part_last_byte {
        return Err(invalid_parameter_at(
            PART_BYTE_RANGE_PARAMETER,
            PART_BYTE_RANGE_CONSTRAINT,
        ));
    }
    Ok(())
}

impl ComAmazonawsEcrAmazonec2containerregistryV20150921State {
    /// Open an in-flight layer upload against `repository_name` in `region` at `now`, and
    /// answer the id a later call addresses it by.
    ///
    /// `None` when this registry already holds [`MAX_LAYER_UPLOADS`] in-flight uploads and
    /// none is reclaimable, which is the one case the caller refuses rather than opening a
    /// session. An upload a client opened and abandoned otherwise holds its slot — and its
    /// received bytes — for the life of the process, so the uploads nobody is owed any more
    /// are reclaimed before the registry decides it is full
    /// ([`Self::reclaim_abandoned_uploads`]); nothing is reclaimed while there is room, and
    /// no upload younger than [`ABANDONED_UPLOAD_AGE`] is ever dropped.
    ///
    /// The repository is NOT resolved here: whether one exists is the caller's question,
    /// because each plane words that refusal its own way.
    pub fn open_layer_upload(
        &mut self,
        region: &str,
        repository_name: &str,
        now: SystemTime,
    ) -> Option<String> {
        if self.uploads.len() >= MAX_LAYER_UPLOADS {
            self.reclaim_abandoned_uploads(now);
        }
        if self.uploads.len() >= MAX_LAYER_UPLOADS {
            return None;
        }
        let upload_id = new_upload_id();
        self.uploads.insert(
            upload_id.clone(),
            LayerUpload {
                region: region.to_string(),
                repository_name: repository_name.to_string(),
                part_size: REPORTED_LAYER_PART_SIZE,
                started_at: now,
                // A freshly opened upload has received nothing: the parts a client sends
                // are what stream the layer's bytes into it.
                received_bytes: Vec::new(),
                last_part_bytes: None,
                undersized_non_final_part: false,
            },
        );
        Some(upload_id)
    }

    /// Register `content` on `repository_name` in `region` as the blob `digest` addresses.
    ///
    /// `digest` is the digest the registry COMPUTED over those bytes
    /// ([`content_digest`]) — a layer is content-addressed, so what a caller claimed about
    /// them is checked before this is called, never here.
    ///
    /// The bytes themselves are what the repository then holds the layer as, so a later
    /// download serves exactly them; what they are a filesystem OF is read here, once,
    /// while they are in hand, so a later basic image scan does not walk the archive again.
    /// The media type stays unset — a blob's media type is what a manifest referencing it
    /// declares, which a push of the blob carries nothing of.
    ///
    /// `Err` only for a repository this registry does not hold.
    pub fn register_layer_blob(
        &mut self,
        region: &str,
        repository_name: &str,
        digest: &str,
        content: Vec<u8>,
    ) -> Result<BlobRegistration, Fault> {
        let repo = self.repository_mut(region, repository_name)?;
        if repo.layer_blobs.contains_key(digest) {
            return Ok(BlobRegistration::AlreadyHeld);
        }
        // Past this registry's own ceiling on how many blobs one repository holds a record
        // of, nothing is registered. See [`MAX_LAYERS_PER_REPOSITORY`].
        if repo.layer_blobs.len() >= MAX_LAYERS_PER_REPOSITORY {
            return Ok(BlobRegistration::RepositoryFull);
        }
        let size = i64::try_from(content.len()).unwrap_or(i64::MAX);
        let filesystem = scan_layer_filesystem(&content);
        repo.layer_blobs.insert(
            digest.to_string(),
            LayerBlob {
                digest: digest.to_string(),
                size: Some(size),
                media_type: None,
                filesystem,
                content,
            },
        );
        Ok(BlobRegistration::Registered)
    }
}
