Issue-Source: trace-sweep-divergence
Issue-Trace: iam-workload-identity-template-attestation-policy-get-and-delete
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-workload-identity-template-attestation-policy-get-and-delete iam-workload-identity-template-attestation-policy-upsert
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetWorkloadIdentityTemplateAttestationPolicy|2xx->4xx|$.GetWorkloadIdentityTemplateAttestationPolicyResponse
Issue-Key: iam|GetWorkloadIdentityTemplateAttestationPolicy|2xx->4xx|status
Issue-Key: iam|GetWorkloadIdentityTemplateAttestationPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 61de967c7b88c2d30e51073e9b393f2be8fdeecf

# IAM workload identity template attestation policies are never persisted

> _Note: this issue was identified against the code base at commit `61de967c7b88c2d30e51073e9b393f2be8fdeecf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkloadIdentityTemplateAttestationPolicy

## Description
Two net-new causes with one root cause: the emulator keeps no attestation-policy state for a workload identity template. A successful PutWorkloadIdentityTemplateAttestationPolicy writes nothing a subsequent Get can read, and because the Get path has no attestation-policy concept at all it reports the TEMPLATE as missing rather than the POLICY.

Cause 1 of 2 - GetWorkloadIdentityTemplateAttestationPolicy answers 404 after a successful Put instead of returning the stored policy.
AWS: Smithy: PutWorkloadIdentityTemplateAttestationPolicy takes WorkloadIdentityTemplateArn (arnType, @required) and AttestationPolicy (policyDocumentType, @required, @length 1..131072) and returns an empty 200 output; GetWorkloadIdentityTemplateAttestationPolicy takes WorkloadIdentityTemplateArn (@required) and returns BOTH WorkloadIdentityTemplateArn and AttestationPolicy as @required output members, with errors NoSuchEntityException (awsQueryError NoSuchEntity, 404), InvalidInputException (InvalidInput, 400) and ServiceFailureException (500). The recording confirms the read-after-write: after the Put succeeds, Get answers 200 with GetWorkloadIdentityTemplateAttestationPolicyResult carrying the AttestationPolicy document byte-for-byte as submitted and the template ARN it was put on. The requirement is read-after-write durability of the policy document for the lifetime of the template, including after the policy is overwritten by a later Put.
Emulator: answers 404 and emits an ErrorResponse instead of a GetWorkloadIdentityTemplateAttestationPolicyResponse; the $.GetWorkloadIdentityTemplateAttestationPolicyResponse body is entirely absent.
Why: a client that attaches an attestation policy to a template and then reads it back - which is how any configuration-convergence tool, CloudFormation-style reconciler or test verifies the attach landed - sees its own successful write disappear, and concludes the template has no policy (or does not exist) when it does. Any workflow that gates on the policy being present stalls or re-attaches forever.
Fix: the state layer for workload identity templates - PutWorkloadIdentityTemplateAttestationPolicy's handler must store the AttestationPolicy document against the template keyed by its ARN, and Get's handler must read it back; today there is no slot for it.
Traces: iam-workload-identity-template-attestation-policy-get-and-delete#task#6 (also #task#8, and iam-workload-identity-template-attestation-policy-upsert#task#5, #task#7, #task#9 - 5 affected steps).

Cause 2 of 2 - the not-found refusal names the wrong missing entity.
AWS: recorded behavior only for the message text (the model gives only NoSuchEntityException / NoSuchEntity / 404 for this case). When the template EXISTS but has no attestation policy attached, AWS answers 404 NoSuchEntity with the message "This Workload Identity Template has no attestation policy attached." That message is entirely fixed text with no variable part - it deliberately names the policy, not the template, because the template was resolved successfully.
Emulator: answers 404 with the right code but the message "The Workload Identity Template with name <templateName> cannot be found." - the emulator's template-not-found message, whose variable part is the template name taken from the request.
Why: the two conditions are operationally different and a caller must distinguish them: "template missing" means create the template, "no policy attached" means attach a policy to an existing template. A client told the template cannot be found will try to create a template that already exists and then fail on EntityAlreadyExists. Hypothesis: the Get handler has no attestation-policy lookup, so every miss falls through to the template lookup's error - which is the same root cause as cause 1.
Fix: the same handler - once attestation-policy state exists, resolve the template first and, when it is present but carries no policy, raise NoSuchEntity with the fixed no-attestation-policy message instead of reusing the template-not-found message.
Traces: iam-workload-identity-template-attestation-policy-get-and-delete#task#3 (also #task#10, and iam-workload-identity-template-attestation-policy-upsert#task#3 - 3 affected steps).

## Evidence
Cause 1 - GetWorkloadIdentityTemplateAttestationPolicy: status expected 200, got 404. $.GetWorkloadIdentityTemplateAttestationPolicyResponse missing - expected GetWorkloadIdentityTemplateAttestationPolicyResult with AttestationPolicy (the policy document submitted by the preceding Put, an sts:IssueWorkloadIdentityContext trust policy) and WorkloadIdentityTemplateArn (arn:aws:iam::<account>:workload-identity-template/<templateName>), got None. Affects 5 steps across iam-workload-identity-template-attestation-policy-get-and-delete and ...-upsert.
Cause 2 - GetWorkloadIdentityTemplateAttestationPolicy: status 404 vs 404 and Error.Code matching, but $.ErrorResponse.Error.Message expected "This Workload Identity Template has no attestation policy attached.", got "The Workload Identity Template with name <templateName> cannot be found." Affects 3 steps. The fixed text of AWS's message is the whole sentence; the emulator's message instead carries the template name from the request as a variable part, which AWS's message for this condition does not contain at all.

## Steps to Reproduce
1. Replay fixture iam-workload-identity-template-attestation-policy-get-and-delete. Step task#3 gets the attestation policy of a template that exists but has none attached and compares $.ErrorResponse.Error.Message (cause 2); step task#6 gets it after a successful PutWorkloadIdentityTemplateAttestationPolicy and compares status plus the whole response body (cause 1).
2. Replay fixture iam-workload-identity-template-attestation-policy-upsert: steps task#5, task#7 and task#9 read back the policy after each Put/overwrite and expect 200 with the most recently written document; step task#3 covers the no-policy-attached refusal.
3. Both causes reproduce on any template: create a workload identity template, PutWorkloadIdentityTemplateAttestationPolicy on it, then GetWorkloadIdentityTemplateAttestationPolicy.
