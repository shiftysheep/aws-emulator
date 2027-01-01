Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__stepfunctions.sdk-execute-statement-select-returns-the-typed-item-the-table-api-wrote
Issue-Key: dynamodb__stepfunctions.sdk-execute-statement-select-returns-the-typed-item-the-table-api-wrote|run#28|AssertionError|assert got == want, f"the SELECT returned {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 41df47014d9425c728e642403db1ba2d00596ecc

# dynamodb: a Step Functions aws-sdk:dynamodb:executeStatement task returns AttributeValue members as the wire names BOOL/NULL instead of the SDK member names Bool/Nul

> _Note: this issue was identified against the code base at commit `41df47014d9425c728e642403db1ba2d00596ecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Cause 1 of 1: the task output of an optimised/SDK Step Functions integration for DynamoDB ExecuteStatement carries the raw protocol member names for the boolean and null arms of AttributeValue.

AWS: Smithy (dynamodb) models AttributeValue as a union whose members on the wire are S, N, B, SS, NS, BS, M, L, NULL (boolean) and BOOL (boolean) — those are the names the DynamoDB JSON protocol uses. Step Functions does not hand the raw protocol body to the state: for `arn:aws:states:::aws-sdk:dynamodb:executeStatement` it re-serialises the response through the SDK's own member names and upper-camel-cases them, which renders the NULL arm as `Nul` and the BOOL arm as `Bool` while S/N/M/L keep their names. The check's expectation is the recorded Step Functions output: {"pk":{"S":...},"qty":{"N":"12.5"},"paid":{"Bool":true},"note":{"Nul":true},"lines":{"L":[...]},"ship":{"M":{...}}}.

Emulator: the task result keeps the protocol names, returning {"paid":{"BOOL":true},"note":{"NULL":true}, ...} — i.e. the DynamoDB wire body is passed through unchanged for those two arms.

Why: a state machine that reads `$.Items[0].paid.Bool` or `$.Items[0].note.Nul` (the paths every real Step Functions ASL written against this integration uses) finds nothing and fails with States.Runtime, while a machine written against the emulator breaks on real AWS. The divergence is silent — the task succeeds and the wrong-shaped result flows on.

Fix: the Step Functions aws-sdk integration response serializer (the layer that maps a service response onto the task result), which must apply the SDK member-name mapping for DynamoDB AttributeValue's NULL->Nul and BOOL->Bool arms rather than echoing the JSON protocol names.

Traces: dynamodb__stepfunctions.sdk-execute-statement-select-returns-the-typed-item-the-table-api-wrote.

## Evidence
Expected task output item: {'pk': {'S': 'basket-7'}, 'qty': {'N': '12.5'}, 'paid': {'Bool': True}, 'note': {'Nul': True}, 'lines': {'L': [{'S': 'apple'}, {'N': '3'}]}, 'ship': {'M': {'city': {'S': 'Springfield'}, 'zip': {'N': '1234'}}}}
Actual: {'lines': {'L': [{'S': 'apple'}, {'N': '3'}]}, 'paid': {'BOOL': True}, 'qty': {'N': '12.5'}, 'note': {'NULL': True}, 'pk': {'S': 'basket-7'}, 'ship': {'M': {'city': {'S': 'Springfield'}, 'zip': {'N': '1234'}}}}
Only the member keys diverge: 'BOOL' where AWS reports 'Bool' and 'NULL' where AWS reports 'Nul'. The attribute names (pk/qty/paid/note/lines/ship) and values come from the request and the table's state; the member-name mapping is the requirement.

## Steps to Reproduce
1. Create a DynamoDB table and PutItem an item with a String, a Number, a BOOL true, a NULL true, a List and a Map attribute.
2. Create a state machine with a Task whose Resource is arn:aws:states:::aws-sdk:dynamodb:executeStatement and Parameters {"Statement": "SELECT * FROM \"<table>\" WHERE pk = 'basket-7'"}.
3. StartExecution and read the execution output.
4. Observe 'BOOL'/'NULL' keys where AWS returns 'Bool'/'Nul'.
