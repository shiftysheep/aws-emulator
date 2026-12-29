Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: f60e2fcc266a10a5e790298b7bc604ba2cf53acd

# authorization.rs says the IAM action is composed "at the one call site in each handler", while the gate's only call site is the shared envelope and no handler calls it

_Filed: 2026-12-29T11:23:44Z_
_Operation: SampleWithResponseStream | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f60e2fcc266a10a5e790298b7bc604ba2cf53acd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/authorization.rs` is this crate's one home for the IAM decision, and its module header states the rule twice in two incompatible ways. Paragraph 2 says the decision "is taken ONCE, in the layer every operation of this service is served behind (`crate::service::EmulatedService::override_operation`), and nowhere else". The "## The action" section eight lines later says the action string is "composed from [`smithy_server_runtime::Operation::NAME`] at the one call site in each handler".

The code matches the first statement and contradicts the second: `authorization::authorize` is called from exactly ONE place in the whole crate — `src/service.rs:595`, inside `access_denied::<O, Eng>`, which `InModelledEnvelope::run` invokes before the wrapped operation runs. None of the four handlers (`src/ops/sample.rs`, `src/ops/sample_with_response_stream.rs`, `src/ops/complete_rollout.rs`, `src/ops/update_reward.rs`) contains a call site at all; each one instead carries a comment saying the opposite — that the decision was already taken ahead of it, in the shared layer.

The stale sentence is a leftover from the per-handler era (the gate was originally absent from the handlers, see the fixed issue "IAM authorization is not evaluated on Sample/SampleWithResponseStream/CompleteRollout"). As written, the crate's one explanation of the gate sends a maintainer looking for an `authorize(..)` call in each `src/ops/*.rs` file, where there is none, and it denies the very "one layer, nowhere else" invariant that the same file, the handlers and `service.rs` all depend on.

## Evidence

Side 1 — the claim, `src/service/authorization.rs:59-60`:
```
//! separately. Nothing here is keyed on which operation asked: the action is composed from
//! [`smithy_server_runtime::Operation::NAME`] at the one call site in each handler.
```
Side 2 — the same file, `src/service/authorization.rs:18-21`:
```
//! Because the decision rests on the request's credentials, the action it names and the
//! `JobArn` it carries rather than on anything a handler goes on to do, it is taken ONCE, in
//! the layer every operation of this service is served behind
//! (`crate::service::EmulatedService::override_operation`), and nowhere else.
```
Side 3 — the only call site, `src/service.rs:594-595`:
```
    let denial =
        authorization::authorize(engine, ctx, O::NAME, authorization::judged_resource(req)).err()?;
```
reached from `src/service.rs:525` (`if let Some(denial) = access_denied::<O, Eng>(&self.engine, ctx, protocol, req)`) inside `InModelledEnvelope::run`.

Side 4 — the handlers deny holding a call site. `src/ops/sample_with_response_stream.rs:176-179`:
```
        // The same gate `Sample` is served behind, under THIS operation's own IAM action:
        // a grant of the non-streaming action is not a grant of the streaming one. The
        // decision is taken ahead of this handler, in the layer every operation of this
        // service is served behind ([`crate::service::authorization`]).
```
and `src/ops/complete_rollout.rs:288-291`:
```
        // IAM has already decided authorization under this operation's own IAM action by
        // the time this runs: the decision is taken in the layer every operation of this
        // service is served behind ([`crate::service::authorization`]), before the
        // trajectory is resolved and before the request's own values are checked.
```
A repo-wide grep for `authorization::` in this crate's `src/` returns only `src/service.rs:595-596` (plus doc links); no `src/ops/*.rs` file calls it.

Test coverage: `tests/all/iam_authorization.rs:360` ("THE RULE: every operation is judged against its OWN `sagemaker:<OperationName>` before …") and `:785` ("THE RULE: the IAM decision is taken BEFORE anything of the request's own values is …") pin the shared-layer behaviour the quoted sentence misdescribes; no test reads the claim "in each handler", so correcting the sentence changes no response and no test.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/service/authorization.rs:59-60` — the action is said to be composed "at the one call site in each handler".
2. grep -rn 'authorization::authorize' services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src — the only hit is `src/service.rs:595`, inside `access_denied`, which `InModelledEnvelope::run` (`src/service.rs:525`) calls before the wrapped operation runs.
3. grep -rn 'authorization' services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops — no handler calls the gate; each one states the decision was taken ahead of it (e.g. `sample_with_response_stream.rs:176-179`, `complete_rollout.rs:288-291`).
4. Compare with `src/service/authorization.rs:18-21`, which says the decision is taken "ONCE, in the layer every operation of this service is served behind … and nowhere else" — the two sentences in one file cannot both be true.
