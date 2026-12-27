Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 244caeca3c3b1c9ba41ea427ac540aa685d22295

# state.rs's two statements of the identity-source IN-USE rule name only a TEAM's approver records, while the resolver they cite, the clock pass, delete_identity_source.rs and the suite all hold a stored SESSION's reference to keep the source

_Filed: 2026-12-27T02:11:30Z_
_Operation: DeleteIdentitySource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `244caeca3c3b1c9ba41ea427ac540aa685d22295`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The identity-source IN-USE rule is written out in four places in this crate, and two of them state a narrower rule than the code implements.

`state.rs`'s module header states it twice — once in the clock bullet list and once in the "Identity sources" section — and both copies scope the rule to the approver records a TEAM holds: "a source a stored team's approvers authenticate through is IN USE, so it stays `DELETING` with the removal still owed until no stored team names it any more" and "A source an approver record of a stored team authenticates through is IN USE and is not removed at all".

The resolver those two sentences point at (`team_arn_using_identity_source`) says the opposite in its own doc — "EVERY stored approver record is therefore read, not the records of one resource kind" — and its body really does fall back to the stored SESSIONS after the teams. `materialize_due`'s removal pass says the same ("whether that record belongs to a stored team or to one of its stored sessions" … "The removal stays owed and is carried out at the first instant nothing stored names the source any more"), and so does `delete_identity_source.rs`'s own in-use bullet.

The divergence is observable: for a team whose live approver set and whose pending-update approver set no longer name the source, but one of whose stored sessions still asks an approver through it, the module header says no stored team names it any more and the removal is carried out — while the code refuses `DeleteIdentitySource` with `ConflictException` (409) and the clock keeps the record `DELETING` with the removal still owed. `tests/all/identity_source_removal_in_use.rs` pins the code's behaviour, so the two header sentences are the stale side, left behind when the rule was broadened; a maintainer who reads them before touching the resolver reads an invariant this crate does not hold. Stating the rule once (every stored approver record, a team's two sets and its sessions' alike) leaves every response and every existing test unchanged.

## Evidence

The narrow side — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:56-62`:
```
//! * The removal of an identity source whose deletion `DeleteIdentitySource` started
//!   ([`IDENTITY_SOURCE_DELETION_DELAY`]). The source is reported `DELETING` — the
//!   model's other non-terminal `IdentitySourceStatus` token — until the removal comes
//!   due, and is gone afterwards, so `ListIdentitySources` omits it. A removal is
//!   carried out only while the rule that permits it still holds at the instant it comes
//!   due: a source a stored team's approvers authenticate through is IN USE, so it stays
//!   `DELETING` with the removal still owed until no stored team names it any more.
```
and `src/state.rs:147-149`:
```
//! record a later read reports — or omits — is this one store's. A source an approver
//! record of a stored team authenticates through is IN USE and is not removed at all
//! ([`ComAmazonawsMpaAwsfluffycoreserviceState::team_arn_using_identity_source`]): the
```

The broad side, in the very resolver those two cite — `src/state.rs:3926-3935`:
```
/// so a source with such a reference is IN USE: removing it would leave a record this
/// store still reports pointing at a source the store no longer holds. EVERY stored
/// approver record is therefore read, not the records of one resource kind:
///
/// * both approver sets a team holds ([`ApprovalTeam::approver_records`]) — the live
///   one and the one belonging to the change the team has been asked to approve, ...
/// * the approver records of every stored SESSION, which carry the source each
///   approver was asked through as it stood when the session started ...
```
and its body, `src/state.rs:3955-3960`:
```
            .or_else(|| {
                self.sessions
                    .values()
                    .find(|session| session.asks_through_identity_source(arn))
                    .map(|session| session.approval_team_arn.as_str())
            })
```
The clock pass, `src/state.rs:3724-3733`:
```
        // condition that permits it still holds — a source an approver record this store
        // holds authenticates through is IN USE and is not removed at all, whether that
        // record belongs to a stored team or to one of its stored sessions — so the path
        ...
        // The removal stays owed and is carried out at the first instant nothing stored names
        // the source any more.
```
The handler, `src/ops/delete_identity_source.rs:64-73`:
```
//!   ([`...::team_arn_using_identity_source`]
//!   resolves the reference). EVERY stored approver record is read, not the records of one
//!   resource kind: a team holds TWO approver sets and a reference in either one is a
//!   reference this store holds ... — and so are the
//!   approver records of the team's stored SESSIONS, which carry the source each approver
//!   was asked through and which `GetSession` reports in `ApproverResponses`
```

Test coverage the fix must leave untouched — `tests/all/identity_source_removal_in_use.rs:14` ("and the approver records of its stored sessions alike"), `:436-438` ("a change that drops the approver holding the reference is not that instant: the session … owed until the team — and with it its sessions — is gone") and `:516-527` ("a stored session still asks an approver through the source, so it is not …") pin exactly the case the two header sentences deny; `tests/all/identity_source_deletion.rs` and `tests/all/identity_source_in_use_by_pending_update.rs` pin the rest of the rule.

## Steps to Reproduce

1. Read `src/state.rs:56-62` and `src/state.rs:147-149`: both state the identity-source IN-USE rule over a stored TEAM's approver records only, the second saying the removal stays owed "until no stored team names it any more".
2. Read the resolver both of them cite, `src/state.rs:3920-3961`: its doc says "EVERY stored approver record is therefore read, not the records of one resource kind" and its body falls back to `self.sessions.values().find(|session| session.asks_through_identity_source(arn))`.
3. Read `src/state.rs:3721-3753` (the clock's removal pass) and `src/ops/delete_identity_source.rs:59-87`: both state the broad rule, naming the team's stored SESSIONS as holding the source in use.
4. Run the scenario `tests/all/identity_source_removal_in_use.rs:436-550` drives: create a team whose approvers use the source, start a session, then update the team so neither approver set names the source any more, then call DeleteIdentitySource — the call is refused 409 and the source stays `DELETING`, although no stored team names it any more.
