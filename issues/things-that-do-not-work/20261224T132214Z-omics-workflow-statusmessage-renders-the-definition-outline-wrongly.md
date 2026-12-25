Issue-Source: trace-sweep-divergence
Issue-Trace: omics-update-workflow-persists-name-description-and-storage
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-update-workflow-persists-name-description-and-storage omics-update-workflow-version-persists-description-and-storage omics-workflow-version-lifecycle
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|GetWorkflow|2xx->2xx|$.statusMessage
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.statusMessage
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: b0b8f6fde847a0b0b68f4a3bb819c3dcae9d2b3f

# omics workflow statusMessage renders the definition outline wrongly: newline separator and dropped nested call lines

> _Note: this issue was identified against the code base at commit `b0b8f6fde847a0b0b68f4a3bb819c3dcae9d2b3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkflow

## Description
The omics emulator appends a summary outline of the submitted workflow definition to the `statusMessage` of a workflow that defines no input parameters. It builds that string in two ways AWS does not, and the SAME builder is shared by the workflow read path and the workflow-version read path, so the identical wrong text is served by GetWorkflow and GetWorkflowVersion. This bundle has 2 causes; both must be closed.

Cause 1 of 2 — GetWorkflow.statusMessage (fixture omics-update-workflow-persists-name-description-and-storage, step task#2; same cluster also at task#4 and task#6).
AWS: recorded behavior only — the Smithy model constrains `GetWorkflowResponse.statusMessage` (target WorkflowStatusMessage) only by `pattern ^[\p{L}||\p{M}||\p{Z}||\p{S}||\p{N}||\p{P}]+$` and says nothing about its content, so the requirement comes from the recording. HTTP status is 200 (GetWorkflow http code 200), no error code. For a workflow whose definition declares no input parameters, AWS returns the fixed sentence `No input parameters found in the workflow definition. Ensure your workflow definition contains valid parameter names or upload a parameters template to define the workflow parameters.` followed by a SINGLE SPACE and then an outline of the parsed definition. In the outline the variable parts are taken entirely from the submitted definition: the main definition file name, each `workflow <name>` declaration indented 4 spaces, each `call <name>` nested inside a workflow indented 8 spaces, and each `task <name>` declaration indented 4 spaces, one per line, terminated by a trailing newline. In the recording the definition is a WDL with main file `main.wdl`, one workflow `tally` containing one call to `count_one`, and one task `count_one`, so the recorded text is `... workflow parameters. main.wdl\n    workflow tally\n        call count_one\n    task count_one\n`. The file name `main.wdl` and the identifiers `tally` / `count_one` are values from the request's definition, not part of the template; the sentence, the single-space separator, the 4/8-space indents, the `workflow`/`call`/`task` keywords and the trailing newline are the fixed structure.
Emulator: returns 200 with the same leading sentence but then `.\nmain.wdl\n    workflow tally\n    task count_one\n` — it (a) separates the sentence from the outline with a newline instead of a space, and (b) omits every nested `call` line from the outline, rendering only the top-level `workflow` and `task` declarations.
Why: a client that surfaces or parses `statusMessage` to show the user why its workflow has no parameter template sees a definition outline with the call graph missing, so a workflow whose tasks are reached only through `call` statements looks as if the calls were not parsed at all; and any client that splits the message on the first newline to separate the advice sentence from the outline mis-splits it.
Fix: the omics GetWorkflow handler's statusMessage/definition-outline builder (the component that walks the parsed workflow definition to render the summary) — it must join the advice sentence to the outline with a space and must emit a line for each `call` inside a workflow block, indented one level deeper than its enclosing `workflow` line.
Traces: omics-update-workflow-persists-name-description-and-storage#task#2 (also task#4, task#6).

Cause 2 of 2 — GetWorkflowVersion.statusMessage (fixture omics-update-workflow-version-persists-description-and-storage, step task#4; same cluster also at task#6, task#9 and omics-workflow-version-lifecycle#task#4).
AWS: recorded behavior only — `GetWorkflowVersionResponse.statusMessage` carries the same `pattern` constraint and no documented content. Status 200 (GetWorkflowVersion http code 200), no error code. AWS serves the version's definition outline with exactly the same shape as Cause 1: fixed advice sentence, single space, main definition file name, then `workflow`/`call`/`task` lines at 4/8/4-space indents, trailing newline.
Emulator: same two deviations as Cause 1 — newline instead of a space after the sentence, and all nested `call` lines dropped.
Why: identical to Cause 1 for the per-version read path, which is the path a client uses after UpdateWorkflowVersion / CreateWorkflowVersion.
Fix: the omics GetWorkflowVersion handler's statusMessage builder, which must share the corrected outline renderer with GetWorkflow rather than keeping a second, equally wrong copy.
Traces: omics-update-workflow-version-persists-description-and-storage#task#4 (also task#6, task#9) and omics-workflow-version-lifecycle#task#4.

Not covered by any open issue: the open omics issues concern StartRunBatch validation ordering, empty list members (ListReferenceImportJobs, ListWorkflows, ListWorkflowVersions and friends), the sequence-store S3 access point and the GetS3AccessPolicy stub — none of them touch statusMessage rendering.

## Evidence
GetWorkflow (fixture omics-update-workflow-persists-name-description-and-storage, step task#6 — representative task#2), status expected 200 / got 200, body member $.statusMessage:
  expected: 'No input parameters found in the workflow definition. Ensure your workflow definition contains valid parameter names or upload a parameters template to define the workflow parameters. main.wdl\n    workflow tally\n        call count_one\n    task count_one\n'
  actual:   'No input parameters found in the workflow definition. Ensure your workflow definition contains valid parameter names or upload a parameters template to define the workflow parameters.\nmain.wdl\n    workflow tally\n    task count_one\n'

GetWorkflowVersion (fixture omics-update-workflow-version-persists-description-and-storage, step task#4), status expected 200 / got 200, body member $.statusMessage: byte-identical expected/actual pair to the above.

Diff, stated as structure rather than values:
  1. separator after the fixed sentence: expected one space, got '\n'.
  2. outline contents: expected a `call <name>` line (8-space indent) for each call nested in a `workflow` block; emulator emits none, leaving only the `workflow <name>` and `task <name>` lines at 4-space indent.

Cluster membership: GetWorkflow affects 3 steps (task#2, task#4, task#6 of omics-update-workflow-persists-name-description-and-storage); GetWorkflowVersion affects 4 steps (task#4, task#6, task#9 of omics-update-workflow-version-persists-description-and-storage and task#4 of omics-workflow-version-lifecycle).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the omics wire fixtures.
2. Cause 1: replay omics-update-workflow-persists-name-description-and-storage. It creates a workflow from a WDL definition that declares no input parameters (main file main.wdl, workflow `tally` calling task `count_one`), then calls GetWorkflow at step task#2 (and again at task#4, task#6 after UpdateWorkflow). Compare the response's `statusMessage` byte-for-byte with the recorded one: the emulator uses '\n' where AWS uses ' ' after '...workflow parameters.', and the '        call count_one' line is absent.
3. Cause 2: replay omics-update-workflow-version-persists-description-and-storage and call GetWorkflowVersion at step task#4 (also task#6, task#9), and omics-workflow-version-lifecycle step task#4. Compare `statusMessage` the same way — the same two deviations appear.
4. Both are fixed when every `call` nested in a workflow block appears in the outline at 8-space indent and the advice sentence is followed by a single space.
