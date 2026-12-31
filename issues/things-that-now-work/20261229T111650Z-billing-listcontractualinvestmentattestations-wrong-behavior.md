Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: ccfbbddc9c4034fe7f2ae4bbb37f02394d163718

# The attestations listing's header states "it writes nothing, and nothing of the clock is owed an attestation", while the handler under it settles the clock-owed lifecycle its own crate drives

_Filed: 2026-12-29T11:16:50Z_
_Operation: ListContractualInvestmentAttestations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ccfbbddc9c4034fe7f2ae4bbb37f02394d163718`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/list_contractual_investment_attestations.rs` states, in the module header that is this crate's statement of what the read does, two rules that the handler directly beneath it breaks and that the crate's own attestation-lifecycle module denies:

1. "This is a pure read: it writes nothing" — the handler takes a MUTABLE guard and calls `settle_due_attestations`, which rewrites `status`, `updated_at`, `rejection_reasons` and the investment's recorded disbursed value.
2. "nothing of the clock is owed an attestation, which waits for an executive's approval rather than for time to pass, so a later caller sees exactly what it saw" — the executive's approval is EXACTLY a span of the clock in this crate: `CreateContractualInvestmentAttestation` stores `lifecycle_due_at = now + EXECUTIVE_APPROVAL`, and `state/attestation_lifecycle.rs` says of that approval and the review that follows it "Both are owed by the clock". A later caller therefore does NOT see what the previous one saw — the crate's own test asserts that it does not.

The header reads like the pre-lifecycle statement of this read (the lifecycle was added when the fixed issue 20261204T120734Z-billing-createcontractualinvestmentattestation-event-propagation closed), and it has not been brought along. The defect is the header, not the handler's answer: the handler does the right thing, and the two sibling headers of the same plane state the right rule (`ListContractualInvestments`: "The one thing it writes is what the clock already owed"; `CancelContractualInvestmentAttestation`: "every reader materialises what has fallen due"), while the one sibling that genuinely IS a pure read (`ListContractualInvestmentSummaries`) proves the distinction by taking a read-only guard.

Why it matters beyond wording: this header is where the next author learns what this read may do. Taken at its word — "it writes nothing", "nothing of the clock is owed an attestation" — the obvious tidy-up is to make this read match `ListContractualInvestmentSummaries`, i.e. take `state.lock()` without `mut` and drop the `settle_due_attestations` call. That single change silently re-opens the fixed gap: every attestation would then report `PENDING_C_LEVEL_APPROVAL` for ever to a client that only ever lists attestations, because this listing is the ONLY surface on which an attestation's status is observable. The fix is to restate the header to say what the handler's own comment says, leaving every response and every existing test unchanged.

## Evidence

The header's claim — services/service-com-amazonaws-billing-awsbilling/src/ops/list_contractual_investment_attestations.rs:14-17:
```
//! outcome's description. This is a pure read: it writes nothing, and nothing
//! of the clock is owed an attestation, which waits for an executive's
//! approval rather than for time to pass, so a later caller sees exactly what
//! it saw.
```

The handler directly beneath it — src/ops/list_contractual_investment_attestations.rs:413-421:
```
        // A reporting operation (`@readonly`): what the clock ALREADY made due
        // is materialised before the records are read — an attestation whose
        // requested cancellation has taken effect is `CANCELLED`, and one whose
        // executive approval or review has fallen due carries what that step
        // left it, whether or not anybody asked about it — and nothing else is
        // written, so two callers reading the same attestations see the same
        // answer and no attestation is moved on by being read.
        let mut state = state.lock();
        state.settle_due_attestations(std::time::SystemTime::now());
```

That the approval IS owed by the clock — src/state/attestation_lifecycle.rs:11-20:
```
//! `CANCELLED` "are terminal". So a submission STARTS a lifecycle no further
//! call of this API drives: nobody asks for the executive's click-to-accept, and
//! nobody asks Amazon Web Services for the review's verdict. Both are owed by
//! the clock, exactly as a requested cancellation is
...
//! * a submitted attestation waits [`EXECUTIVE_APPROVAL`] for the approval the
//!   submission addressed to the executive, then carries `PENDING_REVIEW`;
```
...with the span stored by the submission — src/ops/create_contractual_investment_attestation.rs:541:
```
            lifecycle_due_at: Some(now + crate::state::EXECUTIVE_APPROVAL),
```
...and the span itself — src/state/attestation_lifecycle.rs:51-60: "How long an attestation waits for the executive's click-to-accept, i.e. how long it carries `PENDING_C_LEVEL_APPROVAL` before the review that approval starts begins. ... `pub const EXECUTIVE_APPROVAL: Duration = Duration::from_secs(3);`"

The two sibling headers of the same plane, stating the opposite rule — src/ops/list_contractual_investments.rs:11-16:
```
//! changes only when a recorded investment term does. The one thing it writes
//! is what the clock already owed: an attestation whose review has concluded has
//! grown the `disbursedValue` of the investment it was awarded against
//! ([`crate::state::ComAmazonawsBillingAwsbillingState::settle_due_attestations`]),
//! which happened whether or not this read took place, so a later caller sees
//! exactly what it saw.
```
...and src/ops/cancel_contractual_investment_attestation.rs:34-36:
```
//! it claimed against its investment's cap is released. That is a change the
//! CLOCK owes, so the due instant is stored and every reader materialises what
//! has fallen due ([`crate::state::ComAmazonawsBillingAwsbillingState::settle_due_attestations`])
```
...while the plane's one genuinely pure read takes a read-only guard — src/ops/list_contractual_investment_summaries.rs:331-333:
```
        // A reporting operation (`@readonly`): the guard is only read through, so
        // two callers reading the same summaries see the same answer.
        let state = state.lock();
```

Test coverage pinning the OPPOSITE of the header (so the handler's behaviour must stay) — tests/all/attestation_lifecycle.rs:952-1008, `the_lifecycle_runs_without_anything_asking_it_to`, which reads the status only through this listing (`reported`, tests/all/attestation_lifecycle.rs:315-320: "The attestation `attestation_id` as `ListContractualInvestmentAttestations` reports it") and loops until the status CHANGES by itself:
```
    // The CONDITION is waited for rather than a fixed time ... Nothing in the
    // case settles the store — every step it observes is one the emulator owed
    // the attestation itself.
...
    let lifecycle = [
        ATTESTATION_STATUS_PENDING_C_LEVEL_APPROVAL,
        ATTESTATION_STATUS_PENDING_REVIEW,
        ATTESTATION_STATUS_DISBURSED,
    ];
```

## Steps to Reproduce

1. Read services/service-com-amazonaws-billing-awsbilling/src/ops/list_contractual_investment_attestations.rs:14-17 and note the two claims: "it writes nothing" and "nothing of the clock is owed an attestation, which waits for an executive's approval rather than for time to pass, so a later caller sees exactly what it saw".
2. Read the handler in the same file at lines 413-421: it takes `let mut state = state.lock();` and calls `state.settle_due_attestations(std::time::SystemTime::now())`, whose own comment says what the clock already made due "is materialised before the records are read".
3. Read src/state/attestation_lifecycle.rs:11-20 and :51-60 — the executive's click-to-accept and the review that follows it are "Both ... owed by the clock", with EXECUTIVE_APPROVAL = 3s — and src/ops/create_contractual_investment_attestation.rs:541, where the submission stores `lifecycle_due_at: Some(now + crate::state::EXECUTIVE_APPROVAL)`.
4. Compare the two sibling headers that state the rule correctly: src/ops/list_contractual_investments.rs:11-16 and src/ops/cancel_contractual_investment_attestation.rs:34-36; and the one read that really writes nothing, src/ops/list_contractual_investment_summaries.rs:331-333 (non-mut guard).
5. Over the wire: submit an attestation with CreateContractualInvestmentAttestation, call ListContractualInvestmentAttestations immediately (PENDING_C_LEVEL_APPROVAL), then call it again ~4 seconds later with no other request in between — the status has moved to PENDING_REVIEW/DISBURSED, so the later caller does not see what the first saw and the read did write. tests/all/attestation_lifecycle.rs:952-1008 asserts exactly this through this read.
