// SPDX-License-Identifier: CC0-1.0

//! How a BUSINESS CHAIN is identified, and the BusinessChain IDs a business-chain
//! filter may name.
//!
//! A `BusinessChain` is reported with an `Id` and a `Name` ("the Business Chain
//! Id", `BusinessChain`), and `SearchNearbyFilter$IncludeBusinessChains` /
//! `$ExcludeBusinessChains` name "the Business Chains associated with the place" by
//! either of them. Minting that id and matching a filter entry against it are two
//! halves of one rule, so they live together here — beside the Category IDs
//! (`super::categories`), the other dimension a place is filtered on by a named
//! vocabulary.
//!
//! Like those Category IDs, the chains are a register the service publishes rather
//! than free text the filter matches loosely: an entry naming no chain this service
//! knows names no chain at all, and is refused naming that entry instead of quietly
//! selecting nothing.
//!
//! The register is the published one: the BusinessChain IDs the place-filtering
//! guide lists ([`SUPPORTED_BUSINESS_CHAIN_IDS`]), together with every chain the
//! catalog itself reports under both forms a result hands out — the `Name` and the
//! `Id` derived from it ([`business_chain_id`]) — so a client feeding back an id it
//! was just handed is never refused by the filter that reported it. The register is
//! wider than the catalog: a supported id no seeded place carries is a chain with
//! no branches here, which a search answers with an empty list, while an id outside
//! it names nothing at all and is refused.

use super::*;

/// The `Id` this service reports for the business chain whose name is `name`:
/// the name with the space between its words written as `_`, which is the one
/// punctuation-free token a chain is identified by — `BusinessChain$Id` is "the
/// Business Chain Id" beside the `Name` it is derived from, so a chain named in
/// several words is identified by one word and a chain named in one is
/// identified by its name.
///
/// Minting an id and filtering on one go through this ONE function, as they do
/// for a food type ([`food_type_id`]): the id a result hands out has to be the id
/// a filter derives for the same name, or a client feeding back a reported `Id`
/// would filter on a token nothing compares against.
pub fn business_chain_id(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join("_")
}

impl PlaceRecord {
    /// Does this place belong to one of the named business chains (by id or by
    /// name)? A chain is reported with its name and the identifier derived from
    /// it ([`business_chain_id`]), so the one comparison accepts either reported
    /// form.
    pub fn has_business_chain(&self, chains: &[String]) -> bool {
        self.business_chains.iter().any(|chain| {
            let id = business_chain_id(chain);
            chains.iter().any(|wanted| {
                wanted.eq_ignore_ascii_case(chain) || wanted.eq_ignore_ascii_case(&id)
            })
        })
    }
}

/// Where a caller reads the supported BusinessChain IDs: the place-filtering
/// section of the service's own documentation, which the refusal below points at so
/// a client that sent an unsupported id can look the supported ones up.
pub const BUSINESS_CHAIN_IDS_DOC_URL: &str =
    "https://docs.aws.amazon.com/location/latest/developerguide/places-filtering.html#business-chains";

/// The model's path to the filter member an inclusion list of business chains
/// arrives on, spelled as the model spells it — which is how a refusal names it.
pub const INCLUDE_BUSINESS_CHAINS_MEMBER: &str = "Filter.IncludeBusinessChains";

/// See [`INCLUDE_BUSINESS_CHAINS_MEMBER`]: the exclusion half of the same
/// dimension.
pub const EXCLUDE_BUSINESS_CHAINS_MEMBER: &str = "Filter.ExcludeBusinessChains";

/// The inclusive bottom of one entry's modelled `@length`
/// (`FilterBusinessChainList`'s member targets a `SensitiveString` of `len
/// 1..100`), enforced here because the bound belongs to the ENTRY's shape rather
/// than to the list the boundary walk reads.
const BUSINESS_CHAIN_ENTRY_MIN: usize = 1;

/// The inclusive top of that same `@length`. See [`BUSINESS_CHAIN_ENTRY_MIN`].
const BUSINESS_CHAIN_ENTRY_MAX: usize = 100;

/// The `BusinessChain$Id` values this service supports: the ids a business-chain
/// filter admits beside the chains the catalog itself reports.
///
/// SOURCE: the supported BusinessChain IDs published in the place-filtering guide
/// ([`BUSINESS_CHAIN_IDS_DOC_URL`]) — the register the model itself does not carry.
/// An id is written as the guide writes it: one token per chain, with the space
/// between the words of a chain's name written as `_`, which is the same spelling
/// [`business_chain_id`] derives from a reported `Name`. Written out here rather
/// than taken from a crate, so this service adds no entry to the workspace's
/// dependency lock.
///
/// Compared without case ([`ComAmazonawsGeoplacesPlacesserviceState::is_supported_business_chain_id`]),
/// so an id a client writes in another case is the same id.
pub const SUPPORTED_BUSINESS_CHAIN_IDS: &[&str] = &[
    "&pizza",
    "03",
    "1-800-Flowers",
    "1_Stop",
    "1_Stop_Mart",
    "24_Hour_Fitness",
    "7-Eleven",
    "99_Cents_Only_Stores",
    "ACE_Hardware",
    "Albertsons",
    "Aldi",
    "Applebees",
    "Arbys",
    "AutoZone",
    "Avis",
    "BP",
    "Bank_of_America",
    "Baskin-Robbins",
    "Best_Buy",
    "Big_Lots",
    "Blue_Bottle_Coffee",
    "Burger_King",
    "CVS_Pharmacy",
    "Caribou_Coffee",
    "Chase",
    "Chevron",
    "Chick-fil-A",
    "Chipotle_Mexican_Grill",
    "Circle_K",
    "Citibank",
    "Compass_Coffee",
    "Costco",
    "Cracker_Barrel",
    "Dairy_Queen",
    "Dennys",
    "Dicks_Sporting_Goods",
    "Dollar_General",
    "Dollar_Tree",
    "Dominos",
    "Dunkin",
    "Enterprise",
    "Exxon",
    "Family_Dollar",
    "FedEx",
    "Five_Guys",
    "Food_Lion",
    "Fred_Meyer",
    "GameStop",
    "Great_Clips",
    "Gulf",
    "H-E-B",
    "Hampton_Inn",
    "Hardees",
    "Hertz",
    "Hilton",
    "Holiday_Inn",
    "Home_Depot",
    "Hyatt",
    "IHOP",
    "In-N-Out_Burger",
    "Jack_in_the_Box",
    "Jersey_Mikes",
    "Jimmy_Johns",
    "KFC",
    "Kroger",
    "Kwik_Trip",
    "LA_Fitness",
    "La_Quinta",
    "Little_Caesars",
    "Lowes",
    "Marathon",
    "Marriott",
    "McDonalds",
    "Meijer",
    "Michaels",
    "Motel_6",
    "Nordstrom",
    "OReilly_Auto_Parts",
    "Office_Depot",
    "Olive_Garden",
    "Outback_Steakhouse",
    "Panda_Express",
    "Panera_Bread",
    "Papa_Johns",
    "Peets_Coffee",
    "Petco",
    "PetSmart",
    "Pilot",
    "Pizza_Hut",
    "Planet_Fitness",
    "Popeyes",
    "Publix",
    "QuikTrip",
    "Rite_Aid",
    "Ross_Dress_for_Less",
    "Safeway",
    "Sams_Club",
    "Sheetz",
    "Shell",
    "Sherwin-Williams",
    "Sonic_Drive-In",
    "Speedway",
    "Sprouts_Farmers_Market",
    "Staples",
    "Starbucks",
    "Subway",
    "Sunoco",
    "Super_8",
    "T-Mobile",
    "TJ_Maxx",
    "Taco_Bell",
    "Target",
    "Texaco",
    "The_UPS_Store",
    "Tim_Hortons",
    "Trader_Joes",
    "Travelodge",
    "Valero",
    "Verizon",
    "Vons",
    "Waffle_House",
    "Walgreens",
    "Walmart",
    "Wawa",
    "Wells_Fargo",
    "Wendys",
    "Whataburger",
    "Whole_Foods_Market",
    "Winn-Dixie",
    "Zaxbys",
];

/// The refusal a business-chain filter earns for entries that name no supported
/// BusinessChain ID: the member at fault, the offending entries as the request
/// wrote them, and where the supported ids are published.
pub fn invalid_business_chain_ids(member: &str, entries: &[String]) -> String {
    member_rule(
        member,
        &format!(
            "contains the following entries that are invalid BusinessChain IDs: \
             {}. For more information about the list of supported BusinessChain \
             IDs, see {BUSINESS_CHAIN_IDS_DOC_URL}",
            entries.join(", ")
        ),
    )
}

impl ComAmazonawsGeoplacesPlacesserviceState {
    /// Is `entry` one of the BusinessChain IDs this service supports?
    ///
    /// The published register ([`SUPPORTED_BUSINESS_CHAIN_IDS`]) and the chains the
    /// catalog itself reports, compared without case and against both reported
    /// forms — the way a chain filter matches a record's own chain
    /// ([`PlaceRecord::has_business_chain`]): a value this answers for is a value
    /// the filter can go on to select places with.
    pub fn is_supported_business_chain_id(&self, entry: &str) -> bool {
        SUPPORTED_BUSINESS_CHAIN_IDS
            .iter()
            .any(|supported| entry.eq_ignore_ascii_case(supported))
            || self.places.iter().any(|place| {
                place.business_chains.iter().any(|chain| {
                    entry.eq_ignore_ascii_case(chain)
                        || entry.eq_ignore_ascii_case(&business_chain_id(chain))
                })
            })
    }

    /// Refuse a business-chain filter naming any id this service does not support,
    /// naming every offending entry in the order the request wrote them.
    ///
    /// An entry is read against its own modelled bounds FIRST: `@length` belongs to
    /// the entry's shape (`FilterBusinessChainList`'s member is `len 1..100`), so an
    /// entry outside it broke that bound rather than the register, and the refusal
    /// names the offending ELEMENT by its zero-based position — the one pointer a
    /// caller has back at the entry it sent.
    ///
    /// An absent or empty list constrains nothing and so names no id to check
    /// ([`non_empty`]).
    pub fn check_business_chain_ids(
        &self,
        member: &str,
        entries: Option<&[String]>,
    ) -> Result<(), ValidationException> {
        let Some(entries) = non_empty(entries) else {
            return Ok(());
        };
        for (position, entry) in entries.iter().enumerate() {
            let length = entry.chars().count();
            if (BUSINESS_CHAIN_ENTRY_MIN..=BUSINESS_CHAIN_ENTRY_MAX).contains(&length) {
                continue;
            }
            let element = format!("{member}[{position}]");
            let message = if length < BUSINESS_CHAIN_ENTRY_MIN {
                must_be_at_least_long(&element, BUSINESS_CHAIN_ENTRY_MIN as i64)
            } else {
                must_be_at_most_long(&element, BUSINESS_CHAIN_ENTRY_MAX as i64)
            };
            return Err(validation_exception(
                REASON_FIELD_VALIDATION_FAILED,
                &element,
                message,
            ));
        }
        let invalid: Vec<String> = entries
            .iter()
            .filter(|entry| !self.is_supported_business_chain_id(entry))
            .cloned()
            .collect();
        if invalid.is_empty() {
            return Ok(());
        }
        Err(validation_exception(
            REASON_FIELD_VALIDATION_FAILED,
            member,
            invalid_business_chain_ids(member, &invalid),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every chain the seeded catalog reports is supported under BOTH forms a
    /// result hands out, so a client that feeds back an id or a name it was just
    /// handed is never refused by the filter that reported it.
    #[test]
    fn every_reported_chain_is_supported_under_both_forms() {
        let state = ComAmazonawsGeoplacesPlacesserviceState::default();
        let mut seen = 0_usize;
        for place in &state.places {
            for chain in &place.business_chains {
                seen += 1;
                for form in [chain.clone(), business_chain_id(chain)] {
                    assert!(
                        state.is_supported_business_chain_id(&form),
                        "case {}: the catalog reports the chain {form:?}, which a \
                         chain filter must then accept",
                        place.title
                    );
                }
            }
        }
        assert!(
            seen > 0,
            "case coverage: the catalog must carry business chains for the rule to \
             mean anything, got {seen}"
        );
    }

    /// The register is WIDER than the catalog: a published id no seeded place
    /// carries is supported, so a filter naming it is answered with the places it
    /// selects (none) rather than refused.
    #[test]
    fn a_published_id_the_catalog_carries_no_place_for_is_supported() {
        let state = ComAmazonawsGeoplacesPlacesserviceState::default();
        let carried: Vec<String> = state
            .places
            .iter()
            .flat_map(|place| place.business_chains.iter().cloned())
            .collect();
        let mut beyond = 0_usize;
        for supported in SUPPORTED_BUSINESS_CHAIN_IDS {
            assert!(
                state.is_supported_business_chain_id(supported),
                "case {supported}: a published id must be supported"
            );
            // The same id written in another case is the same id.
            assert!(
                state.is_supported_business_chain_id(&supported.to_uppercase()),
                "case {supported}: an id is compared without case"
            );
            if !carried
                .iter()
                .any(|chain| business_chain_id(chain).eq_ignore_ascii_case(supported))
            {
                beyond += 1;
            }
        }
        assert!(
            beyond > 0,
            "case coverage: the register must hold ids the catalog carries no place \
             for, got {beyond}"
        );
    }

    /// An entry naming no chain the catalog reports is refused, whatever its
    /// length, and the refusal names every offending entry and the member it
    /// arrived on.
    #[test]
    fn an_entry_outside_the_register_is_refused() {
        let state = ComAmazonawsGeoplacesPlacesserviceState::default();
        // Spans the modeled `FilterBusinessChainList` member bounds (`len 1..100`)
        // and the shapes an unlisted entry can take: shortest, longest, a chain
        // name with its separator spelled another way, and plain prose.
        let unlisted = [
            "a".to_string(),
            "z".repeat(100),
            "Not_A_Listed_Chain".to_string(),
            "star bucks".to_string(),
        ];
        for entry in &unlisted {
            assert!(
                !state.is_supported_business_chain_id(entry),
                "case {entry:?}: expected an entry outside the register to be \
                 unsupported"
            );
            let refusal = state
                .check_business_chain_ids(
                    INCLUDE_BUSINESS_CHAINS_MEMBER,
                    Some(std::slice::from_ref(entry)),
                )
                .expect_err("case: an unlisted entry must be refused");
            assert_eq!(
                refusal.message,
                invalid_business_chain_ids(
                    INCLUDE_BUSINESS_CHAINS_MEMBER,
                    std::slice::from_ref(entry)
                ),
                "case {entry:?}: expected the invalid-ids rule, got {:?}",
                refusal.message
            );
            assert_eq!(
                refusal.reason, REASON_FIELD_VALIDATION_FAILED,
                "case {entry:?}: expected a field-level reason, got {:?}",
                refusal.reason
            );
        }
        // An absent or empty list names no id at all.
        for empty in [None, Some(&[][..])] {
            assert!(
                state
                    .check_business_chain_ids(INCLUDE_BUSINESS_CHAINS_MEMBER, empty)
                    .is_ok(),
                "case {empty:?}: an empty filter names no id to check"
            );
        }
    }

    /// An entry outside the modelled length of ONE entry is refused on that bound
    /// rather than on the register, and the refusal names the offending element by
    /// its zero-based position.
    ///
    /// The rows are both ends of the bound and a step past each, written into both
    /// positions of a two-entry list so the position reported is the entry's own.
    #[test]
    fn an_entry_outside_its_modelled_length_is_refused_on_that_bound() {
        let state = ComAmazonawsGeoplacesPlacesserviceState::default();
        let listed = state
            .places
            .iter()
            .find_map(|place| place.business_chains.first().cloned())
            .expect("the catalog reports a business chain");
        for (case, entry, floor_broken) in [
            ("empty", String::new(), true),
            (
                "one-past-the-ceiling",
                "z".repeat(BUSINESS_CHAIN_ENTRY_MAX + 1),
                false,
            ),
            (
                "far-past-the-ceiling",
                "z".repeat(BUSINESS_CHAIN_ENTRY_MAX * 3),
                false,
            ),
        ] {
            for position in 0..2 {
                let mut entries = vec![listed.clone(), listed.clone()];
                entries[position] = entry.clone();
                let refusal = state
                    .check_business_chain_ids(INCLUDE_BUSINESS_CHAINS_MEMBER, Some(&entries))
                    .expect_err("case: an entry outside the bound must be refused");
                let element = format!("{INCLUDE_BUSINESS_CHAINS_MEMBER}[{position}]");
                let expected = if floor_broken {
                    must_be_at_least_long(&element, BUSINESS_CHAIN_ENTRY_MIN as i64)
                } else {
                    must_be_at_most_long(&element, BUSINESS_CHAIN_ENTRY_MAX as i64)
                };
                assert_eq!(
                    refusal.message, expected,
                    "case {case}-{position}: expected the length rule for the element, \
                     got {:?}",
                    refusal.message
                );
                assert_eq!(
                    refusal
                        .field_list
                        .iter()
                        .map(|field| field.name.clone())
                        .collect::<Vec<_>>(),
                    vec![element.clone()],
                    "case {case}-{position}: expected the field list to name the \
                     offending element"
                );
            }
        }
        // An entry AT either end of the bound is read against the register instead.
        for (case, entry) in [
            ("at-the-floor", "z".to_string()),
            ("at-the-ceiling", "z".repeat(BUSINESS_CHAIN_ENTRY_MAX)),
        ] {
            let refusal = state
                .check_business_chain_ids(
                    INCLUDE_BUSINESS_CHAINS_MEMBER,
                    Some(std::slice::from_ref(&entry)),
                )
                .expect_err("case: an unlisted entry must be refused");
            assert_eq!(
                refusal.message,
                invalid_business_chain_ids(
                    INCLUDE_BUSINESS_CHAINS_MEMBER,
                    std::slice::from_ref(&entry)
                ),
                "case {case}: an entry inside the bound is read against the register, \
                 got {:?}",
                refusal.message
            );
        }
    }
}
