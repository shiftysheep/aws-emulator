// SPDX-License-Identifier: CC0-1.0

//! The identifiers the APPSYNC_JS runtime MINTS for a resolver — `util.autoId`,
//! `util.autoKsuid` and `util.autoUlid` — driven over the address the API publishes.
//!
//! The rule these cases assert, one level above the two recorded resolvers (one returning a
//! pair of KSUIDs beside the request's own second, one returning a batch of ULIDs):
//!
//! > Each identifier helper the APPSYNC_JS runtime publishes answers a FRESH value of its own
//! > published format on every call, including several calls inside one request: an `autoId` is
//! > a random UUID; a KSUID is 27 characters of base62 whose first four decoded bytes are the
//! > second the call was made in, counted from the KSUID epoch, and whose payload differs per
//! > call; a ULID is 26 characters of Crockford base32 whose first ten encode the millisecond
//! > the call was made in and whose last sixteen differ per call. So a resolver that mints a
//! > key gets a value it can sort by time and rely on to be its own, rather than a `TypeError`
//! > for a helper the runtime does not publish.
//!
//! The rows span what the rule generalises over: the three helpers the runtime publishes, and,
//! for each, several calls made inside ONE request — which is what shows the random half is
//! drawn per call and the time half is the request's own.
//!
//! The harness (the API, its key, the schema and the resolvers) is the runtime-library suite's,
//! so this suite carries no second way of reaching a published endpoint.

use serde_json::json;

use crate::graphql_api_js_runtime_library::{
    computed, create_api, create_unit_resolver, post_graphql,
};

/// How many values of one kind one request mints, which is what shows two calls in one request
/// differ.
const MINTED_PER_REQUEST: usize = 5;

/// The alphabet a KSUID is written in: base62, digits before the upper case before the lower
/// (the KSUID format's own alphabet, as the APPSYNC_JS reference's `util.autoKsuid` answers
/// one). The service's own copy is `minted_ids::BASE62_ALPHABET`.
const BASE62: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// How many characters a KSUID has.
const KSUID_LEN: usize = 27;

/// The instant a KSUID's four timestamp bytes count seconds from.
const KSUID_EPOCH_SECONDS: i64 = 1_400_000_000;

/// The alphabet a ULID is written in: Crockford's base32, which leaves out the letters a
/// reader confuses with a digit. The service's own copy is `minted_ids::CROCKFORD_ALPHABET`.
const CROCKFORD: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// How many characters a ULID has, and how many of them are its RANDOM half.
const ULID_LEN: usize = 26;
const ULID_RANDOM_LEN: usize = 16;

/// How far a minted identifier's own reading of the clock may sit from the resolver's own
/// reading of it in the same request: the two are read moments apart, so the window is wide
/// enough for a loaded machine and far short of the span that would mean the value carries
/// another instant.
const CLOCK_WINDOW_SECONDS: i64 = 60;

/// The schema the API of this suite serves: one field per helper, each answering the batch of
/// values that helper minted beside the resolver's own reading of the clock.
const SCHEMA: &str = "schema { query: Query }\n\ntype Query {\n  ids: AWSJSON\n  ksuids: AWSJSON\n  \
                      ulids: AWSJSON\n}\n";

/// The response handler of the field that mints `count` values with `helper`, reporting them
/// beside the second and the millisecond the resolver itself read.
fn minting(helper: &str, count: usize) -> String {
    let calls: Vec<String> = (0..count).map(|_| format!("{helper}()")).collect();
    computed(&format!(
        "{{minted: [{}], seconds: util.time.nowEpochSeconds(), \
          millis: util.time.nowEpochMilliSeconds()}}",
        calls.join(", ")
    ))
}

/// The values one field minted, with the clock the resolver read beside them.
struct Minted {
    values: Vec<String>,
    seconds: i64,
    millis: i64,
}

/// RULE (see the module docs): every identifier helper the runtime publishes answers a fresh
/// value of its published format, several times inside one request.
#[tokio::test]
async fn every_identifier_helper_mints_a_fresh_value_of_its_own_format() {
    let router = crate::graphql_api_mapping_template_resolvers::emulator();
    let api = create_api(&router, "minted-ids", SCHEMA).await;
    for (field, helper) in [
        ("ids", "util.autoId"),
        ("ksuids", "util.autoKsuid"),
        ("ulids", "util.autoUlid"),
    ] {
        create_unit_resolver(
            &router,
            &api.api_id,
            "Query",
            field,
            &minting(helper, MINTED_PER_REQUEST),
        )
        .await;
    }

    let case = "the three identifier helpers, in one request";
    let (status, answered) = post_graphql(
        case,
        &api,
        &json!({"query": "query { ids ksuids ulids }"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: an executed document is answered 200, got {status} and {answered}"
    );
    assert!(
        answered.get("errors").is_none(),
        "case {case:?}: every published helper answers a value, got {answered}"
    );

    for field in ["ids", "ksuids", "ulids"] {
        let minted = read_minted(case, field, &answered);
        assert_eq!(
            minted.values.len(),
            MINTED_PER_REQUEST,
            "case {case:?} ({field}): expected one value per call, got {:?}",
            minted.values
        );
        let mut distinct = minted.values.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            minted.values.len(),
            "case {case:?} ({field}): expected every call to mint its own value, got {:?}",
            minted.values
        );
        for value in &minted.values {
            match field {
                "ksuids" => assert_ksuid(case, value, minted.seconds),
                "ulids" => assert_ulid(case, value, minted.millis),
                _ => assert_uuid(case, value),
            }
        }
    }

    // The RANDOM half of a ULID is what differs per call: the time half of two values minted in
    // one request may well agree, so the suffix is held to being its own on each.
    let ulids = read_minted(case, "ulids", &answered).values;
    let mut suffixes: Vec<String> = ulids
        .iter()
        .map(|value| value[ULID_LEN - ULID_RANDOM_LEN..].to_string())
        .collect();
    suffixes.sort();
    suffixes.dedup();
    assert_eq!(
        suffixes.len(),
        ulids.len(),
        "case {case:?}: expected the random part of each ULID to be its own, got {ulids:?}"
    );
}

/// The batch one field answered, parsed out of the `AWSJSON` text it travels as.
fn read_minted(case: &str, field: &str, answered: &serde_json::Value) -> Minted {
    let carried = answered["data"][field].as_str().unwrap_or_default();
    let document: serde_json::Value = serde_json::from_str(carried).unwrap_or_else(|error| {
        panic!("case {case:?} ({field}): expected a JSON document, got {carried:?}: {error}")
    });
    Minted {
        values: document["minted"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .map(|value| value.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default(),
        seconds: document["seconds"].as_i64().unwrap_or_default(),
        millis: document["millis"].as_i64().unwrap_or_default(),
    }
}

/// Hold one KSUID to its format: 27 base62 characters whose first four decoded bytes are the
/// second it was minted in, which is the second the resolver itself read.
fn assert_ksuid(case: &str, value: &str, seconds: i64) {
    assert_eq!(
        value.chars().count(),
        KSUID_LEN,
        "case {case:?}: expected a KSUID of {KSUID_LEN} characters, got {value:?}"
    );
    assert!(
        value.chars().all(|digit| BASE62.contains(digit)),
        "case {case:?}: expected base62 characters only, got {value:?}"
    );
    let stamped = ksuid_seconds(value);
    assert!(
        (stamped - seconds).abs() <= CLOCK_WINDOW_SECONDS,
        "case {case:?}: expected the second the request was served in ({seconds}), got \
         {stamped} from {value:?}"
    );
}

/// The Unix second the first four bytes of `ksuid` state, read back by decoding the whole
/// base62 value into its twenty bytes.
fn ksuid_seconds(ksuid: &str) -> i64 {
    let mut bytes = [0_u8; 20];
    for digit in ksuid.chars() {
        let place = BASE62.find(digit).unwrap_or_default();
        let mut carry = u32::try_from(place).unwrap_or_default();
        for byte in bytes.iter_mut().rev() {
            let current = u32::from(*byte) * 62 + carry;
            *byte = u8::try_from(current & 0xff).unwrap_or_default();
            carry = current >> 8;
        }
    }
    let stamp = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    i64::from(stamp) + KSUID_EPOCH_SECONDS
}

/// Hold one ULID to its format: 26 Crockford base32 characters whose first ten encode the
/// millisecond it was minted in, which is the millisecond the resolver itself read.
fn assert_ulid(case: &str, value: &str, millis: i64) {
    assert_eq!(
        value.chars().count(),
        ULID_LEN,
        "case {case:?}: expected a ULID of {ULID_LEN} characters, got {value:?}"
    );
    assert!(
        value.chars().all(|digit| CROCKFORD.contains(digit)),
        "case {case:?}: expected Crockford base32 characters only, got {value:?}"
    );
    assert!(
        value
            .chars()
            .next()
            .is_some_and(|first| ('0'..='7').contains(&first)),
        "case {case:?}: a ULID's 48-bit timestamp leaves its first character in 0-7, got \
         {value:?}"
    );
    let stamped = ulid_millis(value);
    assert!(
        (stamped - millis).abs() <= CLOCK_WINDOW_SECONDS * 1_000,
        "case {case:?}: expected the millisecond the request was served in ({millis}), got \
         {stamped} from {value:?}"
    );
}

/// The millisecond the first ten characters of `ulid` state.
fn ulid_millis(ulid: &str) -> i64 {
    ulid.chars().take(10).fold(0_i64, |carried, digit| {
        let place = CROCKFORD.find(digit).unwrap_or_default();
        carried * 32 + i64::try_from(place).unwrap_or_default()
    })
}

/// Hold one `autoId` to its format: the 36-character text of a random UUID.
fn assert_uuid(case: &str, value: &str) {
    let groups: Vec<usize> = value.split('-').map(|group| group.chars().count()).collect();
    assert_eq!(
        groups,
        vec![8, 4, 4, 4, 12],
        "case {case:?}: expected the groups of a UUID, got {value:?}"
    );
    assert!(
        value
            .chars()
            .all(|character| character == '-' || character.is_ascii_hexdigit()),
        "case {case:?}: expected hexadecimal characters only, got {value:?}"
    );
}
