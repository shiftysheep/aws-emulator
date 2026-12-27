Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-export-reasoning-policy-arn-version-pattern
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-export-reasoning-policy-arn-version-pattern
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ExportAutomatedReasoningPolicyVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|ExportAutomatedReasoningPolicyVersion|4xx->4xx|status
Issue-Related: 20261217T070813Z-bedrock-refusal-verdicts-diverge-at-operation-boundaries-wrong.md
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: fdf4de3321da7d6d8c9a7b64bf09c14530ff8069

# bedrock ExportAutomatedReasoningPolicyVersion answers 404 ResourceNotFoundException for a cross-account policyArn where AWS refuses 403 AccessDeniedException

> _Note: this issue was identified against the code base at commit `fdf4de3321da7d6d8c9a7b64bf09c14530ff8069`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportAutomatedReasoningPolicyVersion

## Description
ExportAutomatedReasoningPolicyVersion takes one required path identifier, policyArn (Smithy: ExportAutomatedReasoningPolicyVersion.policyArn -> AutomatedReasoningPolicyArn, @httpLabel, @required, @length min 1 max 2048, @pattern ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$). The operation models AccessDeniedException @httpError 403 and ResourceNotFoundException @httpError 404 as distinct errors. A well-formed policyArn whose 12-digit account field is NOT the caller's account is an authorization refusal, not a lookup miss: the emulator never makes that distinction and reports the policy as missing. 1 net-new cause.

Cause 1 of 1: a syntactically valid policyArn naming a DIFFERENT account is answered 404 ResourceNotFoundException instead of 403 AccessDeniedException.
AWS: HTTP 403, error code AccessDeniedException (header x-amzn-errortype: AccessDeniedException; Smithy: com.amazonaws.bedrock#AccessDeniedException, errorKind client, @httpError 403, documented "The request is denied because of missing access permissions."), body message "The provided resource ARN is from a different account." — the entire sentence is FIXED text, including the trailing period; no part of it is taken from the request or from emulator state (the rejected ARN and the account id are NOT echoed). Recorded behavior for this refusal class; the model states only the error classes and their HTTP codes. The refusal is made on the ARN's account field, before and independently of whether any policy with that resource id exists.
Emulator: HTTP 404, x-amzn-errortype: ResourceNotFoundException, body message "Policy does not exist" — the cross-account ARN is taken straight to the policy-store lookup, which misses because the store only holds the emulator's own account's policies, and the miss is reported as the resource not existing.
Why: a client cannot tell "this policy belongs to another account and you may not read it" from "no such policy". SDK error-shape branching keys on the error class, so a caller catching AccessDeniedException (to surface a permissions problem, request a role, or stop retrying) never sees this refusal, while a caller catching ResourceNotFoundException treats a permanent authorization failure as a benign missing resource — typically creating a replacement policy or treating the read as a post-delete race and retrying forever. It also misreports the authorization boundary: the emulator's answer implies the ARN was searched for in the caller's account.
Fix: ExportAutomatedReasoningPolicyVersion's handler — after admitting the policyArn's syntax, compare its account field with the caller's account and emit AccessDeniedException (403) with AWS's fixed sentence when they differ, instead of falling through to the policy-state lookup and its not-found path.
Traces: bedrock-export-reasoning-policy-arn-version-pattern#task#6 (cluster of 1 step).

Related open issues that do NOT cover this: 20261220T060334Z-bedrock-exportautomatedreasoningpolicyversion-arn-refusals-conflate-the-two-invalid.md covers the two INVALID-ARN classes on this same operation (wrong-region ARN answered 404, and malformed ARN given the region sentence) — it does not cover the cross-account/403 class, and the replay reports this cluster as unowned, so it is filed here with its own replay key. 20261217T070813Z-bedrock-refusal-verdicts-diverge-at-operation-boundaries-wrong.md and 20261217T070813Z-bedrock-identifier-refusals-return-the-generic-validation-template.md likewise own other clusters on other operations.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 768 steps replayed, 591 passed, score 77.0%). Of 62 divergence clusters, 61 carry a non-empty owned_by and were skipped; this is the ONE unowned cluster, and no cluster was stub-blocked.

Cluster (divergence_key service=bedrock|ExportAutomatedReasoningPolicyVersion|status=403->404|keys=$.Message,$headers.x-amzn-errortype,status), verdict mismatch, representative bedrock-export-reasoning-policy-arn-version-pattern#task#6, affected_count 1:
  - "status: expected 403, got 404"
  - "$.Message: value_mismatch (expected 'The provided resource ARN is from a different account.', got 'Policy does not exist')"
  - "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')"

Expected (AWS, recorded): 403 / AccessDeniedException / Message = "The provided resource ARN is from a different account."
Actual (emulator): 404 / ResourceNotFoundException / Message = "Policy does not exist".

Model evidence: smithy_query(query="operation", operation="ExportAutomatedReasoningPolicyVersion", model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json") — http GET /automated-reasoning-policies/{policyArn}/export, policyArn @httpLabel/@required with @length {1,2048} and the automated-reasoning-policy ARN @pattern quoted in the description; errors include AccessDeniedException (client, httpError 403) and ResourceNotFoundException (client, httpError 404). smithy_query(query="shape", shape="AccessDeniedException,ResourceNotFoundException") — AccessDeniedException httpError 403 "The request is denied because of missing access permissions."; ResourceNotFoundException httpError 404 "The specified resource Amazon Resource Name (ARN) was not found."

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it.
2. Replay fixture bedrock-export-reasoning-policy-arn-version-pattern, step task#6: GET /automated-reasoning-policies/{policyArn}/export where policyArn is a well-formed automated-reasoning-policy ARN (correct partition, service bedrock and endpoint region, matching the modeled @pattern) whose 12-digit account field is an account other than the caller's.
3. Observe HTTP 404 with x-amzn-errortype: ResourceNotFoundException and body Message "Policy does not exist", where the recording has HTTP 403 with x-amzn-errortype: AccessDeniedException and body Message "The provided resource ARN is from a different account.".
4. After the fix, re-replay bedrock-export-reasoning-policy-arn-version-pattern#task#6; the status, x-amzn-errortype and Message must all match the recording, and the sibling steps of that fixture (the invalid-ARN classes owned by 20261220T060334Z-bedrock-exportautomatedreasoningpolicyversion-arn-refusals-conflate-the-two-invalid.md) must not regress.
