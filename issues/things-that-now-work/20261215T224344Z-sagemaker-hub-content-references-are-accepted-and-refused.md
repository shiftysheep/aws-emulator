Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-hub-and-hub-content-lifecycle
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-hub-and-hub-content-lifecycle sagemaker-hub-content-reference-errors sagemaker-hub-content-reference-lifecycle sagemaker-hub-content-version-resolution sagemaker-hub-model-reference-listing
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateHubContentReference|4xx->2xx|$.__type
Issue-Key: sagemaker|CreateHubContentReference|4xx->2xx|$.message
Issue-Key: sagemaker|CreateHubContentReference|4xx->2xx|status
Issue-Key: sagemaker|DeleteHubContentReference|4xx->2xx|$
Issue-Key: sagemaker|DeleteHubContentReference|4xx->2xx|status
Issue-Key: sagemaker|DeleteHubContentReference|4xx->4xx|$.__type
Issue-Key: sagemaker|DeleteHubContentReference|4xx->4xx|$.message
Issue-Key: sagemaker|DescribeHubContent|2xx->2xx|$.HubContentStatus
Issue-Key: sagemaker|ListHubContents|2xx->2xx|$.HubContentSummaries[*].HubContentDescription
Issue-Key: sagemaker|ListHubContents|2xx->2xx|$.HubContentSummaries[*].HubContentDisplayName
Issue-Key: sagemaker|ListHubContents|2xx->2xx|$.HubContentSummaries[*].HubContentSearchKeywords
Issue-Related: 20261213T161158Z-sagemaker-hub-content-import-update-version-resolution-and.md
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: d0d0b6231289d0ce60478d60b70bb54fe3494b8d

# SageMaker hub content references are accepted and refused wrongly

> _Note: this issue was identified against the code base at commit `d0d0b6231289d0ce60478d60b70bb54fe3494b8d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHubContentReference

## Description
5 net-new causes under the `sagemaker` service heading in the hub / hub-content-reference surface: reference create and delete do not validate their targets, delete misclassifies a non-reference, versioned describe ignores the requested version, and the content listing drops modeled summary members.

Cause 1 of 5 — CreateHubContentReference accepts a SageMakerPublicHubContentArn that does not exist (fixture sagemaker-hub-and-hub-content-lifecycle, step task#2).
AWS:      Smithy: CreateHubContentReference takes a required SageMakerPublicHubContentArn (@pattern ^arn:...:sagemaker:<region>:aws:hub-content/<hub>/Model/<model>$) and declares ResourceNotFound (client error, HTTP 400). AWS resolves the ARN against the managed public hub and refuses an unresolvable one with HTTP 400, __type 'ValidationException', message 'Requested source ARN does not exist.' (fixed text; no variable parts).
Emulator: HTTP 200 with a minted HubArn/HubContentArn — the reference is created against a source that does not exist.
Why:      a client is told a reference to a public model exists; every later describe/invoke of that reference resolves to nothing, and the error AWS uses to drive "pick a valid model" logic never arrives.
Fix:      the CreateHubContentReference handler's validation in the sagemaker service — resolve SageMakerPublicHubContentArn against the public-hub catalog before creating state and refuse with the modeled 400 when it is absent.
Traces:   sagemaker-hub-and-hub-content-lifecycle#task#2, sagemaker-hub-content-reference-errors#task#2.

Cause 2 of 5 — DeleteHubContentReference answers 200 with an empty body for hub content that does not exist (fixture sagemaker-hub-content-reference-errors, step task#4).
AWS:      Smithy: DeleteHubContentReference declares ResourceNotFound (client error, HTTP 400) and has no output members. AWS refuses an unknown HubContentName with HTTP 400, __type 'ResourceNotFound', Message 'Hub content with name {HubContentName} does not exist.' — fixed text with {HubContentName} copied from the request.
Emulator: HTTP 200 with an empty body; the delete of a nonexistent reference is reported as a success.
Why:      a client cannot distinguish "deleted" from "never existed", so cleanup and idempotency logic that relies on the 400 to detect a typo or a wrong hub silently passes.
Fix:      the DeleteHubContentReference handler in the sagemaker service — look the content up in hub state and raise the modeled ResourceNotFound before returning success.
Traces:   sagemaker-hub-content-reference-errors#task#4.

Cause 3 of 5 — DeleteHubContentReference misclassifies existing non-reference content as not found (fixture sagemaker-hub-content-reference-lifecycle, step task#6).
AWS:      Smithy: the operation deletes a REFERENCE-type hub content only; for content that exists but is not a reference AWS refuses with HTTP 400, __type 'ValidationException', message 'Provided HubContentType is not a Reference type.' (fixed text, no variable parts).
Emulator: HTTP 400 but with __type 'ResourceNotFound' and message 'Hub content with name sim2real-probe-sagemaker-hub-content-ref-0479c7cc does not exist.' — the right status, the wrong error class and a message asserting the content is absent when it is present.
Why:      error class drives client behavior: ValidationException means "use DeleteHubContent instead", ResourceNotFound means "the content is gone". A client following the emulator stops cleaning up content that still exists, and a retried delete-by-reference loop never terminates.
Fix:      the DeleteHubContentReference handler's type check in the sagemaker service — distinguish "content absent" from "content present but HubContentType is not Reference" and emit the corresponding modeled error.
Traces:   sagemaker-hub-content-reference-lifecycle#task#6.

Cause 4 of 5 — DescribeHubContent ignores the explicitly requested HubContentVersion and returns the latest version (fixture sagemaker-hub-content-version-resolution, step task#14).
AWS:      Smithy: DescribeHubContent input carries an optional HubContentVersion (@pattern ^\d{1,4}.\d{1,4}.\d{1,4}$); when it is supplied AWS returns THAT version — its own HubContentArn (…/<Type>/<Name>/<requested version>), its HubContentVersion, its HubContentDisplayName and HubContentStatus 'Available' for a fully imported version.
Emulator: returns the newest version's record instead — HubContentArn ending /1.0.1 where /1.0.0 was requested, HubContentVersion '1.0.1', the newer display name, and HubContentStatus 'Importing' instead of 'Available'.
Why:      version pinning is the point of the member: a client that describes an older pinned version to read its document or display name gets the newest one, so deployments resolve to a model version the caller deliberately did not pin, and a status poll on an older version never reaches Available.
Fix:      the DescribeHubContent handler/state in the sagemaker service — key the lookup on (hub, type, name, requested version) rather than returning the latest record, and keep each imported version's own status.
Traces:   sagemaker-hub-content-version-resolution#task#14.

Cause 5 of 5 — ListHubContents summaries omit modeled descriptive members (fixture sagemaker-hub-model-reference-listing, step task#5).
AWS:      Smithy: HubContentInfo models HubContentDisplayName (@length 0..255), HubContentDescription (@length 0..1023) and HubContentSearchKeywords (list, @length 0..50). For a model reference imported from the public hub, AWS copies the source content's display name, description and keyword list into each summary, so the recorded ListHubContents response carries all three.
Emulator: each summary carries the identity members only — HubContentDisplayName, HubContentDescription and HubContentSearchKeywords are all absent from the 200 body.
Why:      a console or catalogue client lists hub contents to render and filter them; with no display name, description or keywords it can neither label a row nor support keyword search, and a typed SDK sees null for members AWS populates.
Fix:      the ListHubContents serializer/state in the sagemaker service — carry the descriptive metadata captured at import/reference time into HubContentInfo.
Traces:   sagemaker-hub-model-reference-listing#task#5.

No open issue owns these clusters (the replay reports stub_path and owned_by empty for all five). The nearest open issues — 20261213T161158Z-sagemaker-hub-content-import-update-version-resolution-and.md and 20261209T113836Z-sagemaker-10-net-new-causes-public-hub-content.md — concern the hub-content import/update path and do not carry these replay keys.

## Evidence
Cause 1 — sagemaker-hub-and-hub-content-lifecycle#task#2, CreateHubContentReference: status expected 400, got 200; $.__type missing (expected 'ValidationException'); $.message missing (expected 'Requested source ARN does not exist.'). Same cluster: sagemaker-hub-content-reference-errors#task#2.
Cause 2 — sagemaker-hub-content-reference-errors#task#4, DeleteHubContentReference: status expected 400, got 200; body empty (expected {'__type': 'ResourceNotFound', 'Message': 'Hub content with name definitely-nonexistent-probe-model does not exist.'}, got {}).
Cause 3 — sagemaker-hub-content-reference-lifecycle#task#6, DeleteHubContentReference (both sides 400): $.__type value_mismatch (expected 'ValidationException', got 'ResourceNotFound'); $.message value_mismatch (expected 'Provided HubContentType is not a Reference type.', got 'Hub content with name sim2real-probe-sagemaker-hub-content-ref-0479c7cc does not exist.').
Cause 4 — sagemaker-hub-content-version-resolution#task#14, DescribeHubContent (both sides 200): $.HubContentArn value_mismatch (expected …/Notebook/<name>/1.0.0, got …/1.0.1); $.HubContentVersion value_mismatch (expected '1.0.0', got '1.0.1'); $.HubContentDisplayName value_mismatch (expected 'Forecast v1', got 'Forecast v1 patch'); $.HubContentStatus value_mismatch (expected 'Available', got 'Importing').
Cause 5 — sagemaker-hub-model-reference-listing#task#5, ListHubContents (both sides 200): $.HubContentSummaries[0].HubContentDescription missing; .HubContentDisplayName missing; .HubContentSearchKeywords missing (expected the imported model's keyword list, got None).

## Steps to Reproduce
Cause 1:
1. CreateHub(HubName=<hub>).
2. CreateHubContentReference(HubName=<hub>, SageMakerPublicHubContentArn=arn:aws:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/<model-that-does-not-exist>) — expect HTTP 400 ValidationException 'Requested source ARN does not exist.' Observed: HTTP 200 with a minted HubContentArn.

Cause 2:
1. CreateHub(HubName=<hub>).
2. DeleteHubContentReference(HubName=<hub>, HubContentType='Model', HubContentName='definitely-nonexistent-probe-model') — expect HTTP 400 ResourceNotFound 'Hub content with name definitely-nonexistent-probe-model does not exist.' Observed: HTTP 200, empty body.

Cause 3:
1. CreateHub, then ImportHubContent to create non-reference content <name> of type Notebook/Model.
2. DeleteHubContentReference(HubName=<hub>, HubContentType=<same type>, HubContentName=<name>) — expect HTTP 400 ValidationException 'Provided HubContentType is not a Reference type.' Observed: HTTP 400 ResourceNotFound '<name> does not exist.'

Cause 4:
1. ImportHubContent version 1.0.0, then ImportHubContent version 1.0.1 of the same HubContentName.
2. DescribeHubContent(HubName=<hub>, HubContentType='Notebook', HubContentName=<name>, HubContentVersion='1.0.0') — expect the 1.0.0 record (ARN ending /1.0.0, HubContentStatus 'Available'). Observed: the 1.0.1 record with status 'Importing'.

Cause 5:
1. CreateHub, then CreateHubContentReference to a public-hub model.
2. ListHubContents(HubName=<hub>, HubContentType='Model') — expect each summary to carry HubContentDisplayName, HubContentDescription and HubContentSearchKeywords. Observed: all three absent.
