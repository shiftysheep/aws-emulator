Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__s3__sts.role-session-get-object-denied-until-attached-policy-applies-and-again-after-detach
Issue-Key: iam__s3__sts.role-session-get-object-denied-until-attached-policy-applies-and-again-after-detach|run#20|AssertionError|assert re.fullmatch(r"ASIA[A-Z0-9]{16}", creds["AccessKeyId"]), (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# sts AssumeRole for S3 role sessions mints an EMULATOR-class AccessKeyId instead of an ASIA key

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
1 cause.

Cause 1 of 1: AssumeRole returns an access key id outside the temporary (ASIA) class, so the S3 role-session check fails on the credential's shape before its attach/detach authorization legs run.

AWS: sts:AssumeRole returns Credentials.AccessKeyId of exactly 20 characters in the ASIA class (ASIA followed by 16 uppercase alphanumerics). The prefix is the documented marker of a temporary credential (https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_identifiers.html#identifiers-unique-ids); character content beyond the class is recorded behavior only.

Emulator: AssumeRole answered AccessKeyId 'EMULATORASOC5NPCXKZQ' — 20 characters, but an 'EMULATOR'-class id rather than ASIA.

Why: clients and tooling classify a credential as temporary by its key prefix; every emulator session is misclassified. Because the assertion is made on the credential before use, the behaviour the check covers (a role session's GetObject denied until an attached policy applies and denied again after detach) is never exercised.

Note: open issue 20261113T093925Z-iam-s3-sts-an-mfa-bearing-getsessiontoken-mints.md describes the same key class for GetSessionToken under this heading; it does not carry this check's replay key, so this AssumeRole case is filed here.

Fix: the AssumeRole handler's credential minting in the STS service (the access-key-id generator).

Traces: iam__s3__sts.role-session-get-object-denied-until-attached-policy-applies-and-again-after-detach

## Evidence
Expected: an AccessKeyId matching ^ASIA[A-Z0-9]{16}$.
Actual: "AssumeRole returned access key id 'EMULATORASOC5NPCXKZQ'".

## Steps to Reproduce
1. Create a role trusted by the account root and AssumeRole it.
2. Inspect Credentials.AccessKeyId.
3. Expect a 20-character ASIA-class id; observe 'EMULATOR...'.
