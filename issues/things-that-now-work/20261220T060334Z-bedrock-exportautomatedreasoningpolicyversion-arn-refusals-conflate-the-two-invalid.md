Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-export-reasoning-policy-arn-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-export-reasoning-policy-arn-length-bound bedrock-export-reasoning-policy-arn-version-pattern
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ExportAutomatedReasoningPolicyVersion|4xx->4xx|$.message
Issue-Related: 20261217T070813Z-bedrock-answers-404-resourcenotfoundexception-where-aws-refuses-a.md
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 0a94897046b2a613467283f89b4e45bc852c4a0a

# bedrock ExportAutomatedReasoningPolicyVersion ARN refusals conflate the two invalid-ARN classes (2 causes)

> _Note: this issue was identified against the code base at commit `0a94897046b2a613467283f89b4e45bc852c4a0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportAutomatedReasoningPolicyVersion

## Description
ExportAutomatedReasoningPolicyVersion takes one required path identifier, policyArn (Smithy: ExportAutomatedReasoningPolicyVersion.policyArn -> AutomatedReasoningPolicyArn, @httpLabel, @required, @length min 1 max 2048, @pattern ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$; modeled errors ValidationException @httpError 400 and ResourceNotFoundException @httpError 404). AWS refuses an unacceptable policyArn with ValidationException BEFORE any state lookup, and it words that refusal differently for two distinct classes of unacceptable ARN. The emulator gets both classes wrong, and in opposite directions: the class AWS rejects with the region sentence is not validated at all and falls through to a not-found lookup, while the class AWS rejects with the generic sentence is given the region sentence. 2 net-new causes.

Cause 1 of 2: a policyArn whose region does not belong to the endpoint's service region is answered 404 ResourceNotFoundException instead of 400 ValidationException.
AWS: HTTP 400, error code ValidationException (header x-amzn-errortype: ValidationException), message "The provided ARN is invalid for the service region" — the whole sentence is fixed text, with no part taken from the request (recorded behavior for this refusal class; the model only states that ValidationException is @httpError 400).
Emulator: HTTP 404, x-amzn-errortype ResourceNotFoundException, message "Policy does not exist".
Why: a client cannot distinguish "you sent an ARN this endpoint will never accept" (a permanent request defect the caller must fix) from "no such policy" (which a caller may treat as a benign race after a delete, or retry). SDK error-shape branching keys on the error class, so a caller catching ValidationException never sees this refusal and a caller catching ResourceNotFoundException swallows a malformed request.
Fix: ExportAutomatedReasoningPolicyVersion's handler — admit/validate the policyArn (partition, service, and region against the endpoint's region) before the policy state lookup, and emit ValidationException rather than reaching the store.
Traces: bedrock-export-reasoning-policy-arn-length-bound#task#1 (cluster of 5 steps: also #task#4, #task#5, #task#7 and bedrock-export-reasoning-policy-arn-version-pattern#task#1).

Cause 2 of 2: a policyArn that is malformed outright (violates the modeled length bound or the modeled ARN/version pattern) is refused with the region sentence instead of AWS's generic ARN sentence.
AWS: HTTP 400, ValidationException, message "The provided ARN is invalid." — the entire sentence is fixed text, including the trailing period, and none of it is taken from the request or from state (recorded behavior; the rejected value is NOT echoed).
Emulator: HTTP 400, ValidationException, message "The provided ARN is invalid for the service region" — the wrong refusal sentence (and it omits the trailing period of AWS's).
Why: the message is the only part of the response that tells a caller which rule it broke; a caller (or an operator reading a log) is told the ARN belongs to the wrong region when in fact it is not a well-formed automated-reasoning-policy ARN at all, sending debugging at the endpoint/region configuration instead of at the identifier.
Fix: ExportAutomatedReasoningPolicyVersion's input validation — keep the two refusal sentences distinct, emitting "The provided ARN is invalid." for a length/pattern failure and reserving "The provided ARN is invalid for the service region" for a well-formed ARN naming another region.
Traces: bedrock-export-reasoning-policy-arn-length-bound#task#3 (cluster of 4 steps: also #task#6, #task#8 and bedrock-export-reasoning-policy-arn-version-pattern#task#5).

Related open issues that do NOT cover these: 20261217T070813Z-bedrock-answers-404-resourcenotfoundexception-where-aws-refuses-a.md describes the same 404-instead-of-400 shape for this operation, and 20261217T070813Z-bedrock-identifier-refusals-return-the-generic-validation-template.md covers identifier refusal text elsewhere in bedrock; the replay reports both of these clusters as unowned, so they are filed here with their own replay keys.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout; 2 unowned mismatch clusters, both on service=bedrock, operation ExportAutomatedReasoningPolicyVersion, neither blocked by a stub.

Cluster 1 (divergence_key service=bedrock|ExportAutomatedReasoningPolicyVersion|status=400->404|keys=$.message,$headers.x-amzn-errortype,status), representative bedrock-export-reasoning-policy-arn-length-bound#task#1, 5 affected steps: "status: expected 400, got 404"; "$.message: value_mismatch (expected 'The provided ARN is invalid for the service region', got 'Policy does not exist')"; "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException'... actual 'ResourceNotFoundException')".

Cluster 2 (divergence_key service=bedrock|ExportAutomatedReasoningPolicyVersion|status=400->400|keys=$.message), representative bedrock-export-reasoning-policy-arn-length-bound#task#3, 4 affected steps: "$.message: value_mismatch (expected 'The provided ARN is invalid.', got 'The provided ARN is invalid for the service region')"; status matches at 400.

Model evidence: smithy_query(operation=ExportAutomatedReasoningPolicyVersion) on services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json — policyArn is @httpLabel/@required with @length {1,2048} and the automated-reasoning-policy ARN @pattern quoted above; ValidationException is @httpError 400 and ResourceNotFoundException @httpError 404 on this operation.

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it.
2. Replay fixture bedrock-export-reasoning-policy-arn-length-bound step task#1 (GET /automated-reasoning-policies/{policyArn}/export with a policyArn whose region is not the endpoint's service region). Observe HTTP 404 with x-amzn-errortype ResourceNotFoundException and body message 'Policy does not exist', where the recording has HTTP 400 ValidationException with 'The provided ARN is invalid for the service region'. The same divergence reproduces on task#4, task#5, task#7 of that fixture and on bedrock-export-reasoning-policy-arn-version-pattern task#1.
3. Replay fixture bedrock-export-reasoning-policy-arn-length-bound step task#3 (same operation with a policyArn that breaks the modeled length bound / ARN version pattern). Observe HTTP 400 ValidationException whose message is 'The provided ARN is invalid for the service region' where the recording has 'The provided ARN is invalid.'. Also reproduces on task#6, task#8 and on bedrock-export-reasoning-policy-arn-version-pattern task#5.
4. Re-replay both fixtures after the fix; all 9 steps across the two clusters must match.
