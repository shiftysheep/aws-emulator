// SPDX-License-Identifier: CC0-1.0

//! The PUBLIC SUFFIX LIST, read once for the whole emulator.
//!
//! # The rule
//!
//! A public suffix is a name registrations are made directly under: `com`, `co.uk`, `com.au`.
//! It decides what several services of this tree have to decide about a domain name a caller
//! sent — whether the name IS such a suffix (so nothing is registered as it), where the
//! registrable boundary of the name sits, and which registered domain covers it. That
//! vocabulary is nobody's to invent: it is the Public Suffix List, carried compiled in by the
//! maintained [`psl`] crate.
//!
//! # Why the list is read HERE
//!
//! That crate answers through functions it marks `#[inline]`, so a crate that calls it
//! compiles a copy of the list's whole generated matcher — megabytes of code — into its own
//! library, once per calling crate, in every binary that links them. This module is the one
//! place that calls it: each entry point below is `#[inline(never)]`, so a service reaches the
//! list through an ordinary call into one home rather than by carrying a copy of it.
//!
//! Nothing about the list itself lives here. The answers are the crate's own, handed back as
//! plain values rather than as its types, so a caller needs neither the dependency nor a
//! reading of its API.

/// What the list answers about ONE name: the public suffix OF that name.
///
/// The suffix is a TAIL of the name it was asked about, so it is reported as the length of
/// that tail rather than as text a caller would have to own — the last `len` bytes of the name
/// ARE the suffix, in the case the caller wrote it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicSuffix {
    /// How many BYTES of the end of the name the suffix takes.
    len: usize,
    /// Whether the list actually CARRIES this suffix, rather than answering it through its
    /// implicit "any unknown single label is a suffix" rule.
    known: bool,
}

impl PublicSuffix {
    /// How many bytes of the end of the name the suffix takes. A suffix as long as the whole
    /// name IS the whole name, which is how a caller asks whether a name is itself a suffix.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the suffix is one the list carries, rather than its implicit rule for an
    /// unknown single label — the difference between a suffix some registry delegates names
    /// under and a label nothing is registered beneath.
    #[must_use]
    pub fn is_known(&self) -> bool {
        self.known
    }

    /// Whether the suffix is empty, which the list never answers — stated because a type with
    /// a `len` is read as one.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// The public suffix OF `name`, or `None` when the list answers none at all.
///
/// Names are case-insensitive (RFC 4343) and the list is asked about the bytes as given, so a
/// caller that needs one case lower-cases the name before asking.
#[must_use]
// Never inlined: the whole point of this module is that the list's matcher is compiled into
// one place rather than into every crate that asks (see the module header).
#[inline(never)]
pub fn suffix_of(name: &str) -> Option<PublicSuffix> {
    let suffix = ::psl::suffix(name.as_bytes())?;
    Some(PublicSuffix {
        len: suffix.as_bytes().len(),
        known: suffix.is_known(),
    })
}

/// The REGISTERED DOMAIN covering `name` — its public suffix with the one label registered in
/// front of it — or `None` for a name that has none (one that is itself a suffix, or one under
/// a suffix the list answers nothing for).
#[must_use]
// Never inlined, for the reason [`suffix_of`] is not.
#[inline(never)]
pub fn registered_domain_of(name: &str) -> Option<String> {
    let domain = ::psl::domain(name.as_bytes())?;
    ::std::str::from_utf8(domain.as_bytes())
        .ok()
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the list answers, for a name, the tail of it that registrations are made under,
    /// and says whether it CARRIES that tail. The rows span a multi-label suffix, a
    /// single-label one, a name under each, a name that IS a suffix, and the labels RFC 2606
    /// reserves, which no registry delegates.
    #[test]
    fn the_list_answers_the_suffix_of_a_name() {
        /// One row: what it stands for, the name asked about, and the suffix length and
        /// whether the list carries it, or `None` for a name it answers nothing for.
        type Row = (&'static str, &'static str, Option<(usize, bool)>);

        let rows: &[Row] = &[
            (
                "a name under a single-label suffix",
                "example.com",
                Some((3, true)),
            ),
            (
                "a name under a multi-label suffix",
                "example.co.uk",
                Some((5, true)),
            ),
            ("a suffix itself", "co.uk", Some((5, true))),
            ("a deeper name", "a.b.example.com", Some((3, true))),
            ("a reserved label", "localhost", Some((9, false))),
            ("an unassigned label", "example.zzz", Some((3, false))),
        ];
        for (case, name, expected) in rows {
            let answered = suffix_of(name).map(|suffix| (suffix.len(), suffix.is_known()));
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?} for {name:?}, got {answered:?}"
            );
        }
    }

    /// RULE: the registered domain of a name is its suffix with one label in front; a name
    /// that is itself a suffix has none.
    #[test]
    fn the_registered_domain_is_the_suffix_with_one_label() {
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("a deeper name", "a.b.example.com", Some("example.com")),
            ("a registered name", "example.co.uk", Some("example.co.uk")),
            ("a suffix itself", "co.uk", None),
        ];
        for (case, name, expected) in rows {
            let answered = registered_domain_of(name);
            assert_eq!(
                answered.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?} for {name:?}, got {answered:?}"
            );
        }
    }
}
