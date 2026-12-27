Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-control-group-delete-requires-empty-group
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-control-group-delete-requires-empty-group assurance-control-group-lifecycle-in-draft-framework assurance-control-group-update-partial-fields assurance-draft-control-edit-and-delete assurance-control-group-id-rules
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetControlGroup|4xx->2xx|$.__type
Issue-Key: assurance|GetControlGroup|4xx->2xx|$.message
Issue-Key: assurance|GetControlGroup|4xx->2xx|status
Issue-Key: assurance|CreateControlGroup|4xx->2xx|$
Issue-Key: assurance|CreateControlGroup|4xx->2xx|status
Issue-Key: assurance|GetControlGroup|2xx->2xx|$.controlGroup.title
Issue-Key: assurance|GetControlGroup|2xx->2xx|$.controlGroup.description
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: f64af79e3b69eb2334fd8d09bc710ff2efaf72a8

# Control group reads validation and updates diverge: stale reads, missing id length check, dropped updates

> _Note: this issue was identified against the code base at commit `f64af79e3b69eb2334fd8d09bc710ff2efaf72a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetControlGroup

## Description
Four distinct causes, all in the assurance control-group surface (create/update/get/delete of a control group inside a custom framework version). All four must be closed before this issue is submitted.

Cause 1 of 4: GetControlGroup still serves a control group that DeleteControlGroup removed.
- AWS: GetControlGroup (Smithy: GetControlGroupInput requires environmentArn, framework, frameworkVersion, controlId; output member controlGroup is required; modeled errors include ResourceNotFoundException with httpError 404 and a required `message`). After a successful DeleteControlGroup the group no longer exists, so the read fails with HTTP 404 and `__type` "com.amazon.truenorthfrontendservice#ResourceNotFoundException". Recorded message text: the fixed text "Control group not found: " followed by the addressed group, formatted as "<framework>/<controlGroupId>" — both parts are values taken from the request (recorded behavior only for the exact wording; the model documents only the error shape).
- Emulator: returns HTTP 200 with a full `controlGroup` body for the deleted group; no `__type`, no `message`.
- Why: a client that deletes a control group and then reads it back (or polls for its disappearance) never observes the delete. Clean-up and "does this group still exist" checks loop forever or take the wrong branch, and a recreate-after-delete flow sees a phantom group.
- Fix: the control-group state for the framework version — DeleteControlGroup must remove the group from state (or mark it absent) and GetControlGroup must raise ResourceNotFoundException when lookup fails, instead of returning a cached/never-removed record.
- Traces: assurance-control-group-delete-requires-empty-group#task#12, plus assurance-control-group-lifecycle-in-draft-framework#task#12, assurance-control-group-update-partial-fields#task#10, assurance-draft-control-edit-and-delete#task#15 (4 steps in the cluster).

Cause 2 of 4: CreateControlGroup accepts an over-long control group id.
- AWS: CreateControlGroup rejects a control group id longer than 240 characters with HTTP 400 and `__type` "com.amazon.truenorthfrontendservice#ValidationException" (Smithy: ControlID is @length min 1 max 256 with pattern ^[a-zA-Z0-9][a-zA-Z0-9._()-]*$, and ValidationException is modeled on CreateControlGroup with httpError 400 and a required `message`; the 240-character service limit itself is recorded behavior only). Message shape: the fixed text "controlGroupId must be at most 240 characters (got " + the submitted length + ")" — the limit 240 is fixed, the length is the value from the request.
- Emulator: accepts the request, answers HTTP 200 with an empty JSON body `{}`, and creates the group.
- Why: a client can create groups whose ids AWS would refuse, so ids that work against the emulator fail against AWS, and the emulator's state holds resources real AWS cannot represent.
- Fix: CreateControlGroup's input validation — add the 240-character ceiling on the control group id ahead of the handler.
- Traces: assurance-control-group-id-rules#task#6, assurance-control-group-id-rules#task#7 (2 steps).

Cause 3 of 4: UpdateControlGroup does not persist a title-only update.
- AWS: UpdateControlGroup takes optional `title` (Smithy: ControlTitle @length max 512) and `description` (ControlDescription @length max 4096) and applies the members present in the request to the stored control group; a subsequent GetControlGroup returns `controlGroup.title` equal to the value last written.
- Emulator: GetControlGroup keeps returning the title the group was created with; the updated title is lost.
- Why: a client that renames a control group and reads it back sees the old title, so any UI or report keyed off the group title shows stale data and an idempotent "update then verify" sequence never converges.
- Fix: the UpdateControlGroup handler/state write — merge the present optional members into the stored control group record rather than discarding them.
- Traces: assurance-control-group-update-partial-fields#task#5 (1 step).

Cause 4 of 4: UpdateControlGroup does not persist a combined title+description update.
- AWS: as above — after an UpdateControlGroup that sets both `title` and `description`, GetControlGroup returns both of the written values.
- Emulator: GetControlGroup returns both the creation-time `controlGroup.title` and the creation-time `controlGroup.description`; neither written value is visible.
- Why: same client impact as cause 3, and it shows the write is dropped for every updatable member, not just the title.
- Fix: same component as cause 3 — the UpdateControlGroup handler's write-back of title and description into control-group state.
- Traces: assurance-control-group-update-partial-fields#task#7, assurance-draft-control-edit-and-delete#task#7 (2 steps).

Related but NOT covering these: open issue 20261218T135005Z-assurance-environment-framework-and-project-updates-not-persisted-and.md covers dropped updates on environments, frameworks and projects, and 20261218T135005Z-assurance-deleted-environments-frameworks-and-projects-remain-readable-after.md covers stale reads of deleted environments/frameworks/projects. Neither names the control-group resource, and the replay reports these clusters as unowned.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 — assurance-control-group-delete-requires-empty-group#task#12, GetControlGroup: expected status 404, got 200. $.__type missing (expected 'com.amazon.truenorthfrontendservice#ResourceNotFoundException', got None); $.message missing (expected 'Control group not found: <framework>/<controlGroupId>' — recorded instance: 'Control group not found: sim2real-probe-asr-fw-5f65d9f2/GRP-B'). 4 affected steps.

Cause 2 — assurance-control-group-id-rules#task#6, CreateControlGroup: expected status 400, got 200. Expected body {'__type': 'com.amazon.truenorthfrontendservice#ValidationException', 'message': 'controlGroupId must be at most 240 characters (got 241)'}; got {} (empty body). 2 affected steps.

Cause 3 — assurance-control-group-update-partial-fields#task#5, GetControlGroup: status 200 both sides; $.controlGroup.title value_mismatch (expected the updated title, e.g. 'Identity and access management'; got the creation-time title 'Access management'). 1 affected step.

Cause 4 — assurance-control-group-update-partial-fields#task#7, GetControlGroup: status 200 both sides; $.controlGroup.title value_mismatch (expected 'Identity and access management', got 'Access management') and $.controlGroup.description value_mismatch (expected 'Covers sign-in and access reviews.', got the creation-time 'Groups the access review controls.'). 2 affected steps.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay assurance-control-group-delete-requires-empty-group step task#12 — create a framework version with control groups, DeleteControlGroup one of them, then GetControlGroup it; the emulator answers 200 with the group instead of 404 ResourceNotFoundException.
4. Cause 2: replay assurance-control-group-id-rules step task#6 — CreateControlGroup with a 241-character control group id; the emulator answers 200 {} instead of 400 ValidationException.
5. Cause 3: replay assurance-control-group-update-partial-fields step task#5 — UpdateControlGroup setting only title, then GetControlGroup; the title is unchanged.
6. Cause 4: replay assurance-control-group-update-partial-fields step task#7 — UpdateControlGroup setting title and description, then GetControlGroup; both are unchanged.
