Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 64a4fc73e0316c728fefd57eba2ea134be45314d

# State the "every handler materialises the clock first" rule once: three copies assert it and three handlers break it (and the same sentence counts two clock-owed changes where six are listed under it)

_Filed: 2026-12-24T13:24:46Z_
_Operation: ListPolicies | Class: maintainability_

> _Note: this issue was identified against the code base at commit `64a4fc73e0316c728fefd57eba2ea134be45314d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs`'s "The clock, and who materialises it" header states the clock rule twice over: how many changes the clock owes, and who applies them. Both statements are restatements of what `materialize_due` and the handlers actually do, and both copies have drifted from the code.

1. The sentence says "Two changes are owed by the passage of time alone" and the bullet list immediately under it enumerates SIX classes (an approver's invitation response; a deletion's approval plus the pending window it starts; an identity source's activation; an identity source's removal; a session's activation plus its expiration; a requested change's approval plus its activation) — which is exactly the six passes `materialize_due` runs.

2. The same sentence says `materialize_due` is "called by every handler before it reads or writes", and that clause is copied verbatim into two more places in this crate (`untag_resource.rs`, `list_resource_policies.rs`). It is false for three of this service's twenty-two handlers: `ListPolicies`, `ListPolicyVersions` and `GetPolicyVersion` take the store lock immutably (`let state = store.lock();`) and never call it. Two of those three say the opposite in their own headers ("it has no clock-owed change to materialise, because no catalog entry changes with time"), so the crate states one rule in four places and contradicts itself in two of them.

Nothing behavioural follows — the catalog is seeded once and no clock-owed change touches it, so the three catalog handlers are right to skip the pass. The defect is that the rule is written out in several places instead of once, so the copies drift: a maintainer adding a clock-owed change reads "Two changes", and one adding a handler reads "every handler" as an invariant this crate does not hold. Stating the rule once (and naming the read-only catalog as the one exception) leaves every response and every existing test unchanged.

## Evidence

The census, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:26-28`:
```
//! Two changes are owed by the passage of time alone, so they are recorded as DUE
//! INSTANTS on the stored record and materialised by [`ComAmazonawsMpaAwsfluffycoreserviceState::materialize_due`],
//! which every handler calls before it reads or writes. Nothing sleeps.
```
SIX classes are listed directly under it — `state.rs:35`, `:39`, `:45`, `:52`, `:59`, `:63`:
```
//! * An invited approver's response ([`INVITATION_RESPONSE_DELAY`]). ...
//! * The approval of an active team's DELETION ([`DELETION_APPROVAL_DELAY`]) and, after
//! * The activation of a new identity source ([`IDENTITY_SOURCE_ACTIVATION_DELAY`]). ...
//! * The removal of an identity source whose deletion `DeleteIdentitySource` started
//! * The activation of a new session ([`SESSION_ACTIVATION_DELAY`]) and, after it, that
//! * The approval of a change an active team was asked for ([`UPDATE_APPROVAL_DELAY`])
```
and `materialize_due` (`state.rs:3452`-`3726`) runs exactly those six passes.

The "every handler" clause, restated twice more in this crate:
`services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/untag_resource.rs:24-25`:
```
//! `materialize_due` runs first, as on every handler: it applies only what the CLOCK
//! already owed at this instant.
```
`services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/list_resource_policies.rs:27-28`:
```
//! A read: it reports what the store holds and changes nothing a later caller sees,
//! beyond the clock-owed changes `materialize_due` materialises for every handler.
```

The other side — the same crate saying the opposite, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/list_policies.rs:6-9`:
```
//! A policy is AWS's, not the caller's: nothing in this model creates, updates or
//! deletes one, so the catalog is seeded when the store is first touched and this
//! handler only reads it — `@readonly`, and unlike `ListApprovalTeams` it has no
//! clock-owed change to materialise, because no catalog entry changes with time.
```
and `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/list_policy_versions.rs:6-9`:
```
//! and this handler only reads it — `@readonly`, and like `ListPolicies` it has no
//! clock-owed change to materialise, because no catalog entry changes with time.
```

And the code that bears them out — no `materialize_due` call in these three handlers:
`src/ops/list_policies.rs:173`: `        let state = store.lock();`
`src/ops/list_policy_versions.rs:227`: `        let state = store.lock();`
`src/ops/get_policy_version.rs:204`: `        let state = store.lock();`
against the nineteen that do call it, e.g. `src/ops/list_approval_teams.rs:176` `state.materialize_due(::std::time::SystemTime::now());` and `src/ops/untag_resource.rs:190` `state.materialize_due(::std::time::SystemTime::now());`.

Test coverage the fix must leave untouched: `tests/all/policy_catalog.rs`, `tests/all/policy_versions.rs`, `tests/all/policy_version_detail.rs` and `tests/all/published_catalog_and_iso_timestamps.rs` pin the three catalog reads' answers, and `tests/all/clock_due_order.rs` / `tests/all/clock_owed_order.rs` / `tests/all/clock_due_instant_arithmetic.rs` pin the clock passes themselves. A documentation-only consolidation changes no response and no assertion in any of them.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:26-28` — the header says "Two changes are owed by the passage of time alone" and that `materialize_due` is "called by every handler before it reads or writes".
2. Read the bullet list at `state.rs:35-68` immediately under that sentence: it enumerates six classes of clock-owed change, and `materialize_due` (`state.rs:3452-3726`) implements six passes, not two.
3. Grep the crate for `materialize_due`: nineteen of the twenty-two handlers call it; `src/ops/list_policies.rs`, `src/ops/list_policy_versions.rs` and `src/ops/get_policy_version.rs` do not — each takes the lock with `let state = store.lock();` (lines 173, 227 and 204 respectively).
4. Read `src/ops/list_policies.rs:6-9` and `src/ops/list_policy_versions.rs:6-9`: both state the opposite of the service-wide claim ("it has no clock-owed change to materialise").
5. Read `src/ops/untag_resource.rs:24-25` and `src/ops/list_resource_policies.rs:27-28`: the false "every handler" clause is copied into two more headers, so one rule is written in four places and two of them disagree.
