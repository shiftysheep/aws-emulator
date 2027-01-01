Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__kms.ml-transform-kms-key-id-that-does-not-exist-rejected glue__kms.ml-transform-sse-kms-key-the-role-cannot-describe-rejected
Issue-Key: glue__kms.ml-transform-kms-key-id-that-does-not-exist-rejected|_refusal#27|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: glue__kms.ml-transform-sse-kms-key-the-role-cannot-describe-rejected|_refused#29|AssertionError|raise AssertionError(f"the request was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.kms#TrentService
Issue-Commit: 0292265cc2e9294f6c5beac027099d5c90ca8aa7

# glue__kms: CreateMLTransform never enforces the input-record-table column bound, so a transform over a >100-column table is created instead of refused (and the KMS key checks behind it are unreachable)

> _Note: this issue was identified against the code base at commit `0292265cc2e9294f6c5beac027099d5c90ca8aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMLTransform

## Description
One net-new root cause in the Glue (sdkId glue, com.amazonaws.glue#AWSGlue) ML-transform surface, reached by two behavioral checks that both replayed with verdict=mismatch and neither of which was marked ALREADY FILED or OWNED, so it is covered by no open issue.

Cause 1 of 1 — CreateMLTransform does not validate the schema width of the tables named in InputRecordTables, so a request whose input record table has more than 100 columns is accepted and a transform is created.
AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): CreateMLTransform.InputRecordTables @required (GlueTables, @length 0..10), Parameters @required, Role @required; modeled errors include InvalidInputException (client, httpError 400 defaulted), and output is a single TransformId. The model does not state the per-table column bound — recorded behavior only: a FIND_MATCHES transform whose InputRecordTables names a catalog table carrying 101 columns is refused with HTTP 400, code InvalidInputException, message `Number of columns in schema exceeded the maximum allowed number`, and NO transform is created (GetMLTransforms with Filter={'Name': <name>} lists none). The message is entirely fixed text; it interpolates nothing from the request. This refusal happens after the role/encryption checks, which is exactly why both checks use a 101-column table as their control: the same request that is otherwise valid must still stop at this bound.
Emulator: the call returns HTTP 200 with a TransformId (e.g. {'TransformId': 'tfm-<hex>'}) and leaves a real transform behind; nothing refuses the over-wide input table.
Why: two things break for a client. First, a client that builds FIND_MATCHES transforms from catalog tables relies on this refusal to tell it a candidate table is too wide for the matching engine before it spends anything; against the emulator the create silently succeeds and the client carries a transform AWS would never have, so its later StartMLEvaluationTaskRun/GetMLTransform flow diverges and its "prune the column list and retry" branch never runs. Second, because the accept happens at the control step, everything the same operation is supposed to do BEHIND this bound is unverifiable against the emulator: whether an SSE-KMS TransformEncryption.MlUserDataEncryption.KmsKeyId naming no key in the account/Region (or a value that is no key identifier at all) is refused with InvalidInputException `KmsKeyId does not exist or user does not have access to it.`, and whether the key is read AS the transform's Role so that a role without kms:DescribeKey is refused with AccessDeniedException carrying KMS's own denial sentence. Those two behaviours were never exercised, and a fixer closing this cause should re-replay the two checks to see whether they then pass or expose further divergence.
Fix: CreateMLTransform's validation in the Glue ML-transform handler — after resolving each InputRecordTables entry against the catalog, refuse a table whose StorageDescriptor.Columns exceeds the maximum allowed number with InvalidInputException and that fixed sentence, creating no transform and leaving no state. The ordering matters: the key/role checks must still run before it, per the checks' sequence.
Traces: glue__kms.ml-transform-kms-key-id-that-does-not-exist-rejected, glue__kms.ml-transform-sse-kms-key-the-role-cannot-describe-rejected.

## Evidence
Behavioral replay (suite simparity-behavioral-aws-v1) against the booted emulator: service glue__kms scored 0/2 (0%), both failures verdict=mismatch, listed under the `### glue__kms` heading with no ALREADY FILED / OWNED marker.

glue__kms.ml-transform-kms-key-id-that-does-not-exist-rejected (check line 131, create_with -> _refusal):
  AssertionError: expected a refusal, the call succeeded: {'TransformId': 'tfm-<hex>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  The request was CreateMLTransform(Name=<generated>, Role=<role trusting glue.amazonaws.com>, GlueVersion='4.0', MaxCapacity=2.0, InputRecordTables=[{DatabaseName: <db>, TableName: 'customer_rows'}], Parameters={'TransformType':'FIND_MATCHES','FindMatchesParameters':{'PrimaryKeyColumnName':'attr0'}}, TransformEncryption={'MlUserDataEncryption':{'MlUserDataEncryptionMode':'SSE-KMS','KmsKeyId':<the check's own real key ARN>}}), over a table created with 101 string columns. Expected ('InvalidInputException', 'Number of columns in schema exceeded the maximum allowed number').

glue__kms.ml-transform-sse-kms-key-the-role-cannot-describe-rejected (check line 125, attempt -> _refused):
  AssertionError: the request was accepted: {'TransformId': 'tfm-<hex>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Same control shape with TransformEncryption={'MlUserDataEncryption':{'MlUserDataEncryptionMode':'DISABLED'}} over a 101-column table ('wide_records'). Expected ('InvalidInputException', 'Number of columns in schema exceeded the maximum allowed number').

In both cases the KMS key used by the control is a key the check itself created via kms.create_key, the role is a freshly created role that trusts glue.amazonaws.com and may kms:DescribeKey, and the transform ids/request ids shown are this run's generated values — the requirement is the 400 + InvalidInputException + that fixed sentence and that no transform is left behind.

## Steps to Reproduce
1. glue.create_database(DatabaseInput={'Name': 'mlwide_db'}).
2. glue.create_table(DatabaseName='mlwide_db', TableInput={'Name':'wide_records','TableType':'EXTERNAL_TABLE','StorageDescriptor':{'Columns':[{'Name': f'field_{n:03d}','Type':'string'} for n in range(101)],'Location':'s3://mlwide-db/wide_records/','SerdeInfo':{'SerializationLibrary':'org.apache.hadoop.hive.serde2.lazy.LazySimpleSerDe'}}}) — 101 columns, one past the bound.
3. iam.create_role(...) with a trust policy for glue.amazonaws.com and an inline policy allowing glue:GetDatabase/glue:GetTable (and kms:DescribeKey for the encrypted variant).
4. glue.create_ml_transform(Name='tf1', Role=<that role ARN>, GlueVersion='4.0', MaxCapacity=2.0, InputRecordTables=[{'DatabaseName':'mlwide_db','TableName':'wide_records'}], Parameters={'TransformType':'FIND_MATCHES','FindMatchesParameters':{'PrimaryKeyColumnName':'field_000'}}, TransformEncryption={'MlUserDataEncryption':{'MlUserDataEncryptionMode':'DISABLED'}}).
   AWS: HTTP 400, InvalidInputException, 'Number of columns in schema exceeded the maximum allowed number'. Emulator: HTTP 200 with a TransformId.
5. glue.get_ml_transforms(Filter={'Name':'tf1'}) — AWS lists none; the emulator lists the transform it should not have created.
6. Re-replay both check ids in trace_ids; with the bound enforced they continue into the SSE-KMS KmsKeyId resolution and the kms:DescribeKey denial assertions, which this accept has so far kept unexercised.
