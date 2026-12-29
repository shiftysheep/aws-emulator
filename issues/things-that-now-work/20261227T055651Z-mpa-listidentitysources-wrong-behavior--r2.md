Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 4731454d787dc429463aca1f847e6a7dd27bd74a

# ListIdentitySources' status-code comment names the statuses this service reaches as "CREATING, then ACTIVE", while the listing also reports DELETING sources — the statuses its sibling read's identical comment lists in full

_Filed: 2026-12-27T05:56:51Z_
_Operation: ListIdentitySources | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4731454d787dc429463aca1f847e6a7dd27bd74a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`list_identity_sources.rs` and `get_identity_source.rs` render an identity source's `StatusCode` / `StatusMessage` the same way (both hard-code `None`) and justify it with the same sentence, but the two copies enumerate different status sets. The listing's copy says a source "in a status this service reaches on its own (`CREATING`, then `ACTIVE`)" carries neither, naming two statuses; the single-source read's copy says "(`CREATING`, `ACTIVE`, `DELETING`)", naming three.

The three-status copy is the correct one for BOTH reads: a source whose deletion has started is reported `DELETING` by this very listing until its removal comes due. `state.rs` states that ("The source is reported `DELETING` … until the removal comes due, and is gone afterwards, so `ListIdentitySources` omits it"), `identity_sources_in_creation_order` — the ordering this handler pages over — filters nothing by status, and `tests/all/identity_source_deletion.rs` pins it ("`ListIdentitySources` reports it `DELETING` straight after the call and omits it afterwards"). So the listing's own comment denies a status its own answers carry.

Nothing behavioural follows: both renderings report no status code, which is right for `DELETING` too. The defect is that one justification is written twice and the copies disagree about which statuses they are justifying, so a maintainer reading the listing's copy before touching the rendering believes a `DELETING` source never reaches this code path. Making the two copies name the same three statuses leaves every response and every existing test unchanged.

## Evidence

The two-status copy — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/list_identity_sources.rs:226-232`:
```
        // Every `IdentitySourceStatusCode` the model declares is a FAILURE reason
        // (`ACCESS_DENIED`, `DELETION_FAILED`, `IDC_INSTANCE_NOT_FOUND`,
        // `IDC_INSTANCE_NOT_VALID`) and `StatusMessage` explains one, so a source in a
        // status this service reaches on its own (`CREATING`, then `ACTIVE`) carries
        // neither.
        status_code: None,
        status_message: None,
```

The three-status copy of the same sentence — `src/ops/get_identity_source.rs:287-293`:
```
        // Every `IdentitySourceStatusCode` the model declares is a FAILURE reason
        // (`ACCESS_DENIED`, `DELETION_FAILED`, `IDC_INSTANCE_NOT_FOUND`,
        // `IDC_INSTANCE_NOT_VALID`) and `StatusMessage` explains one, so a source in a
        // status this service reaches on its own (`CREATING`, `ACTIVE`, `DELETING`)
        // carries neither — the same rendering `ListIdentitySources` reports.
        status_code: None,
        status_message: None,
```

The code that bears out the three-status reading — `src/state.rs:56-62`:
```
//! * The removal of an identity source whose deletion `DeleteIdentitySource` started
//!   ([`IDENTITY_SOURCE_DELETION_DELAY`]). The source is reported `DELETING` — the
//!   model's other non-terminal `IdentitySourceStatus` token — until the removal comes
//!   due, and is gone afterwards, so `ListIdentitySources` omits it.
```
and the ordering this handler pages over, which filters no status — `src/state.rs:3963-3970`:
```
    /// Every stored identity source in creation order — the stable ordering
    /// `ListIdentitySources` pages over.
    #[must_use]
    pub fn identity_sources_in_creation_order(&self) -> Vec<&IdentitySource> {
        let mut sources: Vec<&IdentitySource> = self.identity_sources.values().collect();
        sources.sort_by_key(|source| source.seq);
        sources
    }
```
reached from `src/ops/list_identity_sources.rs:185-191` (`state.identity_sources_in_creation_order()`).

Test coverage the fix must leave untouched — `tests/all/identity_source_deletion.rs:6-8`:
```
//! out of the store — the stored record is put into `DELETING` and is gone once that
//! …
//! `ListIdentitySources` reports it `DELETING` straight after the call and omits it
```
plus `tests/all/identity_sources.rs` and `tests/all/identity_source_portal_on_leaving_creating.rs`, which pin the listed entry's members. A comment-only correction changes no assertion.

## Steps to Reproduce

1. Read `src/ops/list_identity_sources.rs:226-232`: the comment justifies `status_code: None` for "a status this service reaches on its own (`CREATING`, then `ACTIVE`)".
2. Read `src/ops/get_identity_source.rs:287-293`: the identical justification for the identical rendering names "(`CREATING`, `ACTIVE`, `DELETING`)" and says it is "the same rendering `ListIdentitySources` reports".
3. Read `src/state.rs:56-62` and `src/state.rs:3963-3970`: a source whose deletion has started is reported `DELETING` until its removal comes due, and the ordering `ListIdentitySources` pages over returns every stored source regardless of status.
4. Call `CreateIdentitySource`, then `DeleteIdentitySource`, then `ListIdentitySources` within the deletion delay — as `tests/all/identity_source_deletion.rs:8` states, the listing reports the source `DELETING`, a status its own comment says this code path never sees.
