// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `all` filter key as a SEARCH of a secret's attributes,
//! driven over the wire through the multi-service router.
//!
//! The rule under test, from `Filter$Key` (this service's Smithy model): `all`
//! "[b]reaks the filter value string into words and then searches all attributes for
//! matches. Not case-sensitive." — so, unlike the keys the same member documents as a
//! "Prefix match", it finds a word wherever that word OCCURS in one of the attributes
//! it searches, inside a word of one included, and a secret is selected when every
//! word of one value is found. A caller holding a fragment of a generated name, of an
//! identifier or of a description — the console-style search, and the way a
//! create-if-absent flow looks for the secret it is about to create — is answered with
//! the secret that carries that fragment.
//!
//! The rows span the class the rule generalises: WHICH attribute carries the
//! occurrence (the name, the Region, the description, a tag key, a tag value), WHERE
//! in that attribute's word it sits (its start, inside it, its tail, the whole word),
//! the CASE each side is written in, how many WORDS one value carries and in which
//! order, whether the value is negated, and how many secrets the answer holds — none,
//! one and all three. The same selection is asserted through the other operation that
//! selects secrets by filter, `BatchGetSecretValue`, since the two share one matcher.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The harness is the crate's own: the emulator and the request path from
// `secret_client_request_token`, and the paginated `ListSecrets` walk from
// `secret_delete_metadata_and_filters`, so every suite that asserts which secrets a
// filter selects agrees on what walking a selection to its end means.
use crate::secret_client_request_token::{emulator, ok, text, with_staked_version};
use crate::secret_delete_metadata_and_filters::walked;

/// One secret of [`SECRETS`]: its name, the description it was created with when it has
/// one, and its one tag when it carries one.
type Seed = (
    &'static str,
    Option<&'static str>,
    Option<(&'static str, &'static str)>,
);

/// The secrets every table below searches.
///
/// The first carries the searched text INSIDE a word of its generated-looking name, the
/// shape a probe or a deployment builds a secret name in, and inside a word of its
/// description; the third carries it inside a word of a tag key and across the two words
/// of a tag value; the second carries none of it, so every row has a secret it must
/// leave out. All three share a name prefix, which is the text every one of them
/// carries.
const SECRETS: &[Seed] = &[
    (
        "occurs/payments-9fkDatabase42",
        Some("db=prod1 #ops"),
        Some(("owner", "platform-team")),
    ),
    ("occurs/reports-plain", Some("Quarterly reporting"), None),
    (
        "occurs/archive-box",
        None,
        Some(("retention", "cold storage")),
    ),
];

/// The three names, in the order a listing pages them in.
const PAYMENTS: &str = "occurs/payments-9fkDatabase42";
const REPORTS: &str = "occurs/reports-plain";
const ARCHIVE: &str = "occurs/archive-box";

/// An emulator holding [`SECRETS`], each with one stored value.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    for (name, description, tag) in SECRETS {
        let mut create = json!({"Name": name, "SecretString": "stored"});
        if let Some(description) = description {
            create["Description"] = json!(description);
        }
        if let Some((key, value)) = tag {
            create["Tags"] = json!([{"Key": key, "Value": value}]);
        }
        // A write that stores a value creates a version the caller has to name; see
        // `secret_client_request_token::with_staked_version`.
        let create = with_staked_version("CreateSecret", &create);
        ok(&router, "CreateSecret", &create, name).await;
    }
    router
}

/// Assert that one filter set selects exactly `expected`, in that order, walked to the
/// end of the selection.
async fn selects(router: &MultiServiceRouter, filters: &Value, expected: &[&str], case: &str) {
    let expected: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
    let (selected, _) = walked(router, filters, None, case).await;
    assert_eq!(
        selected, expected,
        "case {case:?}: the filters {filters} selected {selected:?}, expected {expected:?}"
    );
}

/// The names `BatchGetSecretValue` answers for one filter set, in the order it answers
/// them.
async fn batched(router: &MultiServiceRouter, filters: &Value, case: &str) -> Vec<String> {
    let answered = ok(
        router,
        "BatchGetSecretValue",
        &json!({"Filters": filters.clone()}),
        case,
    )
    .await;
    answered
        .get("SecretValues")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| text(entry, "Name", case))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn the_all_key_finds_a_word_wherever_it_occurs_in_an_attribute() {
    let router = seeded().await;
    // (the case, the filter value, the names it must select in name order)
    let rows: &[(&str, &str, &[&str])] = &[
        // Inside a word of the NAME: the characters of a generated suffix are part of
        // the attribute the caller searches.
        ("inside a word of the name", "Database", &[PAYMENTS]),
        (
            "inside a word of the name, searched in another case",
            "dataBASE",
            &[PAYMENTS],
        ),
        (
            "the whole word of the name the text sits in",
            "9fkDatabase42",
            &[PAYMENTS],
        ),
        (
            "a span inside a word of the name, starting and ending inside it",
            "kDataba",
            &[PAYMENTS],
        ),
        ("the tail of a word of the name", "ments", &[PAYMENTS]),
        // Inside a word of the DESCRIPTION, and a whole word of it.
        ("a whole word of the description", "prod1", &[PAYMENTS]),
        ("inside a word of the description", "rod", &[PAYMENTS]),
        ("the tail of a word of the description", "ops", &[PAYMENTS]),
        // Inside a tag KEY and a tag VALUE.
        ("inside a word of a tag key", "tenti", &[ARCHIVE]),
        ("the tail of a word of a tag value", "team", &[PAYMENTS]),
        (
            "two words of one tag value, written in the other order",
            "storage cold",
            &[ARCHIVE],
        ),
        // The REGION the secrets are held in is an attribute of each of them.
        ("inside the Region every secret is held in", "west", &[
            ARCHIVE, PAYMENTS, REPORTS,
        ]),
        // The shared name prefix, and words no one secret carries together.
        ("the name prefix all three share", "occurs", &[
            ARCHIVE, PAYMENTS, REPORTS,
        ]),
        (
            "two words no one secret carries together",
            "Database reporting",
            &[],
        ),
        ("a word no attribute carries", "zebra", &[]),
    ];

    for (case, value, expected) in rows {
        let filters = json!([{"Key": "all", "Values": [value]}]);
        selects(&router, &filters, expected, case).await;

        // The batched read selects by the SAME matcher, so it answers the same secrets
        // for the same filter.
        let answered = batched(&router, &filters, case).await;
        let wanted: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            answered, wanted,
            "case {case:?}: the batched read answered {answered:?} for {filters}, expected \
             {wanted:?}"
        );
    }
}

/// One row of the prefix-versus-search table: the case's label, the key that matches by
/// prefix, the value, what that key selects, and what the same value selects under `all`.
type PrefixRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

#[tokio::test]
async fn an_occurrence_the_all_key_finds_is_no_match_for_the_prefix_keys() {
    let router = seeded().await;
    // "description: Prefix match, not case-sensitive." / "name: Prefix match,
    // case-sensitive." / "tag-key: Prefix match, case-sensitive." / "tag-value: Prefix
    // match, case-sensitive." against "all: ... searches all attributes for matches."
    // (`Filter$Key`, this service's Smithy model): the rows run over the keys that
    // match by prefix, each with a value that OCCURS in the attribute that key searches
    // without starting it or any of its words.
    //
    // (the case, the prefix key, the value, what that key selects, what `all` selects)
    let rows: &[PrefixRow] = &[
        (
            "inside a word of the description",
            "description",
            "rod",
            &[],
            &[PAYMENTS],
        ),
        (
            "inside a word of the name",
            "name",
            "Database",
            &[],
            &[PAYMENTS],
        ),
        ("inside a word of a tag key", "tag-key", "tenti", &[], &[ARCHIVE]),
        (
            "the tail of a word of a tag value",
            "tag-value",
            "team",
            &[],
            &[PAYMENTS],
        ),
        (
            // A value that DOES start the attribute selects under either key: the two
            // rules differ only in what more the search finds.
            "the start of the description",
            "description",
            "db=prod",
            &[PAYMENTS],
            &[PAYMENTS],
        ),
    ];

    for (case, key, value, by_prefix, by_search) in rows {
        let prefixed = format!("{case}, under {key}");
        selects(
            &router,
            &json!([{"Key": key, "Values": [value]}]),
            by_prefix,
            &prefixed,
        )
        .await;

        let searched = format!("{case}, under all");
        selects(
            &router,
            &json!([{"Key": "all", "Values": [value]}]),
            by_search,
            &searched,
        )
        .await;
    }
}

#[tokio::test]
async fn a_negated_search_value_excludes_the_secrets_the_search_finds() {
    let router = seeded().await;
    // "You can prefix your search value with an exclamation mark (!) in order to
    // perform negation filters" (`Filter$Values`, this service's Smithy model): the
    // negated value excludes exactly the secrets the same value selects, including the
    // ones it only matches inside a word.
    //
    // (the case, the value as negated, the names left)
    let rows: &[(&str, &str, &[&str])] = &[
        ("inside a word of the name", "!Database", &[ARCHIVE, REPORTS]),
        ("inside a word of a tag key", "!tenti", &[PAYMENTS, REPORTS]),
        (
            "the prefix all three share",
            "!occurs",
            &[],
        ),
        (
            "a word no attribute carries",
            "!zebra",
            &[ARCHIVE, PAYMENTS, REPORTS],
        ),
    ];

    for (case, value, expected) in rows {
        let filters = json!([{"Key": "all", "Values": [value]}]);
        selects(&router, &filters, expected, case).await;
    }
}
