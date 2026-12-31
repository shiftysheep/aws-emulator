Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: 46fe4f2f3ee9b2706c61d1ac423b5ea19be67a6f

# A payment instrument's ARN is composed twice — once where the instrument is stored and once where IAM judges it

_Filed: 2026-12-31T10:01:25Z_
_Operation: GetPaymentInstrument | Class: maintainability_

> _Note: this issue was identified against the code base at commit `46fe4f2f3ee9b2706c61d1ac423b5ea19be67a6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "the ARN of the payment instrument whose id is X" is computed in two independent places in this crate:

1. `src/state/seed.rs` builds the ARN that is STORED on the instrument and reported in `PaymentInstrument$arn` / `PaymentInstrumentSummary$arn`;
2. `src/service/authorization.rs::instrument_resource` re-derives the SAME ARN from the `identifier` a `GetPaymentInstrument` request carries, so IAM can judge the action against it (`gate::addressed_instrument` -> `authorization::instrument_resource` -> `authorization::authorize`).

The two copies must agree exactly, because the whole point of the second one is that a policy whose `Resource` is the ARN `ListPaymentInstruments` returned (as `PaymentInstrumentSummary$arn` documents: "To allow or deny GetPaymentInstrument for this instrument, use the ARN in the Resource element of an ... IAM policy") must match the ARN the gate judges. Nothing in the crate ties them together: each site re-spells the service name and the `payment-instrument` resource-type segment and re-assembles the ARN with its own `format!`. If either copy changes — a different resource-type spelling, a partition/region field, a separator — the judged ARN silently stops being the instrument's own ARN and an instrument-scoped grant stops matching, with no compile error.

The resource-type segment itself is additionally spelled three times (`authorization::PAYMENT_INSTRUMENT_TYPE`, `refusals::PAYMENT_INSTRUMENT_RESOURCE_TYPE`, and the literal inside the seed's `format!`), which is what lets the two assemblies drift independently.

The fix is to compose an instrument ARN in ONE place (e.g. the seed building its `arn` through `authorization::instrument_resource`, or both calling one helper beside `PaymentInstrumentRecord`). Every response and every existing test stays byte-for-byte unchanged: both sites produce `arn:aws:payments::<account>:payment-instrument:<id>` today.

## Evidence

Copy 1 — the ARN stored on the instrument, services/service-com-amazonaws-payments-awspayments/src/state/seed.rs:501-509:
```
    PaymentInstrumentRecord {
        id: id.to_string(),
        arn: ::engine::emulator_arn("payments", "", &format!("payment-instrument:{id}")),
```
with the doc above it at seed.rs:488-491: "Its ARN is built through [`engine::emulator_arn`], so the account segment is the one this emulator presents and the last segment is the `id` — which is what makes `GetPaymentInstrument` resolve the two forms of its `identifier` to one record."

Copy 2 — the ARN IAM is asked about, services/service-com-amazonaws-payments-awspayments/src/service/authorization.rs:132-144:
```
/// The ARN of the payment instrument a request NAMES, from the identifier it carried —
/// either already an ARN or the instrument's id, the two forms the member accepts.
#[must_use]
pub fn instrument_resource(identifier: &str) -> String {
    if identifier.starts_with("arn:") {
        return identifier.to_string();
    }
    ::engine::emulator_arn(
        ACTION_PREFIX,
        "",
        &format!("{PAYMENT_INSTRUMENT_TYPE}:{identifier}"),
    )
}
```

The resource-type segment, spelled a third and fourth time — src/service/authorization.rs:116-118:
```
/// The resource type this service's one addressable resource is published under, as every
/// instrument ARN this service emits spells it.
const PAYMENT_INSTRUMENT_TYPE: &str = "payment-instrument";
```
and src/state/refusals.rs:34-37:
```
/// `ResourceNotFoundException$resourceType` for a payment instrument — the resource
/// type the service's own ARNs name it by
/// (`arn:…:payments::…:payment-instrument:…`).
pub const PAYMENT_INSTRUMENT_RESOURCE_TYPE: &str = "payment-instrument";
```

Why the two must agree — the lookup that resolves a request's identifier against the STORED ARN, src/state/records.rs:364-368:
```
    pub fn lookup(&self, identifier: &str) -> Option<&PaymentInstrumentRecord> {
        self.instruments
            .iter()
            .find(|held| held.id == identifier || held.arn == identifier)
    }
```

Test coverage that keeps the fix response-identical:
- src/service/authorization.rs:403-430 `the_judged_resource_is_built_from_the_request` asserts `instrument_resource("cc-1234") == format!("arn:aws:payments::{account}:payment-instrument:cc-1234")`.
- tests/all/request_authorization.rs:290-296 `instrument_arn` + :548 `an_instrument_permission_is_judged_against_the_instrument_the_request_names` and :473 `every_operation_requires_the_actions_its_documentation_names` (line 523-527 judges `GetPaymentInstrument` against `instrument_arn(instrument)` for an id read off the seeded store).
- tests/all/payment_instruments.rs:107-126 `both_forms_of_the_identifier_resolve_to_one_instrument` asserts the listed `arn` ends in `:payment-instrument:<id>` and that the ARN form and the id form return the same instrument.

## Steps to Reproduce

1. Open services/service-com-amazonaws-payments-awspayments/src/state/seed.rs:503 and read how a stored instrument's `arn` is composed: `::engine::emulator_arn("payments", "", &format!("payment-instrument:{id}"))`.
2. Open src/service/authorization.rs:135-144 and read `instrument_resource`, which composes the same ARN again from the request's identifier, with its own copies of the service name (`ACTION_PREFIX`) and the resource type (`PAYMENT_INSTRUMENT_TYPE`).
3. Confirm nothing links the two: grep the crate for `payment-instrument` and find four independent spellings (seed.rs:503 literal, authorization.rs:118, refusals.rs:37, plus the test helper tests/all/request_authorization.rs:293).
4. Change one copy only — e.g. make seed.rs emit `payment_instrument` as the resource type — and observe that `GetPaymentInstrument` still serves the id form while any IAM policy scoped to the ARN that `ListPaymentInstruments` now returns no longer matches the ARN `instrument_resource` hands to `authorize`, with nothing in the build objecting.
5. Fix: compose an instrument ARN once (seed building its `arn` through the same helper the authorization gate uses) and re-run the tests named in the evidence — responses are unchanged.
