Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.cloudtraildata#CloudTrailDataService
Issue-Commit: fb09e1a9e812f91b85a2444efc6c88d68d64a344

# The operation name the channel-policy action is built from is written twice (state.rs's INGEST_OPERATION duplicates put_audit_events::OPERATION_NAME)

_Filed: 2026-12-25T16:51:07Z_
_Operation: PutAuditEvents | Class: maintainability_

> _Note: this issue was identified against the code base at commit `fb09e1a9e812f91b85a2444efc6c88d68d64a344`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate derives "the IAM action this operation is authorized under" — `action_for(<this operation's name>)` — from TWO independent spellings of the operation name held in the same crate.

`src/ops/put_audit_events.rs` already publishes one `pub(crate)` constant for exactly this purpose, and its doc says so in as many words: it is "what the IAM action it is authorized under is built from". `src/service.rs` builds the authorization gate from that constant, so the action the gate judges and the action a grant of this operation is written with both come from it.

`src/state.rs` does not read that constant. It declares a second, private copy of the same operation name (`INGEST_OPERATION`) and builds the action from that copy in the two places this crate decides a channel's resource policy — `Channel::requiring_external_id` (the document the policy seam writes) and `Channel::accepts_external_id` (the decision `PutAuditEvents` holds a request's `externalId` to). The doc above that copy claims the two agree ("so the policy is evaluated against the same action a grant of this operation is written with"), but nothing in the code makes them agree: the claim holds only while the two literals happen to be spelled identically, and the copies can drift. If they ever diverged, `accepts_external_id` would read a policy's grants of one action while the gate in front of the operation judged another, and the external-id check would silently stop deciding anything (a policy with no grant of the action it looks for "accepts whatever the request supplies", per that function's own doc) — i.e. the drift fails OPEN.

The fix is to read the one constant the crate already exports (`crate::ops::put_audit_events::OPERATION_NAME`, which is `pub(crate)` and therefore visible from `state.rs`) instead of re-spelling the operation name in `state.rs`. Every response and every existing test stays unchanged.

## Evidence

Copy 1 — the constant the crate publishes for this, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:246-249:
```
/// This operation's own name, as the model declares it: the key the service serves it under,
/// what the access record reports, and what the IAM action it is authorized under is built
/// from.
pub(crate) const OPERATION_NAME: &str = "PutAuditEvents";
```
and the gate built from it, src/service.rs:138-146:
```
        stating_submitted_values.add_operation(
            crate::ops::put_audit_events::OPERATION_NAME,
            Box::new(authorization::Authorized::new(
                Arc::clone(&engine),
                crate::ops::put_audit_events::OPERATION_NAME,
```
(the gate turns that name into the action: src/service/authorization.rs:354 `let action = action_for(operation);`).

Copy 2 — the second spelling of the same name, src/state.rs:61-65:
```
/// The operation a channel's resource policy authorizes, whose `externalId` that policy's
/// condition narrows. The ACTION is spelled by this service's own namespace statement
/// ([`crate::service::authorization::action_for`]), so the policy is evaluated against the
/// same action a grant of this operation is written with.
const INGEST_OPERATION: &str = "PutAuditEvents";
```
used to build the action twice, src/state.rs:323:
```
                "Action": crate::service::authorization::action_for(INGEST_OPERATION),
```
and src/state.rs:350-355:
```
        ::service_common::iam_authorization::key_value_satisfies_grants(
            document,
            &crate::service::authorization::action_for(INGEST_OPERATION),
            EXTERNAL_ID_CONDITION_KEY,
            supplied,
        )
```

Why drift fails open — src/state.rs:343-345, the doc of the very function that reads the duplicated name:
```
    /// `…IfExists` clause admits a request carrying nothing, and so on. A channel whose
    /// policy's grants of the ingest condition on the key not at all — including the channel
    /// carrying no policy — accepts whatever the request supplies, including nothing.
```

Tests that pin both sides and must stay unchanged:
* src/service/authorization.rs:856 `the_action_asked_about_carries_this_services_namespace` — the action the gate asks about, built from `OPERATION_NAME`.
* tests/all/put_audit_events.rs:1041 `ownership_and_external_id_decide_permission` — the external-id rows decided by `Channel::accepts_external_id`, which reads `INGEST_OPERATION`.
* src/state/control_plane_seam.rs:171 `the_policy_seam_decides_the_external_id_an_ingest_is_held_to` — the policy document written by `requiring_external_id`, which also reads `INGEST_OPERATION`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:246-249 and note `pub(crate) const OPERATION_NAME: &str = "PutAuditEvents";`, documented as "what the IAM action it is authorized under is built from".
2. Read src/service.rs:138-146 and src/service/authorization.rs:354 and confirm the authorization gate's action is `action_for(OPERATION_NAME)`.
3. Read src/state.rs:61-65 and note the second, private spelling of the same operation name, `const INGEST_OPERATION: &str = "PutAuditEvents";`, whose doc claims the policy "is evaluated against the same action a grant of this operation is written with".
4. Read src/state.rs:323 and src/state.rs:350-355 and confirm the channel resource-policy document and the `externalId` decision are both built from that second copy, never from `OPERATION_NAME`.
5. Observe that `OPERATION_NAME` is `pub(crate)` and therefore already reachable from `state.rs`, so the second copy adds a drift surface and no decision: changing one spelling alone leaves `accepts_external_id` looking for grants of an action the gate never judges, which that function's own doc (src/state.rs:343-345) answers by accepting whatever the request supplies.
