Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: bffc0bf31d742199a66c9f1cf071a6f48f2bb122

# ListSessions' filter comment calls the account boundary the first of "three refusals", which the same handler's own screen comment 25 lines above and the module header contradict

_Filed: 2026-12-28T10:57:07Z_
_Operation: ListSessions | Class: error-response_

> _Note: this issue was identified against the code base at commit `bffc0bf31d742199a66c9f1cf071a6f48f2bb122`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListSessions` decides FOUR refusals in a fixed order, and the handler says so twice in incompatible ways.

The comment above the screen call (and the module header) state the order correctly: the ARN GRAMMAR is decided FIRST (400, `malformed_approval_team_arn`), the ACCOUNT BOUNDARY second (403), both before the lookup — which is exactly what `screen_approval_team_arn` / `screen_addressed_arn` do.

Twenty-five lines further down, the comment that introduces the filter/token screen restates the same ordering rule and gets it wrong twice:

* it calls the chain "the three refusals" while the handler decides four in order — malformed ARN (400), account boundary (403), request shape i.e. filters and token (400), team not found (404);
* it says "the ACCOUNT boundary above answers first", when the thing that answers first is the ARN grammar refusal raised by the very screen that comment points back at ("the ACCOUNT boundary **above**").

Nothing behavioural follows — the code order is the one the header and `addressed_arn` state — but this is the second statement of a service-wide ordering rule inside one handler, and it is the statement a maintainer reads when adding or moving a refusal on this path. It tells that reader that the malformed-ARN refusal this handler itself raises (lines 234-246) is not part of the ordered chain at all, and that a caller outside the account is answered before a value that is not an ARN — the opposite of what `screen_addressed_arn` implements and of what the sibling ARN-addressed handlers of this crate say. Stating the order once (or stating all four steps) leaves every response and every existing test unchanged.

## Evidence

Side A — the order the handler actually applies, stated in this same handler, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/list_sessions.rs:226-233`:
```
        // Both classes the `ApprovalTeamArn` this listing is scoped to can be refused for,
        // in the ONE order this service decides them
        // (`crate::state::addressed_arn::screen_approval_team_arn`): the ARN GRAMMAR first
        // (400, reported for THIS member — the model names it `ApprovalTeamArn` — and
        // raised HERE rather than at the framework's constraint boundary so it reaches the
        // caller on the modelled `ValidationException`'s own `Message` member), then the
        // ACCOUNT BOUNDARY (403, whatever is stored under the ARN, so a client can tell
        // "not permitted" from "does not exist").
```
and the module header it repeats, `src/ops/list_sessions.rs:21-28`:
```
//! `ApprovalTeamArn` names the team whose sessions are asked for, so this read is
//! ARN-addressed like every other of this service: a value that is not a well-formed MPA
//! approval-team ARN is refused 400 with the constraint violation reported for that
//! member ([`crate::state::addressed_arn::malformed_approval_team_arn`]), an ARN outside
//! the caller's account 403, both BEFORE the lookup and in that order
//! ([`crate::state::addressed_arn::screen_approval_team_arn`]), and one the store does not
//! hold earns `ResourceNotFoundException` (404) with the one not-found sentence this
//! service states.
```

Side B — the contradicting restatement, `src/ops/list_sessions.rs:255-260`:
```
        // The filters are read before any session is: a request carrying one this
        // operation cannot apply is refused, never answered with a page that silently
        // ignored it. The order of the three refusals is deliberate: the ACCOUNT
        // boundary above answers first, so a caller outside the account learns nothing
        // about this request's shape; then the request's own shape (its filters and its
        // token); then, below, whether the team exists.
```

The code the two comments annotate, in order — `src/ops/list_sessions.rs:234-246` (grammar 400 / account 403, via the shared screen), `:261` (filters 400), `:269-275` (token grammar 400), `:283-294` (team not found 404):
```
        crate::state::addressed_arn::screen_approval_team_arn(
            Self::NAME,
            "ApprovalTeamArn",
            &input.approval_team_arn,
        )
        .map_err(|refusal| match refusal {
            crate::state::ResourceArnRefusal::Invalid(exception) => {
                ListSessionsErrorModeled::ValidationException(exception)
            }
            crate::state::ResourceArnRefusal::Denied(exception) => {
                ListSessionsErrorModeled::AccessDeniedException(exception)
            }
        })?;
```

And the shared screen those lines call, which puts the grammar ahead of the account — `src/state/addressed_arn.rs:286-297`:
```
pub fn screen_addressed_arn(
    action: &str,
    arn: &str,
    grammar: impl Fn(&str) -> bool,
    malformed: impl FnOnce() -> ValidationException,
) -> Result<(), ResourceArnRefusal> {
    if !grammar(arn) {
        return Err(ResourceArnRefusal::Invalid(malformed()));
    }
    authorize_resource_arn(action, arn).map_err(ResourceArnRefusal::Denied)?;
    Ok(())
}
```
with its own doc at `src/state/addressed_arn.rs:275-285` numbering them "1. The ARN GRAMMAR … 2. The ACCOUNT BOUNDARY … Both precede every lookup, and in this order".

Test coverage a documentation-only consolidation must leave untouched: `tests/all/resource_scoped_listing_refusal_order.rs` ("In WHICH ORDER a paginated listing scoped to ONE named resource decides its two refusals: the request's own shape, then whether that resource exists", lines 3-4) pins the shape-before-existence half, `tests/all/approval_team_arn_refusal_wording.rs` and `tests/all/authorization_gate.rs` pin the grammar-then-account half on this member, and `tests/all/session_listing.rs` / `tests/all/filtered_listing_pagination.rs` pin the filtered listing itself. None of their assertions change.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/list_sessions.rs:226-233`: the handler states that for `ApprovalTeamArn` "the ARN GRAMMAR first (400) … then the ACCOUNT BOUNDARY (403)".
2. Read `src/state/addressed_arn.rs:286-297` (`screen_addressed_arn`, reached through `screen_approval_team_arn`): the grammar refusal is returned before `authorize_resource_arn` is ever called, so the 400 really does precede the 403.
3. Read `src/ops/list_sessions.rs:255-260`: the next comment in the same function says "The order of the three refusals is deliberate: the ACCOUNT boundary above answers first".
4. Count the refusals the handler decides in order: malformed ARN 400 (`:234-246`), account boundary 403 (same call), filters 400 (`:261`), token grammar 400 (`:269-275`), team not found 404 (`:283-294`) — four classes, not three, and the account boundary is the second, not the first.
5. Compare with `src/ops/list_sessions.rs:21-28`, which states the same rule a third time and agrees with step 1 and step 2, not with step 3.
