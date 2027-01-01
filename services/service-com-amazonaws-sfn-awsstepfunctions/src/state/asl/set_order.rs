// SPDX-License-Identifier: CC0-1.0

//! The order a SET of JSON values is enumerated in.
//!
//! One concern, held in one file: the Amazon States Language's `States.ArrayUnique`
//! "removes duplicate values from an array and returns an array containing only unique
//! elements", and the elements it answers come out of a SET, which carries no order of
//! its own. The order the service answers them in is the order the hash table behind that
//! set is walked — ascending bucket, each bucket's chain in the order it was filled — so
//! an array whose elements land in buckets that do not follow their positions comes back
//! in another order than it went in. A caller that indexes the result reads the element
//! AWS puts at that position, so the order is part of what the function answers.
//!
//! It is the SAME table this workspace already states for the collections a front door
//! hashes ([`::service_common::submitted_collections::map_entry_table_buckets`]): sixteen
//! buckets doubling once the entries pass three quarters of its width, the bucket being
//! the hash reduced by that module's own reduction
//! ([`::service_common::submitted_collections::bucket_of_hash`]). Only the hash of one
//! ELEMENT is this module's own, because an element is a whole JSON value rather than a
//! string: a string is hashed by the one derivation this workspace holds
//! ([`::service_common::validation_message::string_hash`]), and the other kinds by the
//! fold each of their types is hashed with — a figure by its binary form, an array by its
//! elements, an object by its members, none of which depends on anything but the value
//! itself.
//!
//! Nothing is DECIDED by these hashes: they order the elements of one answer and nothing
//! else, exactly as the hashes the module above holds order the values of a sentence.

use serde_json::Number;

use super::*;

/// The DISTINCT elements of `items`, in the order a set of them is enumerated in.
///
/// Two elements are the same element when they are the same DOCUMENT whatever order each
/// object under them was written in ([`with_members_in_name_order`]), which is the
/// structural equality `States.ArrayUnique` reduces by; the FIRST of them is the one the
/// answer carries, because that is the one the set took in. The reduction is through a
/// set, so the pass is O(n log n) rather than the O(n^2) a linear scan per element would
/// cost on an array the execution input sized.
pub(super) fn distinct_in_set_order(items: Vec<Value>) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    let mut distinct: Vec<Value> = Vec::new();
    for item in items {
        if seen.insert(with_members_in_name_order(&item).to_string()) {
            distinct.push(item);
        }
    }
    let buckets = ::service_common::submitted_collections::map_entry_table_buckets(distinct.len());
    // A stable sort, so two elements of ONE bucket stay in the order they were taken in,
    // which is the order that bucket's chain was filled in.
    distinct.sort_by_cached_key(|item| value_bucket(item, buckets));
    distinct
}

/// Which bucket of a table of `buckets` buckets `value` sits in: its hash
/// ([`value_hash`]) reduced to the table's width by the ONE reduction this workspace
/// states for such a table ([`::service_common::submitted_collections::bucket_of_hash`],
/// which a string-keyed table reaches through `map_entry_bucket`).
fn value_bucket(value: &Value, buckets: usize) -> usize {
    ::service_common::submitted_collections::bucket_of_hash(value_hash(value), buckets)
}

/// The hash one JSON value is keyed by, kind by kind.
///
/// Each fold is the one its own type is hashed with, so a value's bucket is a function of
/// the value alone:
///
/// * a STRING by the 31-based fold over its UTF-16 code units, the one derivation of that
///   hash this workspace holds;
/// * a FIGURE by its binary form — a whole number by the digits it holds, folded in half
///   for one wider than 32 bits, and a double by the two halves of its bits;
/// * a FLAG and a NULL by the fixed figure each stands for;
/// * an ARRAY by the 31-based fold over its elements' own hashes, so the ORDER of an
///   array is part of its hash;
/// * an OBJECT by the SUM over its members of the member name's hash against the member
///   value's, so the order an object's members were written in is not part of it — which
///   is the same reading the equality above gives two objects.
///
/// The walk is the document's own, and a document reaching it was parsed by the
/// maintained JSON reader, so its nesting is bounded by that reader's own recursion limit.
fn value_hash(value: &Value) -> u32 {
    match value {
        Value::Null => 0,
        Value::Bool(flag) => match flag {
            true => 1231,
            false => 1237,
        },
        Value::Number(number) => number_hash(number),
        Value::String(text) => ::service_common::validation_message::string_hash(text),
        Value::Array(items) => items.iter().fold(1u32, |hash, item| {
            hash.wrapping_mul(31).wrapping_add(value_hash(item))
        }),
        Value::Object(members) => members.iter().fold(0u32, |hash, (name, held)| {
            let member = ::service_common::validation_message::string_hash(name) ^ value_hash(held);
            hash.wrapping_add(member)
        }),
    }
}

/// The hash one FIGURE is keyed by: the digits of a whole number that fits 32 bits, the
/// two halves of a wider one folded together, and the two halves of a double's bits.
fn number_hash(number: &Number) -> u32 {
    if let Some(whole) = number.as_i64() {
        return match i32::try_from(whole) {
            Ok(narrow) => narrow as u32,
            Err(_) => fold_bits(whole as u64),
        };
    }
    if let Some(whole) = number.as_u64() {
        return fold_bits(whole);
    }
    match number.as_f64() {
        Some(figure) => fold_bits(figure.to_bits()),
        // A JSON number is one of the three readings above; text is answered for anything
        // else rather than asserted against.
        None => 0,
    }
}

/// The two halves of a 64-bit figure folded together, which is how a figure wider than a
/// bucket table's keys is keyed.
fn fold_bits(bits: u64) -> u32 {
    (bits as u32) ^ ((bits >> 32) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the distinct elements come back in ascending bucket of each element's own
    /// hash, a bucket's elements in the order they were taken in — so an array whose
    /// elements land out of order comes back reordered, and one whose elements land in
    /// order comes back as it went in.
    ///
    /// The rows differ along what the rule generalises over: how many elements there are
    /// (none, one, several), whether any repeat, the element TYPES (whole numbers,
    /// doubles, strings, flags, nulls, arrays, objects), and whether two elements denote
    /// the same figure in different forms.
    #[test]
    fn the_distinct_elements_come_back_in_the_order_a_set_of_them_is_walked() {
        // (case, the elements, the elements the answer carries)
        let rows: [(&str, Value, Value); 9] = [
            ("no elements at all", json!([]), json!([])),
            ("one element", json!(["only"]), json!(["only"])),
            (
                // Small whole numbers are keyed by the digits they hold, so each sits in
                // the bucket of its own figure and the answer is ascending.
                "whole numbers written out of order, one of them twice",
                json!([3, 1, 2, 3]),
                json!([1, 2, 3]),
            ),
            (
                "whole numbers already in bucket order",
                json!([1, 2, 3]),
                json!([1, 2, 3]),
            ),
            (
                // A double is keyed by its bits, which is not its figure: `1.0` and `1`
                // are two elements, and the double sits in the first bucket.
                "a figure written as a double and as a whole number",
                json!([1, 1.0, "1", true]),
                json!([1.0, 1, "1", true]),
            ),
            (
                // Two objects that differ only in the order their members were written
                // are ONE element, and the first of them is the one the answer carries.
                "objects written in two member orders",
                json!([{ "a": 1, "b": [2] }, { "b": [2], "a": 1 }, [1, 2], [2, 1]]),
                json!([[2, 1], [1, 2], { "a": 1, "b": [2] }]),
            ),
            (
                "a null and a flag",
                json!([null, false, null]),
                json!([null, false]),
            ),
            (
                "the same string twice",
                json!(["z", "z"]),
                json!(["z"]),
            ),
            (
                // Past three quarters of sixteen buckets the table doubles, so a figure's
                // bucket is its low five bits rather than its low four: sixteen then
                // follows the figures below it rather than leading them.
                "more elements than the first table holds",
                json!([16, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
                json!([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 16]),
            ),
        ];

        for (case, items, expected) in rows {
            let items = items.as_array().expect("the row is an array").clone();
            let answered = Value::Array(distinct_in_set_order(items));
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected}, got {answered}"
            );
        }
    }
}
