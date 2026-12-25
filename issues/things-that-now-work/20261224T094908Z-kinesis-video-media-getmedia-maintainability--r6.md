Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: f1a60bc95e5651fb52e743146e3737e1383d6cf3

# State a stream's fragment-number ordering once for both read planes instead of two copies whose docs each say the other must change with it

_Filed: 2026-12-24T09:49:08Z_
_Operation: GetMedia | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f1a60bc95e5651fb52e743146e3737e1383d6cf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "a stream's fragment numbering is one order" is implemented twice: `fragment_number_order` in this service's `GetMedia` handler (used to order the payload's chunks, to resolve the FRAGMENT_NUMBER cursor and to find the chunk NOW starts at) and `numeric_order` in the archived-media read plane (used to order the same stream's archived fragment list). Each copy's doc comment names the other and states that changing one obliges changing the other, which is precisely the drift hazard a single statement removes.

The copies have ALREADY drifted on their domain. `fragment_number_order` deliberately compares by significant-digit count and then bytewise, because the modelled `FragmentNumberString` is up to 128 decimal digits, "wider than any integer type this platform has". `numeric_order` parses into `u128`, which holds at most 39 digits, and falls back to a plain lexicographic compare for anything wider — so for a 40-digit number the two planes of one stream order the same pair of numbers differently, while both docs assert they order them the same way.

This crate already states exactly this kind of two-plane rule ONCE, in the same file family and for the same reason: `crate::state::epoch_millis` delegates to the archive plane's `epoch_millis` rather than hand-rolling a second conversion "that could drift from it" (and a maintainability issue filed on that very duplication has since been fixed). The dependency edge is already in place and already used for shared rules: `get_media.rs` calls the archive crate's `invalid_fragment_numbers_message` and `STREAM_NOT_FOUND_MESSAGE`, and `state.rs` its `epoch_millis`/`from_epoch_millis`. The ordering rule is the remaining copy.

Fix shape: state the order in one place and have the other plane call it, keeping the media plane's wider reading (digit count, then bytes) as the one statement, so neither plane's domain narrows. No response changes: every fragment number either plane mints comes from the same `u64` counter (`state.rs:764`), so it is at most 20 digits — inside both readings alike.

## Evidence

Copy 1 — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:700-727:
```
/// Order two fragment numbers as the stream's numbering orders them: by the VALUE of the
/// decimal number each spells.
///
/// A fragment number is a decimal string of up to 128 digits (the modelled
/// `FragmentNumberString`, `^[0-9]+$`), which is wider than any integer type this platform
/// has, so the spellings are compared by how many significant digits each carries and then
/// byte by byte — which for decimal text is numeric order. [...]
///
/// The stream's ARCHIVE read plane orders the same numbers the same way, for the same
/// reason, where it holds its own fragments in ingestion order
/// (`service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader`'s `numeric_order`):
/// one stream's numbering is one order, so if either of the two is ever changed the other
/// has to change with it.
fn fragment_number_order(left: &str, right: &str) -> std::cmp::Ordering {
    fn digits(number: &str) -> Option<&str> {
        (!number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| number.trim_start_matches('0'))
    }
    match (digits(left), digits(right)) {
        (Some(left), Some(right)) => left
            .len()
            .cmp(&right.len())
            .then_with(|| left.cmp(right)),
        _ => left.cmp(right),
    }
}
```

Copy 2 — services/service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader/src/state.rs:2139-2153:
```
/// Order two fragment numbers the way ingestion order does: numerically when
/// both are decimal (the model's `^[0-9]+$`), lexicographically otherwise, so a
/// non-decimal number still sorts deterministically instead of panicking.
///
/// The stream's LIVE read plane orders the same numbers the same way, where it
/// answers a session's chunks in the order `GetMedia` documents for them
/// (`service_com_amazonaws_kinesisvideomedia_awsacuityinletservice`'s
/// `fragment_number_order`): one stream's numbering is one order, so if either of
/// the two is ever changed the other has to change with it.
fn numeric_order(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.parse::<u128>(), b.parse::<u128>()) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        _ => a.cmp(b),
    }
}
```
The drift the two docs deny: `u128` holds 39 decimal digits, so for the model's 128-digit `FragmentNumberString` copy 2 falls to `a.cmp(b)` (lexicographic) where copy 1 still compares by significant-digit count.

This crate's own convention for the identical situation — src/state.rs:1435-1447:
```
/// `t` as milliseconds since the Unix epoch (negative before it), the unit Kinesis
/// Video Streams reports its `AWS_KINESISVIDEO_*_TIMESTAMP` MKV tags in.
///
/// One ingest records one fragment on BOTH read planes of a stream
/// ([`...::ingest_fragment`]), and both
/// report that fragment's instants in this unit, so the reading is stated ONCE — by the
/// sibling read plane's [`archive::epoch_millis`] [...] rather
/// than by a second conversion here that could drift from it.
pub fn epoch_millis(t: SystemTime) -> i64 {
    archive::epoch_millis(t)
}
```
The edge is already used for shared rules — src/ops/get_media.rs:260-266 calls `::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::invalid_fragment_numbers_message`, and src/ops/get_media.rs:1303 its `STREAM_NOT_FOUND_MESSAGE`.

Why no response or test changes: every number either plane holds is minted from one `u64` counter — src/state.rs:764-765:
```
        let fragment_number = stream.next_fragment_number.to_string();
        stream.next_fragment_number += 1;
```
so it is at most 20 digits, which both readings order identically.

Test coverage that pins the behaviour to stay unchanged: tests/all/get_media_fragment_number_order.rs — `a_payload_answers_its_chunks_in_fragment_number_order`, `resuming_on_a_chunks_token_delivers_the_chunks_it_had_left`, `a_reconnecting_producers_media_is_read_back_in_fragment_number_order`; its oracle already reads a number as `u128` and says so — tests/all/get_media.rs:503-509:
```
/// Reads a number as a `u128`, which every number a suite of this target seeds fits in;
/// the handler compares the modelled 128-DIGIT width instead, so an oracle for numbers
/// past `u128` would have to compare them by significant digits as it does.
pub(crate) fn in_fragment_number_order(numbers: &[String]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..numbers.len()).collect();
    order.sort_by_key(|at| numbers[*at].parse::<u128>().unwrap_or(u128::MAX));
```
Plus the handler's own unit tests in src/ops/get_media.rs (`a_payload_answers_its_chunks_in_fragment_number_order` path via `delivery_order`) and the archive crate's fragment-list ordering suites.

## Steps to Reproduce

1. Open services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:700-727 and read `fragment_number_order` together with its doc sentence "one stream's numbering is one order, so if either of the two is ever changed the other has to change with it".
2. Open services/service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader/src/state.rs:2139-2153 and read `numeric_order` with the mirrored sentence: two functions, one rule.
3. Compare their domains: `numeric_order` parses into `u128` (39 decimal digits) and falls back to lexicographic order beyond that, while `fragment_number_order` compares by significant-digit count for the modelled 128-digit `FragmentNumberString` — the copies already order a 40-digit pair differently while both docs say they agree.
4. Contrast with src/state.rs:1435-1447, where this crate states the OTHER two-plane rule (the epoch-millisecond reading) exactly once by delegating to the archive plane, "rather than by a second conversion here that could drift from it".
5. Note src/ops/get_media.rs:260-266 and :1303 already call into the archive crate for shared rules, so sharing this one needs no new dependency.
