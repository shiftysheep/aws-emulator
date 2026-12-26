Issue-Source: trace-sweep-divergence
Issue-Trace: api-studio-and-app-image-config
Issue-Step: teardown#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: api-studio-and-app-image-config sagemaker-image-and-image-version-lifecycle sagemaker-image-not-found-errors
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeStudioLifecycleConfig|4xx->4xx|$.Message
Issue-Key: sagemaker|DeleteImageVersion|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 110e9207eeb0e4e6943619fecc0aa14511db0500

# sagemaker: 2 not-found refusal messages name the wrong resource in the sentence

> _Note: this issue was identified against the code base at commit `110e9207eeb0e4e6943619fecc0aa14511db0500`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStudioLifecycleConfig

## Description
2 net-new causes, both on service sagemaker, both ResourceNotFound refusals whose HTTP status (400) and error code the emulator already gets right but whose message sentence names the wrong resource (or the wrong resource kind) and therefore cannot be recognised by a client matching AWS's wording. They are one fault in two handlers: the not-found sentence is built from the emulator's own internal entity name instead of AWS's template for that resource.

Cause 1 of 2 (fixture api-studio-and-app-image-config, step teardown#11): DescribeStudioLifecycleConfig for a Studio lifecycle configuration that does not exist (here, one already deleted in the same fixture) is refused with the resource kind spelled out as 'StudioLifecycleConfig' and with no terminal full stop, where AWS says 'LifecycleConfig' and ends the sentence with a period.
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) declares DescribeStudioLifecycleConfig with exactly one modeled error, ResourceNotFound (errorKind client, httpError 400 defaulted); StudioLifecycleConfigName is required, length 0..63, pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$. The model states no message text, so the wording is recorded behavior only: the recording shows HTTP 400, error code ResourceNotFound, and Message 'LifecycleConfig [<studioLifecycleConfigArn>] does not exist.' The FIXED text of that template is 'LifecycleConfig [' and '] does not exist.' (with the trailing full stop); the single VARIABLE part is <studioLifecycleConfigArn>, the studio-lifecycle-config ARN the requested name resolves to in the caller's account and region (arn:aws:sagemaker:<region>:<account>:studio-lifecycle-config/<name>). The region, account id and generated config name in any one recording fill that slot and are not themselves requirements.
Emulator: HTTP 400 and code ResourceNotFound are correct; the Message is 'StudioLifecycleConfig [<studioLifecycleConfigArn>] does not exist' — the resource kind is the full 'StudioLifecycleConfig' instead of AWS's 'LifecycleConfig', and the terminal '.' is missing. The bracketed ARN itself is correct.
Why: a client that discriminates this miss by the refusal sentence — an equality check, a dictionary of known refusal sentences, or a contract/golden test — sees no match and degrades a precise 'this lifecycle config is gone' into an unclassified not-found; teardown and idempotent-delete paths that treat the recognised sentence as 'already deleted' instead surface an error.
Fix: the DescribeStudioLifecycleConfig handler's not-found path in the sagemaker service (the message built next to its ResourceNotFound raise, or the shared studio-lifecycle-config not-found wording helper it routes through), so it emits AWS's template with the resolved ARN interpolated. The 400/ResourceNotFound classification needs no change.
Traces: api-studio-and-app-image-config#teardown#11.

Cause 2 of 2 (fixture sagemaker-image-and-image-version-lifecycle, step task#5): DeleteImageVersion addressed at an ImageName that does not exist at all reports the miss against a synthesised IMAGE VERSION instead of against the image, so the sentence names the wrong resource kind and an ARN the caller never supplied.
AWS: Smithy declares DeleteImageVersion with two modeled errors, ResourceInUse and ResourceNotFound (both client, httpError 400 defaulted); ImageName is required, length 1..63, pattern ^[a-zA-Z0-9]([-.]?[a-zA-Z0-9]){0,62}$, with optional Version (integer, min 0) and Alias. The model states no message text, so the wording is recorded behavior only: the recording shows HTTP 400, code ResourceNotFound, and Message 'Image with ARN <imageArn> does not exist'. FIXED text: 'Image with ARN ' and ' does not exist' (no trailing full stop). The single VARIABLE part is <imageArn>, the image ARN the request's ImageName resolves to (arn:aws:sagemaker:<region>:<account>:image/<imageName>). AWS resolves the parent image first: when the image itself is absent the refusal is about the image, not about any version of it.
Emulator: HTTP 400 and code ResourceNotFound are correct, but the Message is 'ImageVersion with ARN <imageVersionArn> does not exist' — the kind is 'ImageVersion', and the interpolated ARN is an image-version ARN (arn:aws:sagemaker:<region>:<account>:image-version/<imageName>/<version>) built by appending a version suffix the request did not name, so the emulator asserts the non-existence of a child of a parent it never reported missing. The same wrong sentence is produced for a never-created image (sagemaker-image-not-found-errors#task#4).
Why: a caller cannot tell 'the image does not exist' from 'the image exists but this version does not' — two conditions that share status 400 and code ResourceNotFound and are distinguishable only by the message. Cleanup code that deletes versions before the image, and code that retries version deletion when only a version is missing, both mis-branch; the fabricated '/1' version suffix also makes the message point at a resource identifier the client never used, so any log or assertion keyed on the requested name fails to correlate.
Fix: the DeleteImageVersion handler in the sagemaker service — resolve and existence-check the parent image BEFORE resolving the version, and on a missing image raise ResourceNotFound with AWS's image-not-found template carrying the image ARN; keep the existing ImageVersion sentence only for the case where the image exists and the requested version/alias does not.
Traces: sagemaker-image-and-image-version-lifecycle#task#5, sagemaker-image-not-found-errors#task#4.

Related but NOT covering these: open issue 20261221T004700Z-sagemaker-two-not-found-refusal-messages-diverge-from.md is the same family of fault (not-found sentences built from the emulator's internal entity names) for AttachClusterNodeVolume and GetModelMonitorConfig, and 20261216T111807Z-sagemaker-importhubcontent-refuses-hubcontenttype-dataset-with-validationexception-document.md touches a different sagemaker message. Neither carries the replay keys above, so these two causes are filed here; a fixer should expect the same root pattern in all of them.

## Evidence
Cause 1 — DescribeStudioLifecycleConfig(StudioLifecycleConfigName=<a config that does not exist>):
  Expected (recorded AWS): HTTP 400, __type 'ResourceNotFound', Message 'LifecycleConfig [arn:aws:sagemaker:<region>:<account>:studio-lifecycle-config/<name>] does not exist.'
  Actual (emulator):       HTTP 400, __type 'ResourceNotFound' (correct), Message 'StudioLifecycleConfig [arn:aws:sagemaker:<region>:<account>:studio-lifecycle-config/<name>] does not exist'
  Replay divergence: fixture api-studio-and-app-image-config, step teardown#11, verdict mismatch, expected_status 400 / actual_status 400, diverging key $.Message:
    value_mismatch (expected 'LifecycleConfig [arn:aws:sagemaker:us-west-2:000000000000:studio-lifecycle-config/sim2real-probe-sagemaker-studio-lcc-93b1856e] does not exist.', got 'StudioLifecycleConfig [arn:aws:sagemaker:us-west-2:000000000000:studio-lifecycle-config/sim2real-probe-sagemaker-studio-lcc-93b1856e] does not exist')
  Fixed vs variable: fixed text is 'LifecycleConfig [' / '] does not exist.'; the region, 12-digit account and the generated config name in the line above are per-run values filling the ARN slot, not requirements. The two concrete divergences are the resource-kind token and the missing terminal '.'.

Cause 2 — DeleteImageVersion(ImageName=<an image that does not exist>, Version=1):
  Expected (recorded AWS): HTTP 400, __type 'ResourceNotFound', Message 'Image with ARN arn:aws:sagemaker:<region>:<account>:image/<imageName> does not exist'
  Actual (emulator):       HTTP 400, __type 'ResourceNotFound' (correct), Message 'ImageVersion with ARN arn:aws:sagemaker:<region>:<account>:image-version/<imageName>/<version> does not exist'
  Replay divergence: fixture sagemaker-image-and-image-version-lifecycle, step task#5, verdict mismatch, expected_status 400 / actual_status 400, diverging key $.Message:
    value_mismatch (expected 'Image with ARN arn:aws:sagemaker:us-west-2:000000000000:image/sim2real-probe-sagemaker-image-missing-8d0279c6 does not exist', got 'ImageVersion with ARN arn:aws:sagemaker:us-west-2:000000000000:image-version/sim2real-probe-sagemaker-image-missing-8d0279c6/1 does not exist')
  Same cluster, second member: sagemaker-image-not-found-errors#task#4 (affected_count 2).
  Fixed vs variable: fixed text is 'Image with ARN ' / ' does not exist'; the variable part is the image ARN derived from the request's ImageName. The '/1' the emulator appends is not from the request at all.

Model grounding (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json):
  DescribeStudioLifecycleConfig: sole error ResourceNotFound (client, httpError 400 defaulted); StudioLifecycleConfigName required, length 0..63, pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$; StudioLifecycleConfigArn pattern ^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:studio-lifecycle-config/.*|None)$.
  DeleteImageVersion: errors ResourceInUse and ResourceNotFound (both client, httpError 400 defaulted); ImageName required, length 1..63, pattern ^[a-zA-Z0-9]([-.]?[a-zA-Z0-9]){0,62}$; Version integer range min 0; Alias length 1..128.
  Neither operation's model specifies message text, so both templates above are grounded in the recorded responses.

## Steps to Reproduce
Setup: git_clone(), boot the emulator from the checkout, point a botocore sagemaker client at the emulator's data listener.

Cause 1 (DescribeStudioLifecycleConfig):
1. create_studio_lifecycle_config(StudioLifecycleConfigName=<name>, StudioLifecycleConfigContent=<base64 script>, StudioLifecycleConfigAppType='JupyterServer'), then delete_studio_lifecycle_config(StudioLifecycleConfigName=<name>) — or simply pick a name that was never created.
2. describe_studio_lifecycle_config(StudioLifecycleConfigName=<that name>).
3. Observe HTTP 400 / ResourceNotFound with Message 'StudioLifecycleConfig [<arn>] does not exist'; AWS answers 'LifecycleConfig [<arn>] does not exist.' (note both the kind token and the terminal period).
4. Re-replay fixture api-studio-and-app-image-config, step teardown#11 to confirm the fix.

Cause 2 (DeleteImageVersion):
1. Choose an ImageName that was never created (valid against ^[a-zA-Z0-9]([-.]?[a-zA-Z0-9]){0,62}$).
2. delete_image_version(ImageName=<that name>, Version=1).
3. Observe HTTP 400 / ResourceNotFound with Message 'ImageVersion with ARN arn:aws:sagemaker:<region>:<account>:image-version/<name>/1 does not exist'; AWS answers 'Image with ARN arn:aws:sagemaker:<region>:<account>:image/<name> does not exist'.
4. Contrast control: create_image(ImageName=<name>, RoleArn=<a role trusting sagemaker.amazonaws.com>) and then delete_image_version(ImageName=<name>, Version=1) against the now-existing image with no versions — this arm legitimately refuses about the VERSION, and its sentence must stay distinct from the image-missing arm after the fix.
5. Re-replay fixtures sagemaker-image-and-image-version-lifecycle step task#5 and sagemaker-image-not-found-errors step task#4 to confirm the fix.
