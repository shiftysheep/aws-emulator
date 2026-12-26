// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListBuiltInSlotTypes`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the modelled constraints and the error envelopes are
//! exercised exactly as a client sees them. The harness is the other suites', reused rather
//! than copied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * the listing of a locale holds exactly the built-in slot types Amazon Lex publishes for
//!   that locale, each reported under the signature it is published as AND with the
//!   description published beside it, and the response names the locale it listed;
//! * the listing serves the catalogue in the order Amazon Lex publishes it in where the
//!   request names no sort, and ordered by the signature itself — ascending or descending as
//!   asked — where `sortBy` names that attribute, bounded by the modelled page size, with
//!   `nextToken` resuming whichever total order the request chose;
//! * a locale, sort attribute, sort order or token this operation does not accept is refused
//!   with the modelled `ValidationException`.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, error_code, member, text};

/// `ListBuiltInSlotTypes` is a POST on the locale's built-in slot types; `body` carries the
/// sort and paging members.
async fn list(router: &MultiServiceRouter, locale_id: &str, body: Value) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/builtins/locales/{locale_id}/slottypes"),
        Some(body),
    )
    .await
}

/// The signatures of a listing, in the order the response put them.
fn listed_signatures(response: &Value) -> Vec<String> {
    member(response, "builtInSlotTypeSummaries")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| text(entry, "slotTypeSignature"))
                .collect()
        })
        .unwrap_or_default()
}

/// The signature and description of each entry of a listing, in the order the response put
/// them.
fn listed_entries(response: &Value) -> Vec<(String, Value)> {
    member(response, "builtInSlotTypeSummaries")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        text(entry, "slotTypeSignature"),
                        member(entry, "description"),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The signatures Amazon Lex publishes for `locale_id`, in the published order.
fn published_signatures(locale_id: &str) -> Vec<String> {
    state::built_in_slot_types_in_locale(locale_id)
        .into_iter()
        .map(|built_in| built_in.signature.to_string())
        .collect()
}

/// RULE: the built-ins of a locale are the ones Amazon Lex publishes for that locale, so a
/// signature published for one locale alone is in that locale's listing and in no other's.
#[tokio::test]
async fn a_locale_lists_the_built_ins_published_for_it() {
    let router = emulator();

    // Rows differ in the LOCALE asked for: the first supported one, the last, the one a
    // locale-bound signature is published for, another locale of the same language, and a
    // locale of another script.
    let locales = ["ar_AE", "en_GB", "en_US", "ja_JP", "zh_CN"];

    for locale_id in locales {
        let (status, body) = list(&router, locale_id, json!({})).await;
        assert_eq!(
            status, 200,
            "case {locale_id:?}: expected 200, got {status} {body}"
        );
        assert_eq!(
            text(&body, "localeId"),
            locale_id,
            "case {locale_id:?}: expected the listed locale reported back, got {body}"
        );

        let expected: Vec<(String, Value)> = state::built_in_slot_types_in_locale(locale_id)
            .into_iter()
            .map(|built_in| {
                (
                    built_in.signature.to_string(),
                    json!(built_in.description),
                )
            })
            .collect();
        assert_eq!(
            listed_entries(&body),
            expected,
            "case {locale_id:?}: expected the built-ins published for the locale, each with its \
             published description, got {body}"
        );

        // Every published signature is reported, and nothing else is: a signature bound to
        // another locale is absent from this one.
        for (signature, published_for) in state::LOCALE_BOUND_BUILT_IN_SLOT_TYPES {
            let listed = listed_signatures(&body).contains(&(*signature).to_string());
            assert_eq!(
                listed,
                *published_for == locale_id,
                "case {locale_id:?}: expected {signature} listed={}, got {listed}",
                *published_for == locale_id
            );
        }
    }
}

/// RULE: a request that names no sort is served the published catalogue order, and one whose
/// `sortBy` names the signature attribute is served the signatures in their own order, in the
/// direction it asked for.
///
/// The rows differ in the LOCALE listed (so the sorted set differs in both size and
/// membership) and in the sort the request names.
#[tokio::test]
async fn a_sorted_listing_is_ordered_by_signature() {
    let router = emulator();

    // Rows differ in the locale: the first supported one, the one a locale-bound signature is
    // published for, another locale of the same language, and locales of other scripts.
    for locale_id in ["ar_AE", "en_GB", "en_US", "ja_JP", "zh_CN"] {
        let published: Vec<String> = published_signatures(locale_id);
        let mut ascending = published.clone();
        ascending.sort();
        let mut descending = ascending.clone();
        descending.reverse();

        // (case, the sortBy member, the order expected)
        let rows: [(&str, Value, &Vec<String>); 3] = [
            ("no sort member at all", json!({}), &published),
            (
                "ascending by signature",
                json!({ "sortBy": { "attribute": "SlotTypeSignature", "order": "Ascending" } }),
                &ascending,
            ),
            (
                "descending by signature",
                json!({ "sortBy": { "attribute": "SlotTypeSignature", "order": "Descending" } }),
                &descending,
            ),
        ];

        for (case, body, expected) in rows {
            let (status, response) = list(&router, locale_id, body).await;
            assert_eq!(
                status, 200,
                "case {locale_id:?}/{case:?}: expected 200, got {status} {response}"
            );
            assert_eq!(
                &listed_signatures(&response),
                expected,
                "case {locale_id:?}/{case:?}: expected {expected:?}, got {response}"
            );
        }

        // Sorting is what the sort member does: the signature order is NOT the order the
        // catalogue is published in, so a listing that merely echoed the catalogue would not
        // answer a request that sorted.
        assert_ne!(
            ascending, published,
            "case {locale_id:?}: the published catalogue order is not the signature order, got \
             {published:?}"
        );
    }
}

/// RULE: a page holds no more than the modelled page size, and a `nextToken` resumes the
/// same total order at the entry it names, in whichever direction that order runs.
#[tokio::test]
async fn a_page_is_bounded_and_a_token_resumes_the_order() {
    let router = emulator();
    let locale_id = "en_GB";
    let published: Vec<String> = published_signatures(locale_id);
    let mut descending: Vec<String> = published.clone();
    descending.sort();
    descending.reverse();

    // The modelled `BuiltInsMaxResults` admits the one page size, which is also the page a
    // request asking for none is served.
    let page_size = i64::try_from(state::BUILT_INS_PAGE_SIZE).expect("the page size is small");
    let (status, response) = list(
        &router,
        locale_id,
        json!({ "maxResults": page_size }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the modelled page size\": expected 200, got {status} {response}"
    );
    let page = listed_signatures(&response);
    assert!(
        page.len() <= state::BUILT_INS_PAGE_SIZE,
        "case \"the modelled page size\": expected at most {} entries, got {}",
        state::BUILT_INS_PAGE_SIZE,
        page.len()
    );
    assert_eq!(
        member(&response, "nextToken"),
        Value::Null,
        "case \"the modelled page size\": a page holding every entry carries no token, got \
         {response}"
    );

    // Rows differ in the direction the order runs in and in how far into it the token
    // resumes: the first entry, one in the middle and the last.
    let rows: [(&str, Value, &Vec<String>, usize); 4] = [
        ("the published order from the first entry", json!({}), &published, 0),
        (
            "the published order from the middle",
            json!({}),
            &published,
            published.len() / 2,
        ),
        (
            "the published order from the last entry",
            json!({}),
            &published,
            published.len() - 1,
        ),
        (
            "descending from the middle",
            json!({ "sortBy": { "attribute": "SlotTypeSignature", "order": "Descending" } }),
            &descending,
            descending.len() / 2,
        ),
    ];

    for (case, sort, order, resume_at) in rows {
        let mut body = sort;
        let object = body.as_object_mut().expect("the body is a JSON object");
        object.insert(
            "nextToken".to_string(),
            json!(state::encode_page_token(&order[resume_at])),
        );

        let (status, response) = list(&router, locale_id, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {response}"
        );
        assert_eq!(
            listed_signatures(&response),
            order[resume_at..].to_vec(),
            "case {case:?}: expected the order resumed at {:?}, got {response}",
            order[resume_at]
        );
    }
}

/// RULE: a built-in slot type is a PUBLISHED catalogue entry — every summary carries the
/// description published with the signature, and the listing serves the catalogue in its
/// published order rather than one this emulator derived by sorting its own signature set.
#[tokio::test]
async fn every_summary_carries_its_published_description_in_catalogue_order() {
    let router = emulator();

    // Rows differ in the LOCALE listed and in the entry checked inside it: the locale a
    // locale-bound signature is published for, one it is not, and locales of other scripts.
    // Each named entry comes from the published catalogue
    // (`state::BUILT_IN_SLOT_TYPES`), and the ones checked here are entries the
    // issue's traces do not cite.
    let rows: [(&str, &str, &str); 5] = [
        ("a postal code in the locale publishing it", "en_GB", "AMAZON.UKPostalCode"),
        ("a duration in a locale it is published for", "en_US", "AMAZON.Duration"),
        ("a street name in a non-English locale", "ja_JP", "AMAZON.StreetName"),
        ("a percentage in the first supported locale", "ar_AE", "AMAZON.Percentage"),
        ("a last name in the last supported locale", "zh_CN", "AMAZON.LastName"),
    ];

    for (case, locale_id, signature) in rows {
        let (status, body) = list(&router, locale_id, json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {body}"
        );

        let listed = listed_entries(&body);
        let published = state::built_in_slot_types_in_locale(locale_id);

        // The whole page is the published catalogue of the locale, entry for entry: the
        // signature AND the description Amazon Lex publishes beside it.
        let expected: Vec<(String, Value)> = published
            .iter()
            .map(|built_in| {
                (
                    built_in.signature.to_string(),
                    json!(built_in.description),
                )
            })
            .collect();
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the published catalogue entry for entry, got {body}"
        );

        // The one entry this row names is at the position the catalogue publishes it at,
        // with its published description.
        let at = published
            .iter()
            .position(|built_in| built_in.signature == signature)
            .unwrap_or_else(|| panic!("case {case:?}: {signature} is a published signature"));
        let description = published[at].description;
        assert_eq!(
            listed.get(at).cloned(),
            Some((signature.to_string(), json!(description))),
            "case {case:?}: expected {signature} with {description:?} at position {at}, got {body}"
        );

        // The page is NOT the emulator's own ordering of the signatures: the published
        // order is the catalogue's, which sorting the signatures does not reproduce.
        let mut sorted: Vec<String> = listed.iter().map(|(signature, _)| signature.clone()).collect();
        sorted.sort();
        assert_ne!(
            listed_signatures(&body),
            sorted,
            "case {case:?}: expected the published catalogue order rather than a sorted one, got \
             {body}"
        );
    }
}

/// RULE: a built-in slot type is reported with the sentence Amazon Lex publishes for it, word
/// for word, and not with a sentence of this emulator's own wording.
///
/// The rows are the sentences Amazon Lex publishes for its built-in slot types (source: the
/// Amazon Lex V2 documentation of the built-in slot types, which is what the listing reads
/// back); they differ in the KIND of sentence \u2014 one that only names what is recognized, one
/// that names the standard form the value converts into, and one that describes free-form
/// capture \u2014 and cover entries the issue's traces do not cite as well as the ones they do.
#[tokio::test]
async fn every_summary_carries_the_sentence_amazon_publishes() {
    let router = emulator();
    let (status, response) = list(&router, "en_GB", json!({})).await;
    assert_eq!(
        status, 200,
        "setup ListBuiltInSlotTypes: expected 200, got {status} {response}"
    );
    let listed = listed_entries(&response);

    let rows: [(&str, &str); 9] = [
        (
            "AMAZON.AlphaNumeric",
            "Recognizes words made up of letters and numbers.",
        ),
        ("AMAZON.City", "Recognizes words that represent a city."),
        (
            "AMAZON.Duration",
            "Recognizes words that represent duration and converts them to a standard format.",
        ),
        (
            "AMAZON.EmailAddress",
            "Recognizes words that represent an email address and converts them into a standard \
             email address.",
        ),
        (
            "AMAZON.FreeFormInput",
            "Captures user inputs that are open ended and do not follow any specific pattern.",
        ),
        (
            "AMAZON.Number",
            "Recognizes numeric words and converts them into digits.",
        ),
        (
            "AMAZON.Percentage",
            "Recognizes words that represent a percentage and converts them to a number and a \
             percent sign (%).",
        ),
        (
            "AMAZON.PhoneNumber",
            "Recognizes words that represent a phone number and converts them into a numeric \
             string.",
        ),
        (
            "AMAZON.Time",
            "Recognizes words that indicate times and converts them into a time format.",
        ),
    ];

    for (signature, description) in rows {
        let reported = listed
            .iter()
            .find(|(listed_signature, _)| listed_signature == signature)
            .map(|(_, listed_description)| listed_description.clone());
        assert_eq!(
            reported,
            Some(json!(description)),
            "case {signature:?}: expected {description:?}, got {reported:?}"
        );
    }
}

/// RULE: a locale, sort attribute, sort order or token this operation does not accept is
/// refused with the modelled `ValidationException`; the ones this operation words itself
/// name what was sent and what may be sent instead.
#[tokio::test]
async fn an_unacceptable_parameter_is_refused() {
    let router = emulator();

    // (case, the locale, the body, the sentence the refusal states where this operation
    // words it; `None` where the modelled constraint itself is what refuses the value)
    let rows: [(&str, &str, Value, Option<String>); 5] = [
        (
            "a locale Amazon Lex does not support",
            "xx_XX",
            json!({}),
            Some(state::unsupported_locale_message("xx_XX")),
        ),
        (
            "a locale id of another shape entirely",
            "en-US",
            json!({}),
            Some(state::unsupported_locale_message("en-US")),
        ),
        (
            "a sort attribute outside the modelled enum",
            "en_US",
            json!({ "sortBy": { "attribute": "SlotTypeName", "order": "Ascending" } }),
            None,
        ),
        (
            "a sort order outside the modelled enum",
            "en_US",
            json!({ "sortBy": { "attribute": "SlotTypeSignature", "order": "Rising" } }),
            None,
        ),
        (
            "a token this listing never issued",
            "en_US",
            json!({ "nextToken": "not-a-token" }),
            Some(state::INVALID_NEXT_TOKEN_MESSAGE.to_string()),
        ),
    ];

    for (case, locale_id, body, message) in rows {
        let (status, response) = list(&router, locale_id, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {response}"
        );
        if let Some(message) = message {
            assert_eq!(
                text(&response, "message"),
                message,
                "case {case:?}: expected {message:?}, got {response}"
            );
        } else {
            assert!(
                text(&response, "message").contains("SlotTypeSignature")
                    || text(&response, "message").contains(state::SORT_ORDERS[0]),
                "case {case:?}: expected the refusal to name the enum it checked, got \
                 {response}"
            );
        }
    }
}
