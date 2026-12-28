// SPDX-License-Identifier: CC0-1.0

//! The one place this crate draws unpredictable bytes from.
//!
//! Everything this service mints that a caller must not be able to guess is drawn here: the
//! connector and challenge ids its ARNs carry, the challenge `Password` a device enrols with
//! ([`super::new_uuid`]), and the sender nonce and content-encryption key its SCEP answers
//! are built with (`crate::service::scep::pki_message`).
//!
//! One reading of "produce N unpredictable bytes", from the same in-process cryptographic
//! provider the enrolment's own cryptography uses (`aws_lc_rs::rand`, the host's generator),
//! so this crate derives no entropy of its own and a secret and an identifier cannot come
//! from two different sources.

/// Fill `bytes` with that many unpredictable bytes, or `None` when the host hands out none.
///
/// `None` is passed on rather than stood in for: every caller mints something that is
/// unguessable or mints nothing at all, so there is no value to fall back to.
#[must_use]
pub fn fill_random(bytes: &mut [u8]) -> Option<()> {
    ::aws_lc_rs::rand::fill(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One width this crate draws, and whether two draws that wide must differ.
    #[derive(Debug)]
    struct Case {
        name: &'static str,
        width: usize,
        /// A draw wide enough that two of them repeating is not something a run of this
        /// suite can see: a requirement. A draw of one byte repeats once in 256, so for the
        /// narrow rows it is not asserted.
        distinct: bool,
    }

    /// The widths this crate asks for, plus the degenerate ones around them: the sixteen
    /// bytes an identifier and a SCEP sender nonce are laid out over, the thirty-two an
    /// AES-256 content-encryption key carries, and a draw of one byte and of none.
    fn cases() -> [Case; 4] {
        [
            Case {
                name: "no bytes at all",
                width: 0,
                distinct: false,
            },
            Case {
                name: "a single byte",
                width: 1,
                distinct: false,
            },
            Case {
                name: "an identifier or a sender nonce",
                width: 16,
                distinct: true,
            },
            Case {
                name: "a content-encryption key",
                width: 32,
                distinct: true,
            },
        ]
    }

    #[test]
    fn a_draw_fills_exactly_the_width_asked_for_with_bytes_it_did_not_have_before() {
        for case in cases() {
            let name = case.name;
            let mut drawn = vec![0_u8; case.width];
            let filled = fill_random(&mut drawn);
            assert!(
                filled.is_some(),
                "case {name:?}: a draw of {} bytes must be served by the host's generator",
                case.width
            );
            assert_eq!(
                drawn.len(),
                case.width,
                "case {name:?}: expected {} bytes, got {}",
                case.width,
                drawn.len()
            );
            if case.distinct {
                // The buffer went in as zeros, so a draw this wide leaving it zero is a draw
                // that filled nothing.
                assert!(
                    drawn.iter().any(|byte| *byte != 0),
                    "case {name:?}: a draw of {} bytes left the buffer untouched: {drawn:?}",
                    case.width
                );
                let mut again = vec![0_u8; case.width];
                assert!(
                    fill_random(&mut again).is_some(),
                    "case {name:?}: the second draw must be served as well"
                );
                assert_ne!(
                    drawn, again,
                    "case {name:?}: two draws of {} bytes must differ",
                    case.width
                );
            }
        }
    }

    /// The identifier mint this module serves: distinct values, in the canonical hyphenated
    /// lowercase UUID form, whichever of the three identifiers the caller is minting.
    ///
    /// The wire form itself is pinned end to end, over the operations that mint one, by
    /// `tests/all/minted_identifier_form.rs`; what this adds is that the mint behind them
    /// draws from this module and keeps producing fresh values.
    #[test]
    fn the_identifier_mint_draws_a_fresh_canonical_uuid_every_time() {
        let mut minted = ::std::collections::BTreeSet::new();
        for round in 0..64 {
            let id = crate::state::new_uuid();
            let parsed = ::uuid::Uuid::parse_str(&id);
            assert!(
                parsed.is_ok(),
                "round {round}: {id:?} must be a UUID, got {parsed:?}"
            );
            assert_eq!(
                parsed.map(|uuid| uuid.hyphenated().to_string()).ok(),
                Some(id.clone()),
                "round {round}: {id:?} must already be the canonical hyphenated rendering"
            );
            assert!(
                minted.insert(id.clone()),
                "round {round}: {id:?} was minted twice; every mint must be unique"
            );
        }
    }
}
