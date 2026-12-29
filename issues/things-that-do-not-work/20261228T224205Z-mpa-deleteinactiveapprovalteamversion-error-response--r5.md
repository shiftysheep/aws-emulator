Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: b1b71d0a7914123fa7ec5b1a9ef0acfd5a3c14f9

# The delete's not-found contrast names two of the operations that answer RESOURCE_NOT_FOUND_MESSAGE for an absent team, and omits the one that answers a different sentence

_Filed: 2026-12-28T22:42:05Z_
_Operation: DeleteInactiveApprovalTeamVersion | Class: error-response_

> _Note: this issue was identified against the code base at commit `b1b71d0a7914123fa7ec5b1a9ef0acfd5a3c14f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

DeleteInactiveApprovalTeamVersion's module header closes its "an absent target is a 200, not a 404" argument with a census of WHICH operations do report that an approval team is absent, and with WHICH sentence. The census names exactly two operations (`GetApprovalTeam`, `StartActiveApprovalTeamDeletion`) and calls them "the ARN-addressed REPORTING operations".

That census is wrong in both directions against this same crate:

* Two further ARN-addressed operations of this crate answer 404 with the very same `crate::state::resource_not_found()` sentence for the very same absent approval-team ARN — `UpdateApprovalTeam` and `ListSessions` — and neither is named. (`ListSessions` is an ARN-addressed *reporting* operation, so it is not excluded by the "REPORTING" qualifier either.)
* `StartApprovalTeamBaseline` is ARN-addressed by the same `ApprovalTeamArn` and answers 404 for the same absent team with a DIFFERENT sentence, `crate::state::required_resource_not_found()` — and the census does not mention that the sentence it names is not the only 404 sentence an absent approval team earns.

A maintainer diffing this header against the handlers reads that `RESOURCE_NOT_FOUND_MESSAGE` is answered for an absent approval-team ARN by exactly two operations, when four answer it and a fifth answers a second sentence for the same ARN. The header is this operation's one statement of the not-found contrast, so the contrast it states is the one a reader will carry to the other handlers.

## Evidence

The census, in `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/delete_inactive_approval_team_version.rs:56-61`:

```
//! So the modelled `ResourceNotFoundException` (404) is NOT what an absent target earns
//! here: a caller learns that an approval team does not exist from the ARN-addressed
//! REPORTING operations (`GetApprovalTeam`, `StartActiveApprovalTeamDeletion`), which
//! answer 404 with [`crate::state::RESOURCE_NOT_FOUND_MESSAGE`] for the very ARN this
//! delete answers 200 for. Both halves of that contrast are pinned by
//! `tests/all/absent_approval_team_version_delete.rs`.
```

The operations it omits, all keyed by the same approval-team ARN, in the same crate:

`src/ops/update_approval_team.rs:344-350`
```
        let not_found = || {
            UpdateApprovalTeamError::Modeled(
                UpdateApprovalTeamErrorModeled::ResourceNotFoundException(
                    crate::state::resource_not_found(),
                ),
            )
        };
```

`src/ops/list_sessions.rs:294-301`
```
                // The one message this service answers every resource lookup that
                // resolves to nothing with: a service constant that names neither the
                // operation nor the ARN asked for (`crate::state::resource_not_found`).
                return Err(ListSessionsErrorModeled::ResourceNotFoundException(
                    crate::state::resource_not_found(),
                )
                .into());
```

And the one that answers a SECOND sentence for the same absent team, `src/ops/start_approval_team_baseline.rs:236-245`
```
            // This operation does not REPORT the team it is given: the team is what the
            // session it mints requires, so the refusal is worded for a resource the
            // request needs (`crate::state::required_resource_not_found`) rather than with
            // the sentence the ARN-addressed lookups answer for the same ARN.
            return Err(
                StartApprovalTeamBaselineErrorModeled::ResourceNotFoundException(
                    crate::state::required_resource_not_found(),
                )
                .into(),
            );
```

The two sentences are distinct constants in `src/state.rs:4771` (`RESOURCE_NOT_FOUND_MESSAGE = "The requested resource does not exist."`) and `src/state.rs:4795` (`REQUIRED_RESOURCE_NOT_FOUND_MESSAGE`).

Test coverage of the behaviour the census describes: `tests/all/absent_approval_team_version_delete.rs` (the 200-vs-404 contrast the header cites) and `tests/all/resource_arn_reads.rs` / `tests/all/session_listing.rs` (the 404 answers of the omitted reads).

## Steps to Reproduce

1. Read `src/ops/delete_inactive_approval_team_version.rs:56-61` and note it names `GetApprovalTeam` and `StartActiveApprovalTeamDeletion` as the operations that answer 404 with `RESOURCE_NOT_FOUND_MESSAGE` for an approval-team ARN this delete answers 200 for.
2. grep the crate for `resource_not_found()` and observe `src/ops/update_approval_team.rs:347` and `src/ops/list_sessions.rs:298` answer the same sentence for the same absent approval-team ARN, and are not named.
3. grep for `required_resource_not_found()` and observe `src/ops/start_approval_team_baseline.rs:242` answers a DIFFERENT 404 sentence for the same absent approval-team ARN, which the census does not account for.
4. Conclude the census names two of the four operations that answer the sentence it quotes, and omits the one operation that answers a second sentence for the same ARN.
