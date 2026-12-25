Issue-Source: trace-sweep-divergence
Issue-Trace: get-maintenance-window-task-ids-checked-against-their-patterns
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-maintenance-window-task-ids-checked-against-their-patterns ssm-maintenance-window-task-get-id-length-limits ssm-delete-document-name-and-version-pattern ssm-describe-maintenance-window-executions-id-length-and-filter-count ssm-describe-maintenance-windows-page-size-and-filter-count-edges ssm-disassociate-ops-item-related-item-ops-item-id-pattern ssm-get-document-format-outside-enum ssm-get-document-name-and-version-name-pattern-edges ssm-get-maintenance-window-id-one-past-fixed-length ssm-get-maintenance-window-id-pattern-break ssm-maintenance-window-target-update-id-lengths ssm-maintenance-window-target-update-id-pattern-refused ssm-maintenance-window-targets-window-id-and-filters-length ssm-maintenance-window-targets-window-id-pattern ssm-maintenance-window-tasks-describe-window-id-and-filter-count-limits ssm-maintenance-window-tasks-describe-window-id-pattern-refused
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|GetMaintenanceWindowTask|4xx->4xx|$.message
Issue-Key: ssm|DeleteDocument|4xx->4xx|$.message
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|4xx->4xx|$.message
Issue-Key: ssm|DescribeMaintenanceWindows|4xx->4xx|$.message
Issue-Key: ssm|DisassociateOpsItemRelatedItem|4xx->4xx|$.message
Issue-Key: ssm|GetDocument|4xx->4xx|$.message
Issue-Key: ssm|GetMaintenanceWindow|4xx->4xx|$.message
Issue-Key: ssm|UpdateMaintenanceWindowTarget|4xx->4xx|$.message
Issue-Key: ssm|DescribeMaintenanceWindowTargets|4xx->4xx|$.message
Issue-Key: ssm|DescribeMaintenanceWindowTasks|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 24cc10a71abceb75e08f4c31e5a161f482dd3db6

# ssm: validation refusal messages name the rejected value where AWS omits it (10 causes)

> _Note: this issue was identified against the code base at commit `24cc10a71abceb75e08f4c31e5a161f482dd3db6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMaintenanceWindowTask

## Description
SHARED FAULT: the emulator's constraint-validation message renderer always interpolates the rejected value into the clause it emits, producing "Value '<v>' at '<member>' failed to satisfy constraint: ...". For these members AWS emits the clause WITHOUT the value: "Value at '<member>' failed to satisfy constraint: ...". Everything else about the refusal (HTTP 400, the `message` key, the count prefix "N validation error(s) detected: ", the constraint clause itself) already matches, so the only divergence is the ` '<v>'` fragment the emulator inserts after the fixed word `Value`.

The fixed text of the AWS message is: "<N> validation error[s] detected: Value at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" (or "Member must have value less than or equal to <max>", "Member must have length less than or equal to <max>", "Member must satisfy enum value set: [<values>]"). The variable parts are the member name, the modelled pattern/limit/enum set and the violation count — all taken from the request and the model; the rejected value itself is NOT part of the template for these members. (Note the members where AWS DOES quote the value — RoleArn, DocumentVersion — are filed separately; see "ssm: more validation refusal defects".)

Cause 1 of 10: GetMaintenanceWindowTask / WindowId pattern.
AWS: Smithy GetMaintenanceWindowTask.WindowId -> MaintenanceWindowId, @length 20..20, @pattern ^mw-[0-9a-f]{17}$. Recorded 400 body: {"message": "1 validation error detected: Value at 'windowId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^mw-[0-9a-f]{17}$"}.
Emulator: same status and clause, but "Value 'mw-0123456789abcdeF0' at 'windowId' ...".
Why: a client asserting on the refusal text (or redacting logs) sees an extra quoted token that AWS never sends.
Fix: the shared constraint-message renderer used by the ssm crate's input validation.
Traces: get-maintenance-window-task-ids-checked-against-their-patterns#task#1 (also task#2, and ssm-maintenance-window-task-get-id-length-limits#task#2, #task#3).

Cause 2 of 10: DeleteDocument / Name pattern.
AWS: expected "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\\-.]{3,128}$".
Emulator: "Value 'ab' at 'name' ...".
Why/Fix: as above.
Traces: ssm-delete-document-name-and-version-pattern#task#5 (also #task#6).

Cause 3 of 10: DescribeMaintenanceWindowExecutions / WindowId (two violations).
AWS: "2 validation errors detected: Value at 'windowId' ... pattern: ^mw-[0-9a-f]{17}$; Value at 'windowId' ... Member must have length less than or equal to 20".
Emulator: both clauses carry "Value 'mw-0a1b2c3d4e5f607182'".
Traces: ssm-describe-maintenance-window-executions-id-length-and-filter-count#task#2.

Cause 4 of 10: DescribeMaintenanceWindows / MaxResults range.
AWS: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
Emulator: "Value '101' at 'maxResults' ...".
Traces: ssm-describe-maintenance-windows-page-size-and-filter-count-edges#task#2.

Cause 5 of 10: DisassociateOpsItemRelatedItem / OpsItemId pattern.
AWS: "1 validation error detected: Value at 'opsItemId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(oi)-[0-9a-f]{12}$".
Emulator: "Value 'oi-0123456789abc' at 'opsItemId' ...".
Traces: ssm-disassociate-ops-item-related-item-ops-item-id-pattern#task#4.

Cause 6 of 10: GetDocument / DocumentFormat enum.
AWS: "1 validation error detected: Value at 'documentFormat' failed to satisfy constraint: Member must satisfy enum value set: [YAML, JSON, TEXT]".
Emulator: "Value 'XML' at 'documentFormat' ...".
Traces: ssm-get-document-format-outside-enum#task#2 (also ssm-get-document-name-and-version-name-pattern-edges#task#3, #task#5).

Cause 7 of 10: GetMaintenanceWindow / WindowId (two violations).
AWS: "2 validation errors detected: Value at 'windowId' ... ^mw-[0-9a-f]{17}$; Value at 'windowId' ... length less than or equal to 20".
Emulator: value interpolated into both clauses.
Traces: ssm-get-maintenance-window-id-one-past-fixed-length#task#1 (also ssm-get-maintenance-window-id-pattern-break#task#1, #task#2).

Cause 8 of 10: UpdateMaintenanceWindowTarget / WindowId (two violations).
Traces: ssm-maintenance-window-target-update-id-lengths#task#5 (also #task#6, ssm-maintenance-window-target-update-id-pattern-refused#task#3, #task#4).

Cause 9 of 10: DescribeMaintenanceWindowTargets / WindowId (two violations).
Traces: ssm-maintenance-window-targets-window-id-and-filters-length#task#4 (also ssm-maintenance-window-targets-window-id-pattern#task#4, #task#5).

Cause 10 of 10: DescribeMaintenanceWindowTasks / WindowId (two violations).
Traces: ssm-maintenance-window-tasks-describe-window-id-and-filter-count-limits#task#2 (also ssm-maintenance-window-tasks-describe-window-id-pattern-refused#task#2).

No open issue covers this renderer: the nearest open ssm issues (20261209T123728Z-ssm-input-validation-absent-refusals-aws-returns-400.md) own refusals that are ABSENT, not refusals whose message text is wrong.

## Evidence
Representative (GetMaintenanceWindowTask, get-maintenance-window-task-ids-checked-against-their-patterns#task#1): expected HTTP 400 with $.message = "1 validation error detected: Value at 'windowId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^mw-[0-9a-f]{17}$"; actual HTTP 400 with $.message = "1 validation error detected: Value 'mw-0123456789abcdeF0' at 'windowId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^mw-[0-9a-f]{17}$". Status, error shape and every other clause match; the lone divergence is the inserted ` 'mw-0123456789abcdeF0'`. The same single-token insertion is reproduced by all ten clusters (22 affected steps in total) across GetMaintenanceWindowTask, DeleteDocument, DescribeMaintenanceWindowExecutions, DescribeMaintenanceWindows, DisassociateOpsItemRelatedItem, GetDocument, GetMaintenanceWindow, UpdateMaintenanceWindowTarget, DescribeMaintenanceWindowTargets and DescribeMaintenanceWindowTasks.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Call GetMaintenanceWindowTask with WindowId='mw-0123456789abcdeF0' (uppercase F breaks ^mw-[0-9a-f]{17}$) and any WindowTaskId.
3. Observe the 400 body's `message`: it contains "Value 'mw-0123456789abcdeF0' at 'windowId'" where AWS sends "Value at 'windowId'".
4. Repeat with the other nine fixtures listed under Traces (e.g. DescribeMaintenanceWindows MaxResults=101, GetDocument DocumentFormat='XML').
