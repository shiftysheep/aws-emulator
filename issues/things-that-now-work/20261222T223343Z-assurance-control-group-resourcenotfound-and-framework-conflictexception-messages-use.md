Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-control-group-delete-requires-empty-group
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-control-group-delete-requires-empty-group assurance-control-group-lifecycle-in-draft-framework assurance-control-group-update-partial-fields assurance-draft-control-edit-and-delete assurance-custom-framework-control-tree-edits assurance-draft-framework-delete-order
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetControlGroup|4xx->4xx|$.message
Issue-Key: assurance|DeleteFramework|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 8c121e74b5b9bf1a261458e3e919e1f795cca938

# Control group ResourceNotFound and framework ConflictException messages use emulator wording

> _Note: this issue was identified against the code base at commit `8c121e74b5b9bf1a261458e3e919e1f795cca938`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetControlGroup

## Description
Two assurance error messages are composed by the emulator in its own prose rather than in AWS's wording for that error class. The HTTP status and the error code match in both cases; only the message text diverges, and the message is a requirement. This bundle carries 2 causes; both must be closed before submitting.

Cause 1 of 2: GetControlGroup's ResourceNotFoundException message drops the framework qualifier.
AWS: Smithy: GetControlGroup requires environmentArn, framework, frameworkVersion and controlId to address a control group, and declares ResourceNotFoundException with httpError 404. A control group is identified only by framework plus control id, and AWS's message reflects that: fixed text "Control group not found: " followed by "<framework>/<controlGroupId>" - both halves taken from the request (the framework member and the controlId member), joined by a literal slash.
Emulator: HTTP 404 with the correct __type com.amazon.truenorthfrontendservice#ResourceNotFoundException, but message "Control group not found: <controlGroupId>" - it emits only the control id and omits the "<framework>/" qualifier.
Why: a client (or a human reading a log) cannot tell which framework the missing group belongs to, and callers that parse the message to recover the framework/control-id pair from a 404 get a bare id that does not match AWS's format.
Fix: GetControlGroup's error construction in its handler - the not-found message must be built from the request's framework and controlId members, not from controlId alone.
Traces: assurance-control-group-delete-requires-empty-group#task#12 (representative); also assurance-control-group-lifecycle-in-draft-framework#task#12, assurance-control-group-update-partial-fields#task#10, assurance-draft-control-edit-and-delete#task#15.

Cause 2 of 2: DeleteFramework's non-empty ConflictException message is emulator prose instead of AWS's fixed sentence.
AWS: Smithy: DeleteFramework documentation - "A framework in PENDING status must be empty (no control groups or controls) before you delete it. Otherwise, you receive a ConflictException."; ConflictException httpError 409. AWS's message for this class is entirely fixed text with no variable parts: "Framework contains control groups. Delete all control groups before deleting the framework."
Emulator: HTTP 409 with the right __type, but message "Framework not empty: <framework> version <frameworkVersion>" - different fixed text, and it interpolates the framework name and version where AWS interpolates nothing.
Why: the message does not state the required remediation ("Delete all control groups before deleting the framework"), so a client surfacing the service message to a user loses the actionable instruction; message-matching clients also fail to recognise the condition.
Fix: DeleteFramework's error construction in its handler - emit the fixed AWS sentence for the non-empty-framework conflict.
Traces: assurance-control-group-lifecycle-in-draft-framework#task#9; also assurance-custom-framework-control-tree-edits#task#14, assurance-draft-framework-delete-order#task#5.

Related but not covering: the open issue 20261218T135005Z-assurance-resourcenotfound-and-conflict-messages-use-emulator-prose-not.md carries the same family of defect for CreateFramework, GetEnvironment, DeleteProject and GetProject; the replay reports no owner for either cluster here, so these two messages are not covered by it.

## Evidence
Cause 1 - GetControlGroup, assurance-control-group-delete-requires-empty-group#task#12, status 404 expected and 404 observed: $.message value_mismatch - expected 'Control group not found: sim2real-probe-asr-fw-03767004/GRP-B', got 'Control group not found: GRP-B'. Fixed text is "Control group not found: "; the variable part is "<framework>/<controlId>" from the request. Cluster of 4 steps.
Cause 2 - DeleteFramework, assurance-control-group-lifecycle-in-draft-framework#task#9, status 409 expected and 409 observed: $.message value_mismatch - expected 'Framework contains control groups. Delete all control groups before deleting the framework.' (wholly fixed text), got 'Framework not empty: sim2real-probe-asr-fw-00808762 version 1.0'. Cluster of 3 steps.
Model evidence: Smithy GetControlGroup declares ResourceNotFoundException httpError 404 and requires framework + frameworkVersion + controlId as part of the control group's address; DeleteFramework declares ConflictException httpError 409 and its documentation states the empty-framework precondition.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus against the built emulator.
2. Cause 1: replay assurance-control-group-delete-requires-empty-group to step task#12 - call GetControlGroup with a valid environmentArn/framework/frameworkVersion and a controlId that does not exist in that framework. Compare $.message against 'Control group not found: <framework>/<controlId>'.
3. Cause 2: replay assurance-control-group-lifecycle-in-draft-framework to step task#9 - create a draft framework, add a control group to it, then call DeleteFramework. The 409 arrives but $.message reads 'Framework not empty: <name> version <version>' instead of 'Framework contains control groups. Delete all control groups before deleting the framework.'
