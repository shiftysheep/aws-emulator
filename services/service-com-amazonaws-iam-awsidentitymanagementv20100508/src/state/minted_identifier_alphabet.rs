// SPDX-License-Identifier: CC0-1.0

//! The characters an identifier of an UPPERCASE-ALPHANUMERIC id type is minted over.
//!
//! An id type that publishes nothing of its values but a length and the alphabet `^[A-Z0-9]+$`
//! — `privateKeyIdType`, which `GetSAMLProvider$SAMLProviderUUID` and `SAMLPrivateKey$KeyId`
//! both target, is one (`smithy_query(query="shape", shape="privateKeyIdType")`) — leaves the
//! value OPAQUE: the service assigns it, the documentation calls it nothing but "the unique
//! identifier" of its resource, and no part of it is a field a client may read. An id of such
//! a type is therefore drawn from EVERY character the alphabet publishes, because confining it
//! to a narrower set (the sixteen a hexadecimal digest is written in, the thirty-two of RFC
//! 4648 base32) would publish a family the type does not guarantee, and a client keying off
//! the identifier would be reading structure the service never promised.
//!
//! The values are MINTED from a counter rather than from anything the caller sent, so two
//! resources created from one byte-identical request hold two different ids and an id never
//! moves once it is stored with its resource.

use super::*;

/// Every character an uppercase-alphanumeric id type admits: the ten digits and the
/// twenty-six uppercase letters, which is exactly the set `^[A-Z0-9]+$` publishes.
///
/// Wider than [`BASE32_ALPHABET`], which leaves out `0`, `1`, `8` and `9`.
const ALPHANUMERIC_ALPHABET: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// How many [`ALPHANUMERIC_ALPHABET`] characters one mixed 64-bit word of a minted id spells
/// out: thirteen, because 36^13 is larger than 2^64, so thirteen characters carry all 64 bits
/// of the word and no two words spell one run of thirteen characters.
const ALPHANUMERIC_CHARACTERS_PER_WORD: usize = 13;

/// An OPAQUE identifier at position `seq` of the id family keyed by `family`, drawn from the
/// WHOLE uppercase-alphanumeric alphabet: `characters` of [`ALPHANUMERIC_ALPHABET`] and
/// nothing else, with no prefix spelling out what minted it — a prefix would be a property of
/// this emulator rather than of the identifier family AWS guarantees.
///
/// Unique for the same reason [`unique_id`]'s suffix is: the first
/// [`ALPHANUMERIC_CHARACTERS_PER_WORD`] characters are the base-36 digits of the bijective mix
/// of `seq`, so two positions of one family never spell one id, and `family` keys the counter
/// so two families counted from their own sequences do not either.
pub fn alphanumeric_id(family: u64, seq: u64, characters: usize) -> String {
    spell_counter(
        "",
        seq ^ family,
        characters,
        ALPHANUMERIC_ALPHABET,
        ALPHANUMERIC_CHARACTERS_PER_WORD,
    )
}

/// `prefix` followed by `characters` of `alphabet`, spelling out the bijective mix of `seq`:
/// the ONE counter-to-characters speller every minted id of this account is written by,
/// whichever alphabet its type publishes ([`ALPHANUMERIC_ALPHABET`], [`BASE32_ALPHABET`]).
///
/// Unique because the first `characters_per_word` characters are the base-`alphabet.len()`
/// digits of all 64 bits of that mix — which is what the caller picks that count to carry —
/// and every further word is keyed to its own position, so no two positions repeat one word's
/// characters.
pub fn spell_counter(
    prefix: &str,
    seq: u64,
    characters: usize,
    alphabet: &[u8],
    characters_per_word: usize,
) -> String {
    // The same golden-ratio odd constant SplitMix64's step adds, used here to key each word to
    // the position it fills.
    const WORD_KEY: u64 = 0x9E37_79B9_7F4A_7C15;
    let radix = alphabet.len() as u64;

    let mut id = String::with_capacity(prefix.len() + characters);
    id.push_str(prefix);
    let mut word = 0;
    for position in 0..characters {
        if position.is_multiple_of(characters_per_word) {
            let index = (position / characters_per_word) as u64;
            word = splitmix64(seq ^ index.wrapping_mul(WORD_KEY));
        }
        id.push(alphabet[(word % radix) as usize] as char);
        word /= radix;
    }
    id
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The two id families of `privateKeyIdType` this account mints, each keyed to its own
    /// counter: the families the ids the account actually mints are drawn from.
    const FAMILIES: [u64; 2] = [SAML_PROVIDER_UUID_FAMILY_KEY, SAML_PRIVATE_KEY_ID_FAMILY_KEY];

    /// How many counter positions each case walks: enough that the alphabet's coverage is
    /// observed over a run of ids rather than over one.
    const POSITIONS: u64 = 256;

    /// RULE: an id minted for a type that publishes only a length and `^[A-Z0-9]+$` is that
    /// many uppercase alphanumerics, drawn from the whole of that alphabet, and its own.
    #[test]
    fn a_minted_alphanumeric_id_covers_the_whole_published_alphabet() {
        for characters in [PRIVATE_KEY_ID_CHARACTERS, PRIVATE_KEY_ID_CHARACTERS + 1, 64] {
            for family in FAMILIES {
                let case = format!("{characters} characters of family {family:#x}");
                let mut minted: BTreeSet<String> = BTreeSet::new();
                let mut observed: BTreeSet<char> = BTreeSet::new();

                for seq in 1..=POSITIONS {
                    let id = alphanumeric_id(family, seq, characters);
                    assert_eq!(
                        id.chars().count(),
                        characters,
                        "case {case:?} at {seq}: expected {characters} characters, got {id:?}"
                    );
                    assert!(
                        id.chars()
                            .all(|spelled| spelled.is_ascii_uppercase()
                                || spelled.is_ascii_digit()),
                        "case {case:?} at {seq}: every character must be an uppercase \
                         alphanumeric, got {id:?}"
                    );
                    assert!(
                        minted.insert(id.clone()),
                        "case {case:?} at {seq}: every position must mint its own id, got the \
                         held {id:?}"
                    );
                    observed.extend(id.chars());
                }

                // Over a run of ids the whole published alphabet is reached, which neither an
                // id drawn from the hexadecimal alphabet nor one drawn from base32 can be: the
                // first carries no letter past 'F', the second none of '0', '1', '8', '9'.
                let alphabet: BTreeSet<char> = ALPHANUMERIC_ALPHABET
                    .iter()
                    .map(|character| char::from(*character))
                    .collect();
                assert_eq!(
                    observed, alphabet,
                    "case {case:?}: the ids must reach every character ^[A-Z0-9]+$ publishes, \
                     missing {:?}",
                    alphabet.difference(&observed).collect::<Vec<_>>()
                );
            }
        }
    }

    /// RULE, continued: two families counted from their own sequences do not spell one id, so
    /// an id of one family is never an id of the other.
    #[test]
    fn two_id_families_of_one_type_never_spell_one_id() {
        let first: BTreeSet<String> = (1..=POSITIONS)
            .map(|seq| alphanumeric_id(FAMILIES[0], seq, PRIVATE_KEY_ID_CHARACTERS))
            .collect();
        for seq in 1..=POSITIONS {
            let id = alphanumeric_id(FAMILIES[1], seq, PRIVATE_KEY_ID_CHARACTERS);
            assert!(
                !first.contains(&id),
                "case {seq}: an id of the second family must be its own, got the held {id:?}"
            );
        }
    }
}
