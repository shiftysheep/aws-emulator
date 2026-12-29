Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.uxc#AWSAccountUXSetting
Issue-Commit: 70f65280a56b2bd4a017d21446676d251722cb29

# Word the no-resource AccessDeniedException through service-common's shared sentence instead of a hand-rolled copy

_Filed: 2026-12-28T19:00:59Z_
_Operation: ListServices | Class: maintainability_

> _Note: this issue was identified against the code base at commit `70f65280a56b2bd4a017d21446676d251722cb29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::service::authorization` states, twice in its own docs, that the WORDING of an `AccessDeniedException` is `service_common::iam_authorization`'s and not this crate's — so that "two services that reach the same decision cannot word it differently". The code under those comments honours that for the resource-addressing branch (it calls `iam::not_authorized_by_identity_policy`) but hand-rolls the other branch: the sentence for a call that addresses no resource of its own (`ANY_RESOURCE`, which is exactly and only the `ListServices` gate) is spelled out as a local `format!` instead of calling `service_common`'s own `not_authorized_to_perform_action`, which produces that very sentence.

The shared crate is already a dependency of this file (the same function calls `iam::not_authorized_by_identity_policy`, `iam::no_identity_policy_allows`, `iam::IDENTITY_POLICY_EXPLICIT_DENY` and `iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY` from it), and the shared helper's own doc says it is stated there precisely so the wording is not "spelled again in each gate". A sibling service already composes exactly the required form — the shared sentence plus the reason clause — so the replacement is mechanical and byte-identical.

The defect is that this crate now carries a second, independent statement of a sentence it declares it does not own: if `service_common` restates the no-resource wording, the `ListServices` refusal of this service silently keeps the old one, which is the drift the comments above it exist to prevent. Responses are unchanged by the fix.

## Evidence

The crate's own rule, `services/service-com-amazonaws-uxc-awsaccountuxsetting/src/service/authorization.rs:29-32`:

    //!    to IAM's default deny. How the refusal is WORDED is that module's too
    //!    ([`iam::not_authorized_by_identity_policy`] and the reason clauses beside it), so two
    //!    services that reach the same decision cannot word it differently.

Restated at `src/service/authorization.rs:198-201`:

    /// The sentence itself is the shared one every gate in this tree words this refusal with
    /// ([`iam::not_authorized_by_identity_policy`]). An action that addresses no resource of its
    /// own is judged against [`ANY_RESOURCE`], and then there is no resource to name: that form
    /// states the principal, the action and the reason alone.

The code directly under it, `src/service/authorization.rs:208-213` — one branch calls the shared statement, the other hand-rolls it:

    let message = if resource == ANY_RESOURCE {
        format!("User: {principal} is not authorized to perform: {action} {reason}")
    } else {
        iam::not_authorized_by_identity_policy(principal, action, resource, reason)
    };
    AccessDeniedException { message }

The shared helper that already produces that sentence, `services/common/src/iam_authorization.rs:1315-1317`:

    pub fn not_authorized_to_perform_action(principal: &str, action: &str) -> String {
        format!("User: {principal} is not authorized to perform: {action}")
    }

with its own doc at `services/common/src/iam_authorization.rs:1301-1306`:

    /// The same sentence for a call that addresses NO resource of its own: the principal that
    /// signed and the action it asked for, and nothing further.
    ///
    /// Stated beside [`not_authorized_to_perform`] so the family of this refusal's wordings stays
    /// in one place rather than being spelled again in each gate.

The exact composition this gate needs, already written in a sibling service — `services/service-com-amazonaws-directconnect-overtureservice/src/service/authorization.rs:507-513`:

    fn not_authorized(principal: &str, action: &str, reason: &str) -> Denial {
        Denial {
            message: format!(
                "{} {reason}",
                iam::not_authorized_to_perform_action(principal, action)
            ),
        }
    }

so `format!("{} {reason}", iam::not_authorized_to_perform_action(principal, action))` is byte-identical to the hand-rolled line and every response stays the same.

Test coverage that pins this wording and must keep passing unchanged:
* `src/service/authorization.rs:390-425`, `the_refusal_names_the_principal_the_action_and_the_resource`, whose row `("an action that addresses no resource", "ListServices", ANY_RESOURCE, String::new())` asserts `format!("User: {principal} is not authorized to perform: {action}{clause} {reason}")` with an empty clause — i.e. exactly the shared sentence plus the reason.
* `tests/all/identity_authorization.rs` (e.g. the row set at lines 321-329 and 531-552) drives the refusals end-to-end over the wire.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-uxc-awsaccountuxsetting/src/service/authorization.rs:29-32` and `:198-201` — both state that the refusal's wording belongs to `service_common::iam_authorization`, not to this crate.
2. Read `src/service/authorization.rs:208-213` — the `resource == ANY_RESOURCE` branch builds the sentence with a local `format!` while the other branch calls `iam::not_authorized_by_identity_policy`.
3. Read `services/common/src/iam_authorization.rs:1315-1317` — `not_authorized_to_perform_action` already emits `"User: {principal} is not authorized to perform: {action}"`, the identical text, and its doc at `:1301-1306` says it lives there so it is not "spelled again in each gate".
4. Compare with `services/service-com-amazonaws-directconnect-overtureservice/src/service/authorization.rs:507-513`, which composes the same refusal as `format!("{} {reason}", iam::not_authorized_to_perform_action(principal, action))`.
5. Confirm the fix is behaviour-preserving by running the crate's `the_refusal_names_the_principal_the_action_and_the_resource` unit test (`src/service/authorization.rs:391`) and `tests/all/identity_authorization.rs`: both assert the same string before and after.
