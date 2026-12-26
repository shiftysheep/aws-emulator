// SPDX-License-Identifier: CC0-1.0

//! Where the PAIRS of a key value store created from an import source come from: the JSON
//! object Amazon S3 holds at the address `ImportSource$SourceARN` names.
//!
//! "You can also import key value store data in JSON format from an S3 bucket by providing a
//! valid ImportSource that you own" (`CreateKeyValueStore`), whose `ImportSource` carries
//! `SourceType` — the single-value enum `ImportSourceType`, `S3` — and `SourceARN`, "The
//! Amazon Resource Name (ARN) of the import source for the key value store"
//! (`smithy_query(query="shape",shape="ImportSource,ImportSourceType")`). A create that
//! names one therefore cannot answer without READING that object: the pairs the new store
//! serves are the document's, never the request's.
//!
//! This emulator holds an Amazon S3 of its own, reached the way any emulated service reaches
//! another — the AWS SDK over the emulator's in-process transport, through the operation
//! callback ([`smithy_server_runtime::OperationContext::callback`]), which opens no socket,
//! resolves no name and reaches nothing outside this process. An object a caller staged with
//! `PutObject` is therefore the document an import reads, and the read itself is this tree's
//! one read of an object a service was pointed at by an address that states no Region
//! ([`::service_common::s3_object_read::read_object_wherever_it_lives`] — an Amazon S3 object
//! ARN carries no Region field, so the read is addressed to the endpoint that serves a bucket
//! wherever it lives), bounded to [`MAX_IMPORT_SOURCE_BYTES`].
//!
//! ## What a read establishes
//!
//! Every outcome is one of six, and none of them is a success the read did not establish:
//!
//! * the store served the object and its bytes are a key value store import document, so the
//!   pairs are known ([`ImportedPairs::Loaded`]);
//! * the store ANSWERED that it holds nothing at that address ([`ImportedPairs::Absent`]);
//! * the store ANSWERED that the read is not permitted ([`ImportedPairs::Denied`]);
//! * the bytes are no import document at all ([`ImportedPairs::Invalid`]) — the source
//!   addresses no object, the object is empty or larger than this emulator reads, it holds no
//!   JSON object, or the store answered something else about it;
//! * the document holds more pairs, or more key and value bytes, than one key value store may
//!   ([`ImportedPairs::TooLarge`]): the store it would fill cannot hold them, so nothing is
//!   created;
//! * nothing ANSWERED the read ([`ImportedPairs::Unanswered`]) — no object store is mounted
//!   to ask, or the call could not be dispatched — so nothing is known about the document and
//!   nothing is the caller's fault.
//!
//! The JSON layer is read by the crate that owns the format (`serde_json`), so what is
//! imported is pairs a real parser produced out of bounded bytes, never text scanned by hand.
//!
//! ## Where the pairs are PUT
//!
//! Into the key value store DATA PLANE's own record ([`seed_imported_pairs`]) — the store
//! `PutKey`, `GetKey` and `ListKeys` read and write, and the store a running function's
//! `cf.kvs()` binds to ([`super::function_environment`]) — written over the shared engine
//! exactly as this service reads that service's records elsewhere. The pairs belong to the
//! component that OWNS them: nothing here keeps a second copy of a store's data.
//!
//! LOCK ORDER: this service's own store first, then the data plane's — the order the read of
//! a function's associated store already takes ([`super::function_environment`]), and the only
//! order either lock is taken in, since the data plane never reads this service's state.

use std::collections::BTreeMap;
use std::time::SystemTime;

use ::service_com_amazonaws_cloudfrontkeyvaluestore_cloudfrontkeyvaluestore::state as kvs_store;
use ::service_common::s3_object_read::ObjectRead;

use crate::ops::types::ImportSource;

/// The one value `ImportSourceType` declares: the import source is an object in Amazon S3.
pub const IMPORT_SOURCE_TYPE_S3: &str = "S3";

/// The ARN namespace an import source's `SourceARN` names: an object in Amazon S3
/// (`arn:aws:s3:::<bucket>/<key>`), whose Region and account fields are empty.
const IMPORT_SOURCE_VENDOR: &str = "s3";

/// The most import-document bytes this emulator reads into the process.
///
/// Twice the published size quota of one key value store
/// ([`kvs_store::MAX_STORE_BYTES`], "Maximum size of a key value store — 5 MB"): that quota
/// counts a store's key and value bytes, and the JSON framing around them — the member names,
/// the quoting and the separators — is carried by the document but not by the store, so the
/// document a store-sized import arrives as is larger than the store it fills. The read is
/// RANGED to this bound, so a larger object is refused rather than buffered whole.
pub const MAX_IMPORT_SOURCE_BYTES: usize = 2 * kvs_store::MAX_STORE_BYTES as usize;

/// How many distinct key value stores this emulator serves the DATA of: the ceiling the data
/// plane materialises records up to ([`kvs_store::MAX_STORES`]), named here so a refusal that
/// could not put an import anywhere states the number that refused it rather than a second
/// copy of that bound.
pub const MAX_DATA_PLANE_STORES: usize = kvs_store::MAX_STORES;

/// The member of an import document that carries its pairs as a list, in the form AWS/// publishes for a key value store import file: `{"data":[{"key":…,"value":…}]}`.
const IMPORT_DOCUMENT_DATA: &str = "data";

/// The member of one entry of that list carrying the pair's key.
const IMPORT_DOCUMENT_KEY: &str = "key";

/// The member of one entry of that list carrying the pair's value.
const IMPORT_DOCUMENT_VALUE: &str = "value";

/// What a read of a key value store's import source established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportedPairs {
    /// The store served the document, and these are the pairs it holds, key-ordered.
    Loaded(BTreeMap<String, String>),
    /// The store answered that it holds nothing at the address the request named.
    Absent,
    /// The store answered that the read of the object is not permitted.
    Denied,
    /// No import document could be read at that address: the source addresses no object, the
    /// object is empty or past the bound, its bytes are no key value store import document, or
    /// the store answered something else about that object.
    Invalid,
    /// The document holds more pairs, or more key and value bytes, than one key value store
    /// may hold.
    TooLarge,
    /// Nothing answered the read: there is no object store to ask, or the call could not be
    /// dispatched — so nothing is known about the document and nothing is the caller's fault.
    Unanswered,
}

/// The pairs the import source `source` carries, read through the emulator's own Amazon S3.
///
/// The address is checked for being an address at all BEFORE anything is asked of the store:
/// a value that is no Amazon S3 object ARN names no object anywhere, so no read of it could
/// establish anything and the argument itself is what is invalid.
///
/// Call it with NO state guard held — it awaits.
pub async fn resolve_import_source(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    source: &ImportSource,
) -> ImportedPairs {
    if source.source_type != IMPORT_SOURCE_TYPE_S3 {
        // The model declares one source type, so a request naming another is refused at the
        // boundary; a value that reached here naming anything else addresses no object this
        // service knows how to read.
        ::tracing::debug!(
            source_type = ?source.source_type,
            "an import source names no source type this service reads"
        );
        return ImportedPairs::Invalid;
    }
    let Some((bucket, key)) = object_address(&source.source_arn) else {
        ::tracing::debug!(
            source = ?source.source_arn,
            "an import source addresses no Amazon S3 object"
        );
        return ImportedPairs::Invalid;
    };
    // An Amazon S3 object ARN carries NO Region field at all, so the source states only which
    // bucket and key hold the document — and a bucket is served at the endpoint of the Region
    // it lives in, which refuses a read signed for any other Region rather than answering about
    // the object. The read is therefore addressed to the endpoint that is not an endpoint for
    // any one Region, which serves the bucket wherever it lives
    // ([`::service_common::s3_object_read::read_object_wherever_it_lives`]), rather than to a
    // Region picked for an address that names none.
    let read = ::service_common::s3_object_read::read_object_wherever_it_lives(
        ctx.callback(),
        bucket,
        key,
        None,
        MAX_IMPORT_SOURCE_BYTES,
    )
    .await;
    match read {
        ObjectRead::Served(body) => match pairs_in(&body) {
            Some(pairs) if within_store_quota(&pairs) => ImportedPairs::Loaded(pairs),
            Some(_) => ImportedPairs::TooLarge,
            None => ImportedPairs::Invalid,
        },
        ObjectRead::Absent => ImportedPairs::Absent,
        ObjectRead::Denied => ImportedPairs::Denied,
        ObjectRead::Unreadable => ImportedPairs::Invalid,
        ObjectRead::Unanswered => ImportedPairs::Unanswered,
    }
}

/// The bucket and the key within it that an Amazon S3 OBJECT ARN names
/// (`arn:aws:s3:::<bucket>/<key>`), or `None` for a value that names no object.
///
/// The six ARN fields come from this tree's one caller-supplied-ARN parse
/// ([`::service_common::arn::parse_of`]), which also settles that the value is an ARN of the
/// `s3` vendor at all; what is read here is the resource field, whose first segment is the
/// bucket and whose remainder is the key — a key may itself carry `/`, so only the FIRST
/// separator divides them.
fn object_address(source_arn: &str) -> Option<(&str, &str)> {
    let arn = ::service_common::arn::parse_of(source_arn, IMPORT_SOURCE_VENDOR)?;
    let (bucket, key) = arn.resource.split_once('/')?;
    (!bucket.is_empty() && !key.is_empty()).then_some((bucket, key))
}

/// The pairs the import document `body` holds, or `None` when those bytes are no key value
/// store import document.
///
/// Two forms are read, both of them a JSON object as the member documents ("The source must be
/// in a valid JSON format"):
///
/// * the form AWS publishes for a key value store import file — a `data` member holding a list
///   of `{"key":…,"value":…}` entries, each a pair;
/// * a JSON object whose own members ARE the pairs, which is the same data without the
///   envelope.
///
/// Every key and every value is a STRING, because that is what a key value store holds: a
/// document whose entry carries a number, a list or an object in either position is no import
/// document, and neither are bytes that are no JSON object at all. A key the empty string
/// names no pair. The document is parsed by `serde_json`, so what is imported is pairs a real
/// parser produced out of at most [`MAX_IMPORT_SOURCE_BYTES`].
pub fn pairs_in(body: &[u8]) -> Option<BTreeMap<String, String>> {
    let document: ::serde_json::Value = ::serde_json::from_slice(body).ok()?;
    let members = document.as_object()?;
    let mut pairs = BTreeMap::new();
    if let Some(::serde_json::Value::Array(entries)) = members.get(IMPORT_DOCUMENT_DATA) {
        for entry in entries {
            let entry = entry.as_object()?;
            let key = entry.get(IMPORT_DOCUMENT_KEY)?.as_str()?;
            let value = entry.get(IMPORT_DOCUMENT_VALUE)?.as_str()?;
            if key.is_empty() {
                return None;
            }
            pairs.insert(key.to_string(), value.to_string());
        }
        return Some(pairs);
    }
    for (key, value) in members {
        let value = value.as_str()?;
        if key.is_empty() {
            return None;
        }
        pairs.insert(key.clone(), value.to_string());
    }
    Some(pairs)
}

/// Whether `pairs` are within the quotas one key value store is held to — the pair count and
/// the key and value bytes the DATA PLANE refuses a mutation past
/// ([`kvs_store::within_quota`]).
///
/// Asked of the data plane rather than restated here, so an import cannot put into a store
/// more than `PutKey` and `UpdateKeys` would let a client put into it.
fn within_store_quota(pairs: &BTreeMap<String, String>) -> bool {
    let bytes = pairs
        .iter()
        .map(|(key, value)| byte_len(key).saturating_add(byte_len(value)))
        .fold(0i64, i64::saturating_add);
    kvs_store::within_quota(pairs.len(), bytes)
}

/// A string's byte length as the wire type a store's `TotalSizeInBytes` carries.
fn byte_len(value: &str) -> i64 {
    i64::try_from(value.len()).unwrap_or(i64::MAX)
}

/// Why the imported pairs could not be put into the store's data plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportRefused {
    /// The data plane holds as many distinct stores as it will materialise records for, so
    /// the new store's pairs have nowhere to live.
    StoreLimitReached,
    /// This service is mounted on an engine that holds no per-service state, so there is no
    /// data-plane record to write the pairs into.
    DataPlaneUnavailable,
}

/// PUT `pairs` into the data-plane record of the store `kvs_arn`, as the pairs it holds from
/// the instant it was created.
///
/// Written through the data plane's own accessor and committed as one accepted mutation
/// ([`kvs_store::KeyValueStore::commit`]), so the store's `ETag` and `LastModified` are the
/// ones that service answers for a store its pairs were written into — and so a later
/// `GetKey`, `ListKeys` or `DescribeKeyValueStore` serves exactly these pairs out of the
/// record that OWNS them.
///
/// `engine` is the shared engine, reached from a handler as `&*self.engine`. Nothing is
/// written for an import that carries no pair at all: the data plane materialises a record on
/// first reference, and a store holding no pairs is what an empty one answers anyway.
pub fn seed_imported_pairs<Eng: Send + Sync + 'static>(
    engine: &Eng,
    kvs_arn: &str,
    pairs: &BTreeMap<String, String>,
    now: SystemTime,
) -> Result<(), ImportRefused> {
    if pairs.is_empty() {
        return Ok(());
    }
    let Some(state) = kvs_store::service_state(engine) else {
        // An engine that holds no per-service state holds no data-plane record either, so
        // there is nowhere for the pairs to live and no store may be reported as created.
        return Err(ImportRefused::DataPlaneUnavailable);
    };
    let mut data_plane = state.lock();
    let Ok(store) = data_plane.store_mut(kvs_arn, now) else {
        return Err(ImportRefused::StoreLimitReached);
    };
    let changes: kvs_store::PendingChanges<'_> = pairs
        .iter()
        .map(|(key, value)| (key.as_str(), Some(value.as_str())))
        .collect();
    store.apply(&changes);
    store.commit(now);
    Ok(())
}

/// The sentence a create answers an import source whose object addresses nothing with: the
/// modelled `InvalidArgument` prose, keyed by the condition the request's `ImportSource` is in
/// ([`super::invalid_argument_message`] writes that prose for this family of refusal).
///
/// Fixed whole, for the reason [`super::INVALID_CA_CERTIFICATES_BUNDLE_MESSAGE`] is: what the
/// refusal states is that the import source the request carried is not one a key value store
/// can be imported from, which names neither the bucket nor the key.
pub const IMPORT_SOURCE_ABSENT_REASON: &str =
    "the ImportSource names no object in Amazon S3 that this account holds";

/// The same, for a source whose object is no key value store import document at all.
pub const IMPORT_SOURCE_INVALID_REASON: &str =
    "the ImportSource must name an object holding the key value store's data in JSON format";

/// The same, for a source whose document holds more than one key value store may.
pub const IMPORT_SOURCE_TOO_LARGE_REASON: &str =
    "the ImportSource holds more data than one key value store may hold";

/// The message a create answers when nothing in this emulator answered the read of its import
/// source: there is no object store to ask, or the object's bytes never arrived, so the pairs
/// cannot be read here at all.
///
/// The honest claim for that condition — the caller's import source may well name a good
/// document — and NOT a refusal of the request, which is what the scaffold's 501 channel
/// states.
pub const IMPORT_SOURCE_UNREAD: &str =
    "the key value store's import source cannot be read: nothing in this emulator answered the \
     read of the object it names, so no pair of it can be loaded into the store";

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the address table: the case, the value read, and the `(bucket, key)` pair
    /// the reading must report.
    type AddressRow = (
        &'static str,
        &'static str,
        Option<(&'static str, &'static str)>,
    );

    /// RULE: an import source's `SourceARN` names the object whose bucket is the first segment
    /// of the ARN's resource field and whose key is the remainder — and nothing at all for a
    /// value that names no object in Amazon S3.
    #[test]
    fn an_import_source_arn_names_the_object_the_import_reads() {
        let rows: &[AddressRow] = &[
            (
                "a bare key",
                "arn:aws:s3:::kvs-imports/seed.json",
                Some(("kvs-imports", "seed.json")),
            ),
            (
                // A key may carry `/`: only the first separator divides it from the bucket.
                "a key under a prefix",
                "arn:aws:s3:::kvs-imports/pairs/2026/seed.json",
                Some(("kvs-imports", "pairs/2026/seed.json")),
            ),
            (
                "another partition",
                "arn:aws-cn:s3:::kvs-imports/seed.json",
                Some(("kvs-imports", "seed.json")),
            ),
            ("a bucket and no key", "arn:aws:s3:::kvs-imports", None),
            ("an empty key", "arn:aws:s3:::kvs-imports/", None),
            ("an empty bucket", "arn:aws:s3::://seed.json", None),
            (
                "another vendor's resource",
                "arn:aws:cloudfront::000000000000:key-value-store/seed",
                None,
            ),
            ("not an ARN at all", "s3://kvs-imports/seed.json", None),
            ("the empty string", "", None),
        ];
        for (case, value, expected) in rows {
            let actual = object_address(value);
            assert_eq!(
                actual, *expected,
                "case {case:?} ({value}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// One row of the document table: the case, the document's bytes, and the pairs it holds.
    type DocumentRow = (&'static str, &'static str, Option<&'static [(&'static str, &'static str)]>);

    /// The pairs of `rows` as the reading reports them.
    fn expected(rows: &[(&str, &str)]) -> BTreeMap<String, String> {
        rows.iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// RULE: an import document is a JSON object holding string pairs — either the published
    /// `data` list of `{"key":…,"value":…}` entries or the pairs as its own members — and
    /// anything else holds no pairs at all.
    ///
    /// The rows span the form (the published list, the bare object, the empty document), the
    /// pair count, the key and value content (including the characters JSON escapes and
    /// non-ASCII text), and each way a document falls short (a non-string value, a missing
    /// member, an empty key, a list of the wrong shape, bytes that are no JSON object).
    #[test]
    fn an_import_document_holds_the_string_pairs_it_spells() {
        let rows: &[DocumentRow] = &[
            (
                "the published list form",
                r#"{"data":[{"key":"greeting","value":"hello"},{"key":"farewell","value":"bye"}]}"#,
                Some(&[("farewell", "bye"), ("greeting", "hello")]),
            ),
            (
                "the published list form holding one pair",
                r#"{"data":[{"key":"only","value":"one"}]}"#,
                Some(&[("only", "one")]),
            ),
            (
                "the published list form holding no pair",
                r#"{"data":[]}"#,
                Some(&[]),
            ),
            (
                "the pairs as the document's own members",
                r#"{"greeting":"hello","farewell":"bye"}"#,
                Some(&[("farewell", "bye"), ("greeting", "hello")]),
            ),
            (
                "a document holding no member at all",
                r#"{}"#,
                Some(&[]),
            ),
            (
                "values carrying the characters JSON escapes",
                r#"{"quote":"a \"quoted\" value","line":"first\nsecond"}"#,
                Some(&[("line", "first\nsecond"), ("quote", "a \"quoted\" value")]),
            ),
            (
                "a key and a value outside ASCII",
                r#"{"gruß":"schöne grüße"}"#,
                Some(&[("gruß", "schöne grüße")]),
            ),
            (
                "a value that is a number rather than a string",
                r#"{"data":[{"key":"count","value":7}]}"#,
                None,
            ),
            (
                "a member whose value is a number rather than a string",
                r#"{"count":7}"#,
                None,
            ),
            (
                "an entry naming no value",
                r#"{"data":[{"key":"greeting"}]}"#,
                None,
            ),
            (
                "an entry naming no key",
                r#"{"data":[{"value":"hello"}]}"#,
                None,
            ),
            (
                "an entry whose key is the empty string",
                r#"{"data":[{"key":"","value":"hello"}]}"#,
                None,
            ),
            (
                "a member whose name is the empty string",
                r#"{"":"hello"}"#,
                None,
            ),
            (
                "a data list of plain strings",
                r#"{"data":["greeting","hello"]}"#,
                None,
            ),
            (
                "a JSON list rather than an object",
                r#"[{"key":"greeting","value":"hello"}]"#,
                None,
            ),
            ("a JSON string rather than an object", r#""greeting""#, None),
            ("bytes that are no JSON at all", "greeting=hello", None),
            ("no bytes at all", "", None),
        ];
        for (case, document, pairs) in rows {
            let want = pairs.map(expected);
            let actual = pairs_in(document.as_bytes());
            assert_eq!(
                actual, want,
                "case {case:?} ({document}): expected {want:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an import may put into a store no more than the data plane would let a client put
    /// into it — the pair count and the key and value bytes it holds a mutation to.
    ///
    /// The rows sit at the pair-count bound and one past it, and at the byte bound and one
    /// past it, so each published ceiling is read where it decides the answer.
    #[test]
    fn an_import_is_held_to_the_quotas_of_one_store() {
        /// The bytes the key of the single-pair rows below carries (`k0`), which the byte
        /// budget counts beside the value's.
        const KEY_BYTES: usize = 2;

        let rows: [(&str, usize, usize, bool); 5] = [
            ("one pair", 1, 1, true),
            ("as many pairs as a store holds", kvs_store::MAX_ITEMS_PER_STORE, 1, true),
            (
                "one pair past the pair count a store holds",
                kvs_store::MAX_ITEMS_PER_STORE + 1,
                1,
                false,
            ),
            (
                "as many value bytes as a store holds",
                1,
                kvs_store::MAX_STORE_BYTES as usize - KEY_BYTES,
                true,
            ),
            (
                "one value byte past the bytes a store holds",
                1,
                kvs_store::MAX_STORE_BYTES as usize - KEY_BYTES + 1,
                false,
            ),
        ];
        for (case, count, value_bytes, within) in rows {
            let pairs: BTreeMap<String, String> = (0..count)
                .map(|index| (format!("k{index}"), "v".repeat(value_bytes)))
                .collect();
            let actual = within_store_quota(&pairs);
            assert_eq!(
                actual, within,
                "case {case:?} ({count} pairs of {value_bytes} value bytes): expected \
                 {within}, got {actual}"
            );
        }
    }
}
