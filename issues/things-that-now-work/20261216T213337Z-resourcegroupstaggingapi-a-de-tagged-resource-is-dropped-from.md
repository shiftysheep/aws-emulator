Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resourcegroupstaggingapi.get-resources-skips-never-tagged-but-lists-detagged-queue resourcegroupstaggingapi.tag-resources-on-http-api-reaches-its-native-tags resourcegroupstaggingapi.tag-resources-reaches-mediaconvert-queue-native-tags resourcegroupstaggingapi.get-resources-resource-arn-list-with-page-size-rejected
Issue-Shape-Id: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Key: resourcegroupstaggingapi.get-resources-skips-never-tagged-but-lists-detagged-queue|_settle#18|AssertionError|raise AssertionError(f"{what} never settled within {cap:.0f}s; last answer {last!r}")
Issue-Key: resourcegroupstaggingapi.tag-resources-on-http-api-reaches-its-native-tags|_wait_for#14|AssertionError|raise AssertionError(f"{what} did not hold within {budget_s:.0f}s; last read {value!r}")
Issue-Key: resourcegroupstaggingapi.tag-resources-reaches-mediaconvert-queue-native-tags|_settle#16|AssertionError|raise AssertionError(f"{what} never settled within {cap:.0f}s; last answer {last!r}")
Issue-Key: resourcegroupstaggingapi.get-resources-resource-arn-list-with-page-size-rejected|run#11|AssertionError|assert got == ("InvalidParameterException", "Page size is not supported with ResourceARNList."), (
Issue-Finder-Service: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Trace-Services: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: f5b2b13e2ee51cd66d3e5b80b367ed1e0dfc83c1

# resourcegroupstaggingapi: a de-tagged resource is dropped from GetResources, TagResources never reaches apigatewayv2 or MediaConvert native tags, and the ResourceARNList+ResourcesPerPage refusal is re-worded (4 causes)

> _Note: this issue was identified against the code base at commit `f5b2b13e2ee51cd66d3e5b80b367ed1e0dfc83c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources

## Description
Four net-new causes in the Resource Groups Tagging API itself.

Cause 1 of 4: a resource whose tags were all removed stops being listed by GetResources, instead of staying listed with an empty tag set.
AWS: Smithy: GetResources returns ResourceTagMappingList of ResourceTagMapping{ResourceARN, Tags, ComplianceDetails}; Tags is an unconstrained list, so an empty list is a legal mapping. Recorded behavior (API_GetResources): a resource that was NEVER tagged is absent from both an ARN-list query and a type-filter query, but one that was tagged and then had its last tag removed REMAINS listed, with Tags == [] — by ARN list and by ResourceTypeFilters alike.
Emulator: after rgt:UntagResources removes the only tag from an SQS queue (SQS's own ListQueueTags confirms the removal), GetResources(ResourceARNList=[that queue]) returns an empty ResourceTagMappingList and keeps returning it for 30 s. Replay: AssertionError: "the de-tagged queue in an ARN-list query never settled within 30s; last answer {}".
Why: a client that uses GetResources to audit tag coverage cannot distinguish "never tagged" from "tagged and then emptied", and an ARN-list lookup of a known resource returns nothing at all, which clients read as "resource gone".
Fix: the resourcegroupstaggingapi GetResources handler/state — keep the tagging-index entry for a resource once it has been tagged and serve it with Tags == [], rather than deleting the entry when its last key is removed.
Traces: resourcegroupstaggingapi.get-resources-skips-never-tagged-but-lists-detagged-queue

Cause 2 of 4: TagResources on an API Gateway v2 HTTP API ARN reports success but the tag never appears in the API's own tags.
AWS: Smithy: TagResources returns FailedResourcesMap; an ARN absent from that map was tagged. Recorded behavior (API_TagResources): rgt:TagResources on arn:aws:apigateway:<region>::/apis/<api-id> with FailedResourcesMap == {} is followed by apigatewayv2:GetTags on the same ARN returning the create-time tag plus the new key/value, by GetResources listing the API under the new key with both tags, and — after rgt:UntagResources — by GetTags holding only the create-time tag and GetResources no longer listing the API.
Emulator: TagResources reports no failures, yet apigatewayv2:GetTags keeps returning only the create-time tag for the full budget. Replay: AssertionError: "the API's own tags showing the new key did not hold within 30s; last read {'sim2real': 'tag-resources-on-http-api-reaches-its-native-tags'}".
Why: the Tagging API acknowledges a write that the owning service never sees, so the two tag views disagree permanently; anything that reads tags through apigatewayv2 (console, IaC drift detection, tag-based authorization) does not see a tag the client was told it applied.
Fix: the resourcegroupstaggingapi TagResources/UntagResources handler and tag state for apigateway ARNs — the write must land in the same tag store apigatewayv2:GetTags reads, not only in the tagging index.
Traces: resourcegroupstaggingapi.tag-resources-on-http-api-reaches-its-native-tags

Cause 3 of 4: the same divergence for an Elemental MediaConvert queue ARN.
AWS: recorded behavior (API_TagResources): rgt:TagResources naming a MediaConvert queue ARN and an SQS queue ARN returns FailedResourcesMap == {}, and mediaconvert:ListTagsForResource then reports ResourceTags.Tags holding the create-time tag plus the added key; a GetResources key query matches both ARNs; after rgt:UntagResources on the MediaConvert ARN, ListTagsForResource holds only the create-time tag and the key query matches the SQS queue alone.
Emulator: TagResources reports no failures, but mediaconvert:ListTagsForResource never shows the key. Replay: AssertionError: "MediaConvert's own tag list never settled within 30s; last answer {'sim2real': 'tag-resources-reaches-mediaconvert-queue-native-tags'}".
Why: as Cause 2 — an acknowledged tag write is invisible to the owning service, so the authoritative tag set of the MediaConvert queue is wrong.
Fix: as Cause 2, for mediaconvert queue ARNs.
Traces: resourcegroupstaggingapi.tag-resources-reaches-mediaconvert-queue-native-tags

Cause 4 of 4: GetResources refuses ResourceARNList together with ResourcesPerPage with the right class but the wrong message.
AWS: Smithy: GetResources accepts both ResourceARNList (length 1..100) and ResourcesPerPage, and models InvalidParameterException (client, 400); the combination is refused. Recorded behavior: the refusal is InvalidParameterException with the message "Page size is not supported with ResourceARNList." — the whole sentence is fixed text, with no value from the request in it.
Emulator: the same request is refused InvalidParameterException with the message "ResourcesPerPage is not allowed when providing a ResourceARNList." Replay: AssertionError: ResourceARNList with ResourcesPerPage=10 was answered ('InvalidParameterException', 'ResourcesPerPage is not allowed when providing a ResourceARNList.'), expected InvalidParameterException 'Page size is not supported with ResourceARNList.'
Why: the error class is right, so only the operator-facing and log-matching text is wrong; clients that assert on or parse AWS's sentence (tests, runbooks, log alarms) do not match.
Fix: the message text in the resourcegroupstaggingapi GetResources input validation.
Traces: resourcegroupstaggingapi.get-resources-resource-arn-list-with-page-size-rejected

## Evidence
Cause 1 — expected: create an SQS queue with no tags (bare) and one with sim2real=<check>; GetResources(ResourceARNList=[bare, tagged]) returns the tagged queue only; after rgt:TagResources then rgt:UntagResources removes the bare queue's only key, GetResources(ResourceARNList=[bare]) returns {bare: {}} and an ec2-style type query (ResourceTypeFilters=["sqs"]) returns {bare: {}, tagged: {sim2real: <check>}}.
Actual: SQS ListQueueTags shows {} as expected, but GetResources returns an empty ResourceTagMappingList for the de-tagged queue.
  AssertionError: the de-tagged queue in an ARN-list query never settled within 30s; last answer {}

Cause 2 — expected: apigatewayv2:GetTags(api arn) == {sim2real: <check>, <new key>: billing-team} after TagResources returned FailedResourcesMap == {}.
Actual: last read {'sim2real': 'tag-resources-on-http-api-reaches-its-native-tags'} — the new key never arrives.
  AssertionError: the API's own tags showing the new key did not hold within 30s

Cause 3 — expected: mediaconvert:ListTagsForResource(Arn)['ResourceTags']['Tags'] == {sim2real: <check>, <new key>: encode} after TagResources returned FailedResourcesMap == {}.
Actual: last answer {'sim2real': 'tag-resources-reaches-mediaconvert-queue-native-tags'}.
  AssertionError: MediaConvert's own tag list never settled within 30s

Cause 4 — expected: GetResources(ResourceARNList=[queue arn], ResourcesPerPage=10) -> 400 InvalidParameterException, message "Page size is not supported with ResourceARNList." (entirely fixed text).
Actual: 400 InvalidParameterException, message "ResourcesPerPage is not allowed when providing a ResourceARNList."

## Steps to Reproduce
Cause 1:
1. sqs:CreateQueue twice — one with no tags (bare), one with tags={sim2real: <check>}.
2. rgt:GetResources(ResourceARNList=[bare arn, tagged arn]) -> only the tagged queue.
3. rgt:TagResources(ResourceARNList=[bare arn], Tags={<key>: brief}), then rgt:UntagResources(ResourceARNList=[bare arn], TagKeys=[<key>]).
4. Poll rgt:GetResources(ResourceARNList=[bare arn]): AWS returns the queue with Tags == []; the emulator returns nothing.
Replay: resourcegroupstaggingapi.get-resources-skips-never-tagged-but-lists-detagged-queue

Cause 2:
1. apigatewayv2:CreateApi(ProtocolType=HTTP, Tags={sim2real: <check>}); api_arn = arn:aws:apigateway:<region>::/apis/<api-id>.
2. rgt:TagResources(ResourceARNList=[api_arn], Tags={<key>: billing-team}) -> FailedResourcesMap {}.
3. Poll apigatewayv2:GetTags(ResourceArn=api_arn): the new key never appears.
Replay: resourcegroupstaggingapi.tag-resources-on-http-api-reaches-its-native-tags

Cause 3:
1. mediaconvert:CreateQueue(Name, Tags={sim2real: <check>}); also create an SQS queue with the same tag.
2. rgt:TagResources(ResourceARNList=[mc arn, sqs arn], Tags={<key>: encode}) -> FailedResourcesMap {}.
3. Poll mediaconvert:ListTagsForResource(Arn=mc arn): the new key never appears.
Replay: resourcegroupstaggingapi.tag-resources-reaches-mediaconvert-queue-native-tags

Cause 4:
1. sqs:CreateQueue with two tags; read its QueueArn.
2. rgt:GetResources(ResourceARNList=[queue arn]) succeeds.
3. rgt:GetResources(ResourceARNList=[queue arn], ResourcesPerPage=10) and read Error.Message.
Replay: resourcegroupstaggingapi.get-resources-resource-arn-list-with-page-size-rejected
