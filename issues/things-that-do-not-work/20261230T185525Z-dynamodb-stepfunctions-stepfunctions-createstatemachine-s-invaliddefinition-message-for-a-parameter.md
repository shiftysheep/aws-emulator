Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__stepfunctions.put-item-parameter-path-without-the-dollar-root-rejected
Issue-Key: dynamodb__stepfunctions.put-item-parameter-path-without-the-dollar-root-rejected|run#20|AssertionError|assert got == ("InvalidDefinition", _REFUSED), (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 1219913cb476b8c80f9be7221046311bfe072d9b

# stepfunctions: CreateStateMachine's InvalidDefinition message for a `.$` parameter path without the $ root reports the nested member path (/States/WriteCopy/Parameters/Item/qty) instead of AWS's state-level /States/<State>/Parameters

> _Note: this issue was identified against the code base at commit `1219913cb476b8c80f9be7221046311bfe072d9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStateMachine

## Description
One net-new root cause (Cause 1 of 1). The two other dynamodb__stepfunctions failures in this replay are OWNED by open issues (BatchWriteItem over-25 message, ExecuteStatement typed item) and are skipped; neither concerns definition validation.

Cause 1 of 1: CreateStateMachine correctly refuses a Task state whose `.$`-suffixed Parameters field holds a path without the `$` root, with the correct error code and the correct SCHEMA_VALIDATION_FAILED wording, but the location it appends to the message is the nested member path inside Parameters instead of the Parameters field of the state.

AWS: Smithy (services/service-com-amazonaws-sfn-awsstepfunctions) — CreateStateMachine takes a required `definition` and declares InvalidDefinition (client error, HTTP 400) among its errors. Recorded behavior: for a definition in which a Task state's Parameters contains a `<field>.$` whose value is neither a valid JSONPath (i.e. does not start at the `$` root) nor an intrinsic function call, AWS refuses with code InvalidDefinition and message "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The value for the field '<field>' must be a valid JSONPath or a valid intrinsic function call at /States/<StateName>/Parameters'". Fixed text: "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The value for the field '", "' must be a valid JSONPath or a valid intrinsic function call at ", and the trailing "/Parameters'". Variable parts, taken from the request: <field> is the offending key as written in the definition (here 'N.$') and <StateName> is the name of the state under /States (here 'WriteCopy'). AWS points at the state's Parameters field — it does NOT descend into the nested members ('Item', 'qty') that contain the offending key. The refused create also leaves nothing behind: DescribeStateMachine of the would-be ARN is refused StateMachineDoesNotExist / "State Machine Does Not Exist: '<stateMachineArn>'" (the emulator matches this part).

Emulator: answers the same code (InvalidDefinition) and the same SCHEMA_VALIDATION_FAILED sentence, but with the location '/States/WriteCopy/Parameters/Item/qty' — the full nested path to the member holding the 'N.$' key — where AWS reports '/States/WriteCopy/Parameters'.

Why: the location in an InvalidDefinition message is how a caller or a deployment tool points a user at the broken part of a definition; the emulator's deeper path does not match AWS's, so tooling (and tests) that compare or parse the reported location against AWS's state-level convention mis-report where the error is, and a definition that AWS and the emulator both reject is described differently by each.

Fix: the CreateStateMachine definition validator in the stepfunctions service — the JSONPath/intrinsic check for `.$`-suffixed Parameters fields must report the location as the Parameters field of the enclosing state (/States/<StateName>/Parameters) rather than the path of the nested member in which the offending key was found, while keeping the code, the field name and the rest of the sentence as they already are.

Traces: dynamodb__stepfunctions.put-item-parameter-path-without-the-dollar-root-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (2842/2943 checks passed, bootstrap_signal false). Per-service line: dynamodb__stepfunctions 11/14 (79%) 3 failed; this check is marked neither ALREADY FILED nor OWNED.

dynamodb__stepfunctions.put-item-parameter-path-without-the-dollar-root-rejected — verdict 'mismatch':
  File "check_dynamodb__stepfunctions_put_item_parameter_path_without_the_dollar_root_rejected.py", line 147, in run
    assert got == ("InvalidDefinition", _REFUSED), (
  AssertionError: a parameter path without the $ root gave ('InvalidDefinition', "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The value for the field 'N.$' must be a valid JSONPath or a valid intrinsic function call at /States/WriteCopy/Parameters/Item/qty'"), expected InvalidDefinition "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The value for the field 'N.$' must be a valid JSONPath or a valid intrinsic function call at /States/WriteCopy/Parameters'"

The definition is a two-state machine; the failing field is state 'WriteCopy' (Type Task, Resource arn:aws:states:::dynamodb:putItem) with Parameters {"TableName": <table>, "Item": {"pk": {"S": "copy"}, "qty": {"N.$": "read.qty"}}} — the path 'read.qty' lacks the '$' root.
Expected: HTTP 400 InvalidDefinition with the location '/States/WriteCopy/Parameters'.
Observed: HTTP 400 InvalidDefinition with the location '/States/WriteCopy/Parameters/Item/qty'. Error code, the 'N.$' field name and the rest of the sentence match; only the reported location diverges.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Create a DynamoDB table (PAY_PER_REQUEST, HASH key 'pk') and an IAM role trusted by states.amazonaws.com granting dynamodb:GetItem/PutItem on that table.
3. Call stepfunctions CreateStateMachine with that role and a definition whose second state is {"Type": "Task", "Resource": "arn:aws:states:::dynamodb:putItem", "Parameters": {"TableName": <table>, "Item": {"pk": {"S": "copy"}, "qty": {"N.$": "read.qty"}}}, "ResultPath": null, "End": true} named 'WriteCopy'.
4. Expect HTTP 400 InvalidDefinition with message "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The value for the field 'N.$' must be a valid JSONPath or a valid intrinsic function call at /States/WriteCopy/Parameters'"; observe the same message with the location '/States/WriteCopy/Parameters/Item/qty'.
5. Re-run the same create with the path '$.read.qty' to confirm the $-rooted neighbour is accepted.
6. Replay the behavioral suite simparity-behavioral-aws-v1 and read the dynamodb__stepfunctions section.
