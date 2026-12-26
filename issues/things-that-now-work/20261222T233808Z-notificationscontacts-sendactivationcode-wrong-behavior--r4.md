Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Commit: c881da5cb0823dd475f55728bd23fcf8f15093db

# A SendActivationCode that fails because the code generator could not be read is attributed as a caller "refused", the one server-error path in the crate that names no outcome

_Filed: 2026-12-22T23:38:08Z_
_Operation: SendActivationCode | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c881da5cb0823dd475f55728bd23fcf8f15093db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/audit.rs` declares the attribution vocabulary every state-changing call of this service records its outcome from, and it states explicitly WHY a handler that returns without naming an outcome is recorded as `refused`: because the only such paths are refusals. `SendActivationCode` breaks that premise. Its handler has TWO server-error (HTTP 500 `InternalServerException`) exits: the store it cannot reach, which names `OUTCOME_UNAVAILABLE` (the vocabulary's dedicated outcome for exactly that), and the activation code it cannot draw from the system's random generator, which names nothing at all — so the one audit record that call owes is written on `Drop` with `outcome=refused`, telling a consumer of the `emulator::audit` target that the caller's request was refused when in fact the emulator failed to serve it. Every other 500 exit in this crate (the store-unavailable arm of `CreateEmailContact`, `DeleteEmailContact`, `ActivateEmailContact`, `TagResource` and `UntagResource`) does name `OUTCOME_UNAVAILABLE`, so this is the single path in the crate that takes the fallback while not being a refusal — which is precisely what the fallback's own documentation says cannot happen. The same handler applies the attribution two screens earlier and skips it here.

## Evidence

The stated rule, `src/state/audit.rs:23-33`:

```
/// The outcome of a call that ended in a modelled error: the change it was asked for was
/// REFUSED.
...
/// Also what a record carries for a handler that returned without naming an outcome,
/// because the only paths that do are the refusals: an ATTEMPTED change is recorded like
/// any other, so a refused call is attributable too.
pub const OUTCOME_REFUSED: &str = "refused";

/// The outcome of a call that could not reach this service's store at all.
pub const OUTCOME_UNAVAILABLE: &str = "unavailable";
```

The sibling server-error path of the SAME handler, which DOES name an outcome — `src/ops/send_activation_code.rs:157-162`:

```
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            audited.ended(crate::state::audit::OUTCOME_UNAVAILABLE);
            SendActivationCodeErrorModeled::InternalServerException(InternalServerException {
                message: "the email contact store is unavailable".to_string(),
            })
        })?;
```

The path that names none — `src/ops/send_activation_code.rs:205-209`:

```
        let code = crate::state::fresh_activation_code().ok_or_else(|| {
            SendActivationCodeErrorModeled::InternalServerException(InternalServerException {
                message: "the activation code could not be generated".to_string(),
            })
        })?;
```

`fresh_activation_code` returns `None` "when the system's random generator could not be read" (`src/state.rs:824-826`, `840-863`), i.e. this is a server fault, not a refusal of the request. Because `AuditedCall::attempt` seeds `outcome: OUTCOME_REFUSED` (`src/state/audit.rs:88-95`) and `Drop` writes whatever is held (`src/state/audit.rs:108-121`), the record emitted for this 500 reads `outcome=refused`.

Test coverage: `tests/all/email_contacts/state_change_attribution.rs` pins one record per state-changing call and asserts the `outcome=` field for `created`, `deleted`, `code-issued` and the refusals (`assert_attributed`, lines 252-283; `every_call_of_the_activation_slice_is_attributed`, line 327 onward). No case covers either 500 path, so nothing pins this one, and nothing in the crate justifies the divergence from the rule quoted above.

## Steps to Reproduce

1. Read `src/state/audit.rs:30-33`: a handler that returns without naming an outcome is recorded `refused` "because the only paths that do are the refusals".
2. Read `src/ops/send_activation_code.rs:157-162`: the store-unavailable 500 names `OUTCOME_UNAVAILABLE`.
3. Read `src/ops/send_activation_code.rs:205-209`: the generator-failure 500 returns `InternalServerException` with no `audited.ended(..)` call, so the `AuditedCall` seeded at line 155 drops holding `OUTCOME_REFUSED`.
4. Subscribe to the `emulator::audit` target (as `tests/all/email_contacts/state_change_attribution.rs` does) and make `crate::state::fresh_activation_code()` answer `None`; call SendActivationCode on an inactive contact. The response is a 500 server fault while the record reads `operation=SendActivationCode outcome=refused`.
5. Compare with every other 500 exit in the crate (create/delete/activate/tag/untag store-unavailable arms), each of which names `OUTCOME_UNAVAILABLE`.
