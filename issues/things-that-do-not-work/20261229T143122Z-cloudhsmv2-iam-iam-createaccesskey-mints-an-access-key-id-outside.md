Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudhsmv2__iam.iam-user-access-key-wrong-secret-and-inactive-key-rejected
Issue-Key: cloudhsmv2__iam.iam-user-access-key-wrong-secret-and-inactive-key-rejected|run#11|AssertionError|assert key_id.startswith("AKIA"), f"access key id has prefix {key_id[:4]!r}, expected 'AKIA'"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudhsmv2#BaldrApiService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# IAM CreateAccessKey mints an access key id outside the documented AKIA class

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessKey

## Description
Cause 1 of 1: a long-term access key created for an IAM user carries an 'EMUL'-class id instead of the documented 'AKIA' prefix, so callers that classify credentials by their id prefix misread it.

AWS: recorded behavior only for the prefix. AWS documents long-term IAM user access keys as beginning with AKIA and temporary STS keys as beginning with ASIA (https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_identifiers.html); the id is a unique identifier of 16+ uppercase alphanumeric characters whose first four characters are that fixed class prefix. The variable part is the generated id; the prefix is not variable.

Emulator: CreateAccessKey answers an AccessKeyId whose prefix is 'EMUL' (e.g. EMULATORAK…), so the wrong-secret/inactive-key probes in this trace never reach their subject.

Why: SDK and tooling that key off the prefix (credential-type detection, lint rules, log scrubbers) classify a long-term key as unknown, and any check of credential class fails. This is the same defect class as the already-open STS/IAM prefix issues (20261130T123411Z-iam-3-causes…, 20261115T051545Z-sts-assumerole-inside-a-function-still-vends-an-emul-class-accesskeyid.md), but those issues do not carry this check.

Fix: the IAM access-key id generator in the CreateAccessKey handler/state.

Traces: cloudhsmv2__iam.iam-user-access-key-wrong-secret-and-inactive-key-rejected.

## Evidence
Expected an AKIA-prefixed AccessKeyId; got prefix 'EMUL' — "access key id has prefix 'EMUL', expected 'AKIA'".

## Steps to Reproduce
1. CreateUser, then CreateAccessKey for it.
2. Read AccessKeyId[:4] — it is 'EMUL', not 'AKIA'.
