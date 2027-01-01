Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__memorydb.deploy-memorydb-acl-naming-an-absent-user-rejected
Issue-Key: cloudformation__memorydb.deploy-memorydb-acl-naming-an-absent-user-rejected|run#19|AssertionError|assert got == _REJECTED, f"handler reason {got!r}, expected {_REJECTED!r}"
Issue-Finder-Service: com.amazonaws.memorydb#AmazonMemoryDB
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.memorydb#AmazonMemoryDB
Issue-Commit: 7247ea03c5d43f0a839f5dd8402bd99940f61369

# cloudformation__memorydb: the AWS::MemoryDB::ACL provisioner reports HandlerErrorCode NotFound (AWS: InvalidRequest) when UserNames names an absent user

> _Note: this issue was identified against the code base at commit `7247ea03c5d43f0a839f5dd8402bd99940f61369`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: when an AWS::MemoryDB::ACL resource names a user that does not exist, the stack now rolls back with the correct resource-handler message, but the resource-handler failure is classified with the wrong HandlerErrorCode. Failing check: cloudformation__memorydb.deploy-memorydb-acl-naming-an-absent-user-rejected.

AWS: CloudFormation wraps a downstream service refusal raised by a registry resource handler into the failed resource's ResourceStatusReason with the fixed form `Resource handler returned message: "<downstream message>" (RequestToken: <token>, HandlerErrorCode: <code>)`. For AWS::MemoryDB::ACL whose UserNames names a user MemoryDB does not have, the downstream message is `User <user-name> not found. (Service: MemoryDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)` and the HandlerErrorCode is `InvalidRequest`. In that message the fixed text is `User ` / ` not found.` plus the SDK's `(Service: MemoryDb, Status Code: 400, Request ID: ...) (SDK Attempt Count: ...)` envelope; the user name comes from the template's UserNames, and the request id, request token and attempt count are per-run values. Smithy com.amazonaws.memorydb#CreateACL models UserNotFoundFault (awsQueryError code UserNotFound, httpError 404) alongside the 400-class InvalidParameterValueException/DuplicateUserNameFault/DefaultUserRequired; the recorded refusal carries `Status Code: 400`, i.e. a 400-class refusal, which the handler classifies as InvalidRequest rather than the NotFound code reserved for a 404 "the resource being operated on does not exist" outcome. Recorded behavior pins the pair exactly: (message above, `InvalidRequest`).

Emulator: the message is produced verbatim and identically — only the classification diverges. The parsed reason is `('User <name> not found. (Service: MemoryDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'NotFound')` where AWS returns `('User <name> not found. (Service: MemoryDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest')`, so the check fails with `AssertionError: handler reason (..., 'NotFound'), expected (..., 'InvalidRequest')`. The emulator emits `HandlerErrorCode: NotFound` inside the DescribeStackEvents ResourceStatusReason of the CREATE_FAILED row for the ACL resource.

Why: HandlerErrorCode is the machine-readable half of a resource-handler failure and is exactly what clients, Cloud Control API callers and retry/alarm logic branch on. `NotFound` means "the resource this operation addresses is gone", which callers treat as drift (re-import, skip, or treat the delete as already done); `InvalidRequest` means "the template said something invalid", which callers treat as a template defect to fix and never retry. A pipeline that classifies rollbacks by HandlerErrorCode will therefore mis-handle a bad UserNames list as resource drift, retrying an operation that can never succeed, and Cloud Control's ErrorCode surface reports the same wrong class.

Fix: the CloudFormation AWS::MemoryDB::ACL resource provisioner's error classification — the mapping from a MemoryDB refusal to a progress-event HandlerErrorCode. A 400-class MemoryDB refusal about a member user named in UserNames must be classified InvalidRequest; NotFound must be reserved for the 404-class "the ACL itself does not exist" outcomes. The message text is already correct and must not be changed.

Not covering this: open issue 20261209T094936Z-cloudformation-memorydb-a-create-complete-memorydb-stack-is.md carries this check's old replay key (`run#11|AssertionError|assert members == [good_user]`), i.e. the earlier failure that the control ACL was absent from DescribeACLs. That part now passes; the replay key filed here is a different, later assertion in the same check, and that issue does not carry it.

Traces: cloudformation__memorydb.deploy-memorydb-acl-naming-an-absent-user-rejected.

## Evidence
Expected (AWS, recorded): the CREATE_FAILED event row for the "Access" (AWS::MemoryDB::ACL) resource has ResourceStatusReason `Resource handler returned message: "User <absent-user> not found. (Service: MemoryDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)`, i.e. the parsed pair (masked message, code) == ('User <name> not found. (Service: MemoryDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest').

Actual (emulator): the same message with `HandlerErrorCode: NotFound`; parsed pair ('User <name> not found. (Service: MemoryDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'NotFound'). Replay output: `AssertionError: handler reason ('User <name> not found. (Service: MemoryDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'NotFound'), expected ('User <name> not found. (Service: MemoryDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest')` at check line 265 (`assert got == _REJECTED`).

Everything else in the scenario matched: the stack ended ROLLBACK_COMPLETE, there were no early-validation (VALIDATION_ERROR) rows, and the message body — including `Status Code: 400` — is byte-identical to AWS's once per-run ids are masked. The divergence is the HandlerErrorCode token alone. `<name>`, `<id>`, `<token>` and `<n>` are per-run values from the request/state, not literals.

## Steps to Reproduce
1. CreateStack with TemplateBody {"AWSTemplateFormatVersion":"2010-09-09","Resources":{"Access":{"Type":"AWS::MemoryDB::ACL","Properties":{"ACLName":"<acl>","UserNames":["<absent-user>"],"Tags":[{"Key":"sim2real-access","Value":"<acl>"}]}}}} where <absent-user> is a user name no MemoryDB User resource declares and CreateUser was never called for.
2. Poll DescribeStacks(StackName=<stack-id>) until ROLLBACK_COMPLETE.
3. Page DescribeStackEvents(StackName=<stack-id>) and take the single CREATE_FAILED row whose LogicalResourceId is "Access"; read its ResourceStatusReason.
4. Parse it against `^Resource handler returned message: "(?P<message>.*)" \(RequestToken: [0-9a-f-]+, HandlerErrorCode: (?P<code>[A-Za-z]+)\)$`: the emulator yields code `NotFound`, AWS yields `InvalidRequest`.

Or replay the single check id in trace_ids.
