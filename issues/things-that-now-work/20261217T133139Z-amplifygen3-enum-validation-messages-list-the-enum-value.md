Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-environment-update-and-runtime-refusals
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-environment-update-and-runtime-refusals amplifygen3-update-environment-role-and-web-settings amplifygen3-plan-violations-target-plan-bounds
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|UpdateEnvironment|4xx->4xx|$.message
Issue-Key: amplifygen3|ListPlanViolations|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# amplifygen3 enum validation messages list the enum value set in wrong order

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEnvironment

## Description
For an @enum violation the emulator prints the accepted value set in the enum's MODEL DECLARATION order, where AWS prints it in a different, stable order. The status (400), code (ValidationException), violation count, quoted value and member path are correct; only the bracketed value list inside the message diverges.

AWS message template for an enum violation:
  "1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy enum value set: [<v1>, <v2>, ...]"
Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", ", ", "]". Variable parts: <value> is the rejected value from the request, <memberPath> the lowerCamel input path, and the bracketed list is the operation member's accepted enum values in AWS's order. Recorded behavior only for the ORDER: the Smithy model declares the members in the other order, so the order AWS emits is not derivable from the model and must be taken from the recorded responses.

Cause 1 of 2 - UpdateEnvironment, environmentRolePermissionMode (fixture amplifygen3-environment-update-and-runtime-refusals, step task#6).
AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json - UpdateEnvironment input member EnvironmentRolePermissionMode targets enum EnvironmentRolePermissionMode (model values: SCOPED, FULL); operation models ValidationException (HTTP 400). Recorded response lists the set as "[FULL, SCOPED]".
Emulator: lists it as "[SCOPED, FULL]" - i.e. straight from the model's declaration order.

Cause 2 of 2 - ListPlanViolations, targetPlan (fixture amplifygen3-plan-violations-target-plan-bounds, step task#3).
AWS: the targetPlan member's enum; recorded response lists the set as "[PRO, BASIC]".
Emulator: lists it as "[BASIC, PRO]".

Why: the error message is a requirement. A client that surfaces AWS's "enum value set: [...]" text to a user, or that parses it to offer the valid choices, is given a list AWS never emits in that order, so message assertions and golden-file comparisons against the emulator fail even though the refusal is otherwise correct.

Fix: the shared request-validation stage that formats enum constraint violations into the ValidationException message (deserialize -> validate -> handle), not the two operation handlers: render the accepted value list in AWS's order rather than the model's member declaration order. Since the order is not in the model, the per-enum order must come from the service's error-formatting table.

Traces: amplifygen3-environment-update-and-runtime-refusals#task#6 (also amplifygen3-update-environment-role-and-web-settings#task#9); amplifygen3-plan-violations-target-plan-bounds#task#3.

## Evidence
Replay verdict: mismatch on both clusters; expected_status == actual_status == 400, only $.message diverges.

Cause 1 (UpdateEnvironment, amplifygen3-environment-update-and-runtime-refusals#task#6):
  expected: "1 validation error detected: Value 'PARTIAL' at 'environmentRolePermissionMode' failed to satisfy constraint: Member must satisfy enum value set: [FULL, SCOPED]"
  actual:   "1 validation error detected: Value 'PARTIAL' at 'environmentRolePermissionMode' failed to satisfy constraint: Member must satisfy enum value set: [SCOPED, FULL]"
  Smithy confirms the model order is [SCOPED, FULL], so the emulator is echoing declaration order.

Cause 2 (ListPlanViolations, amplifygen3-plan-violations-target-plan-bounds#task#3):
  expected: "1 validation error detected: Value 'FREE' at 'targetPlan' failed to satisfy constraint: Member must satisfy enum value set: [PRO, BASIC]"
  actual:   "1 validation error detected: Value 'FREE' at 'targetPlan' failed to satisfy constraint: Member must satisfy enum value set: [BASIC, PRO]"

Fixed vs variable: everything through "Member must satisfy enum value set: " is fixed text and is correct; 'PARTIAL' and 'FREE' are the rejected values from the request and are correct; the member paths are correct. Only the ordering of the bracketed set is wrong.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Cause 1: UpdateEnvironment with EnvironmentRolePermissionMode='PARTIAL' (not a member of the enum) against an existing app/environment (fixture amplifygen3-environment-update-and-runtime-refusals, step task#6). Read $.message; the bracketed set reads [SCOPED, FULL] where AWS emits [FULL, SCOPED].
3. Cause 2: ListPlanViolations with targetPlan='FREE' (fixture amplifygen3-plan-violations-target-plan-bounds, step task#3). The bracketed set reads [BASIC, PRO] where AWS emits [PRO, BASIC].
4. Status 400 and code ValidationException match in both; only the list order differs.
