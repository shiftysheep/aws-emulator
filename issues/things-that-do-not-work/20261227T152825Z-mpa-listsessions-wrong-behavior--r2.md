Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 4f92545a3b937b9235c3248796b7f0235c141038

# materialize_due's own census — "Only clock-owed changes happen here: …" — names four of the eight transitions its body applies, omitting both identity-source transitions and both session transitions that the same doc comment and the module header go on to describe

_Filed: 2026-12-27T15:28:25Z_
_Operation: ListSessions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4f92545a3b937b9235c3248796b7f0235c141038`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsMpaAwsfluffycoreserviceState::materialize_due` is this crate's one clock pass: every handler on the checklist calls it before it reads or writes, and `ListSessions` reports each session's `Status` / `StatusCode` / `CompletionTime` straight off what that pass applied. Its doc comment opens with a closed census of what it does — "Only clock-owed changes happen here:" followed by four items — but the body beneath it applies eight: besides the four named (an invitation response, a change's approval and activation, a deletion's approval, and the removal an approved deletion owes) it also activates a `CREATING` identity source, removes an identity source whose deletion has come due, moves a `CREATING` session to `PENDING` at its activation, and fails a session with `EXPIRED` at its expiration.

The census contradicts its OWN doc comment, not merely the body: two paragraphs further down the same comment names "the approvers' answer to a session and that session's expiration" as the two changes that bear on one record, and the paragraph after that is entirely about "A removal the clock owes … an identity source an approver record this store holds authenticates through is in use, so it keeps its record and its owed removal". Both of those are transitions the opening "Only … here:" list leaves out. The module header above states the full set — six bullets, including the identity source's activation, its removal, and the session's activation and expiration — so the function-level census is the one statement in the crate that is short of the clock pass it introduces.

The census is what a maintainer diffs the clock pass against (the same role the crate's other censuses play, and the role `tests/all/rule_census_counts.rs` exists to protect for the handler headers). A reader who trusts it concludes that a session's activation and expiration, and an identity source's activation and removal, are materialised somewhere else — by the session handlers, or by `ListIdentitySources` — which no handler in `src/ops/` does; all of them only call `materialize_due`. There is no behavioural divergence today, but the next change to the ordering of the clock pass (the thing this doc exists to fix, "what is owed is applied in the order the CLOCK made it due") would be made against a list that hides half the transitions whose order matters.

Filed against `ListSessions` because the finding is in the shared state module and `ListSessions` is an operation whose handler calls `materialize_due` and whose entire answer — the session statuses it pages over — is computed from the two session transitions the census omits.

## Evidence

The census, in `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:3456`:

```
3456    /// Apply every change the clock already owes at `now`, so each handler reads a
3457    /// store that is current. Idempotent, and a no-op when nothing is due.
3458    ///
3459    /// Only clock-owed changes happen here: an invitation response that has come due, the
3460    /// approval and activation of a change a team was asked for, the approval of a
3461    /// deletion it was asked for, and the removal an APPROVED deletion owes once its
3462    /// pending window has run out. Nothing a caller has to ask for.
```

Four transitions the body of that same function applies and the list above does not name — `state.rs:3522`:

```
3522        // A new identity source is ACTIVE once its activation comes due.
3523        for source in self.identity_sources.values_mut() {
3524            if source.status != IdentitySourceStatus::Creating {
...
3533            source.activate();
```

`state.rs:3562`:

```
3562        for session in self.sessions.values_mut() {
3563            // A new session is PENDING — waiting on its approvers — once its activation
3564            // comes due.
3565            if session.status == SessionStatus::Creating
3566                && session.activation_due.is_some_and(|due| due <= now)
3567            {
3568                session.status = SessionStatus::Pending;
...
3582            if session.status.is_outstanding()
3583                && session.expiration_time <= now
...
3588                session.status = SessionStatus::Failed;
3589                session.status_code = Some(SessionStatusCode::Expired);
```

`state.rs:3741`:

```
3741        let removable: Vec<String> = self
3742            .identity_sources
...
3751        for arn in removable {
3752            self.remove_identity_source(&arn);
```

The SAME doc comment names two of those omitted transitions as things it does — `state.rs:3470` and `state.rs:3474`:

```
3470    /// request that materialises it happens to arrive: where two changes bear on the same
3471    /// record — the approvers' answer to a session and that session's expiration — the one
3472    /// that fell due first is applied first, and the later one acts on its result.
...
3474    /// A removal the clock owes is carried out only while the rule that permits it still
3475    /// holds at the instant it comes due, read out of the store here and not out of the
3476    /// request that scheduled it: an identity source an approver record this store holds
3477    /// authenticates through is in use, so it keeps its record and its owed removal
```

And the module header states the full set the census is short of — `state.rs:45` and `state.rs:56` and `state.rs:63`:

```
45 //! * The activation of a new identity source ([`IDENTITY_SOURCE_ACTIVATION_DELAY`]). A
...
56 //! * The removal of an identity source whose deletion `DeleteIdentitySource` started
...
63 //! * The activation of a new session ([`SESSION_ACTIVATION_DELAY`]) and, after it, that
64 //!   session's expiration ([`SESSION_EXPIRATION`]): a session is `CREATING` until its
```

The caller whose answer depends on the omitted items — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/list_sessions.rs:277`:

```
277        let mut state = store.lock();
278        state.materialize_due(::std::time::SystemTime::now());
```

and the entries it then renders off those statuses, `list_sessions.rs:366`:

```
366        status: Some(session.status.as_wire().to_string()),
367        status_code: session.status_code.map(|code| code.as_wire().to_string()),
```

Test coverage of the transitions the census omits (so the fix is a doc correction that changes no response and no test): `tests/all/clock_due_order.rs`, `tests/all/clock_owed_order.rs`, `tests/all/session_listing.rs`, `tests/all/identity_source_deletion.rs`, `tests/all/identity_source_portal_on_leaving_creating.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs` at line 3459 and read the census sentence "Only clock-owed changes happen here:" together with the four items it lists.
2. Read the body of `materialize_due` (state.rs:3479-3754) and count the transitions it applies: the invitation response (3485-3502), the team activation (3509-3519), the identity-source activation (3522-3534), the session activation (3565-3570), the session expiration (3582-3592), the requested change's approval and activation (3607-3654), the requested deletion's approval (3669-3694), the approved deletion's removal (3706-3719) and the identity-source removal (3741-3753).
3. Compare the four-item census with those nine sites: the identity-source activation, the identity-source removal, the session activation and the session expiration appear in no item of the list.
4. Read on in the same doc comment: state.rs:3470-3472 names "that session's expiration" and state.rs:3474-3478 describes the identity-source removal — both transitions the list above omits, so the comment contradicts itself.
5. Compare with the module header census at state.rs:45, 56 and 63, which does enumerate all four of the omitted transitions.
