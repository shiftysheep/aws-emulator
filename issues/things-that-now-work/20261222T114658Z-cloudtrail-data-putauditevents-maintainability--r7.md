Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.cloudtraildata#CloudTrailDataService
Issue-Commit: 8a1c15c9cde1784b7aaf966db361296546f33855

# state.rs carries two leftovers of the control-plane seam: a doc link to a function that does not exist, and a public ingest-log accessor with no caller

_Filed: 2026-12-22T11:46:58Z_
_Operation: PutAuditEvents | Class: maintainability_

> _Note: this issue was identified against the code base at commit `8a1c15c9cde1784b7aaf966db361296546f33855`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Two dead leftovers sit in this crate's state module, both from the control-plane seam that `PutAuditEvents` ingests through.

1. `register_channel`'s doc tells a reader that the channel's external-id requirement is carried into this registry "through [`set_channel_external_id_requirement`]" (state.rs:522). No such function exists anywhere in the crate (or the repo): the seam that actually writes the channel's resource policy — and therefore its external-id requirement — is `set_channel_resource_policy` (state.rs:587), which the SAME file names correctly in the other place it is referenced (state.rs:249-250, "Written by [`set_channel_resource_policy`]"). So state.rs documents one seam under two names, one of which resolves to nothing; it is a broken intra-doc link that `cargo doc` warns on, and it misdirects the next control-plane integrator looking for the setter.

2. `Channel::event_id_for` (state.rs:431) is a public accessor over the ingest log with NO caller: not `src/ops/put_audit_events.rs`, not `src/service/*`, not the crate's tests, and not the CloudTrail control-plane crate that reads this registry (it reads `channel_ingestion`, cloudtrail channels.rs:456). It was added for the control-plane reporting seam — the fixed event-propagation issue cites it as one of "the readers that could deliver it" — but the delivered seam answers through `latest_ingest`/`latest_refusal` instead (state.rs:645-654), so the accessor is a leftover. It also scans from the OLDEST retained entry ("the first retained event carrying `source_id`"), while every fact this registry actually reports about an assigned event id is the NEWEST one, so if a future caller did reach for it the two readings would disagree.

Neither leftover is reachable from any response, so deleting the dead accessor and pointing the doc at `set_channel_resource_policy` changes no response and no existing test.

## Evidence

The doc names a seam that does not exist — services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs:519-524:
```
/// What the channel's `externalId` requirement is does NOT come from here: it is stated
/// by the channel's RESOURCE POLICY, which no create carries (`cloudtrail:CreateChannel`
/// has no policy member), so the call that attaches, replaces or detaches that policy is
/// what carries it, through [`set_channel_external_id_requirement`]. A channel this
/// function has just registered therefore requires none, ...
```
The function that actually exists — state.rs:587:
```
pub fn set_channel_resource_policy<Eng: Send + Sync + 'static>(
```
and the same file naming it correctly elsewhere — state.rs:249-250:
```
    /// Written by [`set_channel_resource_policy`], the
    /// seam the call that attaches, replaces or detaches that policy drives.
```
A repo-wide grep for `set_channel_external_id_requirement` returns exactly one hit: state.rs:522 (the doc itself). There is no definition.

The uncalled accessor — state.rs:429-436:
```
    /// The event id this channel assigned to the first retained event carrying
    /// `source_id`, if any.
    pub fn event_id_for(&self, source_id: &str) -> Option<&str> {
        self.ingested
            .iter()
            .find(|e| e.source_id == source_id)
            .map(|e| e.event_id.as_str())
    }
```
A repo-wide grep for `event_id_for` returns only that definition in `src/` plus prose inside the already-fixed issue `issues/things-that-now-work/20261120T181532Z-cloudtrail-data-putauditevents-event-propagation.md:20` ("the readers that could deliver it already exist: ... `pub fn event_id_for(&self, source_id: &str) -> Option<&str>`"). The seam that WAS delivered reads other accessors instead — state.rs:645-654 inside `channel_ingestion`: `let attempt = channel.latest_attempt()?; let accepted = channel.latest_ingest();` — and the control-plane consumer calls only `channel_ingestion` (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/state/channels.rs:456).

Test coverage that must stay unchanged: the sibling accessors are pinned by tests/all/put_audit_events.rs:379 `ingest_accumulates_in_the_channel_across_calls` (reads `c.events()`, line 249), tests/all/put_audit_events.rs:1251 `the_ingest_log_is_bounded_by_its_retention_limits` (reads `retained_event_count()`/`retained_bytes()`, line 263) and tests/all/put_audit_events.rs:2117 `ingest_report_and_retire_reach_the_channel_through_one_resolution`; the external-id seam this doc describes is pinned by tests/all/put_audit_events.rs:1042 `ownership_and_external_id_decide_permission` (seeds via `.requiring_external_id("secret-123")`, line 1052) and tests/all/channel_arn_refusals.rs:1054 (line 998). None of them names `event_id_for` or `set_channel_external_id_requirement`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs and read `register_channel`'s doc at lines 519-524: it directs the reader to `[`set_channel_external_id_requirement`]`.
2. Grep the repository for `set_channel_external_id_requirement`: the only hit is that doc line (state.rs:522) — no such item is defined; the real seam is `set_channel_resource_policy` at state.rs:587, which the same file names correctly at state.rs:249-250.
3. Build the crate docs (`cargo doc -p service-com-amazonaws-cloudtraildata-cloudtraildataservice`): the link resolves to nothing and rustdoc reports a broken intra-doc link.
4. Grep the repository for `event_id_for`: the only hit in any `src/` or `tests/` tree is the definition at state.rs:431, so the public accessor has no caller — the control-plane consumer reads `channel_ingestion` (cloudtrail channels.rs:456), which uses `latest_attempt`/`latest_ingest` (state.rs:645-654) instead.
5. Delete `Channel::event_id_for` and repoint the doc at `set_channel_resource_policy`, then run the crate's test target (`tests/all.rs`): every suite still passes and no response body changes.
