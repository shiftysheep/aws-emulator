Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-describe-document-name-and-version-pattern
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-describe-document-name-and-version-pattern ssm-register-default-host-management-invalid-requests-refused ssm-update-association-id-and-document-version-pattern-edges ssm-automation-get-execution-id-above-fixed-length ssm-automation-stop-execution-id-above-fixed-length ssm-describe-maintenance-window-execution-tasks-id-length-and-filter-count ssm-describe-maintenance-window-execution-tasks-id-pattern ssm-list-document-versions-max-results-edge ssm-list-document-versions-name-pattern-edge ssm-put-parameter-empty-value-and-cased-data-type-refused ssm-update-maintenance-window-id-and-name-length-edges ssm-update-maintenance-window-id-and-name-pattern-edges ssm-window-target-id-and-name-pattern-edge ssm-window-target-resource-type-enum-edge
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|DescribeDocument|4xx->4xx|$.message
Issue-Key: ssm|RegisterDefaultHostManagementConfiguration|4xx->4xx|$.message
Issue-Key: ssm|UpdateAssociation|4xx->4xx|$.message
Issue-Key: ssm|GetAutomationExecution|4xx->4xx|$.message
Issue-Key: ssm|StopAutomationExecution|4xx->4xx|$.message
Issue-Key: ssm|DescribeMaintenanceWindowExecutionTasks|4xx->4xx|$.message
Issue-Key: ssm|ListDocumentVersions|4xx->4xx|$.message
Issue-Key: ssm|PutParameter|4xx->4xx|$.message
Issue-Key: ssm|UpdateMaintenanceWindow|4xx->4xx|$.message
Issue-Key: ssm|RegisterTargetWithMaintenanceWindow|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 24cc10a71abceb75e08f4c31e5a161f482dd3db6

# ssm: more validation refusal defects — wrong pattern text, dropped second violation, named value (10 causes)

> _Note: this issue was identified against the code base at commit `24cc10a71abceb75e08f4c31e5a161f482dd3db6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDocument

## Description
SHARED FAULT: the same constraint-validation message renderer, in three further ways — (i) it quotes a constraint text that is not the one AWS enforces (anchors stripped, wrong length bound, missing enum members), (ii) it reports only one of the two violations AWS reports for an over-length id, and (iii) it interpolates the rejected value (the defect filed in "ssm: validation refusal messages name the rejected value..."; the five further operations it reaches are bundled here).

Cause 1 of 10: DescribeDocument / Name — the quoted pattern is unanchored and carries the wrong length bound.
AWS: recorded 400 `message` = "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\\-.:/]{3,200}$". Smithy: DescribeDocument.Name -> DocumentARN @pattern ^[a-zA-Z0-9_\\-.:/]{3,128}$ (the on-disk model is stale here: the recorded wire bound is {3,200}; the recording is authoritative).
Emulator: "Value 'ab' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_\\-.:/]{3,128}" — anchors ^ and $ dropped and the bound rendered as 128.
Why: a client that validates client-side from the quoted pattern, or asserts the refusal text, gets a pattern AWS does not use, and the stricter 128 bound makes names of 129..200 characters look illegal.
Fix: the ssm input-validation layer's pattern-clause renderer (it must print the modelled pattern verbatim, anchors included) and the DocumentARN bound used by DescribeDocument.
Traces: ssm-describe-document-name-and-version-pattern#task#2 (also #task#3, #task#6, #task#7).

Cause 2 of 10: RegisterDefaultHostManagementConfiguration / RoleArn — anchors stripped.
AWS: "1 validation error detected: Value 'role/not-an-iam-role-arn' at 'roleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z0-9-]*:iam::\\d{12}:role/[\\w+=,.@/-]+$" (for THIS member AWS does quote the value). Smithy: RoleArn -> DHMCRoleArn @pattern ^arn:aws[a-z0-9-]*:iam::\\d{12}:role/[\\w+=,.@/-]+$.
Emulator: identical except the pattern is printed without its ^ and $ anchors.
Fix: as cause 1.
Traces: ssm-register-default-host-management-invalid-requests-refused#task#2 (also #task#3).

Cause 3 of 10: UpdateAssociation / DocumentVersion — the quoted alternation omits $APPROVED and $PENDING_REVIEW.
AWS: "1 validation error detected: Value '0' at 'documentVersion' failed to satisfy constraint: Member must satisfy regular expression pattern: ([$]LATEST|[$]DEFAULT|[$]APPROVED|[$]PENDING_REVIEW|^[1-9][0-9]*$)". Smithy: UpdateAssociation.DocumentVersion -> DocumentVersion @pattern ^([$]LATEST|[$]DEFAULT|^[1-9][0-9]*$)$ (again stale against the wire).
Emulator: "... pattern: ([$]LATEST|[$]DEFAULT|^[1-9][0-9]*$)".
Why: $APPROVED/$PENDING_REVIEW are accepted by AWS; a client told they are illegal stops using approval-gated document versions.
Fix: the DocumentVersion constraint used by UpdateAssociation (accept the two extra literals and quote them).
Traces: ssm-update-association-id-and-document-version-pattern-edges#task#4.

Cause 4 of 10: GetAutomationExecution / AutomationExecutionId — only one of two violations reported.
AWS: "2 validation errors detected: Value at 'automationExecutionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-fA-F0-9]{8}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{12}; Value at 'automationExecutionId' failed to satisfy constraint: Member must have length less than or equal to 36".
Emulator: "1 validation error detected: Value '5d0c1e7a-93b4-4f28-a6e1-2b7c9d4e8f10a' at 'automationExecutionId' failed to satisfy constraint: Member must have length less than or equal to 36" — the pattern violation is dropped and the count prefix is wrong.
Why: an over-length id violates BOTH the pattern and the length bound; a client parsing the violation list sees one entry where AWS sends two.
Fix: the validator must evaluate pattern and length independently and emit every violation, in AWS's order (pattern first).
Traces: ssm-automation-get-execution-id-above-fixed-length#task#1.

Cause 5 of 10: StopAutomationExecution / AutomationExecutionId — same dropped pattern violation.
AWS: the same two-violation message as cause 4.
Emulator: "1 validation error detected: Value at 'automationExecutionId' failed to satisfy constraint: Member must have length less than or equal to 36".
Traces: ssm-automation-stop-execution-id-above-fixed-length#task#1.

Cause 6 of 10: DescribeMaintenanceWindowExecutionTasks / WindowExecutionId — rejected value interpolated into both clauses.
AWS: "2 validation errors detected: Value at 'windowExecutionId' ... pattern: ^[0-9a-fA-F]{8}\\-[0-9a-fA-F]{4}\\-[0-9a-fA-F]{4}\\-[0-9a-fA-F]{4}\\-[0-9a-fA-F]{12}$; Value at 'windowExecutionId' ... length less than or equal to 36".
Emulator: both clauses carry "Value '6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b5'".
Traces: ssm-describe-maintenance-window-execution-tasks-id-length-and-filter-count#task#1 (also ssm-describe-maintenance-window-execution-tasks-id-pattern#task#1, #task#2).

Cause 7 of 10: ListDocumentVersions / MaxResults — value interpolated.
AWS: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50".
Emulator: "Value '51' at 'maxResults' ...".
Traces: ssm-list-document-versions-max-results-edge#task#3 (also ssm-list-document-versions-name-pattern-edge#task#3, #task#4, #task#5).

Cause 8 of 10: PutParameter / Value minimum length — value interpolated.
AWS: "1 validation error detected: Value at 'value' failed to satisfy constraint: Member must have length greater than or equal to 1". Smithy: PutParameter.Value -> PSParameterValue is @sensitive, which is exactly why AWS does not echo it.
Emulator: "Value '' at 'value' ..." — it echoes a sensitive member into the error body.
Fix: the renderer must never interpolate a @sensitive member's value.
Traces: ssm-put-parameter-empty-value-and-cased-data-type-refused#task#1.

Cause 9 of 10: UpdateMaintenanceWindow / WindowId — value interpolated into both clauses.
Traces: ssm-update-maintenance-window-id-and-name-length-edges#task#2 (also #task#3, ssm-update-maintenance-window-id-and-name-pattern-edges#task#2, #task#4).

Cause 10 of 10: RegisterTargetWithMaintenanceWindow / WindowId — value interpolated.
AWS: "1 validation error detected: Value at 'windowId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^mw-[0-9a-f]{17}$".
Emulator: "Value 'mw-0123456789ABCDEF0' at 'windowId' ...".
Traces: ssm-window-target-id-and-name-pattern-edge#task#2 (also #task#4, ssm-window-target-resource-type-enum-edge#task#2, #task#3).

## Evidence
Representative (DescribeDocument, ssm-describe-document-name-and-version-pattern#task#2): expected HTTP 400 $.message = "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\\-.:/]{3,200}$"; actual HTTP 400 $.message = "1 validation error detected: Value 'ab' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_\\-.:/]{3,128}" — anchors missing, bound 128 instead of 200, value echoed. Cause 4 evidence (GetAutomationExecution): expected a "2 validation errors detected: ...pattern...; ...length..." body, actual "1 validation error detected: Value '5d0c1e7a-93b4-4f28-a6e1-2b7c9d4e8f10a' at 'automationExecutionId' failed to satisfy constraint: Member must have length less than or equal to 36". Cause 3 evidence (UpdateAssociation): expected alternation "([$]LATEST|[$]DEFAULT|[$]APPROVED|[$]PENDING_REVIEW|^[1-9][0-9]*$)", actual "([$]LATEST|[$]DEFAULT|^[1-9][0-9]*$)". All ten clusters answered HTTP 400 as AWS did; only the message body diverges.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (trace set simparity-wire-aws-v1).
2. DescribeDocument with Name='ab' -> inspect the 400 `message`: unanchored pattern and bound 128.
3. GetAutomationExecution with a 37-character AutomationExecutionId -> the body reports one violation; AWS reports two.
4. UpdateAssociation with DocumentVersion='0' -> the quoted alternation omits [$]APPROVED and [$]PENDING_REVIEW.
5. PutParameter with Value='' -> the sensitive value is echoed into the 400 body.
6. Repeat with the remaining fixtures under Traces.
