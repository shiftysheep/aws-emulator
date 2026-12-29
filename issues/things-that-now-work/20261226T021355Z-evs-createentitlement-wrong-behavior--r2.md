Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: b8f242c6c77001788c6b3cba20ba5beaa9792ef1

# live_connector's doc puts reportable_connector on the wrong side of the line it draws — the two helpers it contrasts share one predicate

_Filed: 2026-12-26T02:13:55Z_
_Operation: CreateEntitlement | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b8f242c6c77001788c6b3cba20ba5beaa9792ef1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` resolves a `connectorId` at three deliberately different lifecycle lines, and the doc on `live_connector` — the helper `CreateEntitlement` consults to resolve the vCenter connector an entitlement is created through (create_entitlement.rs:281), and the one `UpdateEnvironmentConnector` consults through `live_connector_mut` — states that contrast backwards.

`live_connector` filters on `StoredConnector::is_live()`, which excludes BOTH `DELETING` and `DELETED`. `live_connector_of_type` and `reportable_connector` both filter on `!StoredConnector::is_finished()`, which excludes `DELETED` alone. The two are therefore the SAME line, one state LATER (more permissive) than `live_connector`.

The doc on `live_connector` names `live_connector_of_type` as "one state later" (true) and in the very next paragraph names `reportable_connector` as "one state earlier" (false) — so one doc comment places two identical predicates on opposite sides of its own line. Every other statement of the same contrast in the crate says the opposite of that second sentence and agrees with the code: `reportable_connector`'s own doc says "[`live_connector`] draws the line one state earlier", and `list_vm_entitlements.rs` says the operations that act through the appliance "draw the line one state earlier ([`crate::state::live_connector`])".

No response changes: the predicates themselves are correct, and the three gates behave as the rest of the crate documents. The defect is that the one sentence a maintainer reads when touching the gate `CreateEntitlement` and `UpdateEnvironmentConnector` apply tells them that the REPORTING form is the stricter one, which would invite loosening that gate to admit a connector whose teardown this service has already accepted — exactly what the same doc paragraph says must not happen ("starting usage tracking through the appliance it is being disconnected from, would act on a connection this service has already accepted the teardown of").

## Evidence

Both sides are in this crate.

The predicates (identical for the two helpers the doc contrasts):
- services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:4011-4019 — `pub fn live_connector<'a>(...) { environment.connectors.get(connector_id).filter(|connector| connector.is_live()) }`
- state.rs:969-971 — `pub fn is_live(&self) -> bool { self.state != CONNECTOR_DELETING && self.state != CONNECTOR_DELETED }`
- state.rs:3987-3994 — `pub fn live_connector_of_type<'a>(...) { environment.connectors.values().find(|connector| connector.connector_type == connector_type && !connector.is_finished()) }`
- state.rs:4059-4067 — `pub fn reportable_connector<'a>(...) { environment.connectors.get(connector_id).filter(|connector| !connector.is_finished()) }`
- state.rs:2996-2999 — `impl FinishedRecord for StoredConnector { fn is_finished(&self) -> bool { self.state == CONNECTOR_DELETED } }`

The contradicting sentence, inside `live_connector`'s own doc:
- state.rs:4005-4010 — "/// [`live_connector_of_type`] draws the line one state later on purpose: a type whose /// connector is still being deleted is not free for a new connector yet, while the /// connector itself can no longer be used." … "/// [`reportable_connector`] draws it one state earlier, and is the form a request that /// only REPORTS or REMOVES the records a connector tracked resolves the handle with."

The same contrast stated the other way round — agreeing with the code — twice:
- state.rs:4054-4058 (in `reportable_connector`'s doc) — "/// [`live_connector`] draws the line one state earlier, on purpose: a request that acts /// THROUGH a connector's connection to its appliance — reconfiguring it, or starting /// usage tracking through it — may not act through one whose teardown this service has /// already accepted …"
- services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/list_vm_entitlements.rs:256-259 — "// the same reading [`crate::ops::delete_entitlement`] takes of the same member … // The operations that act THROUGH the connector's appliance // draw the line one state earlier ([`crate::state::live_connector`]), which here // means `CreateEntitlement` and `UpdateEnvironmentConnector`."

The callers of the mis-documented helper:
- src/ops/create_entitlement.rs:281-289 — `if crate::state::live_connector(environment, &input.connector_id).filter(|connector| connector.connector_type == crate::state::CONNECTOR_TYPE_VCENTER).is_none() { return Err(... connector_not_found ...) }`
- src/ops/update_environment_connector.rs:310 — `let connector = crate::state::live_connector_mut(environment, &input.connector_id)`

Test coverage of the behaviour the sentence misdescribes (unchanged by the fix): tests/all/connector_deletion.rs (delete of a settled `DELETED` connector is the idempotent 200, line 419), tests/all/delete_entitlement_connector_state.rs, tests/all/list_vm_entitlements_connector.rs, tests/all/entitlement_connector.rs.

## Steps to Reproduce

1. Open services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs and read the doc of `live_connector` at lines 3996-4019.
2. Note it says `live_connector_of_type` "draws the line one state later" and `reportable_connector` "draws it one state earlier".
3. Read the two bodies it names: `live_connector_of_type` (state.rs:3991-3993) and `reportable_connector` (state.rs:4063-4066) — both filter on `!connector.is_finished()`, i.e. the SAME line, so they cannot sit on opposite sides of `live_connector`'s.
4. Read `is_live` (state.rs:969-971) and `FinishedRecord for StoredConnector` (state.rs:2997-2999): `live_connector` excludes `DELETING` and `DELETED`; the other two exclude `DELETED` only, so both are one state LATER than `live_connector`, not earlier.
5. Read the same contrast stated correctly in `reportable_connector`'s doc (state.rs:4054) and in list_vm_entitlements.rs:257-259, and confirm only state.rs:4009 disagrees with the code.
