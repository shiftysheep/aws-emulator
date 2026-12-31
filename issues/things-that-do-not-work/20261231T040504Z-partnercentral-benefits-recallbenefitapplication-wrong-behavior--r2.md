Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: fd3d67240ef5f4da2458fb1826b6a8bf321f3702

# The applied-write record's census claims it is what makes EVERY ClientToken-carrying write idempotent, while the crate's own SpentToken states (and the recall handler proves) one of them is judged elsewhere

_Filed: 2026-12-31T04:05:04Z_
_Operation: RecallBenefitApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `fd3d67240ef5f4da2458fb1826b6a8bf321f3702`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Three places in `state.rs` state, without exception, that the per-application applied-write record (`BenefitApplication::applied_writes`, bounded by `MAX_APPLIED_WRITE_HISTORY`) is the record every `ClientToken`-carrying write of an application is recognised in. `RecallBenefitApplication` is a `ClientToken`-carrying write of an application (it moves `Status`, `StatusReason` and the revision) and it is idempotent in that token, but it neither writes nor reads that record: it keeps its token in `BenefitApplication::recall_client_token` (a `SpentToken`) and never calls `record_write`. The crate states the exception correctly in exactly one place — `SpentToken`'s own doc — so the two sentences disagree about which record makes the recall idempotent, and the bound `MAX_APPLIED_WRITE_HISTORY`'s doc derives from that census ("the record is what bounds how far back a retry is recognised") does not in fact bound how far back a RECALL retry is recognised. A reader (or a later change) taking the census at face value would look for the recall's token in the wrong record, and would read the recall's retry window as 20 writes deep when it is in fact exactly one write wide (any later `revise()` clears it). No response and no existing test changes: the behaviour is already pinned; only the stated census is wrong.

## Evidence

The census, services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:490-498:
```
/// The most writes one benefit application keeps a record of.
///
/// Every operation that changes an application and carries a `ClientToken` is idempotent
/// in that token, which it recognises by looking the token up in this record, so the
/// record is what bounds how far back a retry is recognised.
```
Restated on the field itself, state.rs:1262-1265:
```
    /// The writes a `ClientToken`-carrying operation applied to this application, oldest
    /// first, at most [`MAX_APPLIED_WRITE_HISTORY`] of them. It is what makes those
    /// operations idempotent in their token — see [`BenefitApplication::applied_write`].
    pub applied_writes: Vec<AppliedWrite>,
```
and on the element, state.rs:1149 — "One write a `ClientToken`-carrying operation applied to a benefit application."

The other side of the contradiction, state.rs:1184-1190:
```
/// One `ClientToken` a write spent, with the fingerprint of the request that spent it.
///
/// The pair is what an operation whose idempotency window is the resource's own state —
/// rather than the applied-write record — judges a repeated token against: the token says
/// WHICH request, the fingerprint says whether this is that same request.
#[derive(Debug, Clone)]
pub struct SpentToken {
```

The code that proves the exception — ops/recall_benefit_application.rs:255-265 looks the token up in the resource's own state, not in the applied-write record:
```
        if let Some(token) = input.client_token.as_deref() {
            match store.replayed_recall(token, &fingerprint) {
```
which resolves to state.rs:1943-1952 `application.recall_retry(client_token, request_fingerprint)` and state.rs:1362 `let Some(spent) = self.recall_client_token.as_ref() else {`. `ops/recall_benefit_application.rs:333-338` is the only write it makes of that token:
```
        application.recall_client_token = input.client_token.map(|client_token| {
            crate::state::SpentToken {
```
Grepping the crate for `record_write` shows the three callers that DO use the applied-write record — ops/update_benefit_application.rs:528, ops/cancel_benefit_application.rs:262, ops/amend_benefit_application.rs:1061 — and no call in ops/recall_benefit_application.rs.

Test coverage: tests/all/client_token_idempotency.rs:16-21 tables all four writes ("`UpdateBenefitApplication`, `AmendBenefitApplication`, `CancelBenefitApplication`, `RecallBenefitApplication`"), so the recall's token behaviour is pinned end to end; and a grep of tests/ for `applied_writes` shows only tests/all/amend_terminal_refusal.rs:129 and tests/all/revision_conflict_message/revision_text_one_rendering.rs:88 touch the record directly — nothing pins the census sentence.

## Steps to Reproduce

1. Read state.rs:490-498: "Every operation that changes an application and carries a `ClientToken` is idempotent in that token, which it recognises by looking the token up in this record", and state.rs:1262-1264 restating it on `applied_writes`.
2. Read state.rs:1186-1188 (`SpentToken`): "an operation whose idempotency window is the resource's own state — rather than the applied-write record".
3. Grep the crate for `record_write`: ops/update_benefit_application.rs:528, ops/cancel_benefit_application.rs:262 and ops/amend_benefit_application.rs:1061 are the only callers — ops/recall_benefit_application.rs makes none.
4. Follow ops/recall_benefit_application.rs:256 `store.replayed_recall(token, &fingerprint)` to state.rs:1948 `application.recall_retry(..)` and state.rs:1362 `self.recall_client_token.as_ref()`: the recall's token is judged against `recall_client_token`, never against `applied_writes`.
5. Conclude that the census at state.rs:492-494 and state.rs:1262-1264 is contradicted by SpentToken's doc and by the recall handler, and that `MAX_APPLIED_WRITE_HISTORY` therefore does not bound "how far back a retry is recognised" for RecallBenefitApplication.
