Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: 6319a4596c51f95c49574f283198d6eaabd4428a

# CANCELLATION_SETTLEMENT's doc calls SOURCE_VIEW_PROPAGATION "the one other span of this service's clock", while the attestation lifecycle adds two more that cite CANCELLATION_SETTLEMENT back

_Filed: 2026-12-29T03:04:00Z_
_Operation: CancelContractualInvestmentAttestation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6319a4596c51f95c49574f283198d6eaabd4428a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CANCELLATION_SETTLEMENT` — the span `CancelContractualInvestmentAttestation` dates a requested cancellation by — justifies its length by pointing at `SOURCE_VIEW_PROPAGATION` as "the one other span of this service's clock". That census is wrong: the crate declares FOUR emulator-chosen spans, and the two the attestation lifecycle adds (`EXECUTIVE_APPROVAL` and `ATTESTATION_REVIEW`) explicitly cite `CANCELLATION_SETTLEMENT` itself as the reading they take, so the reference is mutually circular and the count is stale.

The effect is that the one place a reader goes to learn how many clock-driven spans this service has, and which reading they all share, under-reports them by two — exactly the kind of drift the crate's "stated once" discipline exists to prevent.

## Evidence

The claim — services/service-com-amazonaws-billing-awsbilling/src/state/contractual_investments.rs:75-83:
```
/// A span this emulator chooses — AWS publishes none for it — kept short enough
/// that a caller can watch a cancellation settle and long enough that a caller
/// reading the attestation straight after the call still observes the
/// `PENDING_CANCELLATION` the modeled `InvestmentAttestationStatus` declares,
/// the reading [`super::SOURCE_VIEW_PROPAGATION`] takes for the one other span
/// of this service's clock.
...
pub const CANCELLATION_SETTLEMENT: Duration = Duration::from_secs(3);
```

The spans that contradict it — src/state/attestation_lifecycle.rs:55-60:
```
/// A span this emulator chooses — AWS publishes none for it — kept short enough
/// that a caller can watch an attestation run its lifecycle and long enough that
/// a caller reading the attestation straight after the submission still observes
/// the `PENDING_C_LEVEL_APPROVAL` it was submitted in, the reading
/// [`super::CANCELLATION_SETTLEMENT`] takes for the span of a cancellation.
pub const EXECUTIVE_APPROVAL: Duration = Duration::from_secs(3);
```
...and src/state/attestation_lifecycle.rs:62-68:
```
/// How long the review the submission starts takes, i.e. how long an attestation
/// carries `PENDING_REVIEW` before it reaches one of the terminal `DISBURSED`
/// and `REJECTED`.
///
/// A span this emulator chooses, for the same reason and with the same reading
/// as [`EXECUTIVE_APPROVAL`].
pub const ATTESTATION_REVIEW: Duration = Duration::from_secs(3);
```

The full census of this crate's clock spans is four, not two — `grep -n "pub const [A-Z_]*: Duration" src/` yields src/state/attestation_lifecycle.rs:60, src/state/attestation_lifecycle.rs:68, src/state/health.rs:86 (`SOURCE_VIEW_PROPAGATION`) and src/state/contractual_investments.rs:83.

Test coverage: tests/all/attestation_cancellation.rs and tests/all/attestation_lifecycle.rs exercise the spans themselves; no test pins the doc's count.

## Steps to Reproduce

1. Read src/state/contractual_investments.rs:75-83 and note "the one other span of this service's clock".
2. Grep the crate for `pub const [A-Z_]*: Duration`: four spans are declared (attestation_lifecycle.rs:60, attestation_lifecycle.rs:68, health.rs:86, contractual_investments.rs:83).
3. Read src/state/attestation_lifecycle.rs:55-68: both of the two spans the census omits cite CANCELLATION_SETTLEMENT for the same reading, so the reference points back at the constant that claims to have only one sibling.
