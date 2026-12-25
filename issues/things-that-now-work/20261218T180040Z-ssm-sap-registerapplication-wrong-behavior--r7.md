Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: eaa0833d5fea94b8eda98eb1e3700ab4e34ee0ee

# run_document returns a refusal for a walk its own contract says is unanswered, discarding the `unanswered` flag it just set

_Filed: 2026-12-18T18:00:40Z_
_Operation: RegisterApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `eaa0833d5fea94b8eda98eb1e3700ab4e34ee0ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::discovery::run_document` walks the instances a registration (or a refresh) named and aggregates the per-instance verdicts into one `DocumentRun`. Its own inline contract states that a hop nobody answered decides the WHOLE walk — "a discovery is carried out on every instance the registration named or on none of them" — and the code accordingly carries an `unanswered` flag across the loop and checks it after the loop ends.

The loop body contradicts that: the `NotRun` arm `return`s immediately, so a walk in which an EARLIER instance was `Unanswered` and a LATER one was refused by EC2 answers `DocumentRun::NotRun(refusal)` and never reads `unanswered`. The handler then stores that refusal as the registration's `StatusMessage` and settles the application `FAILED`/`REGISTRATION_FAILED`, which is exactly the outcome `DocumentRun::Unanswered` exists to avoid (`DocumentRun::refusal` returns `None` for it, because "this service would be stating, as EC2's answer, something EC2 never said").

No request can reach the second instance today — `InstanceList` is `@length(min: 1, max: 1)`, which the module doc itself cites — so this has no behavioural impact right now; it is a rule written in the file that the code under it breaks, and the only aggregation the unit tests exercise is the per-instance verdict helpers (`reply_verdict`, `refusal_verdict`), never `run_document` itself. Either the loop has to defer to the flag it sets, or the contract that names the flag has to stop claiming it.

## Evidence

Contract, `services/service-com-amazonaws-ssmsap-ssmsap/src/state/discovery.rs:112-115`:
```
    // A hop nobody answered leaves the whole walk unanswered, however the instances asked
    // about after it were answered for: a discovery is carried out on every instance the
    // registration named or on none of them.
    let mut unanswered = false;
```
Code under it, `src/state/discovery.rs:139-152`:
```
        match verdict {
            DocumentRun::Ran => continue,
            DocumentRun::NotRun(refusal) => return DocumentRun::NotRun(refusal),
            DocumentRun::Unanswered => unanswered = true,
        }
    }
    if unanswered {
        DocumentRun::Unanswered
```
The `return` on line 141 leaves the function before line 145 can read `unanswered`, so the flag set on line 142 for an earlier instance is discarded.

What the discarded answer is for, `src/state/discovery.rs:83-88`:
```
    pub fn refusal(self) -> Option<String> {
        match self {
            Self::NotRun(refusal) => Some(refusal),
            Self::Ran | Self::Unanswered => None,
        }
    }
```
and `src/state/discovery.rs:79-82`: "A hop nobody answered words no refusal: this service would be stating, as EC2's answer, something EC2 never said."

Currently inert because the model bounds the list at one — `smithy_query(query="shape", shape="InstanceList")`: `"length": {"min": 1, "max": 1}`, restated at `src/state/discovery.rs:103-105` ("the instances one registration named, which the model bounds at one").

Test coverage: `src/state/discovery/tests.rs` exercises `reply_verdict` (lines 87-129, 136-195), `refusal_verdict` (lines 202-247) and `DocumentRun::refusal` (lines 298-310) only — no test calls `run_document`, so nothing pins the aggregation either way.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmsap-ssmsap/src/state/discovery.rs:112-115` — the comment declares that one unanswered hop leaves the whole walk unanswered, whatever the instances after it answered, and introduces `let mut unanswered = false;` to carry that.
2. Read lines 139-152 — the `DocumentRun::NotRun(refusal)` arm returns straight out of the loop, so `unanswered` (set on line 142 for an earlier instance) is never consulted on line 145.
3. Hand `run_document` two instance ids where the first hop carries no service error code (`refusal_verdict` -> `Unanswered`, see `src/state/discovery/tests.rs:230`) and the second is refused with `InvalidInstanceID.NotFound` (`refusal_verdict` -> `NotRun`, see line 209): the function answers `NotRun(..)` although its contract says `Unanswered`.
4. Follow the answer into `src/ops/register_application.rs:198-200` and `454-469`: the refusal becomes the application's `StatusMessage` and settles it `FAILED` / `REGISTRATION_FAILED`, the outcome `Unanswered` exists to withhold.
5. Confirm no test pins the aggregation: `grep -n 'run_document' services/service-com-amazonaws-ssmsap-ssmsap/src/state/discovery/tests.rs` matches nothing.
