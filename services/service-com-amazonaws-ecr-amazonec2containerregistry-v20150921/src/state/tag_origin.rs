// SPDX-License-Identifier: CC0-1.0

//! WHO wrote each tag a repository publishes, and what that decides about a push aiming
//! another manifest at it.
//!
//! # The rule this module implements
//!
//! A repository's `imageTagMutability` governs the tags the ACCOUNT pushed. The tag Amazon ECR
//! wrote itself while populating a pull through cache is not yet one of them: that setting is
//! documented to stop ECR refreshing the cached tag — "turning on image tag immutability for
//! repositories using a pull through cache rule will prevent Amazon ECR from updating images
//! using the same tag" — so while the setting leaves such a tag MUTABLE that refresh is still
//! running and the tag keeps resolving to the manifest the cache published, and where the
//! setting holds the tag immutable the refresh is off and the tag is the account's to write.
//!
//! A push naming a cache-published tag is TAKEN either way: the manifest is stored and reported
//! under its own content digest, exactly as any other push of it ([`Repo::publish_pushed_tag`]).
//! What differs is what the TAG then resolves to — the refreshed tag stays on the cached
//! manifest ([`Repo::cache_refresh_holds_tag`]), and a tag the refresh no longer holds moves
//! onto the pushed manifest and is the account's from then on, governed by the repository's
//! posture exactly as any tag it pushed itself, so a later push naming it is refused wherever
//! that posture holds it immutable.
//!
//! Each tag's origin is kept beside the tag index it describes
//! ([`Repo::registry_written_tags`]), and written by the SAME call that writes the tag — the
//! import that publishes a cached image ([`Repo::publish_registry_tag`]) and the push that
//! publishes the account's ([`Repo::publish_pushed_tag`]) — so no reader has to guess where a
//! tag came from, and no read has to decide it: the tag index itself already answers what any
//! reader of the repository resolves the tag to.

use super::*;

impl Repo {
    /// Attach `tag` to `digest` as a tag THIS REGISTRY wrote: the tag a pull through cache
    /// publishes the image it just imported under, which no push of the account's has named.
    pub fn publish_registry_tag(&mut self, tag: &str, digest: &str) {
        self.move_tag(tag, digest);
        self.registry_written_tags.insert(tag.to_string());
    }

    /// Attach `tag` to `digest` as a tag the ACCOUNT pushed, whichever plane the push arrived
    /// on.
    ///
    /// The push itself is taken whatever this decides — its manifest is stored and reported
    /// under its own content digest — and what it does to the TAG depends on who holds the tag.
    /// A tag the pull through cache's own refresh still holds
    /// ([`Repo::cache_refresh_holds_tag`]) keeps resolving to the manifest that cache
    /// published, so the push leaves the tag where it is and the tag stays the registry's; any
    /// other tag moves onto the pushed manifest and is the account's from here on, so the
    /// repository's tag mutability governs every later push naming it.
    pub fn publish_pushed_tag(&mut self, tag: &str, digest: &str) {
        if self.cache_refresh_holds_tag(tag) {
            return;
        }
        self.move_tag(tag, digest);
        self.registry_written_tags.remove(tag);
    }

    /// Forget what is known about `tag`'s origin, for a tag that is no longer published —
    /// removing the image a tag points at removes the tag, and a tag nothing holds has no
    /// origin.
    pub fn forget_tag_origin(&mut self, tag: &str) {
        self.registry_written_tags.remove(tag);
    }

    /// Whether `tag` is one this registry wrote itself and no push of the account's has named
    /// yet.
    pub fn tag_is_registry_written(&self, tag: &str) -> bool {
        self.registry_written_tags.contains(tag)
    }

    /// Whether the pull through cache that published `tag` still REFRESHES it, so the tag keeps
    /// resolving to the manifest that cache published whatever a push aims at it.
    ///
    /// Two things make it so: the tag is one this registry wrote while populating the cache
    /// ([`Repo::tag_is_registry_written`]) rather than one the account owns, and the
    /// repository's setting leaves that tag mutable ([`Repo::tag_is_mutable`]) — turning image
    /// tag immutability on for a repository a pull through cache rule populates is what
    /// prevents Amazon ECR from updating the image published under the same tag, so the refresh
    /// runs exactly while the tag is not held immutable.
    pub fn cache_refresh_holds_tag(&self, tag: &str) -> bool {
        self.tag_is_registry_written(tag) && self.tag_is_mutable(tag)
    }

    /// Whether a push may aim another manifest at `tag`.
    ///
    /// The repository's tag mutability decides it ([`Repo::tag_is_mutable`]) for every tag the
    /// account itself pushed; a tag this registry wrote on the account's behalf is not yet the
    /// account's, so the first push naming it is taken whatever that posture says.
    pub fn tag_accepts_another_manifest(&self, tag: &str) -> bool {
        self.tag_is_mutable(tag) || self.tag_is_registry_written(tag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region the repository below belongs to.
    const REGION: &str = "us-east-1";

    /// The digest the cache publishes its imported image under, in this module's own tests.
    const CACHED: &str = "sha256:aa";

    /// The digest the account's own push carries.
    const PUSHED: &str = "sha256:bb";

    /// A repository carrying the tag mutability `setting` and the exclusion filters `filters`.
    fn repository(setting: &str, filters: &[&str]) -> Repo {
        let mut repo = Repo::created(REGION, "team/app", SystemTime::UNIX_EPOCH);
        repo.image_tag_mutability = setting.to_string();
        repo.image_tag_mutability_exclusion_filters = filters
            .iter()
            .map(|filter| ImageTagMutabilityExclusionFilter {
                // The one filter type the member takes (smithy_query shape=
                // ImageTagMutabilityExclusionFilter, member=filterType).
                filter_type: "WILDCARD".to_string(),
                filter: (*filter).to_string(),
            })
            .collect();
        repo
    }

    #[test]
    fn a_cache_published_tag_is_refreshed_while_the_posture_leaves_it_mutable() {
        // (case, the posture, its exclusion filters, the tag, whether the posture holds a tag
        // of the account's immutable)
        let cases: [(&str, &str, &[&str], &str, bool); 6] = [
            ("mutable", "MUTABLE", &[], "1.2", false),
            ("immutable", "IMMUTABLE", &[], "1.2", true),
            (
                "immutable with a filter covering the tag",
                "IMMUTABLE_WITH_EXCLUSION",
                &["snap-*"],
                "snap-7",
                false,
            ),
            (
                "immutable with a filter covering another tag",
                "IMMUTABLE_WITH_EXCLUSION",
                &["snap-*"],
                "release",
                true,
            ),
            (
                "mutable with a filter covering the tag",
                "MUTABLE_WITH_EXCLUSION",
                &["release"],
                "release",
                true,
            ),
            (
                "mutable with a filter covering another tag",
                "MUTABLE_WITH_EXCLUSION",
                &["release"],
                "nightly",
                false,
            ),
        ];

        for (case, setting, filters, tag, immutable) in cases {
            let mut repo = repository(setting, filters);
            // A tag nothing publishes yet is governed by the posture alone.
            assert_eq!(
                repo.tag_accepts_another_manifest(tag),
                !immutable,
                "case {case:?}: expected a tag of no origin to follow the posture (immutable = \
                 {immutable}), got {}",
                repo.tag_accepts_another_manifest(tag)
            );

            // The tag the cache publishes its imported image under takes a push of the
            // account's, whatever the posture says.
            repo.publish_registry_tag(tag, CACHED);
            assert!(
                repo.tag_is_registry_written(tag),
                "case {case:?}: the tag the registry wrote must be recorded as its own"
            );
            assert!(
                repo.tag_accepts_another_manifest(tag),
                "case {case:?}: expected the account's first push naming a tag this registry \
                 wrote to be taken under {setting}, got refused"
            );
            // Whether the cache's refresh still holds the tag is what the posture decides:
            // holding the tag immutable is what stops the registry updating the image
            // published under it.
            assert_eq!(
                repo.cache_refresh_holds_tag(tag),
                !immutable,
                "case {case:?}: expected the cache refresh to hold the tag = {}, got {}",
                !immutable,
                repo.cache_refresh_holds_tag(tag)
            );

            // That push is taken either way, and what the TAG resolves to afterwards is
            // whether the refresh still holds it.
            repo.publish_pushed_tag(tag, PUSHED);
            let expected_digest = if immutable { PUSHED } else { CACHED };
            assert_eq!(
                repo.digest_of_tag(tag).map(String::as_str),
                Some(expected_digest),
                "case {case:?}: expected the tag to resolve to {expected_digest} after the \
                 push, got {:?}",
                repo.digest_of_tag(tag)
            );
            assert_eq!(
                repo.tag_is_registry_written(tag),
                !immutable,
                "case {case:?}: a tag the refresh still holds stays the registry's and one the \
                 account's push took over does not, got {}",
                repo.tag_is_registry_written(tag)
            );
            // A tag the refresh holds takes any further push (and keeps resolving to the
            // cached manifest); a tag the account now owns follows the posture alone.
            assert_eq!(
                repo.tag_accepts_another_manifest(tag),
                !immutable,
                "case {case:?}: expected a later push naming the tag to be taken = {}, got {}",
                !immutable,
                repo.tag_accepts_another_manifest(tag)
            );
            // A second push of the account's changes nothing more: the refresh keeps the
            // cached manifest under the tag however many pushes name it.
            repo.publish_pushed_tag(tag, PUSHED);
            assert_eq!(
                repo.digest_of_tag(tag).map(String::as_str),
                Some(expected_digest),
                "case {case:?}: expected the tag to still resolve to {expected_digest} after a \
                 second push, got {:?}",
                repo.digest_of_tag(tag)
            );
        }
    }

    #[test]
    fn turning_immutability_on_ends_the_refresh_and_hands_the_tag_to_the_next_push() {
        // The tag a cache published in a repository the account then turns immutable: the
        // refresh is off from that point, so the push after it takes the tag.
        let mut repo = repository("MUTABLE", &[]);
        let tag = "3.20";
        repo.publish_registry_tag(tag, CACHED);
        repo.publish_pushed_tag(tag, PUSHED);
        assert_eq!(
            repo.digest_of_tag(tag).map(String::as_str),
            Some(CACHED),
            "a push into the mutable repository must leave the refreshed tag on the cached \
             manifest, got {:?}",
            repo.digest_of_tag(tag)
        );

        repo.image_tag_mutability = "IMMUTABLE".to_string();
        assert!(
            !repo.cache_refresh_holds_tag(tag),
            "turning image tag immutability on must end the refresh of the cache-published tag"
        );
        repo.publish_pushed_tag(tag, PUSHED);
        assert_eq!(
            repo.digest_of_tag(tag).map(String::as_str),
            Some(PUSHED),
            "the push after the refresh ended must take the tag, got {:?}",
            repo.digest_of_tag(tag)
        );
        assert!(
            !repo.tag_accepts_another_manifest(tag),
            "the tag the account now owns in an immutable repository must refuse a further push"
        );
    }
}
