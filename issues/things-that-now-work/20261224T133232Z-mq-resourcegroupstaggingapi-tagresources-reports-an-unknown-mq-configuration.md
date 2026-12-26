Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mq__resourcegroupstaggingapi.tag-resources-unknown-configuration-rejected-beside-tagged-own-configuration
Issue-Key: mq__resourcegroupstaggingapi.tag-resources-unknown-configuration-rejected-beside-tagged-own-configuration|run#16|AssertionError|assert got == (404, "NotFoundException", "Resource was not found"), f"failure entry {entry!r}"
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.mq#mq com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: 64a4fc73e0316c728fefd57eba2ea134be45314d

# mq__resourcegroupstaggingapi: TagResources reports an unknown MQ configuration in FailedResourcesMap as 400/BadRequestException with the emulator's own text instead of 404/NotFoundException/'Resource was not found'

> _Note: this issue was identified against the code base at commit `64a4fc73e0316c728fefd57eba2ea134be45314d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResources

## Description
Cause 1 of 1: the per-resource failure entry the Resource Groups Tagging API returns for an Amazon MQ ARN that does not exist carries the wrong status code, the wrong error code and the wrong message.

AWS: TagResources takes a ResourceARNList and reports per-ARN outcomes in FailedResourcesMap, each entry a FailureInfo with StatusCode, ErrorCode and ErrorMessage copied from the downstream service's refusal of that ARN. Amazon MQ refuses a syntactically valid ARN that names no existing resource with the not-found class — Smithy (services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json) models NotFoundException at httpError 404 alongside BadRequestException at 400 for the tag operations, and the recorded behavior for an unknown configuration ARN is HTTP 404, ErrorCode "NotFoundException", ErrorMessage exactly "Resource was not found". That message is entirely fixed text for this error class: it interpolates nothing from the request. So the required failure entry is {StatusCode: 404, ErrorCode: "NotFoundException", ErrorMessage: "Resource was not found"} — the ARN itself appears only as the map KEY, never inside the message.

Emulator: the entry keyed by the unknown ARN is {'StatusCode': 400, 'ErrorCode': 'BadRequestException', 'ErrorMessage': 'The resource name (ARN) [arn:aws:mq:<region>:<account>:configuration:c-<uuid>] does not exist'} — status 400 instead of 404, error code BadRequestException instead of NotFoundException, and a message of the emulator's own wording that additionally interpolates the ARN (the recorded ARN value itself is per-run and not the point; the template is wrong). The map keys are correct (only the unknown ARN failed), so the batch semantics work — just the failure classification does not. Root cause is shared with the sibling issue filed in this run for service mq (CreateTags/ListTags on a nonexistent ARN answer BadRequestException rather than NotFoundException), but it must be closed here too: TagResources must propagate the downstream status/code/message into FailureInfo unchanged, and the check that is grounded here only passes when the entry reads 404/NotFoundException/"Resource was not found".

Why: a client doing bulk tagging cannot distinguish an ARN that does not exist (safe to skip, resource gone or not yet created) from an ARN its request malformed (a caller bug to fix). Reconciliation loops keyed on ErrorCode == "NotFoundException" or StatusCode == 404 — the documented way to drop stale ARNs from a batch — never fire against the emulator and the batch is reported as a hard client error instead; text matching on "Resource was not found" never matches either.

Fix: the TagResources handler's per-ARN failure mapping (how the downstream service's refusal becomes a FailureInfo), together with the mq tagging handler's ARN-resolution path that produces the refusal — the not-found condition must surface as StatusCode 404 / ErrorCode NotFoundException / ErrorMessage "Resource was not found", not as the 400 BadRequestException used for malformed input.

Traces: behavioral check mq__resourcegroupstaggingapi.tag-resources-unknown-configuration-rejected-beside-tagged-own-configuration.

## Evidence
Check mq__resourcegroupstaggingapi.tag-resources-unknown-configuration-rejected-beside-tagged-own-configuration, check_mq__resourcegroupstaggingapi_tag_resources_unknown_configuration_rejected_beside_tagged_own_configuration.py line 99:
  assert got == (404, "NotFoundException", "Resource was not found"), f"failure entry {entry!r}"
  AssertionError: failure entry {'StatusCode': 400, 'ErrorCode': 'BadRequestException', 'ErrorMessage': 'The resource name (ARN) [arn:aws:mq:us-west-2:000000000000:configuration:c-7a62b731-94b8-4921-91f6-10f5164e8302] does not exist'}

Request: mq CreateConfiguration(Name=<unique>, EngineType=ACTIVEMQ, Tags={...}) to get a real configuration ARN, then
resourcegroupstaggingapi TagResources(ResourceARNList=[<own ARN>, <same prefix + c-<fresh uuid>>], Tags={"batch": <name>}).

Expected (AWS): FailedResourcesMap has exactly one key — the never-created ARN — whose FailureInfo is StatusCode 404, ErrorCode "NotFoundException", ErrorMessage "Resource was not found" (fixed text; the ARN appears only as the map key).
Actual (emulator): the key set is correct, but the FailureInfo is StatusCode 400, ErrorCode "BadRequestException", ErrorMessage "The resource name (ARN) [<the unknown ARN>] does not exist". The bracketed ARN and uuid above are this run's values, not part of the template.

The check never reached its later assertions (that MQ ListTags shows the batch tag on the existing configuration, that GetResources does not list the never-created ARN, and that mq ListTags on the unknown ARN is refused with NotFoundException/"Resource was not found"), so only the failure entry above is grounded here.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. mq CreateConfiguration(Name=<unique>, EngineType="ACTIVEMQ", Tags={"sim2real": <name>}) and keep the returned Arn (arn:aws:mq:<region>:<account>:configuration:c-...).
3. Build a second ARN with the same prefix and a fresh uuid, e.g. arn:aws:mq:<region>:<account>:configuration:c-<uuid4>, which was never created.
4. Call resourcegroupstaggingapi TagResources(ResourceARNList=[<real ARN>, <unknown ARN>], Tags={"batch": <name>}).
5. Inspect FailedResourcesMap[<unknown ARN>]: expect {StatusCode: 404, ErrorCode: "NotFoundException", ErrorMessage: "Resource was not found"}; the emulator returns {StatusCode: 400, ErrorCode: "BadRequestException", ErrorMessage: "The resource name (ARN) [<unknown ARN>] does not exist"}.
6. Also call mq ListTags(ResourceArn=<unknown ARN>) directly — it must be refused with NotFoundException / "Resource was not found" (same classification, filed for service mq in the sibling issue from this run).
