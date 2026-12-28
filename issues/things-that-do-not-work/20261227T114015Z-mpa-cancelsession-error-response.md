Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 3aa86b4dcde90d58a66aaeeab6c169a83e0384e6

# CancelSession's header says the account boundary is decided FIRST, which its own next sentence, the screen it cites, the sibling GetSession header and its own test all contradict

_Filed: 2026-12-27T11:40:15Z_
_Operation: CancelSession | Class: error-response_

> _Note: this issue was identified against the code base at commit `3aa86b4dcde90d58a66aaeeab6c169a83e0384e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`cancel_session.rs`'s header states the order the two `SessionArn` refusal classes are decided in, and states it backwards. The first bullet opens "The account boundary is decided FIRST: a `SessionArn` outside the caller's own account is refused with `AccessDeniedException` (403) before the session is resolved" — and then, two sentences later in the SAME bullet, says the malformed-ARN refusal happens "BEFORE that". The two halves of one bullet cannot both be true.

The code decides the grammar first: the handler calls `crate::state::addressed_arn::screen_session_arn`, which is `screen_addressed_arn(action, arn, is_session_arn, invalid_arn)` — grammar (400) and only then `authorize_resource_arn` (403). That is also the order `screen_addressed_arn`'s own doc numbers ("1. The ARN GRAMMAR … 2. The ACCOUNT BOUNDARY"), the order the sibling handler for the same member states (`get_session.rs`: "both BEFORE the lookup and in that order"), and the order this handler's own test pins: `a_malformed_session_arn_cannot_be_cancelled` sends `arn:aws:mpa:<region>:12345:session/team/session-1` — an account field that is neither twelve digits nor the caller's — and asserts 400 `ValidationException` with `INVALID_ARN_MESSAGE`. Under the order the header's first clause claims (account boundary first), that very row would be a 403.

Nothing behavioural follows today — the handler is right and the test proves it — but the handler header is the ordered refusal census a maintainer reads before adding or moving a refusal on this member's path, and this crate has already had to fix the refusal ORDER on four other operations. A census that says "FIRST" of the wrong class, and contradicts itself inside one bullet, is the copy that gets followed. The fix is to word the bullet in the order the handler and `screen_session_arn` actually apply, leaving every response and every test unchanged.

## Evidence

The claim, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/cancel_session.rs:27-34`:
```
//! * The account boundary is decided FIRST: a `SessionArn` outside the caller's own
//!   account is refused with `AccessDeniedException` (403) before the session is resolved
//!   ([`crate::state::authorize_resource_arn`]), so a cancellation the caller may not make
//!   is never reported as a completed one. A value that is not a well-formed MPA session
//!   ARN is refused BEFORE that, with the one sentence this service answers that class
//!   with ([`crate::state::INVALID_ARN_MESSAGE`], `ValidationException` 400): the two
//!   decisions are the ordered screen [`crate::state::addressed_arn::screen_session_arn`]
//!   states for every member that addresses a session.
```

The code under it, `src/ops/cancel_session.rs:199-208` — one call, whose order is the screen's:
```
        crate::state::addressed_arn::screen_session_arn(Self::NAME, &input.session_arn).map_err(
            |refusal| match refusal {
                crate::state::ResourceArnRefusal::Invalid(exception) => {
                    CancelSessionErrorModeled::ValidationException(exception)
```

The screen it cites, `src/state/addressed_arn.rs:273-281` (numbered the other way round) and `:317-319`:
```
/// 1. The ARN GRAMMAR (`grammar`, the member's own) — a value outside it identifies no
///    resource at all, so no owner can be read out of it: `ValidationException` (400),
...
/// 2. The ACCOUNT BOUNDARY ([`authorize_resource_arn`]) — an ARN whose account field is
///    not the caller's is an AUTHORIZATION decision, read off the ARN itself before
///    anything about the resource it names is: `AccessDeniedException` (403).
```
```
pub fn screen_session_arn(action: &str, arn: &str) -> Result<(), ResourceArnRefusal> {
    screen_addressed_arn(action, arn, is_session_arn, invalid_arn)
}
```
and `src/state/addressed_arn.rs:287-292`, where that function puts the grammar first:
```
    if !grammar(arn) {
        return Err(ResourceArnRefusal::Invalid(malformed()));
    }
    authorize_resource_arn(action, arn).map_err(ResourceArnRefusal::Denied)?;
```

The sibling handler for the SAME member, `src/ops/get_session.rs:4-8`:
```
//! Reports one stored approval session, looked up by ARN in [`crate::state`]. A value that
//! is not a well-formed MPA session ARN is refused with `ValidationException` (400) and
//! the one malformed-ARN sentence, and a session ARN outside the caller's own account with
//! `AccessDeniedException` (403), both BEFORE the lookup and in that order
```

The test that pins the handler's order against the header's first clause, `tests/all/session_cancellation.rs:542-545` and `:552-567`:
```
        (
            "an account id that is not twelve digits",
            format!("arn:aws:mpa:{REGION}:12345:session/team/session-1"),
        ),
```
```
        let (status, body) = cancel_session(&harness, &session_arn).await;
        assert_eq!(
            status, 400,
...
        assert_eq!(
            message(&body),
            state::INVALID_ARN_MESSAGE,
```

Test coverage the fix must leave untouched: `tests/all/session_cancellation.rs` (both `a_session_arn_in_another_account_cannot_be_cancelled` and `a_malformed_session_arn_cannot_be_cancelled`), `tests/all/rejection_wording.rs` (`SESSION_ADDRESSED`, line 1546) and `tests/all/session_arn_nondisclosure.rs` pin both refusals; a wording-only correction changes no response and no assertion.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/cancel_session.rs:27-34`: the bullet opens "The account boundary is decided FIRST" and five lines later says the malformed-ARN refusal is "refused BEFORE that".
2. Read `src/ops/cancel_session.rs:199-208`: the handler makes ONE call, `screen_session_arn`, so the order is that function's.
3. Read `src/state/addressed_arn.rs:273-292` and `:317-319`: `screen_session_arn` is `screen_addressed_arn(.., is_session_arn, invalid_arn)`, which checks the grammar and returns `Invalid` before it calls `authorize_resource_arn` — the doc numbers the grammar 1 and the account boundary 2.
4. Read `src/ops/get_session.rs:4-8`: the sibling handler for the same member states the opposite order from CancelSession's header ("400 … and … 403 … both BEFORE the lookup and in that order").
5. Run `tests/all/session_cancellation.rs::a_malformed_session_arn_cannot_be_cancelled`: its row `arn:aws:mpa:<region>:12345:session/team/session-1` carries an account field that is not the caller's, and the test asserts 400 `ValidationException` / `INVALID_ARN_MESSAGE` — the 403 the header's first clause would require is not what the service answers.
