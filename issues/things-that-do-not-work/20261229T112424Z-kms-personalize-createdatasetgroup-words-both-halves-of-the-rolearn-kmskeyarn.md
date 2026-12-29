Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__personalize.dataset-group-kms-key-without-role-rejected kms__personalize.dataset-group-role-without-kms-key-rejected
Issue-Key: kms__personalize.dataset-group-kms-key-without-role-rejected|run#15|AssertionError|assert got == ("InvalidInputException", "Please provide a valid Role ARN"), (
Issue-Key: kms__personalize.dataset-group-role-without-kms-key-rejected|run#26|AssertionError|assert got == ("InvalidInputException", "Provide a non-empty value for kms key arn for the provided role."), (
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# CreateDatasetGroup words both halves of the roleArn/kmsKeyArn pairing refusal with invented sentences

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDatasetGroup

## Description
Two net-new causes, both in the CreateDatasetGroup key/role pairing check; both are refused with the right code (InvalidInputException, HTTP 400) but a message the emulator invents.

Cause 1 of 2: a kmsKeyArn passed without a roleArn.
AWS: Smithy CreateDatasetGroup.roleArn (pattern ^arn:([a-z\d-]+):iam::\d{12}:role/?[...]+$) and kmsKeyArn (pattern ^arn:aws.*:kms:.*:[0-9]{12}:key/) are documented as a pair — "if you specify a KMS key, you must also include an IAM role that has permission to access the key" — and the modeled refusal is InvalidInputException (HTTP 400). Recorded behavior: the message is exactly "Please provide a valid Role ARN" — all fixed text, no variable part.
Emulator: answers InvalidInputException with "kmsKeyArn requires a roleArn with permission to access the key." (services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_dataset_group.rs, the (None, Some(_)) arm of the pairing match).
Failing check: kms__personalize.dataset-group-kms-key-without-role-rejected.

Cause 2 of 2: a roleArn passed without a kmsKeyArn.
AWS: the same documented pairing in the other direction — "supplying an IAM role is only valid when also specifying a KMS key" — refused with InvalidInputException (HTTP 400). Recorded behavior: the message is exactly "Provide a non-empty value for kms key arn for the provided role." — all fixed text, no variable part.
Emulator: answers InvalidInputException with "roleArn is only valid when kmsKeyArn is also specified." (same file, the (Some(_), None) arm).
Failing check: kms__personalize.dataset-group-role-without-kms-key-rejected.

Why (both): clients and SDK-level tests match on the refusal text to tell the two mis-pairings apart and to surface actionable guidance; an invented sentence breaks message-based branching and any log/alarm pattern keyed on AWS's wording, even though the error code is right.

Fix (both): in the CreateDatasetGroup handler's request validation (create_dataset_group.rs, the match on (role_arn, kms_key_arn)) — replace the two invented sentences with AWS's fixed text for each direction.

Traces: kms__personalize.dataset-group-kms-key-without-role-rejected, kms__personalize.dataset-group-role-without-kms-key-rejected.

## Evidence
Cause 1 — expected ('InvalidInputException', 'Please provide a valid Role ARN'); actual ('InvalidInputException', 'kmsKeyArn requires a roleArn with permission to access the key.').
Cause 2 — expected ('InvalidInputException', 'Provide a non-empty value for kms key arn for the provided role.'); actual ('InvalidInputException', 'roleArn is only valid when kmsKeyArn is also specified.').

## Steps to Reproduce
1. Create a KMS key and an IAM role trusting personalize.amazonaws.com with kms:Decrypt/GenerateDataKey/DescribeKey/ListGrants/CreateGrant.
2. Call CreateDatasetGroup(name=<n>, kmsKeyArn=<key arn>) with NO roleArn — observe 'kmsKeyArn requires a roleArn with permission to access the key.' instead of 'Please provide a valid Role ARN'.
3. Call CreateDatasetGroup(name=<n>, roleArn=<role arn>) with NO kmsKeyArn — observe 'roleArn is only valid when kmsKeyArn is also specified.' instead of 'Provide a non-empty value for kms key arn for the provided role.'
