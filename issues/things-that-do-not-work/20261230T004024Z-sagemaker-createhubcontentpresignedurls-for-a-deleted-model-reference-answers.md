Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.hub-presigned-urls-for-deleted-reference-rejected
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.hub-presigned-urls-for-deleted-reference-rejected|run#20|AssertionError|assert (code, masked) == (
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 2c35c59fc076429ec0074ea5e9e873fb0dad82b2

# sagemaker CreateHubContentPresignedUrls for a deleted model reference answers ResourceNotFound with the bare content name instead of ValidationException naming the hub-content ARN

> _Note: this issue was identified against the code base at commit `2c35c59fc076429ec0074ea5e9e873fb0dad82b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHubContentPresignedUrls

## Description
ONE net-new cause on the sagemaker service, grounded in one failing behavioral check that is marked neither ALREADY FILED nor OWNED by any open issue.

Related open issue (named here, it does not cover this check): 20261229T170722Z-sagemaker-createhubcontentpresignedurls-not-found-refusal-answers-the-wrong.md describes the same emulator defect from the WIRE corpus (fixtures sagemaker-hub-content-reference-errors#task#3 / -lifecycle#task#5). It carries no behavioral replay key, so the check below is not re-replayed by closing it; a fixer closing that issue should re-replay this check too.

=== Cause 1 of 1: the hub-content not-found refusal of CreateHubContentPresignedUrls is classified ResourceNotFound and names the content by bare name, where AWS answers ValidationException naming the full hub-content ARN ===
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) models CreateHubContentPresignedUrls with required HubName (HubNameOrArn), HubContentType (enum) and HubContentName (@length 0..63, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$), optional HubContentVersion/AccessConfig/MaxResults(@range 1..100)/NextToken, and required output AuthorizedUrlConfigs; it declares NO modelled errors (errors: []), so the refusal is recorded behavior only. Recorded AWS behavior: once a ModelReference has been removed from its private hub with DeleteHubContentReference (and DescribeHubContent for it answers ResourceNotFound), CreateHubContentPresignedUrls for that same HubName/HubContentType/HubContentName is refused HTTP 400 with error code ValidationException and the message 'Hub content with name <hub-content-arn> does not exist.' — fixed text `Hub content with name ` + ` does not exist.` wrapped around ONE variable: the fully-qualified hub-content ARN of the form arn:<partition>:sagemaker:<region>:<account>:hub-content/<HubName>/<HubContentType>/<HubContentName>. The ARN FORM is the requirement; the account, Region, hub name and content name of any single run are request/state values filling it.
Emulator: the same call is refused with error code 'ResourceNotFound' and message 'Hub content with name <HubContentName> does not exist.' — the sentence's fixed text matches but its variable is the bare content name, and the error class is the generic ResourceNotFound used elsewhere on the hub surface rather than ValidationException.
Why: SDK clients dispatch on the error type. Against AWS a caller wraps the presign call in a ValidationException handler (or matches the modelled variant in a typed SDK); against the emulator the call raises ResourceNotFound, so that handler does not fire and the error escapes as an unknown/other error — retry, fallback and "re-create the reference then presign again" logic all take the wrong branch. The degraded message also drops the hub and content type, so two different content types or two hubs with the same content name produce an identical, unattributable sentence.
Fix: the CreateHubContentPresignedUrls handler's hub-content lookup — classify the not-found outcome as ValidationException and render the resolved hub-content ARN, not the raw HubContentName, into the message template. The lookup is likely shared with sibling hub-content operations; fix the shared lookup, not the single call site.
Traces: sagemaker.hub-presigned-urls-for-deleted-reference-rejected.

## Evidence
Behavioral replay against the booted emulator (569/644 checks passed; this check is listed under '### sagemaker' with no ALREADY FILED / OWNED marker).

[mismatch] sagemaker.hub-presigned-urls-for-deleted-reference-rejected
  check_sagemaker_hub_presigned_urls_for_deleted_reference_rejected.py:128
  assert (code, masked) == ("ValidationException", "Hub content with name <model-reference-arn> does not exist.")
  AssertionError: presigned URLs for the deleted reference were refused with 'ResourceNotFound', 'Hub content with name sim2real-behav-delref-<suffix> does not exist.'

The check masks any hub-content ARN of the form arn:aws[a-z-]*:sagemaker:<region>:<12-digit account>:hub-content/<hub>/ModelReference/<name> in the message to the literal '<model-reference-arn>' before comparing, so the requirement is the ARN FORM in that slot, not any recorded account/Region/name. The emulator's message survives the mask unchanged, showing it contains a bare name and no ARN at all.

Everything up to the divergence agrees with AWS: CreateHub reaches HubStatus InService, CreateHubContentReference reaches HubContentStatus Available, CreateHubContentPresignedUrls on the live reference returns a non-empty AuthorizedUrlConfigs, DeleteHubContentReference succeeds and DescribeHubContent for the reference then answers ResourceNotFound. Only the presign refusal after the delete diverges.

Expected status 400 / error ValidationException; observed error ResourceNotFound. Message anatomy: fixed text `Hub content with name ` … ` does not exist.`; variable = the hub-content ARN arn:<partition>:sagemaker:<region>:<account>:hub-content/<HubName>/<HubContentType>/<HubContentName>.

Smithy: CreateHubContentPresignedUrls declares errors: [] — the classification and wording come from recorded behavior.

## Steps to Reproduce
Against the booted emulator with a sagemaker SDK client:
1. CreateHub(HubName=<hub>, HubDescription='Hub whose reference is removed'); poll DescribeHub until HubStatus == 'InService'.
2. CreateHubContentReference(HubName=<hub>, SageMakerPublicHubContentArn='arn:aws:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/autogluon-classification-ensemble', HubContentName=<ref>); poll DescribeHubContent(HubName=<hub>, HubContentType='ModelReference', HubContentName=<ref>) until HubContentStatus == 'Available'.
3. CreateHubContentPresignedUrls(HubName=<hub>, HubContentType='ModelReference', HubContentName=<ref>) — succeeds with a non-empty AuthorizedUrlConfigs.
4. DeleteHubContentReference(HubName=<hub>, HubContentType='ModelReference', HubContentName=<ref>); poll DescribeHubContent for it until it raises ResourceNotFound.
5. Repeat the CreateHubContentPresignedUrls call of step 3.
   Expected: HTTP 400, error code ValidationException, message 'Hub content with name arn:aws:sagemaker:<region>:<account>:hub-content/<hub>/ModelReference/<ref> does not exist.'
   Observed: error code ResourceNotFound, message 'Hub content with name <ref> does not exist.' (bare name, no ARN).
6. In an SDK that models errors, catch ValidationException around step 5: it does not match and the error surfaces as unknown/other.
