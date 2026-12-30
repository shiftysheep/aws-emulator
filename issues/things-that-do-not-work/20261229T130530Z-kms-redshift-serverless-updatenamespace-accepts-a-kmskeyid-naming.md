Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__redshift-serverless.namespace-update-to-a-never-created-kms-key-rejected
Issue-Key: kms__redshift-serverless.namespace-update-to-a-never-created-kms-key-rejected|_refusal#18|AssertionError|raise AssertionError(f"the call was expected to be refused and succeeded: {answer!r}")
Issue-Finder-Service: com.amazonaws.redshiftserverless#RedshiftServerless
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.redshiftserverless#RedshiftServerless
Issue-Commit: 29528e51943b134459deac5d1be3c668a1139717

# kms__redshift-serverless: UpdateNamespace accepts a kmsKeyId naming a KMS key that was never created and moves the namespace onto it instead of refusing with ValidationException (1 cause)

> _Note: this issue was identified against the code base at commit `29528e51943b134459deac5d1be3c668a1139717`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateNamespace

## Description
Cause 1 of 1: UpdateNamespace does not verify that the kmsKeyId it is given names a key that exists and is usable in KMS.
Failing check: kms__redshift-serverless.namespace-update-to-a-never-created-kms-key-rejected
  AWS: Smithy models `UpdateNamespace` with `kmsKeyId: String` and the error `ValidationException` (errorKind client, httpError 400) among ConflictException/InternalServerException/ResourceNotFoundException. The model places no pattern or existence constraint on the member, so the existence check is recorded behavior: AWS resolves the key against KMS and, when the key cannot be reached, refuses with HTTP 400 `ValidationException` whose message fixed text is `Unable to proceed with requested operation. The key '` + the kmsKeyId exactly as the request gave it + `' is inaccessible. Restore the KMS key using the AWS KMS console and retry the operation.` The namespace is left untouched: a subsequent GetNamespace still reports the previous `kmsKeyId` (for a namespace created without one, the literal `AWS_OWNED_KMS_KEY`) and the namespace does not enter MODIFYING. The same request naming a key the caller did create is accepted and the new key ARN is read back once the namespace returns to AVAILABLE. KMS itself confirms the key is absent: DescribeKey on that ARN is refused `NotFoundException`.
  Emulator: the update is accepted with HTTP 200. The response body carries the namespace with `status: 'MODIFYING'` and `kmsKeyId` set to a key ARN the caller never asked for and KMS never created — the replay captured `'kmsKeyId': 'arn:aws:kms:us-west-2:000000000000:key/bec08281-01bd-4744-ab22-d62bf9b7d7b1'` in place of the requested made-up ARN, i.e. the handler neither validates the key nor echoes the requested value. No ValidationException is raised and the namespace's prior `AWS_OWNED_KMS_KEY` setting is discarded.
  Why: a client relying on AWS's behavior treats a successful UpdateNamespace as proof that the namespace is now encrypted under the key it named. Here a typo'd, deleted or cross-account key id silently "succeeds", so an encryption-at-rest configuration step that real AWS rejects at the API boundary appears to have landed; infrastructure tests of the rejection path (and any code branching on ValidationException) pass against the emulator and fail against AWS. Worse, the namespace is reported as sitting on a key that differs from both its previous key and the requested one, so the client's recorded encryption state is wrong in either direction.
  Fix: the redshift-serverless UpdateNamespace handler's input validation — resolve `kmsKeyId` against KMS (accepting the `AWS_OWNED_KMS_KEY` sentinel) before mutating namespace state, refuse an unresolvable key with HTTP 400 ValidationException carrying the message above with the requested key id interpolated, and leave the namespace's stored kmsKeyId and status unchanged on refusal; on the accepted path store and read back the key the request named.
  Traces: kms__redshift-serverless.namespace-update-to-a-never-created-kms-key-rejected

## Evidence
Expected (AWS): `redshift-serverless.UpdateNamespace(namespaceName=<ns>, kmsKeyId='arn:aws:kms:<region>:<account>:key/<uuid never created>')` is refused HTTP 400 with error code `ValidationException` and message `Unable to proceed with requested operation. The key '<the kmsKeyId from the request>' is inaccessible. Restore the KMS key using the AWS KMS console and retry the operation.` — fixed text is everything but the quoted key id, which is copied verbatim from the request. GetNamespace afterwards still reports `kmsKeyId == 'AWS_OWNED_KMS_KEY'` (the value from before the refused update).

Actual (emulator): HTTP 200. Replay captured the success body: `{'namespace': {'namespaceArn': 'arn:aws:redshift-serverless:us-west-2:000000000000:namespace/68a62906-...', 'namespaceName': 'sim2real-xsvc-rsnokey-1b5ebd1bb4e3', 'kmsKeyId': 'arn:aws:kms:us-west-2:000000000000:key/bec08281-01bd-4744-ab22-d62bf9b7d7b1', 'status': 'MODIFYING', ...}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}` — note the returned kmsKeyId is neither the pre-update `AWS_OWNED_KMS_KEY` nor the made-up ARN that was requested. Stack: `check_kms__redshift_serverless_namespace_update_to_a_never_created_kms_key_rejected.py` line 114 -> `_refusal` line 25: `AssertionError: the call was expected to be refused and succeeded: {...}`. The specific account id, region, namespace name and key UUIDs above are this run's generated values and are not part of the requirement.

The same check establishes the key really is absent first: `kms.DescribeKey(KeyId=<made-up arn>)` is refused `NotFoundException`, which the emulator gets right.

## Steps to Reproduce
1. kms.CreateKey(Description='...') — keep KeyMetadata.Arn as the valid control key.
2. redshift-serverless.CreateNamespace(namespaceName=<ns>, dbName='dev') with no kmsKeyId; confirm GetNamespace reports kmsKeyId == 'AWS_OWNED_KMS_KEY' and wait for status AVAILABLE.
3. Build missing_arn = 'arn:aws:kms:<region>:<account>:key/<a fresh random uuid4>' and confirm kms.DescribeKey(KeyId=missing_arn) is refused NotFoundException.
4. Call redshift-serverless.UpdateNamespace(namespaceName=<ns>, kmsKeyId=missing_arn).
   Observed: HTTP 200, namespace returned with status MODIFYING and an unrelated kmsKeyId.
   Expected: HTTP 400 ValidationException, "Unable to proceed with requested operation. The key '<missing_arn>' is inaccessible. Restore the KMS key using the AWS KMS console and retry the operation."
5. GetNamespace(namespaceName=<ns>): expected kmsKeyId still 'AWS_OWNED_KMS_KEY'.
6. Control: UpdateNamespace(namespaceName=<ns>, kmsKeyId=<the ARN from step 1>) must be accepted and GetNamespace must read that exact ARN back once status returns to AVAILABLE, with namespaceId unchanged.
