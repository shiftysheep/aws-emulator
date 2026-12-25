// SPDX-License-Identifier: CC0-1.0

//! The AMI watermark names an image recipe attaches to its output AMI, and how a recipe naming
//! one of them twice is refused.
//!
//! `amiWatermarks` is "a list of AMI watermark names to attach to the output AMI. Names are
//! case-sensitive. The recipe does not allow duplicate names."
//! (`smithy_query(query="doc",shape="AmiWatermarksList")`). The model can bound how many names
//! the list holds (1..5) and what each one looks like, but it cannot say that the names have to
//! be DISTINCT, so that requirement is read here: a list naming one watermark twice is a value
//! of that member this service cannot accept, refused before anything is written and under the
//! name's own case, which is part of the name ("names are case-sensitive").

/// The member the watermark names arrive in, as the API addresses it — the parameter a refusal
/// of such a list names, at the position of the entry that repeated a name.
pub const AMI_WATERMARKS_MEMBER: &str = "amiWatermarks";

/// The position and the value of the first repeated watermark name of `names`, or `None` when
/// every name is distinct.
///
/// The position is the zero-based index of the entry that REPEATS a name — the one a caller has
/// to remove — which is how the API addresses an element of a list. Names are compared exactly:
/// "names are case-sensitive", so two names differing in case are two names.
#[must_use]
pub fn duplicate_ami_watermark(names: &[String]) -> Option<(usize, &str)> {
    let mut seen: ::std::collections::BTreeSet<&str> = ::std::collections::BTreeSet::new();
    names
        .iter()
        .enumerate()
        .find(|(_, name)| !seen.insert(name.as_str()))
        .map(|(index, name)| (index, name.as_str()))
}

/// Why a recipe naming one watermark twice is refused.
///
/// Stated in the ONE sentence every refused parameter value of this service is stated in
/// (`service_common::validation_message::parameter_value_mismatch`): the member the value
/// arrived in, at the position of the entry that repeated the name, and then the requirement
/// that value had to satisfy, which quotes the name the request repeated.
#[must_use]
pub fn duplicate_ami_watermark_message(index: usize, name: &str) -> String {
    ::service_common::validation_message::parameter_value_mismatch(
        &format!("{AMI_WATERMARKS_MEMBER}[{index}]"),
        &format!("Duplicate watermark name: '{name}'."),
    )
}

#[cfg(test)]
mod tests {
    //! The reading of the list and the sentence a repeated name is refused in. The wire
    //! behaviour — that `CreateImageRecipe` answers it and stores nothing — is asserted through
    //! the router in `tests/all/ami_watermark_names.rs`.

    use super::*;

    /// One row of the table below: the case, the names the request carries, and the position
    /// and value of the repeat a reader of that list finds.
    type Row<'row> = (&'row str, &'row [&'row str], Option<(usize, &'row str)>);

    /// One list of watermark names, as the request carries them.
    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    /// RULE: a list of watermark names repeats a name exactly when two of its entries are the
    /// same name under the same case, and the refusal addresses the entry that repeated it.
    #[test]
    fn the_first_repeated_watermark_name_is_the_one_a_recipe_is_refused_for() {
        // (case, the names, the position and value of the repeat)
        let rows: &[Row<'_>] = &[
            ("one name", &["gold"], None),
            ("distinct names", &["gold", "silver", "bronze"], None),
            (
                "names differing only in case, which are two names",
                &["Gold", "gold"],
                None,
            ),
            (
                "the same name twice",
                &["gold", "gold"],
                Some((1, "gold")),
            ),
            (
                "a name repeated after another",
                &["gold", "silver", "gold"],
                Some((2, "gold")),
            ),
            (
                "the first of two repeats",
                &["gold", "silver", "silver", "gold"],
                Some((2, "silver")),
            ),
            (
                "a name repeated three times, at its first repeat",
                &["gold", "gold", "gold"],
                Some((1, "gold")),
            ),
            ("an empty list", &[], None),
        ];
        for (case, values, expected) in rows {
            let listed = names(values);
            let actual = duplicate_ami_watermark(&listed);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the sentence names the member at the position of the repeating entry and quotes
    /// the name that was repeated.
    #[test]
    fn the_duplicate_watermark_sentence_addresses_the_repeating_entry() {
        // (case, the position, the name, the sentence)
        let rows: &[(usize, &str, &str)] = &[
            (
                1,
                "gold",
                "The value supplied for parameter 'amiWatermarks[1]' is not valid. Duplicate \
                 watermark name: 'gold'.",
            ),
            (
                4,
                "release 2024",
                "The value supplied for parameter 'amiWatermarks[4]' is not valid. Duplicate \
                 watermark name: 'release 2024'.",
            ),
        ];
        for (index, name, expected) in rows {
            let actual = duplicate_ami_watermark_message(*index, name);
            assert_eq!(
                actual, *expected,
                "case {index}/{name:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
