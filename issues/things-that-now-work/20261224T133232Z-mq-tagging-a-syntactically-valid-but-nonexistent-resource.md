Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mq.create-tags-nonexistent-resource-rejected
Issue-Shape-Id: com.amazonaws.mq#mq
Issue-Key: mq.create-tags-nonexistent-resource-rejected|run#6|AssertionError|assert code == "NotFoundException", code
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.mq#mq
Issue-Commit: 64a4fc73e0316c728fefd57eba2ea134be45314d

# mq: tagging a syntactically valid but nonexistent resource ARN is refused 400 BadRequestException instead of 404 NotFoundException 'Resource was not found'

> _Note: this issue was identified against the code base at commit `64a4fc73e0316c728fefd57eba2ea134be45314d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTags

## Description
Cause 1 of 1: Amazon MQ's tag operations classify an unknown-but-well-formed resource ARN as a NOT-FOUND condition; the emulator classifies it as a BAD REQUEST.

AWS: Smithy (services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json) models CreateTags as POST /v1/tags/{ResourceArn} (ResourceArn an @required httpLabel, success code 204) with errors BadRequestException (400), ForbiddenException (403), NotFoundException (404) and InternalServerErrorException (500). The model therefore distinguishes a malformed/invalid request from a resource that does not exist, and the recorded behavior for a syntactically valid ARN of a configuration that was never created is the not-found class: HTTP 404, error code NotFoundException, message exactly "Resource was not found". That message is entirely FIXED text for this error class — it interpolates nothing from the request (no ARN, no id, no account), so the whole string is the requirement. The same classification governs the companion read, ListTags on an unknown ARN (404 / NotFoundException / "Resource was not found").

Emulator: CreateTags on `arn:aws:mq:<region>:<account>:configuration:c-<nonexistent>` is refused with error code BadRequestException (HTTP 400) instead of NotFoundException (HTTP 404); the check asserts the code first and stops at `assert code == "NotFoundException"` with `AssertionError: BadRequestException`. The emulator's companion message for the same condition, as seen on the cross-service path (see the sibling issue filed in this run for mq__resourcegroupstaggingapi), is "The resource name (ARN) [<arn>] does not exist" — the emulator's own wording, where AWS emits the fixed text "Resource was not found". So all three requirements diverge: status (400 vs 404), error code (BadRequestException vs NotFoundException) and message.

Why: a client cannot tell "this resource does not exist" from "this request is invalid". Tag-reconciliation and cleanup code that treats NotFoundException as "already gone" (idempotent teardown — exactly what the behavioral harness's own `_teardown` helper does) instead propagates a BadRequestException and fails; retry/validation code that treats BadRequestException as a permanent caller bug will refuse to retry a resource that is merely not created yet, and error-text matching against "Resource was not found" never matches. The positive control in the same check (tagging a real configuration, then ListTags) is unaffected — only the refusal class is wrong, so the defect is silent until a caller hits a missing resource.

Fix: the mq tagging handler's resource-ARN resolution shared by CreateTags/DeleteTags/ListTags — when the ARN parses but names no existing broker/configuration in state, emit NotFoundException (404) with the fixed message "Resource was not found" rather than falling through to the BadRequestException path used for malformed input. Note this is NOT covered by the open issue 20261103T045546Z-mq-refuses-invalid-requests-with-the-wrong-status.md: that bundle's eight causes are DescribeBroker/ListBrokers/UpdateConfiguration/DescribeConfigurationRevision/CreateBroker validation, and none of them touches the tagging operations' not-found classification. 20261112T040505Z-mq-tag-mutations-omit-the-content-length-header.md concerns the 204 success response's headers, not the refusal class.

Traces: behavioral check mq.create-tags-nonexistent-resource-rejected.

## Evidence
Check mq.create-tags-nonexistent-resource-rejected, check_mq_create_tags_nonexistent_resource_rejected.py line 31:
  assert code == "NotFoundException", code
  AssertionError: BadRequestException

Request: CreateTags (POST /v1/tags/{ResourceArn}) with ResourceArn = arn:aws:mq:<region>:<account>:configuration:c-nonexistent-<unique> and Tags={"k": "v"}.

Expected (AWS): HTTP 404, Error.Code "NotFoundException", Error.Message "Resource was not found" (fixed text, no interpolated values).
Actual (emulator): HTTP 400, Error.Code "BadRequestException" (the check stops on the code before asserting the message; on the cross-service path the emulator's message for the same condition is "The resource name (ARN) [<arn>] does not exist").

Positive control in the same check passes: CreateTags on a real configuration ARN succeeds and ListTags returns {"k": "v"}.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. sts:GetCallerIdentity to obtain the account id, then build a well-formed but never-created ARN: arn:aws:mq:<region>:<account>:configuration:c-nonexistent-<random>.
3. Call mq CreateTags(ResourceArn=<that ARN>, Tags={"k": "v"}) (POST /v1/tags/{ResourceArn}).
4. Observe the refusal: expect HTTP 404 with Error.Code NotFoundException and Error.Message exactly "Resource was not found"; the emulator answers HTTP 400 with Error.Code BadRequestException.
5. Repeat with mq ListTags(ResourceArn=<that ARN>) — same not-found classification is required (404 / NotFoundException / "Resource was not found").
6. Control: create a configuration (CreateConfiguration EngineType=ACTIVEMQ) and CreateTags against its real ARN — this succeeds and ListTags echoes the tag, so only the missing-resource refusal diverges.
