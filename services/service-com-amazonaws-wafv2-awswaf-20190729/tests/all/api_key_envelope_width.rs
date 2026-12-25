// SPDX-License-Identifier: CC0-1.0

//! What a published `APIKey` is WIDE BY, end to end over the wire.
//!
//! `CreateAPIKey` answers "the generated, encrypted API key" and the key "contains a set
//! of token domains" a caller can "check" by decrypting it
//! (`smithy_query(query="operation",operation="CreateAPIKey")`,
//! `smithy_query(query="doc",shape="APIKeySummary",member="APIKey")`), so the value is
//! that definition sealed. `APIKey` itself fixes only `length 1..2048` and `pattern \S`
//! (`smithy_query(query="shape",shape="APIKey")`).
//!
//! The RULE asserted here is the width that leaves: WAF publishes a key as the CIPHERTEXT
//! BLOB its key data is sealed as — the data WAF bounds by the key service's own
//! data-length quota, which is the resource limit its recorded refusal of an over-large
//! definition names (`API_KEY_DATA_BYTES_QUOTA`) — so every key is published at ONE width
//! (`API_KEY_RENDERED_LEN`), whatever definition it carries. The width is the sealing's own
//! fixed parts over the whole data budget one key has, so it is far wider than the
//! definition sealed inside it and tells a holder of a key NOTHING about that definition:
//! not which scope it lives in, not how many token domains it names, and not how long they
//! are.
//!
//! The sibling suite `crate::api_key_published_encoding` asserts the ALPHABET a key is
//! published over and `crate::api_key_token_form` that the value decrypts back to its own
//! definition; this one asserts the width, over a TABLE spanning what the width has to be
//! independent OF: how many domains a definition names (one to the documented maximum of
//! five), how long each is (the shortest `TokenDomain` allows, widths between, and the
//! longest one key's data carries) and which scope the key lives in.

use serde_json::json;
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    api_key_data_bytes, API_KEY_ENVELOPE_LEN, API_KEY_ENVELOPE_OVERHEAD_LEN, API_KEY_RENDERED_LEN,
    MAX_API_KEYS_PER_SCOPE, MAX_API_KEY_DATA_BYTES, MAX_TOKEN_DOMAINS_PER_API_KEY,
    SCOPE_CLOUDFRONT, SCOPE_REGIONAL,
};

use crate::web_acl_lifecycle::Waf;

/// The longest value `TokenDomain` allows
/// (`smithy_query(query="shape",shape="TokenDomain")` → `length 1..253`, pattern
/// `^[\w\.\-/]+$`).
const MAX_TOKEN_DOMAIN_LENGTH: usize = 253;

/// The shortest it allows; see [`MAX_TOKEN_DOMAIN_LENGTH`].
const MIN_TOKEN_DOMAIN_LENGTH: usize = 1;

/// The longest a SINGLE token domain can be and still be a whole key's definition: one
/// key's data bound (`MAX_API_KEY_DATA_BYTES`) less the data a definition naming no domain
/// already takes, which is narrower than [`MAX_TOKEN_DOMAIN_LENGTH`] — a key carries only
/// as much data as its sealing seals — so the narrower of the two is what a single domain
/// is minted up to.
fn widest_single_domain() -> usize {
    (MAX_API_KEY_DATA_BYTES - api_key_data_bytes(&[])).min(MAX_TOKEN_DOMAIN_LENGTH)
}

/// One definition a key is minted over: what the row is called, the scope it lives in
/// and the token domains it names.
struct Definition {
    case: String,
    scope: &'static str,
    domains: Vec<String>,
}

/// A domain of exactly `width` characters within `TokenDomain`'s own pattern, distinct
/// per `label` so two rows are two definitions.
fn domain_of_width(label: &str, width: usize) -> String {
    let mut domain = format!("{label}{width}");
    domain.truncate(width);
    format!("{domain}{}", "d".repeat(width.saturating_sub(domain.len())))
}

/// The bytes the key `api_key` carries, read back through the rendering a key is handed
/// out in (RFC 4648 section 4, the standard base64 alphabet, padded).
fn carried_bytes(api_key: &str, case: &str) -> usize {
    use base64::Engine as _;

    base64::engine::general_purpose::STANDARD
        .decode(api_key)
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: a key must be a padded standard-base64 value, got \
                 {api_key:?} ({error})"
            )
        })
        .len()
}

/// One `CreateAPIKey`, as a 200, answering the key it published.
async fn mint(waf: &Waf, definition: &Definition) -> String {
    let answered = waf
        .ok(
            "CreateAPIKey",
            json!({ "Scope": definition.scope, "TokenDomains": definition.domains }),
        )
        .await;
    answered["APIKey"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the mint must answer an APIKey, got {answered}",
                definition.case
            )
        })
        .to_string()
}

/// One row per domain WIDTH: a definition of one domain, spanning the bounds it is minted
/// between and widths in between them.
fn width_rows() -> Vec<Definition> {
    [
        MIN_TOKEN_DOMAIN_LENGTH,
        2,
        23,
        97,
        widest_single_domain(),
    ]
    .into_iter()
    .map(|width| Definition {
        case: format!("a single domain of {width} characters"),
        scope: SCOPE_REGIONAL,
        domains: vec![domain_of_width("w", width)],
    })
    .collect()
}

/// One row per domain COUNT, from one domain to the documented maximum of five, plus the
/// other scope — so a row differs from its neighbour in how many domains it names and in
/// which namespace the key lives.
fn count_rows() -> Vec<Definition> {
    let mut rows: Vec<Definition> = (1..=MAX_TOKEN_DOMAINS_PER_API_KEY)
        .map(|count| Definition {
            case: format!("{count} domain(s)"),
            scope: SCOPE_CLOUDFRONT,
            domains: (0..count)
                .map(|index| format!("c{count}-host{index}.example.com"))
                .collect(),
        })
        .collect();
    rows.push(Definition {
        case: "the longest domain one key's data carries, in the other scope".to_string(),
        scope: SCOPE_CLOUDFRONT,
        domains: vec![domain_of_width("x", widest_single_domain())],
    });
    rows
}

/// RULE: every published key is the same width — the sealing's fixed parts over the whole
/// data budget one key has — however many token domains its definition names, however long
/// they are and whichever scope it lives in.
#[tokio::test]
async fn every_published_key_is_the_one_width_a_key_is_published_at() {
    let rows: Vec<Definition> = width_rows().into_iter().chain(count_rows()).collect();
    // A scope holds at most this many keys, so the table stays inside the bound a mint
    // is refused past.
    for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
        let minted = rows.iter().filter(|row| row.scope == scope).count();
        assert!(
            minted <= MAX_API_KEYS_PER_SCOPE,
            "the table must stay within {MAX_API_KEYS_PER_SCOPE} keys per scope, got \
             {minted} in {scope}"
        );
    }

    let waf = Waf::new();
    for definition in &rows {
        let case = definition.case.clone();
        let defined: usize = definition.domains.iter().map(String::len).sum();
        let api_key = mint(&waf, definition).await;

        assert_eq!(
            api_key.len(),
            API_KEY_RENDERED_LEN,
            "case {case:?}: a key is published at {API_KEY_RENDERED_LEN} characters, got \
             {} in {api_key:?}",
            api_key.len()
        );
        let carried = carried_bytes(&api_key, &case);
        assert_eq!(
            carried, API_KEY_ENVELOPE_LEN,
            "case {case:?}: a key must carry {API_KEY_ENVELOPE_LEN} bytes — the whole data \
             budget of a key beside the {API_KEY_ENVELOPE_OVERHEAD_LEN} bytes of sealing — \
             got {carried} in {api_key:?}"
        );
        // Far wider than the definition it carries, which is what says the width is the
        // budget's and not the definition's.
        assert!(
            carried > API_KEY_ENVELOPE_OVERHEAD_LEN + defined,
            "case {case:?}: a key must be wider than its {defined} characters of definition \
             beside the {API_KEY_ENVELOPE_OVERHEAD_LEN} bytes of sealing, got {carried} bytes"
        );
    }
}

/// RULE, stated as the invariant behind it: two definitions that differ in how many bytes
/// they define — in either scope — mint keys of exactly the SAME width, so the width a
/// client is handed discloses nothing about the definition sealed inside the key.
#[tokio::test]
async fn definitions_of_different_widths_mint_keys_of_one_width() {
    let waf = Waf::new();
    let rows = [
        (
            "one domain of 1 character, REGIONAL",
            SCOPE_REGIONAL,
            vec![domain_of_width("a", MIN_TOKEN_DOMAIN_LENGTH)],
        ),
        (
            "one domain of 23 characters, REGIONAL",
            SCOPE_REGIONAL,
            vec![domain_of_width("b", 23)],
        ),
        (
            "the widest single domain, REGIONAL",
            SCOPE_REGIONAL,
            vec![domain_of_width("c", widest_single_domain())],
        ),
        (
            "five domains, CLOUDFRONT",
            SCOPE_CLOUDFRONT,
            (0..MAX_TOKEN_DOMAINS_PER_API_KEY)
                .map(|index| format!("five{index}.example.com"))
                .collect(),
        ),
        (
            "one domain of 2 characters, CLOUDFRONT",
            SCOPE_CLOUDFRONT,
            vec![domain_of_width("e", 2)],
        ),
    ];
    let mut widths: Vec<(String, usize, usize)> = Vec::new();
    for (case, scope, domains) in rows {
        let defined: usize = domains.iter().map(String::len).sum();
        let definition = Definition {
            case: case.to_string(),
            scope,
            domains,
        };
        let api_key = mint(&waf, &definition).await;
        widths.push((case.to_string(), defined, api_key.len()));
    }
    // The table really does span definitions of different widths, which is what makes the
    // equality below a rule and not an accident of one row.
    let spanned: std::collections::BTreeSet<usize> =
        widths.iter().map(|(_, defined, _)| *defined).collect();
    assert!(
        spanned.len() > 1,
        "the table must span definitions of different widths, got {spanned:?}"
    );
    for (case, defined, width) in &widths {
        assert_eq!(
            *width, API_KEY_RENDERED_LEN,
            "case {case:?}: a definition of {defined} characters must mint a key of the one \
             published width {API_KEY_RENDERED_LEN}, got {width}"
        );
    }
}
