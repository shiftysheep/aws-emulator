Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resourcegroupstaggingapi__sagemaker.tagging-api-tags-and-untags-reach-sagemaker-list-tags resourcegroupstaggingapi__sagemaker.tag-resources-for-an-uncreated-experiment-rejected-beside-a-tagged-one
Issue-Key: resourcegroupstaggingapi__sagemaker.tagging-api-tags-and-untags-reach-sagemaker-list-tags|_settle#14|AssertionError|raise AssertionError(f"{what} did not settle in {budget:.0f}s; last read {got!r}")
Issue-Key: resourcegroupstaggingapi__sagemaker.tag-resources-for-an-uncreated-experiment-rejected-beside-a-tagged-one|run#16|AssertionError|assert sorted(failed) == [absent_arn], f"FailedResourcesMap named {sorted(failed)!r}"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126 com.amazonaws.sagemaker#SageMaker
Issue-Commit: 1781c76032057eb3a60d0d91d8df0dd6352207a2

# resourcegroupstaggingapi__sagemaker: 2 net-new causes — TagResources/UntagResources never reach the SageMaker resource, and a never-created resource is not reported in FailedResourcesMap

> _Note: this issue was identified against the code base at commit `1781c76032057eb3a60d0d91d8df0dd6352207a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResources

## Description
2 net-new causes in the Resource Groups Tagging API's cross-service path to SageMaker. Both are reached with a SageMaker experiment ARN; in both the HTTP status is 200 and the response shape is well formed — what diverges is that the call changes nothing and reports nothing.

Cause 1 of 2: TagResources (and UntagResources) report success but the tags never land on the named SageMaker resource. Failing check: resourcegroupstaggingapi__sagemaker.tagging-api-tags-and-untags-reach-sagemaker-list-tags.
AWS: Smithy (services/service-com-amazonaws-resourcegroupstaggingapi-resourcegroupstaggingapi-20170126/smithy-model/...json): TagResources takes ResourceARNList (required, 1..20) and Tags (required TagMap, 1..50) and returns FailedResourcesMap; UntagResources takes ResourceARNList and TagKeys and returns the same. An ARN absent from FailedResourcesMap means the tagging SUCCEEDED for it, which is recorded behavior: after TagResources on a SageMaker experiment ARN with an EMPTY FailedResourcesMap, SageMaker's own ListTags(ResourceArn=<that ARN>) reports the resource's pre-existing tags PLUS exactly the submitted key/value pairs, and GetResources filtered on the new tag key/value lists that ARN. After UntagResources(TagKeys=[<key>]) with an empty FailedResourcesMap, ListTags no longer reports that key (the others are untouched) and GetResources on the removed key/value no longer lists the ARN while the kept key still does.
Emulator: TagResources answers 200 with FailedResourcesMap {} — the success contract — but SageMaker ListTags on the same ARN still reports ONLY the tag the experiment was created with; the submitted keys never appear, for 30 s of polling. The write is silently dropped.
Why: this is a cross-service write that reports success and does nothing. A client that tags fleets of resources through the tagging API (cost allocation, access control through tag conditions, tag-based resource discovery) is told every ARN succeeded while the resources are untagged; every later read — ListTags, GetResources, tag-condition authorization — sees the old state, and the client has no error to retry on.
Fix: TagResources and UntagResources must apply the tag mutation to the owning service's resource state rather than to a tagging-API-local store: the handler must resolve each ARN to its service resource (here, the SageMaker experiment) and write/remove the tags where that service's ListTags reads them, so a resource reported absent from FailedResourcesMap really carries the submitted tags.

Cause 2 of 2: TagResources does not report a never-created resource in FailedResourcesMap. Failing check: resourcegroupstaggingapi__sagemaker.tag-resources-for-an-uncreated-experiment-rejected-beside-a-tagged-one.
AWS: Smithy: TagResources is a partial-success operation — FailedResourcesMap maps each ARN that could not be tagged to a FailureInfo, and the operation itself still answers HTTP 200. Recorded behavior: with ResourceARNList naming one existing SageMaker experiment and one that was never created, the existing one is tagged and the other appears in FailedResourcesMap under its own ARN with StatusCode 400, ErrorCode 'ValidationException' and ErrorMessage `Experiment '<experiment arn>' does not exist.` — fixed text is "Experiment '" ... "' does not exist.", the variable part is the experiment ARN from the request, and it is the same sentence SageMaker's own DescribeExperiment returns for that name. Once that experiment is created, the identical TagResources call returns an EMPTY FailedResourcesMap and both resources carry the tags.
Emulator: FailedResourcesMap comes back EMPTY for the call that names the never-created experiment — the failure is neither reported nor distinguishable from a success.
Why: FailedResourcesMap is the ONLY per-resource error channel a partial-success tagging call has; the operation returns 200 regardless. A client that tags a batch and inspects the map to retry or alert on the failures is told the whole batch succeeded, so a typo'd or deleted ARN is silently skipped forever.
Fix: TagResources must resolve every ARN in ResourceARNList against the owning service's state and, for an ARN that names no existing resource, add an entry keyed by that ARN with StatusCode 400, ErrorCode 'ValidationException' and the owning service's own not-found sentence, while still tagging the resources that do exist and answering 200.

Traces: the two failing checks listed in trace_ids.

## Evidence
Cause 1 — check resourcegroupstaggingapi__sagemaker.tagging-api-tags-and-untags-reach-sagemaker-list-tags (check line 89, settle helper line 40):
  TagResources(ResourceARNList=[<experiment arn>], Tags={'sim2real-stage': <value>, 'team': <value>}) answered FailedResourcesMap {} (asserted at line 627 and passed), then:
  AssertionError: "SageMaker ListTags after TagResources did not settle in 30s; last read {'sim2real': 'tagging-api-tags-and-untags-reach-sagemaker-list-tags'}".
  Expected: ListTags reports the creation tag PLUS both submitted keys. Actual: only the creation tag, unchanged. The specific tag keys/values are per-run; the requirement is that the submitted pairs appear at all.

Cause 2 — check resourcegroupstaggingapi__sagemaker.tag-resources-for-an-uncreated-experiment-rejected-beside-a-tagged-one (check line 88):
  TagResources(ResourceARNList=[<existing experiment arn>, <never-created experiment arn>], Tags={'sim2real-batch': 'first', 'owner': 'ranking'}):
  expected FailedResourcesMap keys: [<never-created experiment arn>], with that entry = {'StatusCode': 400, 'ErrorCode': 'ValidationException', 'ErrorMessage': "Experiment '<that arn>' does not exist."}
  actual:   AssertionError: "FailedResourcesMap named []" — the map is empty.
  The check had already confirmed SageMaker DescribeExperiment on the absent name answers ResourceNotFound with that same sentence, so the wording is available to the tagging path. The ARN is the message's only variable part.

## Steps to Reproduce
Cause 1:
1. CreateExperiment(ExperimentName=<name>, Tags=[{'Key': 'sim2real', 'Value': <v>}]) and keep the ExperimentArn.
2. Call resourcegroupstaggingapi TagResources(ResourceARNList=[<that arn>], Tags={'sim2real-stage': <v1>, 'team': <v2>}); it answers 200 with FailedResourcesMap {}.
3. Call sagemaker ListTags(ResourceArn=<that arn>): AWS reports the creation tag plus both new keys; the emulator reports only the creation tag, indefinitely.
4. Call GetResources filtered on {'Key': 'sim2real-stage', 'Values': [<v1>]}: AWS lists the experiment ARN.
5. Call UntagResources(ResourceARNList=[<that arn>], TagKeys=['sim2real-stage']) and re-read ListTags and GetResources: AWS drops that key only; the emulator's state never changed in the first place.

Cause 2:
1. CreateExperiment(ExperimentName=<present>, Tags=[...]) and keep its ARN; compose the ARN of a second experiment name that is never created (arn:aws:sagemaker:<region>:<account>:experiment/<absent>).
2. Confirm sagemaker DescribeExperiment(ExperimentName=<absent>) answers ResourceNotFound "Experiment '<absent arn>' does not exist."
3. Call TagResources(ResourceARNList=[<present arn>, <absent arn>], Tags={'sim2real-batch': 'first', 'owner': 'ranking'}).
4. Inspect FailedResourcesMap: AWS holds exactly one entry, keyed by <absent arn>, = {'StatusCode': 400, 'ErrorCode': 'ValidationException', 'ErrorMessage': "Experiment '<absent arn>' does not exist."}; the emulator returns {}.
5. CreateExperiment(ExperimentName=<absent>) and re-send the identical TagResources call: FailedResourcesMap must now be empty and both experiments must carry the tags.
