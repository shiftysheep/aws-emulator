// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the UNIT a `ListSecrets` text filter matches, driven over
//! the wire through the multi-service router.
//!
//! The rule under test, from `Filter$Key` (this service's Smithy model, which states
//! the matching rule of every key a filter may carry): the two keys that search text
//! differ in WHAT finding a word is. `description` is a "Prefix match, not
//! case-sensitive", so a value selects a secret when the description, or any WORD of
//! it, STARTS with it, and not when the value merely sits inside a word of it — a
//! description is a sentence, and the word is the unit a prefix search of one selects
//! by. `all` is documented not as a prefix match but as a search — it "[b]reaks the
//! filter value string into words and then searches all attributes for matches. Not
//! case-sensitive." — so each of its words selects a secret wherever that word OCCURS
//! in an attribute, inside a word of one included.
//!
//! That distinction is what a client searching a filtered listing depends on: the
//! secrets below share a name prefix whose one word embeds `db`, `web` and `data`
//! away from any word boundary — the shape of the unique prefix a client scopes its
//! own secrets by — so those three queries reach every secret of the scope under
//! `all`, while the same characters inside a description's word reach none under
//! `description`.
//!
//! Every test is a TABLE over the class the rule generalises: the filter key, which
//! attribute carries the match (name, description, tag key, tag value), where in the
//! attribute's word the value sits (its start, its middle, its end), the case each
//! side is written in, how many words one value carries, and how many secrets the
//! answer holds — none, one, two and all three.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The harness is the crate's own: the emulator and the request path from
// `secret_client_request_token`, and the paginated `ListSecrets` walk from
// `secret_delete_metadata_and_filters`, so every suite that asserts which secrets a
// filter selects agrees on what walking a selection to its end means.
use crate::secret_client_request_token::{emulator, ok, with_staked_version};
use crate::secret_delete_metadata_and_filters::walked;

/// The name prefix every secret below shares, which is what a scoping `name` filter
/// selects them all by.
///
/// Its second word — the shape of the unique suffix a client builds such a prefix
/// from — carries `db`, `web` and `data` inside itself and at no word boundary, so a
/// query for one of those words under `all` reaches every secret of the scope through
/// this prefix, whichever secret carries that word as a word of its own.
const SCOPE: &str = "boundary/x9dbwebdata5";

/// The secrets every table below searches: the scope's three secrets, two of them
/// described, two of them tagged with one shared tag key, and one carrying no
/// description at all.
const SECRETS: &[Seed] = &[
    (
        "boundary/x9dbwebdata5-app-1",
        Some("Payment gateway credentials"),
        Some(("boundary-tier", "web")),
    ),
    (
        "boundary/x9dbwebdata5-app-2",
        Some("reporting Database login"),
        None,
    ),
    (
        "boundary/x9dbwebdata5-db-1",
        None,
        Some(("boundary-tier", "data")),
    ),
];

/// One secret of [`SECRETS`]: its name, the description it was created with when it
/// has one, and its one tag when it carries one.
type Seed = (
    &'static str,
    Option<&'static str>,
    Option<(&'static str, &'static str)>,
);

/// The three names, in the order a listing pages them in.
const APP_1: &str = "boundary/x9dbwebdata5-app-1";
const APP_2: &str = "boundary/x9dbwebdata5-app-2";
const DB_1: &str = "boundary/x9dbwebdata5-db-1";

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

/// Assert that one filter set selects exactly `expected`, in that order, walked to
/// the end of the selection.
async fn selects(router: &MultiServiceRouter, filters: &Value, expected: &[&str], case: &str) {
    let expected: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
    let (selected, _) = walked(router, filters, None, case).await;
    assert_eq!(
        selected, expected,
        "case {case:?}: the filters {filters} selected {selected:?}, expected {expected:?}"
    );
}

#[tokio::test]
async fn a_description_filter_matches_a_word_by_prefix_where_all_searches_inside_one() {
    let router = seeded().await;
    // The rows run over the two keys `Filter$Key` documents as searching text, over
    // the attribute that carries the match, over where the value sits in that
    // attribute's word (its start, its middle, its end), over the case each side is
    // written in, over how many words one value carries, and over how many secrets
    // the answer holds.
    //
    // (the case, the filter key, its value, the names it must select in name order)
    let rows: &[(&str, &str, &str, &[&str])] = &[
        ("description, the first word", "description", "Payment", &[APP_1]),
        (
            "description, the first word in another case",
            "description",
            "payment",
            &[APP_1],
        ),
        ("description, a later word", "description", "gateway", &[APP_1]),
        (
            "description, a later word upper-cased",
            "description",
            "DATABASE",
            &[APP_2],
        ),
        (
            "description, a prefix of a later word",
            "description",
            "cred",
            &[APP_1],
        ),
        (
            "description, the tail of a word rather than its prefix",
            "description",
            "ateway",
            &[],
        ),
        (
            "description, the middle of a word rather than its prefix",
            "description",
            "atabas",
            &[],
        ),
        ("description, a word nothing describes", "description", "absent", &[]),
        ("all, a description word", "all", "gateway", &[APP_1]),
        ("all, a description word upper-cased", "all", "GATEWAY", &[APP_1]),
        // The same three values the `description` rows above find nothing with, which
        // is what tells the prefix match from the search: `web`, `data` and `db` each
        // sit inside the word of the shared name prefix as well as in one secret's own
        // tag or description, so under `all` they reach the whole scope.
        (
            "all, a tag value the scope embeds",
            "all",
            "web",
            &[APP_1, APP_2, DB_1],
        ),
        (
            "all, a description word and a tag value the scope embeds",
            "all",
            "data",
            &[APP_1, APP_2, DB_1],
        ),
        (
            "all, a word of a hyphenated name the scope embeds",
            "all",
            "db",
            &[APP_1, APP_2, DB_1],
        ),
        (
            "all, a whole hyphenated tag key, its words ANDed",
            "all",
            "boundary-tier",
            &[APP_1, DB_1],
        ),
        (
            "all, one word of a hyphenated tag key",
            "all",
            "tier",
            &[APP_1, DB_1],
        ),
        (
            "all, a word no attribute of the scope carries",
            "all",
            "absent",
            &[],
        ),
        (
            "all, two words no secret carries together",
            "all",
            "payment login",
            &[],
        ),
        (
            "all, the whole word of the shared name prefix",
            "all",
            "x9dbwebdata5",
            &[APP_1, APP_2, DB_1],
        ),
        (
            "all, a prefix of the word of the shared name prefix",
            "all",
            "x9db",
            &[APP_1, APP_2, DB_1],
        ),
        (
            "all, the tail of the word of the shared name prefix",
            "all",
            "9dbwebdata5",
            &[APP_1, APP_2, DB_1],
        ),
        (
            "all, the middle of the word of the shared name prefix",
            "all",
            "ebdat",
            &[APP_1, APP_2, DB_1],
        ),
    ];

    for (case, key, value, expected) in rows {
        let filters = json!([{"Key": key, "Values": [value]}]);
        selects(&router, &filters, expected, case).await;

        // The same text filter beside a scoping `name` filter every one of these
        // secrets satisfies selects the same set, since separate filters are ANDed —
        // which is how a caller searches inside a prefix of its own.
        let scoped = json!([
            {"Key": "name", "Values": [SCOPE]},
            {"Key": key, "Values": [value]},
        ]);
        let scoped_case = format!("{case}, scoped by name");
        selects(&router, &scoped, expected, &scoped_case).await;
    }
}

#[tokio::test]
async fn a_scoping_name_filter_is_anded_with_a_text_filter_and_stays_case_sensitive() {
    let router = seeded().await;
    // "name: Prefix match, case-sensitive." against "description: Prefix match, not
    // case-sensitive." (`Filter$Key`, this service's Smithy model): the rows run over
    // the case the scoping value is written in and over the text filter beside it, so
    // only the scope written as the names store it selects anything at all.
    //
    // (the case, the scoping `name` value, the text key, its value, what is selected)
    let rows: &[(&str, &str, &str, &str, &[&str])] = &[
        (
            "the scope as the names store it",
            SCOPE,
            "description",
            "Payment",
            &[APP_1],
        ),
        (
            "the scope upper-cased, which no name starts with",
            "BOUNDARY/X9DBWEBDATA5",
            "description",
            "Payment",
            &[],
        ),
        (
            "the scope with one letter upper-cased",
            "Boundary/x9dbwebdata5",
            "all",
            "gateway",
            &[],
        ),
        (
            "the scope as stored, beside an `all` filter",
            SCOPE,
            "all",
            "gateway",
            &[APP_1],
        ),
        (
            "the scope as stored, beside a text filter every secret in it holds for",
            SCOPE,
            "all",
            "x9db",
            &[APP_1, APP_2, DB_1],
        ),
    ];

    for (case, scope, key, value, expected) in rows {
        let filters = json!([
            {"Key": "name", "Values": [scope]},
            {"Key": key, "Values": [value]},
        ]);
        selects(&router, &filters, expected, case).await;
    }
}
