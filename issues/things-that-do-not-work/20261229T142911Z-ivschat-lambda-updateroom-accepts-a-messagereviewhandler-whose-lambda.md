Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ivschat__lambda.room-review-function-scoped-to-another-room-is-rejected
Issue-Key: ivschat__lambda.room-review-function-scoped-to-another-room-is-rejected|_error#15|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.ivschat#AmazonInteractiveVideoServiceChat com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# ivschat__lambda: UpdateRoom accepts a messageReviewHandler whose Lambda grant is scoped to another room instead of refusing it

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateRoom

## Description
Cause 1 of 1: a room is updated to use a message-review handler whose Lambda resource policy only permits invocation on behalf of a DIFFERENT room, and the update succeeds.
AWS: recorded behavior only (the Smithy model declares UpdateRoom's refusals but not this rule). AWS validates the messageReviewHandler at UpdateRoom time: when the function's resource policy does not allow ivschat to invoke it for the room being updated (the SourceArn condition names another room), the call is REFUSED with a client error naming the handler URI; the room keeps its previous messageReviewHandler.
Emulator: the call answers HTTP 200 and the response echoes the foreign-scoped handler as the room's messageReviewHandler ({'uri': '<function-arn>', 'fallbackResult': 'ALLOW'}), i.e. no grant check is performed at all.
Why: a room is left configured with a handler the service can never invoke; every message then silently takes the fallbackResult path instead of being reviewed, and the misconfiguration is invisible to the caller that AWS would have told at configuration time.
Fix: UpdateRoom (and CreateRoom) validation in the ivschat room handler — resolve the messageReviewHandler function's resource policy and refuse the call when no statement permits ivschat to invoke it for this room's ARN.
Traces: ivschat__lambda.room-review-function-scoped-to-another-room-is-rejected.

## Evidence
AssertionError: expected the call to be refused, but it succeeded: HTTPStatusCode 200 with 'messageReviewHandler': {'uri': 'arn:aws:lambda:<region>:<account>:function:<fn>', 'fallbackResult': 'ALLOW'} on room arn:aws:ivschat:<region>:<account>:room/<id>, where the function's lambda:AddPermission grant names a different room as SourceArn.

## Steps to Reproduce
1. Create two ivschat rooms, A and B, and a review-handler Lambda function.
2. Grant ivschat invoke permission on the function with SourceArn = room A only.
3. Call UpdateRoom on room B with messageReviewHandler.uri = that function; observe a 200 instead of a refusal.
