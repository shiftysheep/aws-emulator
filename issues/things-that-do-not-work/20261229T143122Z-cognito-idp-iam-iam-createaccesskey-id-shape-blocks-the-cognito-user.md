Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__iam.admin-add-user-to-group-denied-while-the-policy-names-another-pool
Issue-Key: cognito-idp__iam.admin-add-user-to-group-denied-while-the-policy-names-another-pool|run#21|AssertionError|assert re.fullmatch(r"(AKIA|ASIA)[A-Z0-9]{16,}", key_id), "CreateAccessKey returned an AccessKeyId of unexpected shape"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# IAM CreateAccessKey id shape blocks the Cognito user-pool scoping trace

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessKey

## Description
Cause 1 of 1: CreateAccessKey answers an AccessKeyId outside the documented long-term-key shape, so this trace never reaches the AdminAddUserToGroup authorization it exists to check.

AWS: recorded behavior only for the prefix. A long-term IAM access key id begins with the fixed class prefix 'AKIA' followed by generated uppercase alphanumeric characters (https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_identifiers.html). Only the generated tail varies per run.

Emulator: the id is minted in an 'EMULATOR…' class, so the check's shape assertion on CreateAccessKey fails before the Cognito calls. (The related open issues 20261130T123411Z-iam-3-causes… and 20261115T051545Z-sts-… describe the same minting defect for other traces but do not carry this check.)

Why: credential-class detection is wrong for every long-term key, and any trace that validates credential shape before exercising a service is blocked.

Fix: the IAM access-key id generator in the CreateAccessKey handler/state.

Traces: cognito-idp__iam.admin-add-user-to-group-denied-while-the-policy-names-another-pool.

## Evidence
'AssertionError: CreateAccessKey returned an AccessKeyId of unexpected shape' — the id is minted in the EMULATOR… class instead of AKIA….

## Steps to Reproduce
1. CreateUser, then CreateAccessKey.
2. Inspect AccessKeyId — it does not match the documented AKIA[0-9A-Z]{16,} shape.
