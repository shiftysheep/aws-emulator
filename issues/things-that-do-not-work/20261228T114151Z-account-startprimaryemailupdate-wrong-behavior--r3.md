Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 2a1c647ca5b52c6839f60ebf8be77bc65afa67d4

# state.rs documents PrimaryEmailUpdateStatus as a four-value enum twice, while the model, the generated constant and this crate's own mpa.rs all say five

_Filed: 2026-12-28T11:41:51Z_
_Operation: StartPrimaryEmailUpdate | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2a1c647ca5b52c6839f60ebf8be77bc65afa67d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` introduces the two primary-email update statuses it defines (`PENDING`, written by `StartPrimaryEmailUpdate`, and `ACCEPTED`, written by `AcceptPrimaryEmailUpdate`) as "one of that enum's four values" and "another of that enum's four values", naming `PRIMARY_EMAIL_UPDATE_STATUS_VALUES` as the source. That census is wrong: `PrimaryEmailUpdateStatus` has FIVE values, and the fifth — `PENDING_APPROVAL` — is one this very crate writes and reports (`state/mpa.rs` defines `PENDING_APPROVAL_PRIMARY_EMAIL_UPDATE_STATUS`, `PrimaryEmailUpdate::accept_pending_approval` stores it, `GetPrimaryEmailUpdateStatus` and `AcceptPrimaryEmailUpdate` answer it).

So the same crate states two different sizes for one enum, 400 lines apart: `state.rs` says four and `state/mpa.rs` says five. A reader who trusts the `state.rs` census concludes that the status set reachable from `StartPrimaryEmailUpdate`'s record is `PENDING | ACCEPTED | COMPLETED | FAILED` and that there is no approval-gated status to carry — the exact status the start operation's record can be carried to by an acceptance on an account the organization protects with multi-party approval. Every other value-set census in the crate (`RequestStatus` four, `PrimaryEmailMpaSessionStatus` four, `ValidationExceptionReason` two, `RegionOptStatus` five) is correct, so these two sentences are the only ones out of step.

## Evidence

THE MODEL — `smithy_query(query="shape", shape="PrimaryEmailUpdateStatus")`:
```
{"shape_id": "com.amazonaws.account#PrimaryEmailUpdateStatus", "type": "string", "values": ["PENDING", "ACCEPTED", "COMPLETED", "FAILED", "PENDING_APPROVAL"]}
```
(five values)

THE WRONG CENSUS — services/service-com-amazonaws-account-account/src/state.rs:455-457:
```
/// The `PrimaryEmailUpdateStatus` an update carries from the moment
/// `StartPrimaryEmailUpdate` records it: `PENDING`, one of that enum's four
/// values (`PRIMARY_EMAIL_UPDATE_STATUS_VALUES` in `ops::types`).
```
and src/state.rs:466-468:
```
/// The `PrimaryEmailUpdateStatus` an update carries from the moment
/// `AcceptPrimaryEmailUpdate` confirms it: `ACCEPTED`, another of that enum's
/// four values.
```

THE SAME CRATE ON THE OTHER SIDE — src/state/mpa.rs:85-88:
```
/// The `PrimaryEmailUpdateStatus` an update carries while the approval session
/// `AcceptPrimaryEmailUpdate` started for it has not been approved:
/// `PENDING_APPROVAL`, one of that enum's five values
/// (`PRIMARY_EMAIL_UPDATE_STATUS_VALUES` in `ops::types`).
```
the generated constant the census cites, src/ops/types/shared_types.rs:105-106:
```
/// The values `PrimaryEmailUpdateStatus` accepts on the wire.
pub const PRIMARY_EMAIL_UPDATE_STATUS_VALUES: &[&str] = &["ACCEPTED", "COMPLETED", "FAILED", "PENDING", "PENDING_APPROVAL"];
```
and OPERATIONS.md:154 (StartPrimaryEmailUpdate): "**Output:** `Status` (string, one of: ACCEPTED | COMPLETED | FAILED | PENDING | PENDING_APPROVAL)".

THE FIFTH VALUE IS LIVE CODE, not a value the crate declines to serve: src/state.rs:982-988 (`accept_pending_approval` sets `self.status = PENDING_APPROVAL_PRIMARY_EMAIL_UPDATE_STATUS`), src/state.rs:946-948 (`is_awaiting_approval`), src/ops/accept_primary_email_update.rs:350-361 (the acceptance answers it), and tests/all/primary_email_update_acceptance.rs exercises it.

The crate's other censuses are right, which is what makes these two the outliers: src/state/mpa.rs:57-60 (`RequestStatus` "four values"), :75-78 (`PrimaryEmailMpaSessionStatus` "four values"), src/state.rs:116-119 (`ValidationExceptionReason` "two values"), src/state.rs:490-491 (`RegionOptStatus`'s "five values").

## Steps to Reproduce

1. Read services/service-com-amazonaws-account-account/src/state.rs:455-457 and :466-468: `PrimaryEmailUpdateStatus` is described as a four-value enum, sourced to `PRIMARY_EMAIL_UPDATE_STATUS_VALUES`.
2. Read src/ops/types/shared_types.rs:106: `PRIMARY_EMAIL_UPDATE_STATUS_VALUES` holds five values, including `PENDING_APPROVAL`.
3. Read src/state/mpa.rs:85-88: the same crate calls `PENDING_APPROVAL` "one of that enum's five values" for the same enum and cites the same constant.
4. Confirm with `smithy_query(query="shape", shape="PrimaryEmailUpdateStatus")`: the model declares five values, so state.rs's two sentences are the ones that are wrong.
