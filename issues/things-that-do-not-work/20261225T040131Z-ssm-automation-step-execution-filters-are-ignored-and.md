Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed ssm-automation-step-filter-values-and-parent-iteration-key
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.AutomationExecutionStatus
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.inspect.countPlusOne
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.inspect.enabledFlipped
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.inspect.firstColour
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.inspect.itemCount
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.inspect.joined
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.inspect.kinds
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.Outputs.inspect.tier
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Inputs.InputPayload
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.ExecutedRuntime
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.IsRuntimeAutoUpgraded
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.OutputPayload
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.ScriptExecutionId
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.countPlusOne
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.enabledFlipped
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.firstColour
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.itemCount
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.joined
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.kinds
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.tier
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].StepStatus
Issue-Key: ssm|DescribeAutomationStepExecutions|2xx->2xx|$.StepExecutions[*]
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: b6c5285b80a22c3221f3d3e64d2aebe00a7156bf

# ssm Automation: step-execution filters are ignored and typed runbook parameters are flattened before aws:executeScript

> _Note: this issue was identified against the code base at commit `b6c5285b80a22c3221f3d3e64d2aebe00a7156bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomationExecution

## Description
Two net-new wire divergences of the ssm emulator's Automation engine, both replayed from the simparity-wire-aws-v1 corpus, both in how an execution's steps are resolved and read back. Each must be closed before this issue is submitted.

Cause 1 of 2: typed runbook parameters are stringified before they are substituted into an aws:executeScript InputPayload, and the step then fails (fixture ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed, step task#7, HTTP 200 vs 200).
  AWS: Automation resolves a {{ Parameter }} reference to the parameter's typed value and preserves that type when it is substituted into a step's Inputs. Smithy: GetAutomationExecution -> AutomationExecution with StepExecutions (com.amazonaws.ssm#StepExecution), whose Inputs are documented as "Fully-resolved values passed into the step before execution" and whose Outputs are "Returned values from the execution of the step"; Action is @pattern ^aws:[a-zA-Z]{3,40}$ and StepStatus is an AutomationExecutionStatus. The recording shows what AWS produces for an aws:executeScript step: InputPayload is a JSON object whose members keep their declared types — StringList as a JSON array ["alpha","beta","gamma"], MapList/StringMap as JSON objects, Integer as the number 41, Boolean as true — the step reaches StepStatus 'Success', the execution reaches AutomationExecutionStatus 'Success', and the step publishes Outputs OutputPayload, ExecutedRuntime, IsRuntimeAutoUpgraded, ScriptExecutionId plus one entry per declared script output, which are then surfaced on AutomationExecution.Outputs.
  Emulator: every typed value is flattened to a string before substitution — the StringList becomes the single string "alpha,beta,gamma", the maps become strings holding escaped JSON fragments, the Integer becomes "41" and the Boolean becomes "true" — so the script receives a payload of strings instead of the declared types. The execution then ends AutomationExecutionStatus 'Failed' instead of 'Success', the step publishes no Outputs at all (OutputPayload, ExecutedRuntime, IsRuntimeAutoUpgraded, ScriptExecutionId and every declared script output are absent) and AutomationExecution.Outputs carries none of the runbook's outputs.
  Why: this is the core of a Python runbook — a script that indexes a list, reads a map key or does arithmetic on an integer raises on a string, so the runbook fails on the emulator while succeeding on AWS. The failure is also silent at the API edge: GetAutomationExecution answers 200, so a client only discovers it by reading the status, and a client that polls for outputs finds none and cannot tell a failed resolution from a runbook that produced nothing.
  Fix: the Automation parameter-resolution/substitution path in the ssm crate (the code that builds a step's resolved Inputs from the execution's parameters) and the aws:executeScript action's output publication — the resolved payload must preserve the parameter's declared type rather than rendering it to a string, and the step must publish its OutputPayload/ExecutedRuntime/IsRuntimeAutoUpgraded/ScriptExecutionId and the script's declared outputs.
  Traces: ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed#task#7. Related but NOT covering this: open issues 20261213T034626Z-ssm-automation-a-started-execution-never-leaves-pending and 20261221T225314Z-ssm-automation-an-aws-waitforawsresourceproperty-gate-that-is concern other Automation defects and carry no key for this step.

Cause 2 of 2: DescribeAutomationStepExecutions ignores a step filter that matches nothing and returns the run's step anyway (fixture ssm-automation-step-filter-values-and-parent-iteration-key, step task#7, HTTP 200 vs 200).
  AWS: DescribeAutomationStepExecutions returns only the steps of the named execution that satisfy the request's Filters. Smithy: Filters is a StepExecutionFilterList @length 1..6 of com.amazonaws.ssm#StepExecutionFilter, whose Key is required (enum StartTimeBefore, StartTimeAfter, StepExecutionStatus, StepExecutionId, StepName, Action, ParentStepExecutionId, ParentStepIteration, ParentStepIteratorValue) and whose Values are required (@length 1..10) — "A filter to limit the amount of step execution information returned by the call", "The values of the filter key". A filter whose values match no step of the execution yields an empty StepExecutions list, not the unfiltered list; the operation is @paginated over StepExecutions.
  Emulator: with such a filter applied the response still contains the execution's step row (the aws:sleep step of the run, StepStatus 'Success'), i.e. the filter's Values are not applied and the unfiltered step list is served. The recording expects no element at that position.
  Why: a client uses these filters to find one step in a long run — by StepName, by Action, by StepExecutionStatus or by parent iteration when a run fans out. Serving the unfiltered list makes a non-matching filter indistinguishable from a matching one, so a client that asks 'did any step with this name/status run?' is told yes for steps that do not match, and a client that pages a filtered view re-reads rows it has already excluded.
  Fix: the DescribeAutomationStepExecutions handler's filter application in the ssm crate — each StepExecutionFilter's Values must be evaluated against the step record for every supported Key before the page is built, and the empty result must be served as an empty StepExecutions list. The sibling precondition on this operation (ParentStepExecutionId required alongside ParentStepIteration) is owned by open issue 20261209T123728Z-ssm-input-validation-absent-refusals-aws-returns-400 and is NOT part of this cause.
  Traces: ssm-automation-step-filter-values-and-parent-iteration-key#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 493 fixtures replayed, 2874 steps, 2827 passed, 38 mismatched, score 98.4%. Both clusters below carry no stub_path and no owning issue. Generated step/execution ids and epochs are per-run values and are not part of any requirement.

Cause 1 — ssm|GetAutomationExecution|status=200->200, fixture ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed step task#7:
  $.AutomationExecution.AutomationExecutionStatus: expected 'Success', got 'Failed'
  $.AutomationExecution.StepExecutions[0].Inputs.InputPayload: expected '{"names":["alpha","beta","gamma"],"flags":{"tier":"gold"},"count":41,"items":[{"colour":"teal"},{"colour":"amber"}],"enabled":true}', got '{"flags":"{\"tier\": \"gold\"}","items":"{\"colour\": \"teal\"},{\"colour\": \"amber\"}","names":"alpha,beta,gamma","count":"41","enabled":"true"}'
  $.AutomationExecution.StepExecutions[0].Outputs.OutputPayload: expected ['{"Payload":{"kinds":"dict,list,list,int,bool","tier":"gold","firstColour":"teal","itemCount":2,"joined":"alpha|beta|gamma","countPlusOne":42,"enabledFlipped":false}}'], got None
  $.AutomationExecution.StepExecutions[0].Outputs.ExecutedRuntime: expected ['python3.11'], got None; .IsRuntimeAutoUpgraded expected ['false'], got None; .ScriptExecutionId expected (shaped), got None; .countPlusOne/.enabledFlipped/.firstColour/.itemCount/.joined/.kinds/.tier all expected, got None
  $.AutomationExecution.StepExecutions[0].StepStatus and $.AutomationExecution.Outputs.inspect.* likewise diverge (no runbook outputs published).

Cause 2 — ssm|DescribeAutomationStepExecutions|status=200->200, fixture ssm-automation-step-filter-values-and-parent-iteration-key step task#7:
  $.StepExecutions[0]: extra — expected no element, got {'Action': 'aws:sleep', 'StepName': 'pauseBriefly', 'StepStatus': 'Success', 'IsStepBlocked': False, 'OnFailure': 'Abort', 'Inputs': {'Duration': '"PT1S"'}, 'Outputs': {}, 'OverriddenParameters': {}, 'StepExecutionId': <generated>, 'ExecutionStartTime'/'ExecutionEndTime': <per-run>}.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: replay fixture ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed and inspect step task#7 — start the runbook with its StringList/StringMap/MapList/Integer/Boolean parameters, then call GetAutomationExecution and check that StepExecutions[0].Inputs.InputPayload keeps each parameter's declared JSON type (array/object/number/boolean, not a quoted string), that StepStatus and AutomationExecutionStatus are 'Success', and that the step publishes OutputPayload, ExecutedRuntime, IsRuntimeAutoUpgraded, ScriptExecutionId and the script's declared outputs.
4. Cause 2: replay fixture ssm-automation-step-filter-values-and-parent-iteration-key and inspect step task#7 — call DescribeAutomationStepExecutions for the execution with the fixture's StepExecutionFilter whose Values match no step, and check the response's StepExecutions list is empty rather than the unfiltered step list.
