Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-custom-control-id-and-requirement-rules
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-custom-control-id-and-requirement-rules assurance-custom-framework-draft-publish-lifecycle
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|CreateControl|4xx->2xx|$
Issue-Key: assurance|CreateControl|4xx->2xx|status
Issue-Key: assurance|CreateControl|4xx->4xx|$.__type
Issue-Key: assurance|CreateControl|4xx->4xx|$.message
Issue-Key: assurance|CreateControl|4xx->4xx|status
Issue-Key: assurance|CreateControl|2xx->4xx|$
Issue-Key: assurance|CreateControl|2xx->4xx|status
Issue-Key: assurance|DeleteControlGroup|2xx->4xx|status
Issue-Key: assurance|DeleteFramework|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 32e7305979138ab33cd7be7567daad3f831932f5

# CreateControl accepts invalid control ids and duplicate requirement ids, then conflicts block later steps

> _Note: this issue was identified against the code base at commit `32e7305979138ab33cd7be7567daad3f831932f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateControl

## Description
CreateControl performs none of the id and requirement validation the real service performs: it accepts a lower-case control id, accepts a control id that collides with an existing control group id, and accepts a requirements list with duplicate (post-canonicalization) requirement ids. Each wrongly-accepted create also PERSISTS a control the real service never stores, which then makes the legitimate create and both teardown deletes fail with a conflict the recording does not contain. There are 6 distinct causes in this issue; all 6 must be closed.

Note: the open issue 20261220T210721Z-assurance-createcontrol-stub.md describes CreateControl as an unimplemented scaffold answering HTTP 501. The code has drifted: in this replay CreateControl answers 200/409, so it is implemented and these are fidelity defects in the implemented handler, not stub blockage (the replay reports no stub_path for any of these clusters).

Cause 1 of 6 — a lower-case control id is accepted instead of rejected with ValidationException (fixture assurance-custom-control-id-and-requirement-rules, step task#4).
AWS: recorded behavior only. The model's `CreateControlInput.controlId` is `ControlID` with @length min 1 max 256 and @pattern `^[a-zA-Z0-9][a-zA-Z0-9._()-]*$`, which by itself admits lower case, and CreateControl models ValidationException (httpError 400). The recording shows the service additionally requires a NEW control id to be upper case, to match managed control ids, and rejects a lower-case one with HTTP 400 and `__type` `com.amazon.truenorthfrontendservice#ValidationException`. Message template — fixed text: `A new control id must be upper case, as managed control ids are: controlId "` + <the controlId as submitted> + `" contains lower-case letters; use "` + <the same id upper-cased> + `"`. The two quoted strings are values taken from the request (the rejected id and its upper-cased form); nothing in the message is per-run.
Emulator: HTTP 200 with an empty body `{}` — the control is created.
Why: a client that mistypes a control id in lower case gets a success from the emulator and a 400 from AWS, so code that handles the ValidationException (prompting, retrying with the upper-cased id) is never exercised, and the emulator's framework then contains a control id real Assurance cannot hold.
Fix: input validation in the CreateControl handler, before the state write, in the assurance crate's control ops.
Traces: assurance-custom-control-id-and-requirement-rules#task#4, assurance-custom-control-id-and-requirement-rules#task#7, assurance-custom-framework-draft-publish-lifecycle#task#5.

Cause 2 of 6 — a control id colliding with an existing control group id is accepted instead of rejected with ConflictException (fixture assurance-custom-control-id-and-requirement-rules, step task#5).
AWS: the model declares ConflictException (httpError 409, "A conflict occurred (for example, resource already exists)") on CreateControl; the id namespace rule is recorded behavior only — control ids and control GROUP ids share one namespace within a framework version, so creating a leaf control whose `controlId` equals an existing group's id fails with HTTP 409 and `__type` `com.amazon.truenorthfrontendservice#ConflictException`. Message template — fixed text: `A control group with this id already exists: ` + <the colliding id from the request>. The trailing id is a request value.
Emulator: HTTP 200 with an empty body `{}` — the colliding control is created alongside the group of the same id.
Why: the emulator lets a framework hold a control and a control group with the same id, which every later addressing call (GetControl vs GetControlGroup, deletes, tree walks) then resolves ambiguously; a client never sees the 409 that tells it to choose a different id.
Fix: a cross-namespace existence check against stored control groups in the CreateControl handler's validation, in the assurance crate's control ops/state.
Traces: assurance-custom-control-id-and-requirement-rules#task#5, assurance-custom-framework-draft-publish-lifecycle#task#6, assurance-custom-framework-draft-publish-lifecycle#task#12.

Cause 3 of 6 — duplicate requirement ids are reported as the wrong error class, code and message (fixture assurance-custom-control-id-and-requirement-rules, step task#8).
AWS: ValidationException (httpError 400) is modeled on CreateControl; the uniqueness rule is recorded behavior only. Because requirement ids are canonicalized to `<controlId>-R<n>` (see the companion GetControl issue), two submitted requirements that canonicalize to the same id are rejected with HTTP 400 and `__type` `com.amazon.truenorthfrontendservice#ValidationException`. Message template — fixed text: `Requirements "` + <first submitted requirement id> + `" and "` + <second submitted requirement id> + `" on control "` + <controlId> + `" are both requirement "` + <the canonical id they collide on> + `"; requirement ids must be unique within a control.` All four quoted strings are values from the request and the canonicalization rule.
Emulator: HTTP 409 with `__type` `com.amazon.truenorthfrontendservice#ConflictException` and message `Control already exists: ACCESS-1` — the wrong status, the wrong error shape and a message about the wrong subject (it reports the control already existing, a state that only arose because Cause 1 wrongly persisted it).
Why: a client distinguishes a retriable/renameable conflict from a malformed request by status and `__type`; here it is told the control exists when the actual fault is in its requirements list, so it renames the control instead of fixing the duplicate requirement and the request fails again.
Fix: requirement-list validation in the CreateControl handler (reject before the state write, raising ValidationException/400) in the assurance crate's control ops.
Traces: assurance-custom-control-id-and-requirement-rules#task#8, assurance-custom-control-id-and-requirement-rules#task#9.

Cause 4 of 6 — a legitimate CreateControl is refused with a spurious ConflictException (fixture assurance-custom-control-id-and-requirement-rules, step task#10).
AWS: HTTP 200 with an empty body. In the recording the earlier creates of this control id were all REJECTED (Causes 1-3), so the id is free and the corrected request succeeds.
Emulator: HTTP 409 with `{"__type": "com.amazon.truenorthfrontendservice#ConflictException", "message": "Control already exists: ACCESS-1"}`, because its state holds the control the earlier invalid requests should never have created.
Why: the client's corrected, valid request is permanently refused — the emulator's id namespace is poisoned by requests AWS rejected, so no retry can ever succeed.
Fix: follows from Causes 1-3 — rejected creates must not write state; verify in the CreateControl handler that validation runs before any mutation of the assurance crate's control state.
Traces: assurance-custom-control-id-and-requirement-rules#task#10.

Cause 5 of 6 — DeleteControlGroup is refused with a conflict instead of succeeding (fixture assurance-custom-control-id-and-requirement-rules, step teardown#14).
AWS: DeleteControlGroup is @idempotent and returns HTTP 200 with an empty body once the group holds no controls. In the recording the group is empty at teardown, so the delete succeeds.
Emulator: HTTP 409 — the group is not empty, because it still holds the control wrongly persisted by Causes 1-3.
Why: teardown cannot complete, so a client (or test harness) cannot release the control group it created; the emulator reports a non-empty-group conflict for a group AWS considers empty.
Fix: as Cause 4 (no state write on a rejected create); re-verify the emptiness check in the DeleteControlGroup handler of the assurance crate's control-group ops.
Traces: assurance-custom-control-id-and-requirement-rules#teardown#14.

Cause 6 of 6 — DeleteFramework is refused with a conflict instead of succeeding (fixture assurance-custom-control-id-and-requirement-rules, step teardown#15).
AWS: DeleteFramework is @idempotent and returns HTTP 200 with an empty body once the framework version holds no control groups.
Emulator: HTTP 409 — the framework still holds the control group that Cause 5 could not delete.
Why: the custom framework can never be deleted, so the emulator accumulates framework versions a client believes it cleaned up, and later ListFrameworks/create-with-same-name calls diverge.
Fix: as Causes 4 and 5; re-verify the emptiness check in the DeleteFramework handler of the assurance crate's framework ops.
Traces: assurance-custom-control-id-and-requirement-rules#teardown#15.

Related open issue 20261222T223343Z-assurance-control-group-resourcenotfound-and-framework-conflictexception-messages-use.md covers the WORDING of DeleteFramework's not-empty ConflictException; it does not cover these six causes, where the status itself (200 vs 409) or the error class is wrong.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (emulator_up=true, bootstrap_signal=false). All six clusters report stub_path="" and owned_by=[], so CreateControl is implemented and unowned.

Cause 1 — assurance-custom-control-id-and-requirement-rules#task#4, CreateControl, expected 400 / actual 200:
  expected body {'__type': 'com.amazon.truenorthfrontendservice#ValidationException', 'message': 'A new control id must be upper case, as managed control ids are: controlId "access-1" contains lower-case letters; use "ACCESS-1"'}; got {} (empty_body)
  also affected: assurance-custom-control-id-and-requirement-rules#task#7, assurance-custom-framework-draft-publish-lifecycle#task#5

Cause 2 — assurance-custom-control-id-and-requirement-rules#task#5, CreateControl, expected 409 / actual 200:
  expected body {'__type': 'com.amazon.truenorthfrontendservice#ConflictException', 'message': 'A control group with this id already exists: ACCESS'}; got {} (empty_body)
  also affected: assurance-custom-framework-draft-publish-lifecycle#task#6, #task#12

Cause 3 — assurance-custom-control-id-and-requirement-rules#task#8, CreateControl, expected 400 / actual 409:
  $.__type: expected 'com.amazon.truenorthfrontendservice#ValidationException', got 'com.amazon.truenorthfrontendservice#ConflictException'
  $.message: expected 'Requirements "R1" and "ACCESS-1-R1" on control "ACCESS-1" are both requirement "ACCESS-1-R1"; requirement ids must be unique within a control.', got 'Control already exists: ACCESS-1'
  also affected: assurance-custom-control-id-and-requirement-rules#task#9

Cause 4 — assurance-custom-control-id-and-requirement-rules#task#10, CreateControl, expected 200 / actual 409:
  expected {}; got {'__type': 'com.amazon.truenorthfrontendservice#ConflictException', 'message': 'Control already exists: ACCESS-1'}

Cause 5 — assurance-custom-control-id-and-requirement-rules#teardown#14, DeleteControlGroup, expected 200 / actual 409 (status only)

Cause 6 — assurance-custom-control-id-and-requirement-rules#teardown#15, DeleteFramework, expected 200 / actual 409 (status only)

Model evidence (services/service-com-amazonaws-assurance-assurance/smithy-model/com-amazonaws-assurance-assurance.json):
  CreateControl errors: ValidationException 400, ConflictException 409, ResourceNotFoundException 404, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500; output shape empty
  CreateControlInput.controlId -> ControlID @length 1..256 @pattern ^[a-zA-Z0-9][a-zA-Z0-9._()-]*$ (admits lower case on its own)
  CreateControlInput.requirements -> RequirementList @length max 100; Requirement.id required @length 1..256
  ConflictException doc: "A conflict occurred (for example, resource already exists)"; ValidationException doc: "The request failed validation"
  DeleteControlGroup and DeleteFramework are @idempotent with empty outputs
The upper-case id rule, the control/control-group shared id namespace and the requirement-id uniqueness rule are not stated in the model; they are taken from the recordings and labelled recorded-behavior-only above.

## Steps to Reproduce
1. Boot the assurance emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Create a draft custom framework and a control group `ACCESS` in it.
3. Cause 1: call CreateControl with controlId `access-1` and observe HTTP 200 with an empty body instead of HTTP 400 ValidationException naming the lower-case id and its upper-cased form — replay assurance-custom-control-id-and-requirement-rules#task#4.
4. Cause 2: call CreateControl with controlId `ACCESS` (the existing control GROUP's id) and observe HTTP 200 instead of HTTP 409 ConflictException 'A control group with this id already exists: ACCESS' — replay #task#5.
5. Cause 3: call CreateControl for `ACCESS-1` with two requirements whose ids canonicalize to the same `ACCESS-1-R1` and observe HTTP 409 ConflictException 'Control already exists: ACCESS-1' instead of HTTP 400 ValidationException about duplicate requirement ids — replay #task#8 and #task#9.
6. Cause 4: call the corrected, valid CreateControl for `ACCESS-1` and observe HTTP 409 'Control already exists: ACCESS-1' instead of HTTP 200 — replay #task#10.
7. Causes 5-6: run the teardown — DeleteControlGroup `ACCESS` then DeleteFramework — and observe HTTP 409 on both instead of HTTP 200 — replay #teardown#14 and #teardown#15.
8. Re-replay every fixture#step listed in Traces above; all six causes must pass before this issue is closed.
