Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 4fe709437c13a9436fe2da4f0447925938735ef5

# The crate README states the malformed-ARN class is ONE sentence "whichever member carried it", which addressed_arn.rs (two wordings) and the identity-source constant (a third) both contradict

_Filed: 2026-12-27T10:18:46Z_
_Operation: GetIdentitySource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4fe709437c13a9436fe2da4f0447925938735ef5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate README opens its "Amazon Resource Names, and `skip_validation`" section by stating the service's malformed-ARN rule as a single wording: one `ValidationException` sentence, from `src/state/addressed_arn.rs`, "whichever member carried it". The code states the opposite rule in two places and implements three distinct wordings:

* `src/state/addressed_arn.rs`'s own header says in capitals that the sentence is PER MEMBER and that there are two of them — the per-member constraint-violation report for the members that ADDRESS AN APPROVAL TEAM, and the one fixed sentence for every other ARN-valued member — and adds that "the two have to stay distinguishable by their text, so neither is stated for the other".
* `src/state.rs`'s own refusal-wording census lists THREE constructors for this one class: `invalid_arn` / `INVALID_ARN_MESSAGE` ("Invalid Resource Arn"), `addressed_arn::malformed_approval_team_arn` (the constraint report) and `invalid_identity_source_arn` / `INVALID_IDENTITY_SOURCE_ARN_MESSAGE` ("Invalid IdentitySourceArn.") — the last being the sentence `GetIdentitySource` and `DeleteIdentitySource` refuse an `IdentitySourceArn` that addresses no identity source with.

So the README's rule is false in both halves: there is not one sentence, and `addressed_arn.rs` is not where the sentence a member earns is stated (two of the three constructors live in `state.rs`). The README is the first thing a maintainer adding an ARN-valued member reads; following it would word that member's refusal with `invalid_arn()` even where the crate requires the per-member report or the identity-source sentence, which is the exact distinction two already-fixed refusals in this crate exist to keep. (The README's second claim, that each patterned ARN member carries `skip_validation` for itself, does hold — all twelve such input shapes carry it.)

## Evidence

The README's rule, `services/service-com-amazonaws-mpa-awsfluffycoreservice/README.md:77-79`:
```
This service words ONE refusal for every ARN-valued member: a value that is not a
well-formed MPA ARN of the kind the member carries earns `ValidationException` (400) with
the single sentence `src/state/addressed_arn.rs` states, whichever member carried it.
```

The other side, `src/state/addressed_arn.rs:10-16`:
```
//! WHICH SENTENCE that refusal carries is PER MEMBER, because the text is recorded
//! behaviour and the recordings show two: a member that ADDRESSES AN APPROVAL TEAM is
//! answered the standard constraint-violation report, which names the member and the
//! expression its value had to satisfy ([`malformed_approval_team_arn`]), while every
//! other ARN-valued member of this service is answered the one fixed sentence it words
//! the class with ([`super::invalid_arn`]), which names neither. The two have to stay
//! distinguishable by their text, so neither is stated for the other.
```

And the THIRD wording the same class carries, `src/state.rs:4817` and `src/state.rs:4798`:
```
pub const INVALID_IDENTITY_SOURCE_ARN_MESSAGE: &str = "Invalid IdentitySourceArn.";
pub const INVALID_ARN_MESSAGE: &str = "Invalid Resource Arn";
```
with `src/state.rs:260-263` censusing it as its own wording:
```
//! * [`invalid_identity_source_arn`] / [`INVALID_IDENTITY_SOURCE_ARN_MESSAGE`] — the one
//!   message the two operations ADDRESSED BY an identity source's ARN refuse a value that
//!   addresses none with ([`addresses_identity_source`], raised in the order
//!   [`screen_identity_source_arn`] fixes); it names the member it rejected.
```

The handler that answers that third sentence, `src/ops/get_identity_source.rs:222-231`, maps `crate::state::screen_identity_source_arn(Self::NAME, &input.identity_source_arn)`'s `Invalid` refusal — built by `invalid_identity_source_arn()` at `src/state.rs:2782-2784` and `2787-2790` — onto its `ValidationException`, not `invalid_arn()`.

Test coverage the fix must leave untouched: `tests/all/approval_team_arn_refusal_wording.rs`, `tests/all/identity_source_arn_addressing.rs`, `tests/all/rejection_wording.rs` and `tests/all/refusal_message_bound.rs` pin all three wordings; correcting the README changes no response and no assertion.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/README.md:77-79`: the malformed-ARN class is "ONE refusal for every ARN-valued member", "the single sentence `src/state/addressed_arn.rs` states, whichever member carried it".
2. Read `src/state/addressed_arn.rs:10-16`: the same rule is stated as PER MEMBER, with two wordings that "have to stay distinguishable by their text".
3. Read `src/state.rs:250-263`: the refusal census lists three constructors for the class — `invalid_arn`, `addressed_arn::malformed_approval_team_arn` and `invalid_identity_source_arn`.
4. Send `GetIdentitySource` an `IdentitySourceArn` that is not an identity-source ARN and observe `Invalid IdentitySourceArn.` (`src/state.rs:4817`), not the `Invalid Resource Arn` the README says every ARN-valued member answers; send `GetApprovalTeam` a malformed `Arn` and observe the per-member constraint report instead (`src/state/addressed_arn.rs:338-342`).
