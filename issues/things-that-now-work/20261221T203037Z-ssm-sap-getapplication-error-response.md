Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 154e45a9e039d2a37128b5aaffd8cb601b24ec82

# The "no registered application" refusal constructor names two of the four operations that answer that condition with it, contradicting its sibling census in the same file

_Filed: 2026-12-21T20:30:37Z_
_Operation: GetApplication | Class: error-response_

> _Note: this issue was identified against the code base at commit `154e45a9e039d2a37128b5aaffd8cb601b24ec82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::no_registered_application` is the ONE construction site of this service's 400-family "this account holds no such registered application" refusal. Its doc comment enumerates the operations refused with it as `(GetApplication, DeregisterApplication)`. Four handlers actually reach that constructor: `GetApplication` calls it directly, and `DeregisterApplication`, `GetComponent` and `GetDatabase` all reach it through `RegionState::registered_application`, whose own `ok_or_else` builds exactly this exception.

The second census, on `RegionState::registered_application` twenty-five hundred lines earlier in the SAME file, names a DIFFERENT set for the same condition — `(DeregisterApplication, GetComponent, GetDatabase)` — so the two enumerations of one rule in one file disagree, and neither names all four call sites: the constructor's own doc omits the two reads (`GetComponent`, `GetDatabase`) that reach it indirectly, while the resolver's doc omits the one caller (`GetApplication`) that reaches it directly.

The refusal itself (status, shape, wording) is correct for every one of the four; the defect is that the census a reader consults to learn which calls answer the condition this way is incomplete, so a handler reworded or added later is checked against an enumeration that does not contain it — the same drift a previously fixed issue of this crate found between its two TEST censuses of this very condition (20261216T080050Z-ssm-sap-getcomponent-error-response), now present between the two SOURCE censuses. The fix is to name all four call sites in one place (or narrow the sentence, the way the file's other censuses are narrowed), leaving every response and every existing test unchanged.

## Evidence

The constructor's census, services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4043-4054:
```rust
/// The modelled `ValidationException` an operation that models no
/// `ResourceNotFoundException` is refused with when no registered application answers
/// the reference it named (`GetApplication`, `DeregisterApplication`).
...
pub fn no_registered_application(reference: &str) -> ValidationException {
```

The sibling census in the same file, which names a different set for the same refusal, src/state.rs:2479-2497:
```rust
    /// The same convention [`Self::listed_applications`] holds for the 404 family: ONE
    /// rule decides whether an `ApplicationId` names an application registered here and
    /// ONE place words the refusal, while the error channel stays the handler's — each
    /// call that models no `ResourceNotFoundException` lifts what comes back into its own
    /// modelled variant (`DeregisterApplication`, `GetComponent`, `GetDatabase`). A
...
    pub fn registered_application(
        &self,
        application_id: &str,
    ) -> Result<&StoredApplication, ValidationException> {
        self.applications
            .get(application_id)
            .ok_or_else(|| no_registered_application(application_id))
    }
```

The four call sites, two of which the constructor's census does not name:
- src/ops/get_application.rs:183-186 (direct): `return Err(GetApplicationErrorModeled::ValidationException(crate::state::no_registered_application(&reference)).into());`
- src/ops/deregister_application.rs:166-169: `state.region(&region).registered_application(&input.application_id).map_err(DeregisterApplicationErrorModeled::ValidationException)?;`
- src/ops/get_component.rs:171-173: `let application = region_state.registered_application(&input.application_id).map_err(GetComponentErrorModeled::ValidationException)?;`
- src/ops/get_database.rs:183-187: `region_state.registered_application(application_id).map_err(GetDatabaseErrorModeled::ValidationException)?;`

Test coverage of the behaviour the census is about (so the gap is the claim, not the response): tests/all/application_reference_refusals.rs pins the `GetApplication`/`DeregisterApplication` rows, tests/all/deregistration_window.rs:134 pins `/get-component`, and tests/all/database_reference_rule.rs:298-306 ("an application nothing registered") pins `GetDatabase` — all four answer with this one construction.

## Steps to Reproduce

1. Read services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4043-4045 — the constructor's doc enumerates the operations refused with it as `(GetApplication, DeregisterApplication)`.
2. Read src/state.rs:2490-2497 — `RegionState::registered_application` builds that very exception via `ok_or_else(|| no_registered_application(application_id))`.
3. Read its doc at src/state.rs:2479-2483 — the sibling census for the same refusal names `(DeregisterApplication, GetComponent, GetDatabase)`, a different set.
4. Grep the handlers for both entry points: src/ops/get_application.rs:183-186 calls the constructor directly; src/ops/deregister_application.rs:166-169, src/ops/get_component.rs:171-173 and src/ops/get_database.rs:183-187 reach it through `registered_application` — four call sites in total.
5. Compare: the constructor's census omits `GetComponent` and `GetDatabase`, the resolver's census omits `GetApplication`, and neither names all four, so the two enumerations of one rule in one file contradict each other.
