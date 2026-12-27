Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-get-custom-model-deployment-identifier-length
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-get-custom-model-deployment-identifier-length bedrock-prompt-optimization-job-get-identifier-pattern-edge bedrock-export-reasoning-policy-arn-version-pattern
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|GetCustomModelDeployment|4xx->4xx|$.Message
Issue-Key: bedrock|GetCustomModelDeployment|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|GetCustomModelDeployment|4xx->4xx|status
Issue-Key: bedrock|GetAdvancedPromptOptimizationJob|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|GetAdvancedPromptOptimizationJob|4xx->4xx|status
Issue-Key: bedrock|ExportAutomatedReasoningPolicyVersion|4xx->4xx|$.Message
Issue-Related: 20261217T070813Z-bedrock-multi-error-validationexception-lists-constraint-failures-in.md
Issue-Related: 20261222T010553Z-bedrock-exportautomatedreasoningpolicyversion-answers-404-resourcenotfoundexception-for-a-cross.md
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: b0d6b23264f0ff2e23986d469ce347fc63d7fdce

# bedrock: cross-account resource ARNs are answered 404 ResourceNotFoundException instead of 403 AccessDeniedException

> _Note: this issue was identified against the code base at commit `b0d6b23264f0ff2e23986d469ce347fc63d7fdce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCustomModelDeployment

## Description
Three ARN-addressed bedrock read operations share one defect: when the caller supplies a SYNTACTICALLY VALID resource ARN whose 12-digit account field names an account other than the caller's, the emulator takes the ARN straight to its local resource store, misses (the store only ever holds the emulator's own account's resources) and reports the miss as the resource not existing. AWS makes the authorization decision on the ARN's account field FIRST, before and independently of whether any resource with that resource id exists, and refuses with AccessDeniedException. Every one of these operations models AccessDeniedException (@httpError 403) and ResourceNotFoundException (@httpError 404) as DISTINCT errors, so conflating them is a wire-visible defect, not a wording nit. 3 net-new causes.

Cause 1 of 3: GetCustomModelDeployment answers 404 ResourceNotFoundException for a cross-account custom-model-deployment ARN.
AWS: HTTP 403, error code AccessDeniedException (header x-amzn-errortype: AccessDeniedException), body message "The provided resource ARN is from a different account." — the whole sentence is FIXED text including the trailing period; it has NO variable parts, i.e. neither the rejected ARN nor either account id is interpolated into it. Smithy: GetCustomModelDeployment.customModelDeploymentIdentifier -> CustomModelDeploymentIdentifier, @httpLabel @required, @length {1,93}, @pattern ^(arn:aws(|-us-gov|-cn|-iso|-iso-b):bedrock:[a-z0-9-]{1,20}:[0-9]{12}:custom-model-deployment/[a-z0-9]{12})|^([0-9a-zA-Z][_-]?){1,63}$; errors include AccessDeniedException (client, httpError 403) and ResourceNotFoundException (client, httpError 404); com.amazonaws.bedrock#AccessDeniedException is documented "The request is denied because of missing access permissions." The model states the error classes and their HTTP codes; the specific sentence is recorded behavior only.
Emulator: HTTP 404, x-amzn-errortype: ResourceNotFoundException, body Message "no custom model deployment <arn> exists in this account" — a re-worded not-found sentence into which the emulator interpolates the rejected ARN (the recorded run shows arn:aws:bedrock:us-west-2:000000000000:custom-model-deployment/k3m9p2x7w4q8; that value is the fixture's, not part of any requirement).
Why: a client cannot distinguish "this deployment belongs to another account and you may not read it" from "no such deployment". SDK error branching keys on the error class, so a caller catching AccessDeniedException (to surface a permissions problem, assume a role, or stop retrying) never sees the refusal, while a caller catching ResourceNotFoundException treats a permanent authorization failure as a benign missing resource and typically re-creates the deployment or retries a presumed post-delete race forever. The 404 also misreports the authorization boundary: it implies the foreign-account ARN was searched for in the caller's account.
Fix: GetCustomModelDeployment's handler — after admitting the identifier's syntax and before the deployment-state lookup, compare the ARN form's account field with the caller's account and emit AccessDeniedException (403) with AWS's fixed sentence when they differ.
Traces: bedrock-get-custom-model-deployment-identifier-length#task#5 (cluster of 1 step).

Cause 2 of 3: GetAdvancedPromptOptimizationJob answers 404 ResourceNotFoundException for a cross-account advanced-prompt-optimization-job ARN.
AWS: HTTP 403, AccessDeniedException, body message "The provided resource ARN is from a different account." — same fixed sentence, no variable parts. Smithy: GetAdvancedPromptOptimizationJob.jobIdentifier -> AdvancedPromptOptimizationJobIdentifier, @httpLabel @required, @length max 1011, @pattern ^((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:advanced-prompt-optimization-job/)?[a-z0-9]{12})$; errors include AccessDeniedException (403) and ResourceNotFoundException (404). Sentence is recorded behavior only.
Emulator: HTTP 404, x-amzn-errortype: ResourceNotFoundException, body message "Cannot find advanced prompt optimization job <arn>." — again a re-worded not-found sentence with the rejected ARN interpolated (recorded run: arn:aws:bedrock:us-west-2:000000000000:advanced-prompt-optimization-job/7c3495cbac00; a fixture value, not a requirement).
Why: identical client consequence to cause 1 — a cross-account read of someone else's optimization job looks like a job that does not exist, so polling clients keep polling and provisioning clients re-submit the job instead of reporting a permissions failure.
Fix: GetAdvancedPromptOptimizationJob's handler — evaluate the ARN's account field before the job-state lookup and refuse 403 AccessDeniedException with AWS's fixed sentence.
Traces: bedrock-prompt-optimization-job-get-identifier-pattern-edge#task#3 (cluster of 1 step).

Cause 3 of 3: ExportAutomatedReasoningPolicyVersion answers 404 ResourceNotFoundException for a cross-account policyArn.
AWS: HTTP 403, AccessDeniedException, body message "The provided resource ARN is from a different account." — same fixed sentence. Smithy: ExportAutomatedReasoningPolicyVersion.policyArn -> AutomatedReasoningPolicyArn, @httpLabel @required, @length {1,2048}, @pattern ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$; errors include AccessDeniedException (403) and ResourceNotFoundException (404); http GET /automated-reasoning-policies/{policyArn}/export. Sentence is recorded behavior only.
Emulator: HTTP 404, x-amzn-errortype: ResourceNotFoundException, body Message "Policy does not exist".
Why: same as above; additionally this operation is a bulk export, so a caller that reads the 404 as "nothing to export" silently produces an empty export instead of raising an access problem.
Fix: ExportAutomatedReasoningPolicyVersion's handler — account-field check before the policy-store lookup, emitting 403 AccessDeniedException with AWS's fixed sentence.
Traces: bedrock-export-reasoning-policy-arn-version-pattern#task#6 (cluster of 1 step).

Related open issues that do NOT cover this bundle: 20261222T010553Z-bedrock-exportautomatedreasoningpolicyversion-answers-404-resourcenotfoundexception-for-a-cross.md describes cause 3 on its own, but this replay reports that cluster with an EMPTY owned_by (no open issue carries its replay key for this corpus run), and it does not cover causes 1 and 2 at all — the same account-field check is missing on GetCustomModelDeployment and GetAdvancedPromptOptimizationJob, so the three are filed together here as the one shared fault. 20261220T060334Z-bedrock-exportautomatedreasoningpolicyversion-arn-refusals-conflate-the-two-invalid.md covers the INVALID-ARN classes (wrong-region and malformed ARNs) on ExportAutomatedReasoningPolicyVersion, not the cross-account/403 class. 20261217T070813Z-bedrock-identifier-refusals-return-the-generic-validation-template.md, 20261217T070813Z-bedrock-validationexception-messages-echo-the-rejected-value-where.md and 20261217T070813Z-bedrock-refusal-verdicts-diverge-at-operation-boundaries-wrong.md own other clusters on other operations (they are the owned_by of 55 of this run's 58 clusters) and do not cover these three.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, /__admin/health answered 200 and the data listener accepts; 137 fixtures replayed, 768 steps total, 595 passed, 173 mismatched, 0 errored, 0 blocked, score_pct 77.5. 58 divergence clusters; 55 carry a non-empty owned_by and were skipped, 0 were stub-blocked, and these 3 are the unowned remainder. All 3 are service=bedrock.

Cause 1 — divergence_key service=bedrock|GetCustomModelDeployment|status=403->404|keys=$.Message,$headers.x-amzn-errortype,status, verdict mismatch, representative bedrock-get-custom-model-deployment-identifier-length#task#5, affected_count 1:
  - "status: expected 403, got 404"
  - "$.Message: value_mismatch (expected 'The provided resource ARN is from a different account.', got 'no custom model deployment arn:aws:bedrock:us-west-2:000000000000:custom-model-deployment/k3m9p2x7w4q8 exists in this account')"
  - "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')"
Expected (AWS, recorded): 403 / AccessDeniedException / "The provided resource ARN is from a different account."  Actual (emulator): 404 / ResourceNotFoundException / account-qualified not-found text with the ARN interpolated.

Cause 2 — divergence_key service=bedrock|GetAdvancedPromptOptimizationJob|status=403->404|keys=$.message,$headers.x-amzn-errortype,status, verdict mismatch, representative bedrock-prompt-optimization-job-get-identifier-pattern-edge#task#3, affected_count 1:
  - "status: expected 403, got 404"
  - "$.message: value_mismatch (expected 'The provided resource ARN is from a different account.', got 'Cannot find advanced prompt optimization job arn:aws:bedrock:us-west-2:000000000000:advanced-prompt-optimization-job/7c3495cbac00.')"
  - "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')"

Cause 3 — divergence_key service=bedrock|ExportAutomatedReasoningPolicyVersion|status=403->404|keys=$.Message,$headers.x-amzn-errortype,status, verdict mismatch, representative bedrock-export-reasoning-policy-arn-version-pattern#task#6, affected_count 1:
  - "status: expected 403, got 404"
  - "$.Message: value_mismatch (expected 'The provided resource ARN is from a different account.', got 'Policy does not exist')"
  - "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')"

Model evidence: smithy_query(query="operation", operation="ExportAutomatedReasoningPolicyVersion,GetCustomModelDeployment,GetAdvancedPromptOptimizationJob", model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json") — all three bind their identifier as @httpLabel/@required with the ARN @pattern quoted above, and all three list AccessDeniedException (client, httpError 403) and ResourceNotFoundException (client, httpError 404) among their errors. smithy_query(query="shape", shape="AccessDeniedException,ResourceNotFoundException") — AccessDeniedException: errorKind client, httpError 403, member message -> NonBlankString, doc "The request is denied because of missing access permissions."; ResourceNotFoundException: errorKind client, httpError 404, doc "The specified resource Amazon Resource Name (ARN) was not found."

Note on the body key: the recordings assert $.Message for GetCustomModelDeployment and ExportAutomatedReasoningPolicyVersion and $.message for GetAdvancedPromptOptimizationJob; in every case the asserted value is the same fixed sentence, and in every case only the value diverged (the key itself was present).

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from this checkout.
2. Replay fixture bedrock-get-custom-model-deployment-identifier-length, step task#5: GET /model-customization/custom-model-deployments/{customModelDeploymentIdentifier} where the identifier is a well-formed custom-model-deployment ARN (correct partition, service bedrock, endpoint region, 12-char resource id, matching the modeled @pattern) whose 12-digit account field is an account other than the caller's. Observe HTTP 404 with x-amzn-errortype: ResourceNotFoundException and an account-qualified not-found Message echoing the ARN, where the recording has HTTP 403 with x-amzn-errortype: AccessDeniedException and Message "The provided resource ARN is from a different account.".
3. Replay fixture bedrock-prompt-optimization-job-get-identifier-pattern-edge, step task#3: GET /advanced-prompt-optimization-jobs/{jobIdentifier} with a well-formed advanced-prompt-optimization-job ARN naming a foreign account. Observe 404 ResourceNotFoundException "Cannot find advanced prompt optimization job <arn>." instead of 403 AccessDeniedException with the fixed sentence.
4. Replay fixture bedrock-export-reasoning-policy-arn-version-pattern, step task#6: GET /automated-reasoning-policies/{policyArn}/export with a well-formed automated-reasoning-policy ARN naming a foreign account. Observe 404 ResourceNotFoundException "Policy does not exist" instead of 403 AccessDeniedException with the fixed sentence.
5. After the fix, re-replay all three steps — bedrock-get-custom-model-deployment-identifier-length#task#5, bedrock-prompt-optimization-job-get-identifier-pattern-edge#task#3 and bedrock-export-reasoning-policy-arn-version-pattern#task#6 — and confirm status, x-amzn-errortype and the message value all match their recordings. Also confirm the sibling steps of those fixtures (the length/pattern ValidationException classes, owned by the existing bedrock identifier-refusal issues) do not regress.
