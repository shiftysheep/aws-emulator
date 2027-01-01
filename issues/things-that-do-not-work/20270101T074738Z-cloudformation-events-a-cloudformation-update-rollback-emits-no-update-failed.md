Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__events.cfn-archive-update-after-backing-record-deleted-out-of-band-rejected
Issue-Key: cloudformation__events.cfn-archive-update-after-backing-record-deleted-out-of-band-rejected|run#29|AssertionError|assert len(control_failed) == 1, f"expected exactly one ArchiveControl UPDATE_FAILED, got {control_failed!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.eventbridge#AWSEvents
Issue-Commit: ee9277d7b01888a1e409aed5bc80b83243d07b45

# A CloudFormation update rollback emits no UPDATE_FAILED row for the sibling AWS::Events::Archive whose update was cancelled

> _Note: this issue was identified against the code base at commit `ee9277d7b01888a1e409aed5bc80b83243d07b45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1: when one resource of an UpdateStack fails, the in-flight update of every OTHER resource in the same update is cancelled, and CloudFormation records that cancellation as its own stack event. The emulator records nothing for the cancelled sibling.

AWS: DescribeStackEvents returns one StackEvent per resource transition. When a stack update fails on one resource and the stack rolls back, CloudFormation writes, for each resource whose own update was cancelled by that failure, a row with LogicalResourceId = that resource, ResourceStatus = UPDATE_FAILED and ResourceStatusReason = "Resource update cancelled". That reason is entirely fixed text — it carries no value from the request or from state. Smithy: cloudformation DescribeStackEvents -> DescribeStackEventsOutput.StackEvents: StackEvent{LogicalResourceId, ResourceStatus: ResourceStatus (enum contains UPDATE_FAILED), ResourceStatusReason: String}. The rest of the recorded sequence is the model-silent part and is recorded behavior only: the failing resource (an AWS::Events::Archive whose backing archive was deleted out of band) gets exactly one UPDATE_FAILED row reasoned `Resource handler returned message: "Archive <archive-name> does not exist. (Service: EventBridge, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: NotFound)` — fixed text apart from the archive name taken from the request and the per-run id/attempt/token — the stack settles UPDATE_ROLLBACK_COMPLETE, and the untouched sibling archive on the other event bus reverts its RetentionDays.

Emulator: the failing Archive's UPDATE_FAILED row and its reason are correct and the stack does settle at UPDATE_ROLLBACK_COMPLETE, but the sibling resource (logical id ArchiveControl, a second AWS::Events::Archive on an untouched bus, whose RetentionDays change was part of the same update) has NO UPDATE_FAILED row at all: filtering DescribeStackEvents for that logical id and ResourceStatus UPDATE_FAILED yields [] where AWS yields exactly one row reasoned "Resource update cancelled".

Why: a client that attributes a failed stack update by walking DescribeStackEvents cannot tell that the sibling's update was cancelled rather than never attempted or silently applied. Deploy tooling and CI gates that count UPDATE_FAILED rows per logical id, or that surface "Resource update cancelled" to explain why an unrelated resource did not change, report an incomplete story and can conclude the sibling update succeeded.

Fix: the CloudFormation stack-update orchestration that cancels the remaining resource updates once one resource fails, and the stack-event writer behind DescribeStackEvents that must emit an UPDATE_FAILED row reasoned "Resource update cancelled" for each cancelled resource.

Traces: cloudformation__events.cfn-archive-update-after-backing-record-deleted-out-of-band-rejected (mismatch: `expected exactly one ArchiveControl UPDATE_FAILED, got []`).

## Evidence
Check cloudformation__events.cfn-archive-update-after-backing-record-deleted-out-of-band-rejected, AssertionError at its line 130:
  expected exactly one ArchiveControl UPDATE_FAILED, got []

Expected (AWS): DescribeStackEvents for the stack contains exactly one row with LogicalResourceId 'ArchiveControl' and ResourceStatus 'UPDATE_FAILED', whose ResourceStatusReason is exactly 'Resource update cancelled'.
Actual (emulator): no such row exists; the filtered list is empty. The preceding assertions passed, so the emulator DID roll the stack back to UPDATE_ROLLBACK_COMPLETE and DID emit the failing Archive's UPDATE_FAILED row with the NotFound handler reason — only the cancelled sibling's row is missing.

## Steps to Reproduce
1. Create two event buses A and B.
2. CreateStack with two AWS::Events::Archive resources: 'Archive' (SourceArn = bus A) and 'ArchiveControl' (SourceArn = bus B), both RetentionDays 7. Wait for CREATE_COMPLETE.
3. Out of band, call events:DeleteArchive on the first archive's name (the backing record is now gone while the stack still owns the resource).
4. UpdateStack with the same template but RetentionDays 30 on both archives.
5. Wait for the stack to settle (it reaches UPDATE_ROLLBACK_COMPLETE).
6. Page DescribeStackEvents and filter for LogicalResourceId == 'ArchiveControl' and ResourceStatus == 'UPDATE_FAILED'. AWS returns exactly one row with ResourceStatusReason 'Resource update cancelled'; the emulator returns none.
