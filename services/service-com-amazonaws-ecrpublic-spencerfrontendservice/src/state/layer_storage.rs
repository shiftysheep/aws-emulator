// SPDX-License-Identifier: CC0-1.0

//! What a COMPLETED layer costs this process, and the ceilings on it.
//!
//! A completed layer is kept whole ([`super::StoredLayer`]): the registry API serves a blob
//! back by its digest, so the content has to be there, and nothing reclaims it — no read may
//! stop answering what was stored, and this model publishes no lifetime for a layer. An
//! in-flight upload is bounded in bytes on both scopes it can grow
//! ([`super::MAX_LAYER_UPLOAD_BYTES`] for one upload, [`super::MAX_IN_FLIGHT_LAYER_BYTES`]
//! across every open upload), and a completed layer needs the same: a COUNT of layers bounds
//! how many entries a repository records, not how much memory this process holds, so
//! finishing uploads in ordinary push cycles would otherwise grow the store without limit
//! until the host is out of memory.
//!
//! So the retained content is bounded in bytes too, on the same two scopes — what ONE
//! repository retains ([`MAX_LAYER_BYTES_PER_REPOSITORY`]) and what every repository of this
//! registry retains at once ([`MAX_STORED_LAYER_BYTES`]) — and a completion that would carry
//! the registry past either is refused instead, leaving what is already stored exactly as it
//! was. Reaching such a ceiling is this registry's own capacity rather than a fault in the
//! caller's request, which is why the control plane answers it with the `ServerException`
//! `CompleteLayerUpload` models and the registry API answers it as a registry that will not
//! take the blob.
//!
//! Both are the emulator's OWN bounds, like the in-flight ones: AWS publishes adjustable
//! quotas rather than a fixed maximum, so no single number is the contract, and these are
//! set well above any image a test or an ordinary `docker push` stores while staying inside
//! what a developer's machine can hold.

/// The most layer CONTENT one repository retains, in bytes — four times what one upload may
/// accrue ([`super::MAX_LAYER_UPLOAD_BYTES`]), so every layer an upload can produce fits and
/// an ordinary multi-layer image stores whole.
pub const MAX_LAYER_BYTES_PER_REPOSITORY: usize = 256 * 1024 * 1024;

/// The same across every repository of this registry at once: [`super::MAX_REPOSITORIES`]
/// repositories each holding [`MAX_LAYER_BYTES_PER_REPOSITORY`] would be far more than this
/// process keeps in memory, so the total is capped too.
pub const MAX_STORED_LAYER_BYTES: usize = 512 * 1024 * 1024;

/// Which retained-byte ceiling a completed layer would carry this registry past.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerStorageCeiling {
    /// What ONE repository retains ([`MAX_LAYER_BYTES_PER_REPOSITORY`]).
    Repository,
    /// What every repository of this registry retains at once
    /// ([`MAX_STORED_LAYER_BYTES`]).
    Registry,
}

impl LayerStorageCeiling {
    /// The ceiling itself, in bytes — what a refusal states as the maximum.
    #[must_use]
    pub fn bytes(self) -> usize {
        match self {
            Self::Repository => MAX_LAYER_BYTES_PER_REPOSITORY,
            Self::Registry => MAX_STORED_LAYER_BYTES,
        }
    }
}

/// The ceiling a layer of `adding` bytes would carry past, given what the repository it
/// enters already retains (`repository_held`) and what this registry retains across every
/// repository (`registry_held`) — or `None` when the layer fits both.
///
/// The repository's own ceiling is reported in preference to the registry's: it is the
/// narrower of the two, so a caller told which one it reached is told the one it can act on.
/// The sums saturate, so a count no allocation could reach still compares as over the
/// ceiling rather than wrapping under it.
#[must_use]
pub fn layer_storage_ceiling_reached(
    repository_held: usize,
    registry_held: usize,
    adding: usize,
) -> Option<LayerStorageCeiling> {
    if repository_held.saturating_add(adding) > MAX_LAYER_BYTES_PER_REPOSITORY {
        return Some(LayerStorageCeiling::Repository);
    }
    if registry_held.saturating_add(adding) > MAX_STORED_LAYER_BYTES {
        return Some(LayerStorageCeiling::Registry);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ceilings hold what the scope below them can produce: a layer as large as one
    /// upload may accrue ([`super::super::MAX_LAYER_UPLOAD_BYTES`]) is admitted by an empty
    /// repository, and one as large as a whole repository is admitted by an empty registry.
    /// Driven through the decision itself, so the properties are read off the rule rather
    /// than off the constants.
    #[test]
    fn each_ceiling_admits_what_the_scope_below_it_can_produce() {
        let one_whole_upload = layer_storage_ceiling_reached(
            0,
            0,
            super::super::MAX_LAYER_UPLOAD_BYTES,
        );
        assert_eq!(
            one_whole_upload, None,
            "case \"a layer as large as one upload may accrue\": expected it to be admitted, \
             got {one_whole_upload:?}"
        );
        let one_whole_repository =
            layer_storage_ceiling_reached(0, 0, MAX_LAYER_BYTES_PER_REPOSITORY);
        assert_eq!(
            one_whole_repository, None,
            "case \"a layer as large as a whole repository\": expected it to be admitted, got \
             {one_whole_repository:?}"
        );
    }

    /// Which ceiling a layer reaches, over the class the rule generalises across: nothing
    /// held, something held, exactly at each ceiling, one byte past it, and a count no
    /// allocation could reach.
    #[test]
    fn a_layer_is_admitted_until_it_would_carry_a_scope_past_its_ceiling() {
        let repository_ceiling = MAX_LAYER_BYTES_PER_REPOSITORY;
        let registry_ceiling = MAX_STORED_LAYER_BYTES;
        // (case, what the repository holds, what the registry holds, the layer's bytes, the
        // ceiling it reaches)
        let rows: Vec<(&str, usize, usize, usize, Option<LayerStorageCeiling>)> = vec![
            ("an empty registry and an empty layer", 0, 0, 0, None),
            ("an empty registry and one byte", 0, 0, 1, None),
            (
                "a layer that fills the repository exactly",
                0,
                0,
                repository_ceiling,
                None,
            ),
            (
                "one byte past the repository's ceiling",
                0,
                0,
                repository_ceiling + 1,
                Some(LayerStorageCeiling::Repository),
            ),
            (
                "a repository already at its ceiling",
                repository_ceiling,
                repository_ceiling,
                1,
                Some(LayerStorageCeiling::Repository),
            ),
            (
                "a repository one byte under its ceiling",
                repository_ceiling - 1,
                repository_ceiling - 1,
                1,
                None,
            ),
            (
                "a registry already at its ceiling, in another repository",
                0,
                registry_ceiling,
                1,
                Some(LayerStorageCeiling::Registry),
            ),
            (
                "a registry one byte under its ceiling, in another repository",
                0,
                registry_ceiling - 1,
                1,
                None,
            ),
            (
                "a layer no allocation could reach",
                0,
                0,
                usize::MAX,
                Some(LayerStorageCeiling::Repository),
            ),
            (
                "a registry whose held count saturates the sum",
                0,
                usize::MAX,
                1,
                Some(LayerStorageCeiling::Registry),
            ),
        ];

        for (case, repository_held, registry_held, adding, expected) in rows {
            let reached = layer_storage_ceiling_reached(repository_held, registry_held, adding);
            assert_eq!(
                reached, expected,
                "case {case:?}: expected {expected:?}, got {reached:?}"
            );
        }
    }

    /// What each ceiling reports as its maximum is the constant it is the ceiling of.
    #[test]
    fn a_ceiling_reports_the_bound_it_is() {
        assert_eq!(
            LayerStorageCeiling::Repository.bytes(),
            MAX_LAYER_BYTES_PER_REPOSITORY,
            "the repository ceiling reports its own bound"
        );
        assert_eq!(
            LayerStorageCeiling::Registry.bytes(),
            MAX_STORED_LAYER_BYTES,
            "the registry ceiling reports its own bound"
        );
    }
}
