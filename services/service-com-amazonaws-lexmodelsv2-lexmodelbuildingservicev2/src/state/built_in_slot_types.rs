// SPDX-License-Identifier: CC0-1.0

//! The BUILT-IN slot types Amazon Lex V2 publishes, which are the only slot types a slot may
//! elicit values for without the bot defining one.
//!
//! The modelled `BuiltInOrCustomSlotTypeId`
//! (`smithy_query(query="shape",shape="BuiltInOrCustomSlotTypeId")`) admits two forms —
//! `AMAZON.<name>` and a plain id — so a reference carrying the Amazon prefix
//! ([`super::BUILT_IN_SLOT_TYPE_PREFIX`]) names a slot type Amazon Lex supplies rather than
//! one of the locale's own. The FORM alone does not make it one: the signature has to name a
//! slot type Amazon Lex really publishes, and the catalogue below is that list, as the Amazon
//! Lex V2 documentation of its built-in slot types publishes it. A signature outside it
//! resolves to no slot type at all, exactly as an id naming no custom slot type of the locale
//! does.
//!
//! The catalogue is also what `ListBuiltInSlotTypes` reads back, SCOPED to the language and
//! locale the request names: a built-in slot type is published for a locale or it is not
//! ([`built_in_slot_type_published_in_locale`]), and the listing of a locale holds exactly
//! the signatures published for it. A published slot type is published WITH its description
//! ([`BuiltInSlotType::description`]), so every entry of the listing carries both members the
//! modelled `BuiltInSlotTypeSummary` holds, and the listing reports the catalogue in the
//! order Amazon Lex publishes it in unless the request asks to sort it by signature
//! ([`built_in_slot_types_sorted_by_signature`]), which is the one ordering the modelled
//! `BuiltInSlotTypeSortBy` can ask for.

/// One built-in slot type as Amazon Lex V2 publishes it: the signature it is published under
/// and the description published beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltInSlotType {
    /// The signature a slot references the built-in slot type by, and the value
    /// `ListBuiltInSlotTypes` reports as `slotTypeSignature`.
    pub signature: &'static str,
    /// The sentence Amazon Lex publishes with the slot type, which `ListBuiltInSlotTypes`
    /// reports as the summary's `description`.
    pub description: &'static str,
}

/// Every built-in slot type Amazon Lex V2 publishes, each with the description published
/// with it, in the order Amazon Lex publishes the catalogue in.
///
/// Source: the Amazon Lex V2 documentation of its built-in slot types — the same catalogue
/// `ListBuiltInSlotTypes` reads back, which serves it in this published order, not in one
/// derived by sorting the signatures.
pub const BUILT_IN_SLOT_TYPES: &[BuiltInSlotType] = &[
    BuiltInSlotType {
        signature: "AMAZON.AlphaNumeric",
        description: "Recognizes words made up of letters and numbers.",
    },
    BuiltInSlotType {
        signature: "AMAZON.City",
        description: "Recognizes words that represent a city.",
    },
    BuiltInSlotType {
        signature: "AMAZON.Country",
        description: "Recognizes words that represent a country.",
    },
    BuiltInSlotType {
        signature: "AMAZON.Currency",
        description: "Recognizes words that represent a currency and converts them to a standard \
                      format.",
    },
    BuiltInSlotType {
        signature: "AMAZON.Date",
        description: "Recognizes words that represent a date and converts them to a standard \
                      format.",
    },
    BuiltInSlotType {
        signature: "AMAZON.Duration",
        description: "Recognizes words that represent duration and converts them to a standard \
                      format.",
    },
    BuiltInSlotType {
        signature: "AMAZON.EmailAddress",
        description: "Recognizes words that represent an email address and converts them into a \
                      standard email address.",
    },
    BuiltInSlotType {
        signature: "AMAZON.FreeFormInput",
        description: "Captures user inputs that are open ended and do not follow any specific \
                      pattern.",
    },
    BuiltInSlotType {
        signature: "AMAZON.Confirmation",
        description: "Recognizes words for Yes/No/Maybe/Don't know",
    },
    BuiltInSlotType {
        signature: "AMAZON.Number",
        description: "Recognizes numeric words and converts them into digits.",
    },
    BuiltInSlotType {
        signature: "AMAZON.Percentage",
        description: "Recognizes words that represent a percentage and converts them to a number \
                      and a percent sign (%).",
    },
    BuiltInSlotType {
        signature: "AMAZON.PhoneNumber",
        description: "Recognizes words that represent a phone number and converts them into a \
                      numeric string.",
    },
    BuiltInSlotType {
        signature: "AMAZON.FirstName",
        description: "Recognizes words that represent a first name.",
    },
    BuiltInSlotType {
        signature: "AMAZON.LastName",
        description: "Recognizes words that represent a last name.",
    },
    BuiltInSlotType {
        signature: "AMAZON.Time",
        description: "Recognizes words that indicate times and converts them into a time \
                      format.",
    },
    BuiltInSlotType {
        signature: "AMAZON.StreetName",
        description: "Recognizes words that represent a street name.",
    },
    BuiltInSlotType {
        signature: "AMAZON.State",
        description: "Recognizes words that represent a state.",
    },
    BuiltInSlotType {
        signature: "AMAZON.UKPostalCode",
        description: "Recognizes words that represent a UK postal code and converts them to a \
                      standard format.",
    },
];

/// The signatures Amazon Lex V2 publishes for ONE language and locale only, each beside
/// that locale.
///
/// A built-in slot type is published for a locale or it is not, and a listing of the
/// built-ins of a locale holds exactly the ones published for it. Every entry of
/// [`BUILT_IN_SLOT_TYPES`] is published for every supported locale
/// ([`super::SUPPORTED_LOCALES`]) except the ones named here: the documentation of
/// `AMAZON.UKPostalCode` publishes it for English (GB) alone, which is also the locale its
/// own signature names.
pub const LOCALE_BOUND_BUILT_IN_SLOT_TYPES: &[(&str, &str)] = &[("AMAZON.UKPostalCode", "en_GB")];

/// Does Amazon Lex publish the built-in slot type `signature` for `locale_id`?
///
/// A signature outside [`LOCALE_BOUND_BUILT_IN_SLOT_TYPES`] is published for every locale
/// this service supports, so it is in every locale's listing; one inside it is published
/// for the single locale recorded beside it and is in no other locale's listing.
#[must_use]
pub fn built_in_slot_type_published_in_locale(signature: &str, locale_id: &str) -> bool {
    LOCALE_BOUND_BUILT_IN_SLOT_TYPES
        .iter()
        .find(|(bound, _)| *bound == signature)
        .is_none_or(|(_, locale)| *locale == locale_id)
}

/// Every built-in slot type Amazon Lex publishes for `locale_id`, in the order
/// [`BUILT_IN_SLOT_TYPES`] publishes the catalogue in — which is the order
/// `ListBuiltInSlotTypes` serves it in where the request asks for no sort.
#[must_use]
pub fn built_in_slot_types_in_locale(locale_id: &str) -> Vec<BuiltInSlotType> {
    BUILT_IN_SLOT_TYPES
        .iter()
        .copied()
        .filter(|built_in| built_in_slot_type_published_in_locale(built_in.signature, locale_id))
        .collect()
}

/// Every built-in slot type Amazon Lex publishes for `locale_id`, ordered by the signature
/// each is published under rather than by the catalogue's own order.
///
/// The modelled `BuiltInSlotTypeSortBy` names the signature as the one attribute a listing
/// may be sorted by and the direction as the one thing the caller chooses
/// ([`BUILT_IN_SLOT_TYPE_SORT_ATTRIBUTES`], [`super::SORT_ORDERS`]), so a request that sorts
/// is served the signatures in their own ascending order — reversed for the descending
/// direction — and not the order the catalogue is published in.
#[must_use]
pub fn built_in_slot_types_sorted_by_signature(
    locale_id: &str,
    descending: bool,
) -> Vec<BuiltInSlotType> {
    let mut sorted = built_in_slot_types_in_locale(locale_id);
    sorted.sort_by(|left, right| left.signature.cmp(right.signature));
    if descending {
        sorted.reverse();
    }
    sorted
}

/// Every member of the modelled `BuiltInSlotTypeSortAttribute` enum
/// (`smithy_query(query="shape",shape="BuiltInSlotTypeSortAttribute")`).
pub const BUILT_IN_SLOT_TYPE_SORT_ATTRIBUTES: [&str; 1] = ["SlotTypeSignature"];

/// The number of built-ins one page of a built-in listing holds.
///
/// The modelled `BuiltInsMaxResults` admits the single value 20
/// (`smithy_query(query="shape",shape="BuiltInsMaxResults")`, `@range(min:20,max:20)`), so
/// that is both the page size a request may ask for and the one a request asking for none
/// is served.
pub const BUILT_INS_PAGE_SIZE: usize = 20;

/// Does `slot_type_id` name a built-in slot type this service publishes
/// ([`BUILT_IN_SLOT_TYPES`])?
///
/// The comparison is exact: the signatures are published values, so a near miss — another
/// case, another name, a signature Amazon Lex publishes no slot type under — names none.
#[must_use]
pub fn is_published_built_in_slot_type(slot_type_id: &str) -> bool {
    BUILT_IN_SLOT_TYPES
        .iter()
        .any(|built_in| built_in.signature == slot_type_id)
}

#[cfg(test)]
mod tests {
    use super::super::{is_built_in_slot_type, SUPPORTED_PARENT_SLOT_TYPE_SIGNATURE};
    use super::*;

    /// RULE: a reference in the Amazon form resolves only when the catalogue publishes a slot
    /// type under that exact signature; the form alone resolves to nothing.
    #[test]
    fn only_a_published_built_in_slot_type_signature_resolves() {
        // (case, the reference, whether Amazon Lex publishes a slot type under it)
        let rows: [(&str, &str, bool); 9] = [
            // Entries of the catalogue the issue's traces do not cite.
            ("a duration", "AMAZON.Duration", true),
            ("a postal code", "AMAZON.UKPostalCode", true),
            ("free-form input", "AMAZON.FreeFormInput", true),
            ("a currency", "AMAZON.Currency", true),
            ("a name no built-in slot type carries", "AMAZON.NotASlotType", false),
            ("the Amazon namespace alone", "AMAZON.", false),
            // A built-in INTENT signature is not a slot type signature.
            ("a built-in intent", "AMAZON.HelpIntent", false),
            ("another case of a published signature", "AMAZON.NUMBER", false),
            ("a custom slot type id", "PizzaSizes", false),
        ];

        for (case, slot_type_id, published) in rows {
            assert_eq!(
                is_published_built_in_slot_type(slot_type_id),
                published,
                "case {case:?}: expected published={published}, got {:?}",
                is_published_built_in_slot_type(slot_type_id)
            );
        }
    }

    /// RULE: every published signature carries the prefix the modelled shape gives a built-in
    /// reference, the catalogue lists each of them once with the description published beside
    /// it, and the one signature a custom slot type may extend is one of them.
    #[test]
    fn the_catalogue_holds_each_published_signature_once() {
        let mut seen: Vec<&str> = Vec::new();
        for built_in in BUILT_IN_SLOT_TYPES {
            let signature = built_in.signature;
            assert!(
                is_built_in_slot_type(signature),
                "case {signature:?}: expected the modelled built-in form, got {signature:?}"
            );
            assert!(
                !seen.contains(&signature),
                "case {signature:?}: expected one entry per signature, got a second"
            );
            // The modelled `Description` holds 0..2000 characters, and a published slot type
            // is published WITH one, so no entry may carry an empty description.
            assert!(
                !built_in.description.is_empty() && built_in.description.len() <= 2000,
                "case {signature:?}: expected a published description within the modelled \
                 length, got {:?}",
                built_in.description
            );
            seen.push(signature);
        }
        assert!(
            is_published_built_in_slot_type(SUPPORTED_PARENT_SLOT_TYPE_SIGNATURE),
            "the signature a custom slot type may extend must be a published built-in, got \
             {SUPPORTED_PARENT_SLOT_TYPE_SIGNATURE:?}"
        );
    }

    /// RULE: a listing sorted by the one modelled sort attribute holds the same entries as the
    /// locale's listing, ordered by the signature itself in the direction asked for — which is
    /// NOT the order the catalogue is published in.
    #[test]
    fn a_sorted_listing_runs_in_signature_order() {
        for (locale_id, _) in super::super::SUPPORTED_LOCALES {
            let published = built_in_slot_types_in_locale(locale_id);
            let ascending = built_in_slot_types_sorted_by_signature(locale_id, false);
            let descending = built_in_slot_types_sorted_by_signature(locale_id, true);

            let mut expected: Vec<&str> = published.iter().map(|entry| entry.signature).collect();
            expected.sort_unstable();
            let got: Vec<&str> = ascending.iter().map(|entry| entry.signature).collect();
            assert_eq!(
                got, expected,
                "case {locale_id:?}: expected the signatures in their own order, got {got:?}"
            );

            let mut reversed = ascending.clone();
            reversed.reverse();
            assert_eq!(
                descending, reversed,
                "case {locale_id:?}: expected the descending direction to be that order \
                 reversed, got {descending:?}"
            );

            assert_ne!(
                got,
                published.iter().map(|entry| entry.signature).collect::<Vec<&str>>(),
                "case {locale_id:?}: the published catalogue order is not the signature order, \
                 got {published:?}"
            );
        }
    }

    /// RULE: a locale's built-ins are the catalogue's entries Amazon Lex publishes for that
    /// locale; one published for a single locale is in that locale's listing and in no
    /// other's.
    #[test]
    fn a_locale_holds_the_built_in_slot_types_published_for_it() {
        // (case, the locale, a signature, whether it is published for that locale)
        let rows: [(&str, &str, &str, bool); 7] = [
            ("a postal code in the locale publishing it", "en_GB", "AMAZON.UKPostalCode", true),
            ("a postal code in another English locale", "en_US", "AMAZON.UKPostalCode", false),
            ("a postal code in a non-English locale", "ja_JP", "AMAZON.UKPostalCode", false),
            ("a number in the first supported locale", "ar_AE", "AMAZON.Number", true),
            ("a duration in the last supported locale", "zh_CN", "AMAZON.Duration", true),
            ("free-form input in a Spanish locale", "es_419", "AMAZON.FreeFormInput", true),
            ("a confirmation in a Nordic locale", "nb_NO", "AMAZON.Confirmation", true),
        ];

        for (case, locale_id, signature, published) in rows {
            let listed = built_in_slot_types_in_locale(locale_id);
            let holds = listed.iter().any(|built_in| built_in.signature == signature);
            assert_eq!(
                holds, published,
                "case {case:?}: expected {signature} published={published} for {locale_id}, got \
                 {listed:?}"
            );
            assert_eq!(
                built_in_slot_type_published_in_locale(signature, locale_id),
                published,
                "case {case:?}: expected published={published}, got {:?}",
                built_in_slot_type_published_in_locale(signature, locale_id)
            );
        }
    }

    /// RULE: every supported locale's listing is the catalogue in the order Amazon Lex
    /// publishes it in, minus exactly the signatures published for some other locale alone.
    #[test]
    fn every_locale_lists_the_published_catalogue_in_its_published_order() {
        for (locale_id, _) in super::super::SUPPORTED_LOCALES {
            let listed = built_in_slot_types_in_locale(locale_id);
            let published: Vec<BuiltInSlotType> = BUILT_IN_SLOT_TYPES
                .iter()
                .copied()
                .filter(|built_in| {
                    built_in_slot_type_published_in_locale(built_in.signature, locale_id)
                })
                .collect();
            assert_eq!(
                listed, published,
                "case {locale_id:?}: expected the catalogue in its published order, got {listed:?}"
            );

            let bound_elsewhere = LOCALE_BOUND_BUILT_IN_SLOT_TYPES
                .iter()
                .filter(|(_, locale)| *locale != locale_id)
                .count();
            assert_eq!(
                listed.len(),
                BUILT_IN_SLOT_TYPES.len() - bound_elsewhere,
                "case {locale_id:?}: expected the catalogue minus {bound_elsewhere} entries \
                 published for another locale, got {} entries",
                listed.len()
            );
            for built_in in &listed {
                assert!(
                    is_published_built_in_slot_type(built_in.signature),
                    "case {locale_id:?}: expected every listed signature in the catalogue, got \
                     {:?}",
                    built_in.signature
                );
            }
        }
    }
}
