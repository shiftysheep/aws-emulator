Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr__iam__kms.create-studio-key-policy-deny-overrides-role-grant-rejected emr__iam__kms.create-studio-service-role-without-key-grant-rejected-until-granted
Issue-Key: emr__iam__kms.create-studio-key-policy-deny-overrides-role-grant-rejected|run#35|AssertionError|assert (code, value) == ("InvalidRequestException", _ROLE_REFUSED), (
Issue-Key: emr__iam__kms.create-studio-service-role-without-key-grant-rejected-until-granted|run#32|AssertionError|assert (code, value) == ("InvalidRequestException", _NO_ACCESS + _SUFFIX), (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kms#TrentService
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# EMR CreateStudio does not exercise the KMS key policy of the key it is given

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStudio

## Description
Cause 1 of 1: CreateStudio accepts an EncryptionKeyArn whose KMS key policy denies — or simply does not grant — the studio service role, instead of failing the way AWS does when EMR cannot use the key.

AWS: recorded behavior only. EMR uses the studio's service role to call KMS against the supplied key; when the key policy denies that role (explicit Deny) or never grants it kms:Encrypt/Decrypt/GenerateDataKey*, CreateStudio is refused — the caller receives an error, not a StudioId — and only once the key policy grants the role is the same request accepted.

Emulator: both requests are served; the replay records ('', 'es-0000000000002'), i.e. a studio id and no error, for a key whose policy denies the role and for a key the role may not use.

Why: a client validating its KMS wiring through CreateStudio gets a studio that could never have been created in AWS, and the key-policy misconfiguration is never surfaced.

Fix: the CreateStudio handler — resolve EncryptionKeyArn and evaluate the key policy for the studio service role before creating the studio.

Traces: emr__iam__kms.create-studio-key-policy-deny-overrides-role-grant-rejected, emr__iam__kms.create-studio-service-role-without-key-grant-rejected-until-granted.

## Evidence
"CreateStudio naming a key whose policy denies the role answered ('', 'es-0000000000002')" and "CreateStudio naming a key the role may not use answered ('', 'es-0000000000002')" — a studio id where a refusal was required (the id is a per-run value).

## Steps to Reproduce
1. Create a KMS key whose policy explicitly denies the EMR studio service role (and a second key that simply does not grant it).
2. Call CreateStudio with that key as EncryptionKeyArn.
3. The studio is created instead of the call being refused.
