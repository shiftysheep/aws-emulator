Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__s3__s3tables.create-table-with-a-key-lacking-maintenance-access-rejected
Issue-Key: kms__s3__s3tables.create-table-with-a-key-lacking-maintenance-access-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3 com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# kms__s3__s3tables: CreateTable accepts a customer managed KMS key whose policy does not grant the S3 Tables maintenance principal, instead of refusing the table

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
Cause 1 of 1 — CreateTable never consults KMS about the key it is handed, so a table encrypted with a CMK that the S3 Tables maintenance principal cannot use is created instead of refused.

AWS: CreateTable's encryptionConfiguration may name sseAlgorithm='aws:kms' with a kmsKeyArn (Smithy: CreateTable input member encryptionConfiguration -> EncryptionConfiguration; modeled errors include BadRequestException, httpError 400). Before the table exists, S3 Tables verifies it can use that key for table maintenance: the key must exist, be enabled, and its resource policy must grant the service principal 'maintenance.s3tables.amazonaws.com' the cryptographic actions it needs. When that grant is absent the create is refused with HTTP 400 BadRequestException and the message 'Insufficient access to perform table maintenance. Ensure that the key used to encrypt the table still exists, is active, and has a resource policy granting access to the S3 service principal \'maintenance.s3tables.amazonaws.com\'.' — that message is entirely fixed text, it carries no value from the request. No table is created, so a following GetTable is NotFoundException with 'The specified table does not exist.' Once the key policy is amended to grant that principal, the same request creates the table. (Reference: the S3 Tables KMS permissions documentation the check cites; the error identity is also what the recording shows.)

Emulator: the create succeeds with HTTP 200 and returns a tableARN and versionToken even though the key's policy holds only an account-root statement and no maintenance grant. The handler stores the requested encryption configuration verbatim and never asks KMS anything: services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/create_table.rs lines 820-838 convert encryptionConfiguration through `crate::state::stored_encryption` (shape validation only) and lines 881-892 settle it onto the table; nothing between there and the table being inserted reads the key's existence, state or policy.

Why: a client relying on AWS's behavior gets a table that AWS would never have created. The refusal is the signal that the key policy is wrong — losing it means the misconfiguration is discovered only later, when maintenance (compaction, snapshot expiry) silently cannot read or write the table's data. Worse for tests and provisioning flows: the negative case cannot be reproduced at all, and a flow that creates the table only after amending the key policy cannot distinguish the two states.

Fix: the CreateTable handler's encryption path — it must resolve the named kmsKeyArn against the KMS service state and refuse with BadRequestException and the maintenance sentence when the key is absent, not enabled, or its key policy does not allow 'maintenance.s3tables.amazonaws.com' the cryptographic actions for this table bucket, before any table id, ARN or record is minted. The same authorization gate belongs wherever a table's encryption is set (table-level and bucket-default), so the created table's GetTableEncryption keeps reporting the caller's own key and the bucket default is untouched.

Traces: kms__s3__s3tables.create-table-with-a-key-lacking-maintenance-access-rejected. No existing open issue covers S3 Tables' use of a customer managed key.

## Evidence
Check kms__s3__s3tables.create-table-with-a-key-lacking-maintenance-access-rejected:
  Setup: kms:CreateKey with a policy holding only the account-root 'kms:*' statement (no statement for the service principal maintenance.s3tables.amazonaws.com); CreateTableBucket; CreateNamespace.
  Call: s3tables:CreateTable(tableBucketARN, namespace='ledger', name='invoices', format='ICEBERG', encryptionConfiguration={'sseAlgorithm': 'aws:kms', 'kmsKeyArn': <that key's ARN>}).
  Expected: HTTP 400 BadRequestException, message 'Insufficient access to perform table maintenance. Ensure that the key used to encrypt the table still exists, is active, and has a resource policy granting access to the S3 service principal \'maintenance.s3tables.amazonaws.com\'.' (all fixed text), and a following GetTable refused NotFoundException 'The specified table does not exist.'
  Actual: HTTP 200 with a tableARN and versionToken — 'AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'tableARN': 'arn:aws:s3tables:<region>:<account>:bucket/<bucket>/table/<uuid>', 'versionToken': '<token>'}'. (The ARN, uuid and token are per-run values, not part of the requirement.)

## Steps to Reproduce
1. kms:CreateKey with Policy = {Version 2012-10-17, Statement: [{Sid: AccountAdministers, Effect: Allow, Principal: {AWS: arn:aws:iam::<account>:root}, Action: 'kms:*', Resource: '*'}]} — i.e. no grant to maintenance.s3tables.amazonaws.com.
2. s3tables:CreateTableBucket(name=<bucket>) and s3tables:CreateNamespace(tableBucketARN, namespace=['ledger']).
3. s3tables:CreateTable(tableBucketARN, namespace='ledger', name='invoices', format='ICEBERG', encryptionConfiguration={'sseAlgorithm':'aws:kms','kmsKeyArn':<key ARN>}).
4. Observe HTTP 200 instead of 400 BadRequestException with the maintenance-access message; s3tables:GetTable then finds the table instead of answering NotFoundException.
5. kms:PutKeyPolicy adding an Allow for Principal {Service: maintenance.s3tables.amazonaws.com} on kms:GenerateDataKey/kms:Decrypt and repeat step 3 — AWS creates the table only at this point, the emulator cannot tell the two states apart.
6. Replay check kms__s3__s3tables.create-table-with-a-key-lacking-maintenance-access-rejected.
