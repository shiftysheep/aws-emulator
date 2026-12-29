Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-control-comments-and-requirement-override
Issue-Step: task#15
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-control-comments-and-requirement-override assurance-control-status-override-not-applicable-and-cleared assurance-control-status-of-unassessed-document-control
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|PutControlStatusOverride|4xx->4xx|$.message
Issue-Key: assurance|GetControlStatus|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 6fc9cf641a26eebea391a51b55ed4497cd18f2cb

# Assurance not-applicable and not-found error messages diverge from AWS wording

> _Note: this issue was identified against the code base at commit `6fc9cf641a26eebea391a51b55ed4497cd18f2cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutControlStatusOverride, GetControlStatus

## Description
Two causes, both in the assurance service's error-message wording: the HTTP status and the error class agree with AWS in both, and ONLY the message text diverges. Message text is part of the error contract for these classes, so each is a defect on its own and each must be closed before this issue is submitted.

Cause 1 of 2 - PutControlStatusOverride refuses a NOT_APPLICABLE override that carries NO justification with the wrong ValidationException message. Fixture assurance-control-comments-and-requirement-override, step task#15 (also assurance-control-status-override-not-applicable-and-cleared#task#8).
AWS: Smithy (services/service-com-amazonaws-assurance-assurance/smithy-model/com-amazonaws-assurance-assurance.json) models PutControlStatusOverrideInput$justification as Justification with @length min 1 / max 1024 and @sensitive, documented as "Required when type is NOT_APPLICABLE, and must contain 1-1,024 characters that aren't all whitespace. Omit it when type is NONE."; the modelled refusal is ValidationException (errorKind client, httpError 400). The recorded AWS response for a NOT_APPLICABLE override submitted with no justification at all is HTTP 400 with the message exactly: 'A NOT_APPLICABLE override requires a justification of 1 to 1024 characters'. Message anatomy: the whole sentence is FIXED text for this error class - 'NOT_APPLICABLE' is the StatusOverrideType enum value the rule is about and 1 / 1024 are Justification's modelled @length min and max, not values echoed from the request. Nothing request-supplied appears, which matters because justification is @sensitive.
Emulator: returns HTTP 400 with the right class but a self-authored sentence instead: 'justification is required when type is NOT_APPLICABLE' - built by justification_required_message() in this service's control-decisions state module and returned from the PutControlStatusOverride handler's missing-justification arm. It names the input member rather than stating the service's rule, and it omits the 1-to-1024 bound AWS states in the same sentence.
Why: a client that asserts on, logs or surfaces the refusal of an unjustified not-applicable declaration never sees AWS's sentence; error-mapping tables, test suites and operator-facing text keyed on the AWS wording do not match the emulator, and the user is not told the length rule the request must satisfy to be accepted.
Fix: the validation wording for PutControlStatusOverride - the justification_required_message() helper in the control-decisions state module and the handler arm that returns it. NOTE: open issue 20261228T093658Z-assurance-putcontrolstatusoverride-refuses-a-whitespace-only-justification-with-the.md covers the SIBLING helper justification_blank_message() (the whitespace-only justification case) and does NOT cover this one and does not carry this fixture's replay key; both helpers emit the same AWS sentence and should be corrected together, along with justification_not_allowed_message().

Cause 2 of 2 - GetControlStatus's 404 for a control that does not exist appends request identifiers to AWS's fixed message. Fixture assurance-control-status-of-unassessed-document-control, step task#9.
AWS: recorded behavior only for the message text - the model states that GetControlStatus answers ResourceNotFoundException (errorKind client, httpError 404) and that GetControlStatusInput$controlId's "control must exist in the framework version", but does not give the sentence. The recorded AWS response for a controlId absent from the enabled framework version is HTTP 404 with the message exactly: 'Control not found'. Message anatomy: the message is ENTIRELY fixed text - it has no variable parts, and in particular neither the framework name nor the control id is interpolated into it.
Emulator: returns HTTP 404 with the right class but appends a request-derived suffix: 'Control not found: <framework>/<controlId>' (one recorded run shows 'Control not found: sim2real-probe-assurance-cst-fw-a70c1be0/G1.9'; that framework name and control id are this run's request values filling the emulator's template, not part of any requirement). The suffix comes from control_not_found_message(framework, control_id) in this service's state module, called from the GetControlStatus handler's control-lookup arm.
Why: a client comparing the not-found message against AWS's 'Control not found' never matches, because the emulator's text varies with every request; retry/branching logic and assertions keyed on the AWS sentence break, and the emulator discloses the addressed framework and control in a message AWS keeps identifier-free.
Fix: the not-found message builder for controls in this service's state module and its use by the GetControlStatus handler - the message must be the fixed sentence with no interpolated identifiers. A related open issue, 20261225T030449Z-assurance-getproject-not-found-error-names-the-environment-instead.md, concerns a different not-found message (GetProject) and does not cover this one.

Traces: assurance-control-comments-and-requirement-override#task#15 (cause 1), assurance-control-status-of-unassessed-document-control#task#9 (cause 2).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200):

Cause 1 - divergence key service=assurance|PutControlStatusOverride|status=400->400|keys=$.message
  fixture assurance-control-comments-and-requirement-override, step task#15 (cluster also covers assurance-control-status-override-not-applicable-and-cleared#task#8)
  verdict: mismatch; expected HTTP 400, actual HTTP 400
  $.message: value_mismatch
    Expected (AWS):    'A NOT_APPLICABLE override requires a justification of 1 to 1024 characters'
    Actual (emulator): 'justification is required when type is NOT_APPLICABLE'
  Fixed text vs variables: the AWS sentence is fixed in full; 'NOT_APPLICABLE' is the StatusOverrideType enum value and 1/1024 are Justification's @length min/max. No request or state value appears.
  Emulator source: justification_required_message() at services/service-com-amazonaws-assurance-assurance/src/state/control_decisions.rs:226-228, returned by the PutControlStatusOverride handler.

Cause 2 - divergence key service=assurance|GetControlStatus|status=404->404|keys=$.message
  fixture assurance-control-status-of-unassessed-document-control, step task#9
  verdict: mismatch; expected HTTP 404, actual HTTP 404
  $.message: value_mismatch
    Expected (AWS):    'Control not found'
    Actual (emulator): 'Control not found: sim2real-probe-assurance-cst-fw-a70c1be0/G1.9'
  Fixed text vs variables: AWS's message is fixed text with NO variable part. The emulator's suffix '<framework>/<controlId>' is taken from the request; the literal names in the recorded run are per-run values, not requirements.
  Emulator source: crate::state::control_not_found_message(&input.framework, &input.control_id) called at services/service-com-amazonaws-assurance-assurance/src/ops/get_control_status.rs:222-229.

In both causes the HTTP status and the modelled error class match AWS; only $.message diverges.

## Steps to Reproduce
Cause 1 (PutControlStatusOverride, fixture assurance-control-comments-and-requirement-override step task#15):
1. CreateEnvironment and capture environmentArn; CreateProject under it.
2. CreateFramework, CreateControlGroup, CreateControl (workflowType 'document', at least one requirement), PublishFramework, EnableFramework for the project.
3. Call PutControlStatusOverride with that environmentArn/project/framework/frameworkVersion/controlId (and optionally requirementId), type='NOT_APPLICABLE', and NO justification member.
4. Observe HTTP 400 / ValidationException with message 'justification is required when type is NOT_APPLICABLE' instead of AWS's 'A NOT_APPLICABLE override requires a justification of 1 to 1024 characters'.

Cause 2 (GetControlStatus, fixture assurance-control-status-of-unassessed-document-control step task#9):
1. Stand up the same environment/project and an enabled published framework version.
2. Call GetControlStatus with that environmentArn/project/framework/frameworkVersion and a controlId that does not exist in the framework version.
3. Observe HTTP 404 / ResourceNotFoundException with message 'Control not found: <framework>/<controlId>' instead of AWS's fixed 'Control not found'.

Re-replay fixtures assurance-control-comments-and-requirement-override#task#15 and assurance-control-status-of-unassessed-document-control#task#9 to confirm both causes are closed.
