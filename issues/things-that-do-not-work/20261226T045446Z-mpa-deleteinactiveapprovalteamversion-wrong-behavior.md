Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 8289d8e64d96430385ba8797c547fb6971947aa4

# The handler header says any VersionId other than the live one is an idempotent no-op, which the same header and the handler's own pending-update branch both contradict

_Filed: 2026-12-26T04:54:46Z_
_Operation: DeleteInactiveApprovalTeamVersion | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8289d8e64d96430385ba8797c547fb6971947aa4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ops/delete_inactive_approval_team_version.rs` states the operation's idempotent-no-op rule twice, and the two copies disagree.

The module header enumerates the pairs that "name NOTHING this store holds" as (a) an ARN under which no team is stored and (b) "a `VersionId` other than the stored team's current one", and says such a pair "is a success that changes nothing". That enumeration is false for one of exactly two version ids a team can hold: the version the team was ASKED TO APPROVE (`ApprovalTeam::pending_update.version_id`) is other than the team's current `version_id`, yet the store holds it and the handler never treats it as absent. For that version the handler either

* removes the stored pending update and answers 200 — a success that very much changes state, because `GetApprovalTeam` then stops reporting `PendingUpdate` and `UpdateSessionArn` for that team — or
* answers `ConflictException` (409) while the version is still one the team is moving to.

The same header already says so two paragraphs earlier ("Deleting the version a team was asked to approve leaves the team running on the version it already had"), and the handler's own inline comment states the rule correctly ("neither the stored team's current one nor the version it has been asked to approve"). So one rule has three homes in this one file and the header copy is the wrong one — exactly the reader-facing invariant someone relies on when deciding whether a `(Arn, VersionId)` pair needs a store lookup at all. Correcting the header sentence to the inline comment's wording changes no response and no test.

## Evidence

The false enumeration — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/delete_inactive_approval_team_version.rs:37-40`:
```
//! A pair that names NOTHING this store holds — an ARN under which no team is stored, or
//! a `VersionId` other than the stored team's current one — is a success that changes
//! nothing: the operation is `@idempotent`, so asking for a version that is already gone
//! leaves the caller in the state it asked for.
```

The same header contradicting it — `delete_inactive_approval_team_version.rs:26-28`:
```
//! Deleting the version a team was asked to approve leaves the team running on the
//! version it already had; deleting the version it IS running on takes the team with it,
//! the store holding one live version per team.
```

The handler's own inline comment, which states the rule correctly — `delete_inactive_approval_team_version.rs:360-364`:
```
        // What the decision needs, read out of the store before anything is removed. A
        // pair naming no stored version — an ARN under which no team is stored, or a
        // `VersionId` that is neither the stored team's current one nor the version it has
        // been asked to approve — leaves the caller in the state it asked for, so the
        // idempotent delete answers success and writes nothing.
```

And the code that bears the comment out, not the header — `delete_inactive_approval_team_version.rs:425-448`:
```
        if let Some(requested) = team
            .pending_update
            .as_ref()
            .filter(|update| update.version_id == input.version_id)
        {
            if !RefusedVersion::Requested
                .deletable()
                .contains(&requested.status)
            {
                return Err(conflict(
                    RefusedVersion::Requested,
                    requested.status.as_wire(),
                    ...
                ));
            }
            if let Some(team) = state.team_mut(&input.arn) {
                team.remove_pending_update();
            }
            return Ok(DeleteInactiveApprovalTeamVersionOutput {});
        }
```

That the removal is observable (so "changes nothing" is false) — `src/ops/get_approval_team.rs:278-281` reports `UpdateSessionArn` and `:295` reports `PendingUpdate` straight off `team.pending_update`, and `src/state.rs:1874-1879` `remove_pending_update` sets `self.pending_update = None`.

Test coverage the fix must leave untouched: `tests/all/absent_approval_team_version_delete.rs` pins the genuine no-op (absent ARN / unknown version), while `tests/all/inactive_team_version_deletion.rs` and `tests/all/version_delete_refusal_statuses.rs` pin the pending-update version's 200-that-removes and its 409. A header-only correction changes no response and no assertion in any of them.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/delete_inactive_approval_team_version.rs:37-40`: a `VersionId` "other than the stored team's current one" is said to name nothing the store holds and to be "a success that changes nothing".
2. Read lines 26-28 of the same header: deleting "the version a team was asked to approve" is described as a real deletion that leaves the team on its previous version — a version id that is, by construction, other than the current one.
3. Read the handler's inline comment at lines 360-364: it scopes the no-op to a `VersionId` that is "neither the stored team's current one nor the version it has been asked to approve".
4. Read lines 425-448: a request whose `VersionId` equals `team.pending_update.version_id` is answered either with `ConflictException` (409) or with a 200 that calls `team.remove_pending_update()` — never with the header's "success that changes nothing".
5. Conclude that the header's enumeration of the idempotent-no-op case is false for one of the two version ids a team holds, and disagrees with both the rest of the same header and the code beneath it.
