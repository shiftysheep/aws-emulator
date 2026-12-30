Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptune__resource-explorer-2.neptune-parameter-group-listed-as-rds-pg-never-as-own-type
Issue-Key: neptune__resource-explorer-2|GetIndex|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.neptune#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.neptune#AmazonRDSv19 com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# Resource Explorer GetIndex: the no-index refusal message diverges from AWS's 'No index found for the account.'

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
Cause 1 of 1: when the account holds no Resource Explorer index, GetIndex answers the right error code with the wrong message, so a caller cannot recognise 'there is no index yet' and the error escapes as a hard failure.

AWS: with no index in the account, GetIndex answers HTTP 404 with code ResourceNotFoundException and the message `No index found for the account.` — fixed text with no variable part (Smithy: GetIndex takes no input and models ResourceNotFoundException at httpError 404; the message is recorded behavior only). That exact (code, message) pair is how a client distinguishes 'no index has ever existed' from a genuine lookup failure before calling CreateIndex.
Emulator: GetIndex answers ResourceNotFoundException with the message `Index not found in Region us-west-2` — different fixed text, and it interpolates the region, which AWS's message for this condition does not.
Why: a client that matches the no-index message to decide whether to bootstrap an index treats the refusal as an unexpected error and aborts instead of creating the index. Here it aborts the whole cross-service check before the index, view, Neptune DB parameter group and the rds:pg type-aliasing assertions are ever exercised, so the Resource Explorer indexing surface is untested behind this one string.
Note: the open issue 20261209T124555Z-cloudformation-resource-explorer-2-resource-explorer-getindex-answers-resourcenotfoundexception-after-a-cloudformation.md concerns a DIFFERENT cause (an index created by CloudFormation being invisible to GetIndex) and asserts `Index not found in Region <region>` is AWS's wording; the recording here shows the no-index message AWS actually serves is `No index found for the account.`, so that wording must be corrected as part of this fix.
Fix: the GetIndex handler's not-found error construction in the resource-explorer-2 service (the message served when the account/region holds no index).
Traces: neptune__resource-explorer-2.neptune-parameter-group-listed-as-rds-pg-never-as-own-type (the check's _index_state helper only treats ('ResourceNotFoundException', 'No index found for the account.') as 'no index' and re-raises anything else).

## Evidence
Expected (recorded AWS): ('ResourceNotFoundException', 'No index found for the account.') — HTTP 404.
Actual (emulator): botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetIndex operation: Index not found in Region us-west-2

## Steps to Reproduce
1. Against a region with no Resource Explorer index, call resource-explorer-2 GetIndex.
2. Observe code ResourceNotFoundException with message 'Index not found in Region <region>' instead of 'No index found for the account.'.
3. Replay neptune__resource-explorer-2.neptune-parameter-group-listed-as-rds-pg-never-as-own-type, whose index bootstrap depends on recognising that message.
