Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Commit: ec96046ee443534a1c4ed7253ec34733eb31636f

# The audit module's premise that "a handler cannot word a server error of this service without attributing it" is contradicted by the three reporting handlers, which word one inline

_Filed: 2026-12-27T16:23:28Z_
_Operation: GetEmailContact | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ec96046ee443534a1c4ed7253ec34733eb31636f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/audit.rs` states, as the premise that justifies `OUTCOME_REFUSED` being the fallback outcome of a record, an ABSOLUTE rule about every server error this service words: "a handler cannot word a server error of this service without attributing it — every one of them is worded by [`AuditedCall::store_unavailable`] or [`AuditedCall::failed_to_serve`]".

Three handlers of this crate word a modelled `InternalServerException` through neither: `GetEmailContact`, `ListEmailContacts` and `ListTagsForResource` each build the struct literal inline, with the same sentence ("the email contact store is unavailable") that `AuditedCall::store_unavailable` words, and they open no `AuditedCall` at all. So "every one of them" is false as written: there are six server-error exits worded through the assembler and three worded beside it.

The handlers are the correct side here — a reporting call must record nothing, which this crate pins with a test that drives exactly these three operations (`a_reporting_call_records_nothing`) and with a harness that panics for any non-state-changing operation ("{other:?} is not a state-changing operation of this service"). Routing the three reads through `AuditedCall` to make the stated rule true would emit an audit record for a read and break that test. What is wrong is the SCOPE of the stated premise: the rule holds for the state-changing calls the module is about (all six of those do attribute), and the sentence claims it for every handler of the service.

The defect is that a reader taking the sentence at face value draws a false conclusion about this crate in either direction: either that a 500 from a read is attributed on `emulator::audit` (it is not — nothing is recorded), or that the three inline literals are an omission to be "fixed" by attributing reads, which the pinned rule above forbids. Narrowing the sentence to the state-changing calls the module governs (the scope its own opening paragraph already states) leaves every response and every existing test unchanged.

## Evidence

The absolute claim — services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state/audit.rs:32-37:
```
/// Also what a record carries for a handler that returned without naming an outcome,
/// because the only paths that do are the refusals: an ATTEMPTED change is recorded like
/// any other, so a refused call is attributable too. What holds that premise up is that
/// a handler cannot word a server error of this service without attributing it — every
/// one of them is worded by [`AuditedCall::store_unavailable`] or
/// [`AuditedCall::failed_to_serve`], each of which names its own outcome.
```
The three server errors worded by neither — src/ops/get_email_contact.rs:150-154:
```
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            GetEmailContactErrorModeled::InternalServerException(InternalServerException {
                message: "the email contact store is unavailable".to_string(),
            })
        })?;
```
src/ops/list_email_contacts.rs:204-208:
```
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ListEmailContactsErrorModeled::InternalServerException(InternalServerException {
                message: "the email contact store is unavailable".to_string(),
            })
        })?;
```
src/ops/list_tags_for_resource.rs:157-161:
```
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ListTagsForResourceErrorModeled::InternalServerException(InternalServerException {
                message: "the email contact store is unavailable".to_string(),
            })
        })?;
```
where the assembler the rule names words the identical sentence — src/state/audit.rs:119-124:
```
    pub fn store_unavailable(&mut self, why: &str) -> InternalServerException {
        self.ended(OUTCOME_UNAVAILABLE);
        InternalServerException {
            message: why.to_string(),
        }
    }
```
The scope the module's own opening states — src/state/audit.rs:5-6:
```
//! Every call of this service that CHANGES stored state records exactly one event for
//! attribution, on the dedicated [`AUDIT_TARGET`] ...
```
Test coverage that must stay green and unchanged, and that forbids "fixing" this by attributing the reads — tests/all/email_contacts/state_change_attribution.rs:606-641 (`a_reporting_call_records_nothing`, driving GetEmailContact / ListEmailContacts / ListTagsForResource and asserting `records.is_empty()`):
```
/// RULE: a call that only REPORTS records nothing — it changes nothing to attribute, so
/// reading a contact, listing them or listing a contact's tags leaves the trail empty.
```
and the server-fault suite, whose rows are the six state-changing operations only — tests/all/email_contacts/state_change_attribution.rs:899 and :908-925:
```
        other => panic!("{other:?} is not a state-changing operation of this service"),
```
```
/// The rows span the operations the rule generalises over: every state-changing call of
/// this service, each driven over an engine whose store is out of reach.
```

## Steps to Reproduce

1. Read services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state/audit.rs:32-37 — the premise is stated over every server error of the service: "a handler cannot word a server error of this service without attributing it — every one of them is worded by [`AuditedCall::store_unavailable`] or [`AuditedCall::failed_to_serve`]".
2. Read src/ops/get_email_contact.rs:150-154, src/ops/list_email_contacts.rs:204-208 and src/ops/list_tags_for_resource.rs:157-161 — each words a modelled `InternalServerException` as an inline struct literal, with the same sentence `AuditedCall::store_unavailable` words (src/state/audit.rs:119-124), and opens no `AuditedCall`, so none of the three is attributed.
3. Compare with the six state-changing handlers (src/ops/create_email_contact.rs:218-222, delete_email_contact.rs:157-161, activate_email_contact.rs:169-173, send_activation_code.rs:185-189 and :235-239, tag_resource.rs:226-230, untag_resource.rs:205-209) — those do reach the assembler, which is the scope the rule actually holds over.
4. Read tests/all/email_contacts/state_change_attribution.rs:606-641 — `a_reporting_call_records_nothing` drives exactly those three reads and asserts the audit trail stays empty, so the stated rule cannot be satisfied by attributing them; and :899/:908-925, where the server-fault harness panics for any operation that is not state-changing.
5. Conclude: the sentence at src/state/audit.rs:32-37 claims for every handler what the crate implements (and pins) for state-changing handlers only; narrow it to that scope, leaving responses and tests untouched.
