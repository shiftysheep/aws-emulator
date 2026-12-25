// SPDX-License-Identifier: CC0-1.0

//! The ONE rule this service draws a server-owned value that becomes a store KEY by.
//!
//! Three of this service's values are minted from the system's randomness and then
//! used as the key of a store map: a connection's `ConnectionId` (the key of
//! `connections`), the `ActivationKey` the partner portal resolves a proposal through
//! (the key of `activation_keys`) and a search's `SearchIdentifier` (the key of
//! `searches`). A key is a HANDLE: each of those maps holds one entry per resource, and
//! an insert under a key the map already holds would replace the entry the earlier
//! resource is reached through, leaving that resource reachable through no handle at
//! all — which no repair pass can undo, because the overwritten entry is simply gone.
//!
//! So a candidate is drawn against the map it will key: one the map already holds is
//! re-rolled, a bounded number of times ([`ID_ALLOCATION_ATTEMPTS`]) so the loop cannot
//! spin while the store's lock is held, and a store that yields no free candidate is the
//! caller's cue to answer a SERVER fault rather than overwrite. That rule lives here
//! once, so no mint site can be written without it.

use std::collections::BTreeMap;

use super::ID_ALLOCATION_ATTEMPTS;

/// Draw a server-owned value that is free of the store map it is about to key.
///
/// `mint` is the value's own form (the member's pattern decides that, not this
/// function) and `index` is the map the value will key. The answer is a candidate
/// `index` does not hold, or `None` when [`ID_ALLOCATION_ATTEMPTS`] draws all came back
/// taken — with a random source of the published widths and a bounded store that means
/// the randomness itself is broken, which is a server fault and never a silent
/// overwrite.
///
/// Call it under the SAME lock the insert happens under: the freeness of what it hands
/// back is a property of the store at the instant it looked.
pub fn allocate_free_key<V>(
    index: &BTreeMap<String, V>,
    mut mint: impl FnMut() -> String,
) -> Option<String> {
    // The loop itself is compiled once however many kinds of record the maps hold: the
    // generic wrapper only hands it this map's membership test.
    fn allocate(
        mint: &mut dyn FnMut() -> String,
        is_taken: &dyn Fn(&str) -> bool,
    ) -> Option<String> {
        (0..ID_ALLOCATION_ATTEMPTS)
            .map(|_| mint())
            .find(|candidate| !is_taken(candidate))
    }
    allocate(&mut mint, &|candidate| index.contains_key(candidate))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mint whose draws are SCRIPTED, so a case can present the collisions a random
    /// source presents only by chance: each call hands back the next value of `script`
    /// and then repeats its last value for ever.
    fn scripted<'a>(script: &'a [&'a str]) -> impl FnMut() -> String + 'a {
        let mut drawn = 0usize;
        move || {
            let value = script[drawn.min(script.len() - 1)].to_string();
            drawn += 1;
            value
        }
    }

    /// One row of the re-roll table: the case, the keys the index already holds, the
    /// scripted draws, and the candidate expected back.
    type RerollRow = (
        &'static str,
        &'static [&'static str],
        &'static [&'static str],
        Option<&'static str>,
    );

    /// One row of the minted-form table: the case, the keys the index already holds, and
    /// the mint that draws this service's value of that form.
    type MintRow<'a> = (&'static str, &'a [String], &'a dyn Fn() -> String);

    /// A store map holding `taken` as keys — the index a candidate is drawn against.
    fn index_of(taken: &[&str]) -> BTreeMap<String, u8> {
        taken
            .iter()
            .enumerate()
            .map(|(position, key)| ((*key).to_string(), position as u8))
            .collect()
    }

    /// The rule over a table whose rows differ in how many of the draws collide: the
    /// first free candidate is what comes back, whatever the map already holds.
    #[test]
    fn a_candidate_the_index_holds_is_re_rolled() {
        let table: [RerollRow; 6] = [
            ("an empty index takes the first draw", &[], &["a", "b"], Some("a")),
            (
                "a free first draw is not re-rolled",
                &["x", "y"],
                &["a", "b"],
                Some("a"),
            ),
            (
                "one collision is re-rolled once",
                &["a"],
                &["a", "b", "c"],
                Some("b"),
            ),
            (
                "several collisions are re-rolled in turn",
                &["a", "b", "c"],
                &["a", "b", "c", "d"],
                Some("d"),
            ),
            (
                "a collision at the last allowed draw still yields it",
                &["a"],
                &["a", "z"],
                Some("z"),
            ),
            (
                "an index that holds every candidate yields nothing",
                &["a"],
                &["a"],
                None,
            ),
        ];

        for (case, taken, script, expected) in table {
            let index = index_of(taken);
            let allocated = allocate_free_key(&index, scripted(script));
            assert_eq!(
                allocated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {allocated:?}"
            );
            if let Some(allocated) = allocated {
                assert!(
                    !index.contains_key(&allocated),
                    "case {case:?}: expected a candidate the index does not hold, got {allocated:?}"
                );
            }
        }
    }

    /// The loop is BOUNDED: a store that keeps colliding is given up on after
    /// [`ID_ALLOCATION_ATTEMPTS`] draws rather than spun on, and it is given that many —
    /// a free candidate on the last allowed draw is still found.
    #[test]
    fn the_re_roll_loop_is_bounded_by_the_attempt_cap() {
        let index = index_of(&["taken"]);

        let mut draws = 0usize;
        let exhausted = allocate_free_key(&index, || {
            draws += 1;
            "taken".to_string()
        });
        assert!(
            exhausted.is_none(),
            "case \"every draw collides\": expected no free candidate, got {exhausted:?}"
        );
        assert_eq!(
            draws, ID_ALLOCATION_ATTEMPTS,
            "case \"every draw collides\": expected exactly {ID_ALLOCATION_ATTEMPTS} draws, got {draws}"
        );

        let mut draws = 0usize;
        let last_chance = allocate_free_key(&index, || {
            draws += 1;
            if draws < ID_ALLOCATION_ATTEMPTS {
                "taken".to_string()
            } else {
                "free".to_string()
            }
        });
        assert_eq!(
            last_chance.as_deref(),
            Some("free"),
            "case \"free on the last allowed draw\": expected that candidate, got {last_chance:?}"
        );
    }

    /// The rule holds for the value forms this service actually mints, over the maps
    /// those values key: a key the index already holds is never handed back, whatever
    /// the mint's alphabet and width are.
    #[test]
    fn every_minted_store_key_is_drawn_free() {
        let connection_ids: Vec<String> = (0..8)
            .map(|_| crate::state::new_connection_id("mcc"))
            .collect();
        let activation_keys: Vec<String> =
            (0..8).map(|_| crate::state::new_activation_key()).collect();
        let search_ids: Vec<String> = (0..8)
            .map(|_| crate::state::partner_availability::new_search_id())
            .collect();

        let table: [MintRow; 3] = [
            ("ConnectionId", &connection_ids[..], &|| {
                crate::state::new_connection_id("mcc")
            }),
            ("ActivationKey", &activation_keys[..], &|| {
                crate::state::new_activation_key()
            }),
            ("SearchIdentifier", &search_ids[..], &|| {
                crate::state::partner_availability::new_search_id()
            }),
        ];

        for (case, minted, mint) in table {
            // Every minted value is distinct to begin with: the forms are wide enough
            // that a repeat is a vanishing chance, and the index below is what makes
            // "vanishing" into "never".
            let index = index_of(&minted.iter().map(String::as_str).collect::<Vec<_>>());
            assert_eq!(
                index.len(),
                minted.len(),
                "case {case:?}: expected {} distinct minted values, got {}",
                minted.len(),
                index.len()
            );

            let allocated = allocate_free_key(&index, mint)
                .unwrap_or_else(|| panic!("case {case:?}: expected a free candidate"));
            assert!(
                !index.contains_key(&allocated),
                "case {case:?}: expected a candidate the index does not hold, got {allocated:?}"
            );

            // And a mint that can only draw a value the index holds yields nothing, so
            // the caller refuses instead of overwriting that entry.
            let held = minted[minted.len() / 2].clone();
            let colliding = allocate_free_key(&index, || held.clone());
            assert!(
                colliding.is_none(),
                "case {case:?}: expected no candidate when every draw is already held, got {colliding:?}"
            );
        }
    }
}
