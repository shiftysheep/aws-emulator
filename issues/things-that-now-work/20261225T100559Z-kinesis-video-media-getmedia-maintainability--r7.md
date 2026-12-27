Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: b12b0c59b1cc420da0ebfea8f6a90cc08bba06bb

# Fold GetMedia's hand-rolled wire-timestamp rounding into the sibling reader the crate already delegates every other shared reading to

_Filed: 2026-12-25T10:05:59Z_
_Operation: GetMedia | Class: maintainability_

> _Note: this issue was identified against the code base at commit `b12b0c59b1cc420da0ebfea8f6a90cc08bba06bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartSelector$StartTimestamp` is converted to epoch milliseconds by a private copy of a rounding rule the crate's own dependency already publishes. `crate::ops::get_media::wire_timestamp_millis` re-implements `secs * 1000 + (subsec_nanos + half a millisecond) / 1_000_000`, together with its own `HALF_MILLISECOND_NANOS` constant, while `service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::date_time_millis` — a crate already in this crate's dependency graph, cited by name in the doc comment sitting directly above the copy — states exactly that computation with its own `HALF_MILLI_NANOS`. Everywhere else this crate deliberately refuses to keep a second copy of such a reading: `crate::state::epoch_millis` is a one-line delegation to the same sibling crate "rather than by a second conversion here that could drift from it", and `get_media::fragment_number_order` delegates for the same stated reason. The two copies of the rounding can already be seen drifting: the sibling saturates where this one uses checked arithmetic. The fix is to express the one rounding rule once, keeping the out-of-range refusal this route answers (`StartSelector.StartTimestamp is out of range.`) and every existing response byte-for-byte identical.

## Evidence

Copy 1 — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:518-541:
```
/// Half a millisecond, in nanoseconds: what [`wire_timestamp_millis`] adds before it
/// divides, which is what makes that division round to the nearest millisecond.
const HALF_MILLISECOND_NANOS: i64 = 500_000;
...
/// The sibling read plane reads the same wire form at the same resolution
/// ([`::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::date_time_millis`]),
/// so one archive is queried in one integer space.
...
fn wire_timestamp_millis(value: &::aws_smithy_types::DateTime) -> Option<i64> {
    value.secs().checked_mul(1000).and_then(|millis| {
        millis.checked_add((i64::from(value.subsec_nanos()) + HALF_MILLISECOND_NANOS) / 1_000_000)
    })
}
```

Copy 2 — services/service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader/src/state.rs:63-70 (the API the doc above names, in a crate this one already depends on):
```
pub fn date_time_millis(value: &::aws_smithy_types::DateTime) -> i64 {
    const HALF_MILLI_NANOS: i64 = 500_000;
    let nanos = i64::from(value.subsec_nanos());
    value
        .secs()
        .saturating_mul(1000)
        .saturating_add((nanos + HALF_MILLI_NANOS) / 1_000_000)
}
```

The crate's own stated policy for exactly this kind of reading, which it follows twice and breaks once:
- services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/state.rs:1437-1446: "both report that fragment's instants in this unit, so the reading is stated ONCE — by the sibling read plane's [`archive::epoch_millis`] ... rather than by a second conversion here that could drift from it" followed by `pub fn epoch_millis(t: SystemTime) -> i64 { archive::epoch_millis(t) }`.
- services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:707-718: "so the order is stated ONCE, by the sibling read plane's [`...state::fragment_number_order`], rather than by a second comparison here that could drift from it" followed by a one-line delegation.

Test coverage that pins the behaviour the fix must not change: tests/all/get_media_one_stamp_reading.rs:37-43 sends an instant "as the epoch-seconds number restJson1 binds a timestamp from, whose decimal fraction of a second is not a binary fraction, so a handler reading it has to round it back to the millisecond the client meant"; tests/all/get_media_timestamp_cursor.rs (both timestamp selectors over shared instants); tests/all/both_read_planes_one_epoch_reading.rs for the reporting direction.

## Steps to Reproduce

1. Open services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs and read lines 518-541: the `HALF_MILLISECOND_NANOS` constant and `wire_timestamp_millis`.
2. Open services/service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader/src/state.rs lines 63-70 and compare `date_time_millis`: the same `secs * 1000 + (subsec_nanos + 500_000) / 1_000_000` rounding with its own copy of the half-millisecond constant.
3. Note that the doc comment above the first copy names the second as the place the reading is stated, and that the same crate delegates `epoch_millis` (src/state.rs:1444) and `fragment_number_order` (src/ops/get_media.rs:714) to that same sibling for the stated reason that a second copy could drift.
4. Observe the drift that already exists: the sibling saturates (`saturating_mul`/`saturating_add`) while the copy here uses `checked_mul`/`checked_add` and answers `InvalidArgumentException` for the values it refuses — so one wire timestamp has two readings in the tree.
5. Run `cargo test -p service-com-amazonaws-kinesisvideomedia-awsacuityinletservice` before and after folding the rounding into one statement: get_media_one_stamp_reading, get_media_timestamp_cursor and both_read_planes_one_epoch_reading must pass unchanged, including the `StartSelector.StartTimestamp is out of range.` refusal.
