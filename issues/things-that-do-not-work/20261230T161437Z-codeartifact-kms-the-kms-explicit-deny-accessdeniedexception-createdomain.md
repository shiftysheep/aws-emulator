Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact__kms.create-domain-with-describe-key-denied-through-codeartifact-rejected
Issue-Key: codeartifact__kms.create-domain-with-describe-key-denied-through-codeartifact-rejected|run#23|AssertionError|assert message.startswith(head) and message.endswith("; Proxy: null)"), (
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService com.amazonaws.kms#TrentService
Issue-Commit: a54f3277e71fae063589be7edc24696f02eca252

# codeartifact__kms: the KMS explicit-deny AccessDeniedException CreateDomain relays ends the denial sentence with a period AWS does not emit

> _Note: this issue was identified against the code base at commit `a54f3277e71fae063589be7edc24696f02eca252`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
One cause.

Cause 1 of 1: when a CMK's key policy carries an explicit Deny on kms:DescribeKey conditioned on kms:ViaService = codeartifact.<region>.amazonaws.com, CodeArtifact's CreateDomain correctly fails with AccessDeniedException and correctly relays the KMS refusal with the SDK-style '(Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)' suffix, but the relayed KMS denial sentence is terminated with a '.' that AWS does not write. Failing check: codeartifact__kms.create-domain-with-describe-key-denied-through-codeartifact-rejected.

AWS: CreateDomain (Smithy com.amazonaws.codeartifact) models AccessDeniedException, ConflictException, InternalServerException, ResourceNotFoundException, ServiceQuotaExceededException, ThrottlingException and ValidationException; the wording of the relayed KMS authorization refusal is not modeled, so it is recorded behavior only. The recorded AWS message is the KMS explicit-deny sentence, which terminates at the word 'policy' with NO punctuation, followed by the relaying SDK's parenthetical:

    User: <caller-arn> is not authorized to perform: kms:DescribeKey on resource: <key-arn> with an explicit deny in a resource-based policy (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <request-id>; Proxy: null)

Fixed text: 'User: ', ' is not authorized to perform: ', ' on resource: ', ' with an explicit deny in a resource-based policy', and the parenthetical '(Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: ', '; Proxy: null)'. Variable parts taken from the request and from state: <caller-arn> is the calling principal's ARN (the value sts:GetCallerIdentity returns), the action is the IAM action KMS refused (kms:DescribeKey for the key-details read CreateDomain performs on the caller's behalf), <key-arn> is the ARN of the key named by the request's encryptionKey, and <request-id> is the per-call KMS request id. The account, user name, region and key id in the replay output are one run's values filling that template, not part of it.

Emulator: the refusal, the HTTP status (400), the error code (AccessDeniedException) and the whole relayed parenthetical are correct, but the denial sentence is served as '... with an explicit deny in a resource-based policy. (Service: AWSKMS; ...' — a '.' inserted after 'policy', before the space and the opening parenthesis. The replay shows expected and actual differing only in that one character.

Why: AccessDeniedException is the same code for an explicit Deny and for an implicit missing-permission refusal, so callers distinguish the two by matching the message text, and a relayed cross-service refusal is usually parsed by splitting the KMS sentence off the '(Service: ...' parenthetical. A client that compares or prefix-matches that sentence against AWS's wording gets no match here, so deny attribution, policy-debugging tooling and incident triage that works against AWS silently fails to classify this refusal.

Fix: the shared KMS authorization-denial message formatter that renders the explicit-deny AccessDeniedException (the refusal/serializer path, not CodeArtifact's CreateDomain handler, which only relays the text it is given) must end the sentence at 'policy' with no terminating period. Note two open issues report this same trailing-period formatter defect reached through other callers and do not cover this check's replay key: 20261230T143004Z-kms-secretsmanager-kms-explicit-deny-accessdeniedexception-message-carries-a-trailing.md (direct GenerateDataKey/Encrypt) and 20261230T142258Z-bedrock-agentcore-control-kms-getconfigurationbundle-s-kms-explicit-deny-accessdeniedexception-ends-the.md (relayed through GetConfigurationBundle). Fixing the one formatter should close all three.

Traces: codeartifact__kms.create-domain-with-describe-key-denied-through-codeartifact-rejected — CreateDomain against a key whose policy denies kms:DescribeKey via CodeArtifact is refused with the right code but the wrong message text.

## Evidence
Check: codeartifact__kms.create-domain-with-describe-key-denied-through-codeartifact-rejected
Verdict: mismatch

AssertionError: CreateDomain under the denying policy answered the message
  got      'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:DescribeKey on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy. (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <request-id>; Proxy: null)'
  expected 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:DescribeKey on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <request-id>; Proxy: null)'

The only difference is the '.' the emulator appends after 'resource-based policy'. Error.Code (AccessDeniedException) and the relayed status 400 match AWS, and the check deliberately tolerates the per-run request id (it asserts the message's head and its '; Proxy: null)' tail), so the request id, ARNs, key id and user name shown are the run's values filling the template and are not part of the requirement.

## Steps to Reproduce
1. kms:CreateKey a symmetric CMK; note its KeyId and Arn, and read its default policy with kms:GetKeyPolicy(PolicyName='default').
2. kms:PutKeyPolicy with the default policy plus a statement: Sid 'RefuseKeyDetailsToCodeArtifact', Effect Deny, Principal {"AWS": "arn:aws:iam::<account>:root"}, Action 'kms:DescribeKey', Resource '*', Condition {"StringEquals": {"kms:ViaService": "codeartifact.<region>.amazonaws.com"}}.
3. Confirm a direct kms:DescribeKey(KeyId=<key-id>) still succeeds (it is not routed through CodeArtifact).
4. codeartifact:CreateDomain(domain=<new-domain>, encryptionKey=<key-arn>). It is refused with AccessDeniedException (correct).
5. Read Error.Message. Observed: it reads '...with an explicit deny in a resource-based policy. (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)'. AWS writes no period after 'policy'.
6. Remove the Deny statement and re-issue the same CreateDomain; it succeeds, confirming the deny path is the only thing exercised.
