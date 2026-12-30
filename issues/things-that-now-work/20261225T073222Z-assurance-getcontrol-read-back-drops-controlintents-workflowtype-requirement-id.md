Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-control-group-delete-requires-empty-group
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-control-group-delete-requires-empty-group assurance-control-update-moves-group-and-replaces-requirements assurance-custom-control-lifecycle assurance-custom-controls-paged-and-workflow-defaults assurance-draft-framework-delete-order assurance-custom-framework-control-tree-edits assurance-custom-framework-draft-publish-lifecycle
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetControl|2xx->2xx|$.control.controlIntents
Issue-Key: assurance|GetControl|2xx->2xx|$.control.requirements[*]
Issue-Key: assurance|GetControl|2xx->2xx|$.control.groupId
Issue-Key: assurance|GetControl|2xx->2xx|$.control.title
Issue-Key: assurance|GetControl|2xx->2xx|$.control.workflowType
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 32e7305979138ab33cd7be7567daad3f831932f5

# GetControl read-back drops controlIntents workflowType requirement-id namespacing and control updates

> _Note: this issue was identified against the code base at commit `32e7305979138ab33cd7be7567daad3f831932f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetControl

## Description
GetControl on a leaf control of a custom framework returns a Control structure that diverges from AWS in four related ways: the server-assigned requirement ids are not applied, the controlIntents member is omitted instead of serialized as an empty list, the workflowType default is omitted, and edits made by UpdateControl are not reflected. There are 7 distinct causes in this issue; all 7 must be closed.

Cause 1 of 7 — requirement ids are echoed instead of namespaced to the control (fixture assurance-control-group-delete-requires-empty-group, step task#8).
AWS: recorded behavior only. The Smithy model (com.amazonaws.assurance#Requirement) declares `id` as a required string with @length min 1 max 256 and states that "Findings, assessment results, and remediation tasks reference the requirement by id", but it does not state the id format. Every recording shows the service ASSIGNING the requirement id rather than echoing the client's: a requirement created on control `GRP-B-1` with the client id `R1` is read back as `GRP-B-1-R1`. The rule the recordings show is `<controlId>-R<n>`, where `<controlId>` is the control the requirement belongs to and `<n>` is the requirement's 1-based position in the submitted `requirements` list; the client-supplied id is discarded. HTTP 200, no error.
Emulator: returns HTTP 200 with the client-supplied id verbatim — `{"id": "R1", "description": "A change record names its approver."}` where AWS returns `{"id": "GRP-B-1-R1", "description": "A change record names its approver."}`. In this cause the only difference is the `id` value; the `description` matches.
Why: a client that stores the requirement id returned by GetControl and later references it from an assessment result, finding or remediation task will use an id the real service never issued, so every downstream lookup keyed on the requirement id misses. Two controls that each submit a requirement called `R1` also become indistinguishable, because the namespacing is what makes the id unique.
Fix: the CreateControl/UpdateControl state write (requirement ids must be canonicalized to `<controlId>-R<n>` on store) and the GetControl serializer for the `requirements` list, in the assurance crate's control ops/state.
Traces: assurance-control-group-delete-requires-empty-group#task#8.

Cause 2 of 7 — UpdateControl does not persist a group move, a title change or a replaced requirement list (fixture assurance-control-update-moves-group-and-replaces-requirements, step task#7).
AWS: recorded behavior only; the model shows UpdateControl takes `parentControlId`, `title`, `description`, `requirements`, `displayOrder`, `controlIntents` and `workflowType`, all optional, and returns an empty body. After a successful UpdateControl, GetControl reflects every supplied member: `control.groupId` becomes the new `parentControlId` (`OPS`), `control.title` becomes the new title (`Retain and test backups`), and `control.requirements` is REPLACED by the submitted list — not merged — so the control's requirements become exactly the two submitted ones, namespaced per Cause 1 (`DATA-1-R2`, `DATA-1-R3`).
Emulator: returns HTTP 200 for GetControl but serves the pre-update state: `groupId` is still `DATA`, `title` is still `Retain backups`, and `requirements` still holds the single original entry (`{"id": "R1", "description": "A written backup retention policy exists."}`) instead of the two replacement requirements. `controlIntents` is also missing (see Cause 4).
Why: a client that updates a control and re-reads it sees its edit silently discarded; a control moved to another group stays in the old group, so framework trees and any traversal that walks groups to controls are wrong. Because requirements are replaced rather than merged on AWS, a client that removes a requirement finds it still scored.
Fix: the UpdateControl handler's state mutation (apply every supplied member, replacing `requirements` wholesale rather than leaving the stored list untouched) in the assurance crate's control ops.
Traces: assurance-control-update-moves-group-and-replaces-requirements#task#7, assurance-control-update-moves-group-and-replaces-requirements#task#11.

Cause 3 of 7 — workflowType default and requirement ids absent on a control created without a workflowType (fixture assurance-custom-control-lifecycle, step task#5).
AWS: the model declares `Control.workflowType` as the WorkflowType enum with values `automated-scan`, `document`, `hybrid`, documented as "How AWS Assurance evaluates the control. Applies only to leaf controls." Recorded behavior shows that when CreateControl omits `workflowType`, the stored leaf control DEFAULTS to `document` and GetControl returns `workflowType: "document"`; the member is always present on a leaf control. The same response namespaces the two requirements to `STORE-1-R1` and `STORE-1-R2` even though the client submitted `R1` and `STORE-1.r2` — confirming the positional `<controlId>-R<n>` rule of Cause 1 rather than any echo of the submitted text.
Emulator: HTTP 200 with `workflowType` absent (expected `document`), `controlIntents` absent (expected `[]`), and both requirement ids echoed as submitted (`R1`, `STORE-1.r2`).
Why: a client that branches on `workflowType` to decide whether a control is evidence-based or scanned gets None and cannot classify the control it just created; `None` is not a member of the enum, so a strict SDK deserializer can fail outright.
Fix: the CreateControl handler's defaulting of `workflowType` on store, plus the GetControl serializer, in the assurance crate's control ops.
Traces: assurance-custom-control-lifecycle#task#5.

Cause 4 of 7 — controlIntents omitted where AWS returns an empty list (fixture assurance-custom-framework-control-tree-edits, step task#10).
AWS: the model declares `Control.controlIntents` as ControlIntentList (@length max 20), documented "The technical control intents classify how an assessment evaluates this leaf control. Leaf controls only." Recorded behavior shows that for a leaf control with no intents the member is PRESENT and serialized as an empty list `[]` — unlike `requirements`, whose documentation explicitly says "Absent when the control has none". HTTP 200.
Emulator: HTTP 200 with `controlIntents` entirely absent from `$.control`.
Why: a client that reads `control.controlIntents` and iterates it has to handle a missing member where the real service guarantees a list, so intent-driven evaluation logic takes a null path AWS never produces.
Fix: the GetControl serializer — emit `controlIntents` as an empty list rather than skipping the member when the stored control has no intents — in the assurance crate's control ops.
Traces: assurance-custom-framework-control-tree-edits#task#10, assurance-custom-framework-draft-publish-lifecycle#task#8.

Cause 5 of 7 — requirement id echoed on a paged/workflow-default control read (fixture assurance-custom-controls-paged-and-workflow-defaults, step task#6).
AWS: recorded behavior only, same rule as Cause 1 — control `CRYPTO-1`'s single requirement reads back as `CRYPTO-1-R1`. HTTP 200.
Emulator: HTTP 200 with `{"id": "R1", ...}`. This cluster isolates the id-namespacing defect on its own: `controlIntents` and `workflowType` are correct here, so a fix that only touches the serializer's missing members leaves this step failing.
Why: as Cause 1 — the requirement id a client persists is not the one the service issues.
Fix: requirement-id canonicalization on store, in the assurance crate's control state.
Traces: assurance-custom-controls-paged-and-workflow-defaults#task#6.

Cause 6 of 7 — controlIntents, workflowType default and requirement id all diverge on one control (fixture assurance-custom-controls-paged-and-workflow-defaults, step task#7).
AWS: as Causes 1, 3 and 4 combined — HTTP 200 with `controlIntents: []`, `workflowType: "document"` (defaulted because CreateControl omitted it) and requirement id `CRYPTO-2-R1`.
Emulator: HTTP 200 with `controlIntents` missing, `workflowType` missing and requirement id `R1`.
Why: the control the client just created is unclassifiable and its requirement unaddressable at the same time.
Fix: as Causes 1, 3 and 4 — the CreateControl defaulting/canonicalization and the GetControl serializer.
Traces: assurance-custom-controls-paged-and-workflow-defaults#task#7, assurance-draft-framework-delete-order#task#7.

Cause 7 of 7 — a control title update is not persisted (fixture assurance-custom-framework-control-tree-edits, step task#13).
AWS: recorded behavior only; after UpdateControl changes a leaf control's `title`, GetControl returns the NEW title (`Semiannual access review`) with HTTP 200, together with `controlIntents: []`.
Emulator: HTTP 200 with the stale title (`Quarterly access review`) and `controlIntents` absent. This is the title half of Cause 2 on a different control, and it fails even when no group move or requirement replacement is involved — so it must be re-checked separately.
Why: a client that renames a control and re-reads it sees the old name, and any cache or UI keyed on the read-back never converges.
Fix: the UpdateControl handler's state mutation for `title`, in the assurance crate's control ops.
Traces: assurance-custom-framework-control-tree-edits#task#13.

Related open issues cover the SAME shape of defect on neighbouring resources but do NOT cover these control-level causes: 20261218T135005Z-assurance-environment-framework-and-project-updates-not-persisted-and.md (environments/projects) and 20261220T102308Z-assurance-control-group-reads-validation-and-updates-diverge-stale.md (control GROUPS, not leaf controls).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (emulator_up=true, bootstrap_signal=false).

Cause 1 — assurance-control-group-delete-requires-empty-group#task#8, GetControl, expected 200 / actual 200:
  $.control.requirements[0]: expected {'id': 'GRP-B-1-R1', 'description': 'A change record names its approver.'}, got {'id': 'R1', 'description': 'A change record names its approver.'}
  $.control.controlIntents: expected [], got None

Cause 2 — assurance-control-update-moves-group-and-replaces-requirements#task#7, GetControl, expected 200 / actual 200:
  $.control.groupId: expected 'OPS', got 'DATA'
  $.control.title: expected 'Retain and test backups', got 'Retain backups'
  $.control.requirements[0]: expected {'id': 'DATA-1-R2', 'description': 'Restores are tested every quarter.'}, got {'id': 'R1', 'description': 'A written backup retention policy exists.'}
  $.control.requirements[1]: expected {'id': 'DATA-1-R3', 'description': 'Restore test results are recorded.'}, got None
  $.control.controlIntents: expected [], got None
  (also assurance-control-update-moves-group-and-replaces-requirements#task#11)

Cause 3 — assurance-custom-control-lifecycle#task#5, GetControl, expected 200 / actual 200:
  $.control.workflowType: expected 'document', got None
  $.control.controlIntents: expected [], got None
  $.control.requirements[0]: expected {'id': 'STORE-1-R1', ...}, got {'id': 'R1', ...}
  $.control.requirements[1]: expected {'id': 'STORE-1-R2', ...}, got {'id': 'STORE-1.r2', ...}

Cause 4 — assurance-custom-framework-control-tree-edits#task#10, GetControl, expected 200 / actual 200:
  $.control.controlIntents: expected [], got None (also assurance-custom-framework-draft-publish-lifecycle#task#8)

Cause 5 — assurance-custom-controls-paged-and-workflow-defaults#task#6, GetControl, expected 200 / actual 200:
  $.control.requirements[0]: expected {'id': 'CRYPTO-1-R1', ...}, got {'id': 'R1', ...}

Cause 6 — assurance-custom-controls-paged-and-workflow-defaults#task#7, GetControl, expected 200 / actual 200:
  $.control.controlIntents: expected [], got None
  $.control.workflowType: expected 'document', got None
  $.control.requirements[0]: expected {'id': 'CRYPTO-2-R1', ...}, got {'id': 'R1', ...}
  (also assurance-draft-framework-delete-order#task#7)

Cause 7 — assurance-custom-framework-control-tree-edits#task#13, GetControl, expected 200 / actual 200:
  $.control.title: expected 'Semiannual access review', got 'Quarterly access review'
  $.control.controlIntents: expected [], got None

Model evidence (services/service-com-amazonaws-assurance-assurance/smithy-model/com-amazonaws-assurance-assurance.json):
  com.amazonaws.assurance#Control.controlIntents -> ControlIntentList @length max 20, "Leaf controls only"
  com.amazonaws.assurance#Control.workflowType -> WorkflowType enum values [automated-scan, document, hybrid]
  com.amazonaws.assurance#Control.requirements -> RequirementList @length max 100, "Absent when the control has none"
  com.amazonaws.assurance#Requirement.id -> required, @length min 1 max 256, referenced by findings/results/tasks
  GetControl errors: AccessDenied 403, InternalServer 500, ResourceNotFound 404, Throttling 429, Validation 400
The model does not state the requirement-id format or the workflowType default; those two are taken from the recordings and labelled recorded-behavior-only above.

## Steps to Reproduce
1. Boot the assurance emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1/5/6: create a custom framework, a control group and a leaf control whose `requirements` carry client-chosen ids (e.g. `R1`), then call GetControl and compare `$.control.requirements[*].id` against `<controlId>-R<n>` — replay assurance-control-group-delete-requires-empty-group#task#8, assurance-custom-controls-paged-and-workflow-defaults#task#6 and #task#7.
3. Cause 2/7: call UpdateControl changing `parentControlId`, `title` and `requirements`, then GetControl and compare `$.control.groupId`, `$.control.title` and `$.control.requirements` — replay assurance-control-update-moves-group-and-replaces-requirements#task#7 and assurance-custom-framework-control-tree-edits#task#13.
4. Cause 3/4/6: create a leaf control WITHOUT `workflowType` and without `controlIntents`, then GetControl and observe `$.control.workflowType` and `$.control.controlIntents` are absent instead of 'document' and [] — replay assurance-custom-control-lifecycle#task#5 and assurance-custom-framework-control-tree-edits#task#10.
5. Re-replay every fixture#step listed in Traces above; all seven causes must pass before this issue is closed.
