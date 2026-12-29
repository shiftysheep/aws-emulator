Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mq.deleted-configuration-tags-refused
Issue-Shape-Id: com.amazonaws.mq#mq
Issue-Key: mq.deleted-configuration-tags-refused|run#18|AssertionError|assert added == want, f"CreateTags on the deleted configuration answered {added[:2]!r}"
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.mq#mq
Issue-Commit: 047ed81c1199098d80d67efa0705e28a7bc96b15

# mq: tag mutations on a deleted configuration's ARN are refused 404 NotFoundException instead of 400 BadRequestException naming the ARN

> _Note: this issue was identified against the code base at commit `047ed81c1199098d80d67efa0705e28a7bc96b15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTags

## Description
Cause 1 of 1: the MQ tagging surface classifies an ARN that names no live resource as a resource-not-found, instead of as the bad-ARN refusal AWS serves for tag operations. Failing check id: mq.deleted-configuration-tags-refused.

AWS: MQ's tagging operations are bound to /v1/tags/{ResourceArn} (Smithy: CreateTags POST /v1/tags/{ResourceArn} code 204; DeleteTags DELETE /v1/tags/{ResourceArn} code 204; ListTags GET /v1/tags/{ResourceArn} code 200 — all four model BadRequestException (httpError 400), ForbiddenException (403), NotFoundException (404) and InternalServerErrorException (500)). Recorded behavior: after DeleteConfiguration, the configuration's own read is refused 404 NotFoundException with the message "Configuration ID [<configuration-id>] can't be found. Make sure it exists.", but the TAG operations on that same ARN are refused 400 BadRequestException with the message "The resource name (ARN) [<resource-arn>] does not exist" — the ARN-shaped surface reports a dangling ARN as a bad request, not as a missing resource. In that message the fixed text is "The resource name (ARN) [" ... "] does not exist"; the only variable part is the ARN, taken verbatim from the request's ResourceArn path label. The configuration-not-found message's fixed text is "Configuration ID [" ... "] can't be found. Make sure it exists." with the configuration id taken from the request. Recorded behavior also has ListTags on that dangling ARN answer 200 with an empty tag map rather than refusing.

Emulator: CreateTags on the deleted configuration's ARN answers (404, 'NotFoundException') — both the HTTP status and the error code diverge, and with them the message, which is the configuration-not-found sentence rather than the ARN sentence. The check asserts the same contract for DeleteTags and for ListTags(=> {}) immediately after; it aborted on CreateTags, so those two are unverified but share this one root cause (one ARN-resolution path behind all three).

Why: a client that distinguishes "this ARN is not a resource of mine" (400 BadRequestException, non-retryable, a request defect) from "the resource is gone" (404 NotFoundException) branches the wrong way. Tag-reconciling tooling that treats NotFoundException as a signal to recreate-then-retag, or that retries 404s, will loop or mis-report; error handlers keyed on BadRequestException never fire.

Fix: the mq CreateTags/DeleteTags/ListTags handlers' ResourceArn resolution — a syntactically valid ARN that resolves to no live resource must produce BadRequestException/400 with the ARN sentence for the two mutations, and an empty Tags map with 200 for ListTags, rather than being funnelled through the per-resource NotFoundException used by DescribeConfiguration. Note the open issue 20261103T045546Z-mq-refuses-invalid-requests-with-the-wrong-status.md covers other mq refusal divergences; it does not carry this check's replay key and does not cover the tag-ARN path.

Traces: mq.deleted-configuration-tags-refused (assertion: "CreateTags on the deleted configuration answered (404, 'NotFoundException')").

## Evidence
Expected (AWS, as recorded): CreateTags(ResourceArn=<deleted configuration ARN>, Tags={...}) -> HTTP 400, Error.Code "BadRequestException", Error.Message "The resource name (ARN) [<resource-arn>] does not exist"; DeleteTags on the same ARN -> the identical 400/BadRequestException/same message; ListTags on the same ARN -> HTTP 200 with Tags = {}.
Actual (emulator): CreateTags(ResourceArn=<deleted configuration ARN>) -> HTTP 404, Error.Code "NotFoundException" (the configuration-not-found refusal), so the check's tuple comparison fails: "CreateTags on the deleted configuration answered (404, 'NotFoundException')".
Context that did pass in the same check: CreateConfiguration returns a c-<uuid> Id and an arn:<partition>:mq:<region>:<account>:configuration:<id> ARN; CreateTags/ListTags on the LIVE configuration work; DescribeConfiguration after DeleteConfiguration correctly answers 404 NotFoundException with "Configuration ID [<id>] can't be found. Make sure it exists." — so only the tag-operation ARN path diverges.

## Steps to Reproduce
1. mq.create_configuration(EngineType="ACTIVEMQ", Name=<unique>, Tags={"stage":"review"}) -> note Id and Arn.
2. mq.create_tags(ResourceArn=<Arn>, Tags={"tier":"live"}); mq.list_tags(ResourceArn=<Arn>) -> both succeed.
3. mq.delete_configuration(ConfigurationId=<Id>).
4. mq.create_tags(ResourceArn=<Arn>, Tags={"late":"added"}) -> observe HTTP 404 / NotFoundException instead of HTTP 400 / BadRequestException with "The resource name (ARN) [<Arn>] does not exist".
5. Also check mq.delete_tags(ResourceArn=<Arn>, TagKeys=["stage"]) (same 400 refusal expected) and mq.list_tags(ResourceArn=<Arn>) (expected 200 with an empty Tags map).
Replay: behavioral check mq.deleted-configuration-tags-refused.
