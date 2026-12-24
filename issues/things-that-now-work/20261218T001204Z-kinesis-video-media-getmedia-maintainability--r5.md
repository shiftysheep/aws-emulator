Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 1da3e2b817e525976cd8489b511c80f47fff694e

# State the epoch-millisecond conversion once for both read planes instead of hand-rolling a second copy

_Filed: 2026-12-18T00:12:04Z_
_Operation: GetMedia | Class: maintainability_

> _Note: this issue was identified against the code base at commit `1da3e2b817e525976cd8489b511c80f47fff694e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The timestamps a `GetMedia` chunk reports (`AWS_KINESISVIDEO_SERVER_TIMESTAMP`, `AWS_KINESISVIDEO_PRODUCER_TIMESTAMP`, `AWS_KINESISVIDEO_MILLIS_BEHIND_NOW`) and the instant a continuation token states it was minted at are all produced by `crate::state::epoch_millis`, a hand-rolled `SystemTime` -> epoch-millisecond conversion in this crate's `state.rs`. The Kinesis Video Archived Media crate — which this crate already declares as a direct dependency and imports as `archive`, and which this crate already uses as the ONE statement of several rules both read planes share (the stream-not-found sentence, the invalid-fragment-number sentence, the continuation-token lifetime) — publishes the identical computation as `pub fn epoch_millis`.

The two copies are the same rule: one ingest write records one fragment on BOTH read planes (`ingest_fragment`), and both planes then report that fragment's two instants in epoch milliseconds, so if either copy is ever changed the two planes disagree about the timestamps of one fragment. This crate's own handler already names that hazard for the sibling conversion of the same quantity (`wire_timestamp_millis` vs `archive::date_time_millis`): "so one archive is queried in one integer space".

The two bodies differ only in the pre-epoch overflow branch (`-i64::MAX` here vs `i64::MIN` there), which needs a `SystemTime` some 292 million years before the Unix epoch to reach, so no instant this service can store or read distinguishes them: delegating to the dependency's function leaves every response byte and every existing test unchanged.

## Evidence

This crate's copy — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/state.rs:1418-1425:
```
/// `t` as milliseconds since the Unix epoch (negative before it), the unit Kinesis
/// Video Streams reports its `AWS_KINESISVIDEO_*_TIMESTAMP` MKV tags in.
pub fn epoch_millis(t: SystemTime) -> i64 {
    match t.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_millis()).unwrap_or(i64::MAX),
    }
}
```
The dependency's copy — services/service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader/src/state.rs:38-44:
```
pub fn epoch_millis(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_millis())
            .map_or(i64::MIN, |millis| -millis),
    }
}
```
That crate is already a direct dependency and is already imported in the very file holding the second copy — Cargo.toml:31 `service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader = { workspace = true }` and src/state.rs:53 `use ::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state as archive;` — and this crate already states other cross-plane rules once through it: src/ops/get_media.rs:262 (`...::state::invalid_fragment_numbers_message`), src/ops/get_media.rs:1270 (`...::state::STREAM_NOT_FOUND_MESSAGE`), src/state/continuation_token.rs:50-53 (`...::state::DEFAULT_SESSION_EXPIRES_SECS`).

The crate itself states the drift hazard for the sibling conversion of the same quantity — src/ops/get_media.rs:530-533:
```
//! The sibling read plane reads the same wire form at the same
//! resolution
//! ([`::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::date_time_millis`]),
//! so one archive is queried in one integer space.
```
GetMedia reaches the duplicated copy on every served chunk — src/ops/get_media.rs:547-557:
```
fn server_millis_of(fragment: &crate::state::Fragment) -> i64 {
    crate::state::epoch_millis(fragment.server_timestamp)
}
...
fn producer_millis_of(fragment: &crate::state::Fragment) -> i64 {
    crate::state::epoch_millis(fragment.producer_timestamp)
}
```
and src/state/continuation_token.rs:204-206 (`token_millis` -> `super::epoch_millis`).

Tests that cover both sides and must stay green unchanged: tests/all/get_media_one_stamp_reading.rs:149-209 ("a chunk's framing states the same millisecond reading of the fragment's capture and receive instants"), tests/all/get_media.rs:584 `earliest_returns_every_persisted_chunk_with_its_metadata`, tests/all/get_media_now_selector.rs:223 `now_starts_at_the_chunk_the_service_received_most_recently`, and the token-window cases in src/state/continuation_token.rs:273 `a_token_is_live_until_its_lifetime_has_passed`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/state.rs:1418 and read `epoch_millis`.
2. Open services/service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader/src/state.rs:38 and read the identically-shaped `pub fn epoch_millis`.
3. Confirm the second crate is already a direct dependency (Cargo.toml:31) and already imported in the first file (src/state.rs:53), and that this crate already routes other shared rules through it (src/ops/get_media.rs:262, src/ops/get_media.rs:1270, src/state/continuation_token.rs:50).
4. Note that a change to either copy alone makes the two read planes report different epoch milliseconds for the ONE fragment that `ingest_fragment` writes to both (src/state.rs:856-887).
