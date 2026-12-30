Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca__iam__sts.issue-certificate-outside-the-session-policy-denied
Issue-Key: acm-pca__iam__sts.issue-certificate-outside-the-session-policy-denied|run#28|AssertionError|assert refused == ("AccessDeniedException", (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# acm-pca: IssueCertificate is not gated by the AssumeRole session policy

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
IssueCertificate

## Description
1 cause.

Cause 1 of 1: ACM-PCA does not evaluate the caller's session policy before serving IssueCertificate, so a scope-down policy that omits the action is ignored and the request falls through to the CA-existence lookup.

AWS: a session of a role allowed acm-pca:* whose AssumeRole `Policy` allows only acm-pca:DescribeCertificateAuthority is refused IssueCertificate with HTTP 403 AccessDeniedException and the message "User: <session-arn> is not authorized to perform: acm-pca:IssueCertificate on resource: <certificate-authority-arn> because no session policy allows the acm-pca:IssueCertificate action". Fixed text: "User: ", " is not authorized to perform: ", " on resource: ", " because no session policy allows the ", " action"; the variable parts are the assumed-role session ARN of the caller, the CertificateAuthorityArn from the request and the action name. Authorization is decided before the CA is resolved, so a session that IS allowed the action reaches the service's ResourceNotFoundException "Could not find specified CA" for the same absent CA (the check's own control leg). Smithy: IssueCertificate models AccessDeniedException; session-policy semantics per https://docs.aws.amazon.com/IAM/latest/UserGuide/access_policies.html#policies_session.

Emulator: the narrowed session's IssueCertificate answers ('ResourceNotFoundException', 'Could not find specified CA') — the same answer the unrestricted session gets — so the session policy was never consulted.

Why: a client that narrows a session's permissions with a session policy gets no refusal at all; the privilege reduction it relies on is silently void, and code that distinguishes "not allowed" from "CA missing" takes the wrong branch.

Fix: the IssueCertificate handler's authorization step for the acm-pca service — evaluate the request's session policy (and order the decision before the CA lookup).

Traces: acm-pca__iam__sts.issue-certificate-outside-the-session-policy-denied

## Evidence
Expected: ('AccessDeniedException', 'User: arn:<partition>:sts::<account>:assumed-role/<role>/pca-narrow is not authorized to perform: acm-pca:IssueCertificate on resource: <ca-arn> because no session policy allows the acm-pca:IssueCertificate action').
Actual: ('ResourceNotFoundException', 'Could not find specified CA') — identical to the answer the session WITHOUT a session policy receives, proving no authorization was performed.

## Steps to Reproduce
1. Create a role trusted by the account root and attach an inline policy allowing acm-pca:* on *.
2. AssumeRole twice: once with Policy allowing only acm-pca:DescribeCertificateAuthority, once with no Policy.
3. Call IssueCertificate on an arbitrary (nonexistent) CA ARN with both sessions.
4. The unrestricted session answers ResourceNotFoundException 'Could not find specified CA'; the narrowed session must answer AccessDeniedException with the session-policy message, but answers ResourceNotFoundException too.
