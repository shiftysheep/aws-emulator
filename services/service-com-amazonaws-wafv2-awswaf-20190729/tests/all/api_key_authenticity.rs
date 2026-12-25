// SPDX-License-Identifier: CC0-1.0

//! Which refusal an `APIKey` value earns when WAF cannot OPEN it, end to end over the
//! wire.
//!
//! `CreateAPIKey` answers "the generated, encrypted API key" and `GetDecryptedAPIKey`
//! "returns your API key in decrypted form", so the value a client holds IS the key's
//! record sealed. The RULE asserted here follows from that and from the two failure
//! classes the model declares for an operation taking a key
//! (`smithy_query(query="operation",operation="GetDecryptedAPIKey")` →
//! `WAFInvalidParameterException` and `WAFNonexistentItemException`, both client
//! errors at HTTP 400, which are not interchangeable): a value WAF cannot open as a
//! key it sealed is the INVALID PARAMETER, naming the rejected value and no field,
//! whatever any scope holds; the NONEXISTENT ITEM is only for a value that opens
//! cleanly yet names no key the scope asked holds. Which `Reason` the invalid
//! parameter carries follows the STEP the value failed at: a value WAF cannot read as
//! an envelope at all is the formatting sentence, an envelope it reads whose sealed
//! record does not authenticate is the one WAF words a value it read and did not
//! accept with.
//!
//! Each suite asserts that over a TABLE spanning the class rather than over one
//! request: a key altered at the front, an eighth in, a quarter in, in the middle, three
//! quarters in, seven eighths in and at the last character carrying whole bytes, and a key
//! with two of its characters transposed — each of those still a value of the width WAF
//! publishes a key at, so each is read as a blob — beside a key with one rendering group
//! cut out of the middle, one appended, a key carrying a character the rendering has no
//! place for and one cut to a width no rendering ever takes, which are not. Every row is a
//! value the model still accepts as an `APIKey`, and every row
//! runs on both operations that take a key, in both scopes. Against the second failure
//! class stand the key of another scope and a key already deleted.
//!
//! A refusal is a pure READ-SIDE rejection: the issued key keeps decrypting to its own
//! definition with the creation instant it was minted at, the scope keeps listing it
//! exactly once, and no altered value is ever listed.
//!
//! Every call goes through the router's front door, the same door an SDK uses; the
//! only direct calls into the crate are [`is_api_key_shaped`] and [`decrypt_api_key`],
//! used to assert which step each row fails at.

use serde_json::json;
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    decrypt_api_key, is_api_key_shaped, SCOPE_CLOUDFRONT, SCOPE_REGIONAL,
};

use crate::web_acl_lifecycle::Waf;

/// The operations under test, named once.
const CREATE: &str = "CreateAPIKey";
/// See [`CREATE`].
const DECRYPT: &str = "GetDecryptedAPIKey";
/// See [`CREATE`].
const DELETE: &str = "DeleteAPIKey";
/// The listing an altered value must never show up in.
const LIST: &str = "ListAPIKeys";

/// The longest value `APIKey` allows
/// (`smithy_query(query="shape",shape="APIKey")` → `length 1..2048`).
const MAX_API_KEY_LENGTH: usize = 2048;

/// The `ErrorReason` WAF carries for an envelope it reads whose sealed record does not
/// authenticate, as the recorded WAF responses word it — WAF's own wording,
/// grammatical slip included. Written out here rather than imported, so the table does
/// not restate the code under test.
const KEY_NOT_VALID_REASON: &str = "Your request in not valid.";

/// The `ErrorReason` WAF carries for a value it cannot read in the form an API key
/// takes at all, as the recorded WAF responses word it. See [`KEY_NOT_VALID_REASON`].
const KEY_FORMAT_REASON: &str = "The parameter contains formatting that is not valid.";

/// The sentence `WAFNonexistentItemException` carries, as recorded from WAF: no
/// variable part, so a value that names no key of the scope says only that. The shape
/// carries it in `Message`
/// (`smithy_query(query="shape",shape="WAFNonexistentItemException")`), not in the
/// `message` the parameter exception words its own refusal in.
const NONEXISTENT_ITEM_MESSAGE: &str =
    "AWS WAF couldn’t perform the operation because your resource doesn’t exist.";

/// How many characters base64 renders one whole group of three bytes as, which is the
/// unit a rendering can be cut or extended by and stay a rendering.
const RENDERING_GROUP: usize = 4;

/// The one width past a whole group no base64 rendering ever has: a single base64
/// character carries six bits, which is no byte.
const CHARACTERS_NO_RENDERING_ENDS_ON: usize = 1;

/// One altered value, and what the row is called in an assertion.
struct Altered {
    /// The case name.
    case: String,
    /// The value handed to the operations under test.
    value: String,
    /// `true` when the row is still a rendering WAF reads as an envelope, so its
    /// refusal is the one for a record that does not authenticate rather than the one
    /// for a value WAF cannot read as a key at all.
    rendered: bool,
}

/// Mint one key for `scope` over `token_domains`; the call must succeed and answer a
/// key value.
async fn mint(waf: &Waf, scope: &str, token_domains: &[&str], case: &str) -> String {
    let answered = waf
        .ok(
            CREATE,
            json!({ "Scope": scope, "TokenDomains": token_domains }),
        )
        .await;
    answered["APIKey"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a mint must answer an APIKey, got {answered}"))
        .to_string()
}

/// The key values `scope` lists, in the order the listing reports them.
async fn listed_keys(waf: &Waf, scope: &str) -> Vec<String> {
    let page = waf.ok(LIST, json!({ "Scope": scope })).await;
    page["APIKeySummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("scope {scope}: a listing must carry summaries, got {page}"))
        .iter()
        .map(|summary| summary["APIKey"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// `api_key` with the character at `at` replaced by a DIFFERENT one of the same
/// alphabet, so the altered value is as long as the key, carries the same characters
/// everywhere else and still satisfies `APIKey`'s own form.
fn with_character_replaced(api_key: &str, at: usize) -> String {
    let mut bytes = api_key.as_bytes().to_vec();
    let found = *bytes
        .get(at)
        .unwrap_or_else(|| panic!("a key of {} characters has no character {at}", api_key.len()));
    // Two characters of the key alphabet, so whichever one is already there the
    // replacement is the other.
    bytes[at] = if found == b'A' { b'B' } else { b'A' };
    String::from_utf8(bytes).unwrap_or_else(|error| panic!("the key alphabet is ASCII ({error})"))
}

/// Every way the rendering of `api_key` can be altered while staying a value the model
/// accepts as an `APIKey`, each row saying whether WAF still reads it as a blob.
///
/// The rows that stay blobs are altered only inside the groups of the value that carry
/// WHOLE bytes, so each still decodes to a blob of the one width a key is published at and
/// fails at the authentication of its record; the last group is left alone, because it is
/// the one the rendering pads out and a replacement there would be rejected for its padding
/// rather than for the record it seals. The rows that are no blob carry a character the
/// key's alphabet has no place for, or a width no key is published at — a group cut out, a
/// group appended, and a value cut to a width no rendering ever takes.
fn alterations(api_key: &str) -> Vec<Altered> {
    let length = api_key.len();
    // Every character before the value's LAST group: those groups carry whole bytes, so
    // replacing one leaves a value that still decodes at the key's own width.
    let whole = length.saturating_sub(RENDERING_GROUP) / RENDERING_GROUP * RENDERING_GROUP;
    let mut rows: Vec<Altered> = [
        ("the first character", 0),
        ("an eighth in", whole / 8),
        ("a quarter in", whole / 4),
        ("the middle character", whole / 2),
        ("three quarters in", whole * 3 / 4),
        ("seven eighths in", whole * 7 / 8),
        ("the last character carrying whole bytes", whole - 1),
    ]
    .into_iter()
    .map(|(case, at)| Altered {
        case: format!("one character replaced {case}"),
        value: with_character_replaced(api_key, at),
        rendered: true,
    })
    .collect();

    // Two characters traded, which alters no character and no length: a value carrying
    // exactly the key's own characters is still not the key.
    let (left, right) = (whole / 3, whole * 2 / 3);
    let mut transposed = api_key.as_bytes().to_vec();
    transposed.swap(left, right);
    if let Ok(value) = String::from_utf8(transposed) {
        if value != api_key {
            rows.push(Altered {
                case: "two characters transposed".to_string(),
                value,
                rendered: true,
            });
        }
    }

    // A whole group taken out of the middle and a whole group added at the end: each
    // leaves a value of a width no key is published at, so neither is a blob WAF reads.
    let cut_at = whole / 2 / RENDERING_GROUP * RENDERING_GROUP;
    rows.push(Altered {
        case: "a rendering group cut out of the middle".to_string(),
        value: format!(
            "{}{}",
            &api_key[..cut_at],
            &api_key[cut_at + RENDERING_GROUP..]
        ),
        rendered: false,
    });
    rows.push(Altered {
        case: "a rendering group appended".to_string(),
        // Every character of the added group is the alphabet's zero, so the group the
        // value grows by carries no bits the decoder rejects.
        value: format!("{api_key}AAAA"),
        rendered: false,
    });

    // And the rows WAF cannot read as a rendering at all: `-` is the URL-safe alphabet's
    // character for a value the standard one writes as `+`, so it has no place in a key,
    // and a width one character past a whole group is one no rendering takes, a single
    // character carrying six bits, which is no byte.
    let mut outside_alphabet = api_key.as_bytes().to_vec();
    outside_alphabet[whole / 2] = b'-';
    if let Ok(value) = String::from_utf8(outside_alphabet) {
        rows.push(Altered {
            case: "a character the key's alphabet has no place for".to_string(),
            value,
            rendered: false,
        });
    }
    let mut shortened = api_key.to_string();
    while shortened.len() % RENDERING_GROUP != CHARACTERS_NO_RENDERING_ENDS_ON {
        shortened.pop();
    }
    rows.push(Altered {
        case: "a width no rendering ever takes".to_string(),
        value: shortened,
        rendered: false,
    });
    rows
}

/// A value WAF cannot open as a key it sealed is the invalid parameter on every
/// operation that takes a key, naming the rejected value and no field — and the key it
/// was altered from is left exactly as it was.
#[tokio::test]
async fn an_api_key_the_service_cannot_open_is_the_invalid_parameter() {
    let waf = Waf::new();
    let issued = mint(
        &waf,
        SCOPE_REGIONAL,
        &["altered.example.com"],
        "the issued key",
    )
    .await;
    // The record the issued key reports before anything is altered: the refusals below
    // must leave it untouched, creation instant included.
    let before = waf
        .ok(DECRYPT, json!({ "Scope": SCOPE_REGIONAL, "APIKey": &issued }))
        .await;

    let altered = alterations(&issued);
    assert!(
        altered.iter().filter(|row| row.rendered).count() >= 7
            && altered.iter().filter(|row| !row.rendered).count() >= 4,
        "the table must span both steps a value can fail at, got {} rows",
        altered.len()
    );
    for row in &altered {
        let case = &row.case;
        let value = &row.value;
        assert!(
            value != &issued
                && (1..=MAX_API_KEY_LENGTH).contains(&value.len())
                && !value.chars().any(char::is_whitespace),
            "case {case:?}: the row must still satisfy APIKey's own form and differ \
             from the issued key, got {value:?}"
        );
        assert_eq!(
            is_api_key_shaped(value),
            row.rendered,
            "case {case:?}: the row must fail at the step it says it does"
        );
        assert!(
            decrypt_api_key(value).is_none(),
            "case {case:?}: the row must be a value the service cannot OPEN, got one \
             it decrypts"
        );
        // The sentence of the step the value failed at: a rendering WAF reads whose
        // record does not authenticate is a value WAF read and did not accept, and a
        // value it cannot read as a key at all is the formatting refusal.
        let reason = if row.rendered {
            KEY_NOT_VALID_REASON
        } else {
            KEY_FORMAT_REASON
        };

        // Both operations that take a key, and both scopes: the value is no key WAF
        // could open, whatever namespace it is addressed in.
        for operation in [DECRYPT, DELETE] {
            for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
                let case = format!("{case} on {operation} in {scope}");
                let body = waf
                    .refused(
                        operation,
                        json!({ "Scope": scope, "APIKey": value }),
                        "WAFInvalidParameterException",
                        &case,
                    )
                    .await;
                assert_eq!(
                    (
                        body["Parameter"].as_str(),
                        body["Field"].as_str(),
                        body["Reason"].as_str()
                    ),
                    (Some(value.as_str()), None, Some(reason)),
                    "case {case:?}: the refusal must name the rejected value and no \
                     field, got {body}"
                );
                assert_eq!(
                    body["message"].as_str().unwrap_or_default(),
                    format!("Error reason: {reason}, field: null, parameter: {value}"),
                    "case {case:?}: the refusal must read the way WAF words it, got \
                     {body}"
                );
                assert!(
                    body["TokenDomains"].is_null() && body["CreationTimestamp"].is_null(),
                    "case {case:?}: a refusal must carry no decrypted key, got {body}"
                );
            }
        }
    }

    // A pure read-side rejection: the issued key reports the same record it did before,
    // the scope lists it exactly once, and no altered value is listed.
    let after = waf
        .ok(DECRYPT, json!({ "Scope": SCOPE_REGIONAL, "APIKey": &issued }))
        .await;
    assert_eq!(
        after, before,
        "the issued key must keep decrypting to the record it was minted with, got \
         {after} after {before}"
    );
    let listed = listed_keys(&waf, SCOPE_REGIONAL).await;
    assert_eq!(
        listed,
        vec![issued.clone()],
        "the scope must still list the issued key exactly once, got {listed:?}"
    );
    for row in &altered {
        assert!(
            !listed.contains(&row.value),
            "case {:?}: an altered value must never be listed, got {listed:?}",
            row.case
        );
    }
}

/// The other class: a value that OPENS cleanly and names no key the scope holds is the
/// nonexistent item, on both operations — the key of another scope and a key already
/// deleted.
#[tokio::test]
async fn an_api_key_that_opens_but_names_no_key_is_the_nonexistent_item() {
    let waf = Waf::new();
    let issued = mint(
        &waf,
        SCOPE_REGIONAL,
        &["namespaced.example.com"],
        "the issued key",
    )
    .await;
    assert!(
        decrypt_api_key(&issued).is_some(),
        "the issued key must be one the service can OPEN, got {issued:?}"
    );

    // A scope is a namespace, so the key of one scope names no key of the other —
    // although it opens cleanly.
    for operation in [DECRYPT, DELETE] {
        let case = format!("{operation} on a key of {SCOPE_REGIONAL} in {SCOPE_CLOUDFRONT}");
        let body = waf
            .refused(
                operation,
                json!({ "Scope": SCOPE_CLOUDFRONT, "APIKey": &issued }),
                "WAFNonexistentItemException",
                &case,
            )
            .await;
        assert_eq!(
            body["Message"].as_str().unwrap_or_default(),
            NONEXISTENT_ITEM_MESSAGE,
            "case {case:?}: the refusal must carry WAF's own not-found sentence, got \
             {body}"
        );
        assert!(
            body["TokenDomains"].is_null() && body["Parameter"].is_null(),
            "case {case:?}: the nonexistent item names no parameter and no key, got \
             {body}"
        );
    }
    assert_eq!(
        listed_keys(&waf, SCOPE_REGIONAL).await,
        vec![issued.clone()],
        "a refusal in the other scope must leave the key where it was minted"
    );

    // A key that was deleted opens cleanly too, and names nothing any more.
    waf.ok(DELETE, json!({ "Scope": SCOPE_REGIONAL, "APIKey": &issued }))
        .await;
    for operation in [DECRYPT, DELETE] {
        let case = format!("{operation} on a deleted key");
        let body = waf
            .refused(
                operation,
                json!({ "Scope": SCOPE_REGIONAL, "APIKey": &issued }),
                "WAFNonexistentItemException",
                &case,
            )
            .await;
        assert_eq!(
            body["Message"].as_str().unwrap_or_default(),
            NONEXISTENT_ITEM_MESSAGE,
            "case {case:?}: the refusal must carry WAF's own not-found sentence, got \
             {body}"
        );
    }
    assert!(
        listed_keys(&waf, SCOPE_REGIONAL).await.is_empty(),
        "a deleted key must be gone from the scope's listing"
    );
}
