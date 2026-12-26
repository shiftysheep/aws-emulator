Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.workload-identity-provider-trust-domain-taken-refused
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.workload-identity-provider-trust-domain-taken-refused|run#14|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b76505b0f604051226045e2c7eb21ee085356d8f

# iam: GetWorkloadIdentityProvider's NoSuchEntity for a provider that was never created names the ARN instead of AWS's "The Workload Identity Provider with name <name> cannot be found."

> _Note: this issue was identified against the code base at commit `b76505b0f604051226045e2c7eb21ee085356d8f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkloadIdentityProvider

## Description
Cause 1 of 1: the NoSuchEntity message for a workload identity provider the account does not hold is not IAM's wording, on the read-after-refused-create path.

AWS: Smithy (iam) — GetWorkloadIdentityProvider declares NoSuchEntityException (awsQueryError code `NoSuchEntity`, httpError 404) alongside InvalidInputException (400) and ServiceFailureException (500). Reading a provider ARN the account holds no provider for — here because CreateWorkloadIdentityProvider was refused EntityAlreadyExists for claiming a trust domain another provider already holds, so nothing was created — is refused 404 NoSuchEntity with the message `The Workload Identity Provider with name <name> cannot be found.` Fixed text: "The Workload Identity Provider with name " + " cannot be found."; its single variable part is the provider NAME (the ProviderName the request's ARN names, not the ARN). This is IAM's house wording for a missing entity (cf. "The role with name <name> cannot be found."); the exact sentence is recorded behavior only.
Emulator: the status and code are right, but the message is `Workload identity provider not found for arn arn:<partition>:iam::<account>:workload-identity-provider/<name>` — different fixed text, and an ARN where AWS puts the bare name.
Why: a client that matches IAM's missing-entity wording (error-message assertions, operators reading the text, branch logic keyed on it) does not recognise the refusal, and the message leaks an ARN where every other IAM entity reports a name. Because the check compares the whole (code, message) tuple, the legs after it — re-creating the same provider name against a free trust domain, confirming the holder's domain is untouched, and the ACCOUNT listing holding both providers — are never reached.
Fix: the message of the not-found path in the iam GetWorkloadIdentityProvider handler (and the shared provider-lookup helper behind it), so the NoSuchEntity refusal carries the entity NAME in IAM's standard sentence.
Note: the open issue 20261221T000250Z-iam-getworkloadidentityprovider-s-nosuchentity-message-for-a-deleted.md describes this same wording on the read-AFTER-DELETE path and carries only the replay key of iam.workload-identity-provider-name-reused-after-deletion-gets-new-id; it does not own this check, which reaches the same message with a provider that was never created, so it is filed here. Fixing the shared lookup message closes both.
Traces: iam.workload-identity-provider-trust-domain-taken-refused.

## Evidence
Expected ('NoSuchEntity', 'The Workload Identity Provider with name <provider name> cannot be found.'). Actual, from the replay: AssertionError: reading the refused provider gave 'NoSuchEntity' 'Workload identity provider not found for arn arn:aws:iam::<account>:workload-identity-provider/<provider name>'. The leg before it passes: the second CreateWorkloadIdentityProvider claiming the taken trust domain is refused EntityAlreadyExists with AWS's 'Workload Identity Provider with workload identity domain <domain> already exists.' and nothing is created. Provider names, the domain and the account id are this run's values only; the requirement is the sentence and the fact that its variable part is the provider name.

## Steps to Reproduce
1. CreateWorkloadIdentityProvider(ProviderName=<holder>, Scheme=SPIFFE, WorkloadIdentityDomain=<domain>, ResourceScope=ACCOUNT).
2. CreateWorkloadIdentityProvider(ProviderName=<rival>, Scheme=SPIFFE, WorkloadIdentityDomain=<the same domain>, ResourceScope=ACCOUNT) — refused EntityAlreadyExists, nothing created.
3. GetWorkloadIdentityProvider(WorkloadIdentityProviderArn=arn:aws:iam::<account>:workload-identity-provider/<rival>) and compare the refusal: expect 404 NoSuchEntity 'The Workload Identity Provider with name <rival> cannot be found.'; observed the ARN-naming message above.
