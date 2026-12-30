Issue-Source: trace-sweep-divergence
Issue-Trace: s3t-create-table-kms-alias-arn-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3t-create-table-kms-alias-arn-rejected s3t-create-table-kms-key-arn-length-bound s3t-create-table-tag-key-length-bound s3t-create-table-unknown-storage-class-rejected s3tables-table-tag-value-length-bounds-at-create s3tables-table-name-length-bounds-at-create
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables|CreateTable|4xx->4xx|$.message
Issue-Key: s3tables|CreateTable|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: s3tables|CreateTable|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 5bef733fa97b4c3df2e691d54985df890dc9e565

# CreateTable parameter rejections use the wrong status, error type and message (3 causes)

> _Note: this issue was identified against the code base at commit `5bef733fa97b4c3df2e691d54985df890dc9e565`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
S3 Tables CreateTable validates its request members (encryptionConfiguration.kmsKeyArn, tags keys/values, storageClassConfiguration.storageClass, name) and refuses a bad one with a modeled, parameter-specific 400 BadRequestException. The emulator's CreateTable path instead (a) falls through to a bucket-existence NotFoundException for some rejectable parameter values, and (b) where it does refuse with 400, emits generic framework-constraint text and an error type that is not in this service's model at all. Three distinct causes, all in CreateTable's request validation; they are net-new and are NOT covered by the open issue 20261229T124414Z-kms-s3-s3tables-createtable-accepts-a-customer-managed.md (that one is about a CMK whose key policy omits the S3 Tables maintenance principal being ACCEPTED, not about the status/code/message of a rejection).

Cause 1 of 3 - a rejectable encryption/tag parameter is answered with 404 NotFoundException 'The specified bucket does not exist.' instead of a 400 BadRequestException about the parameter (fixture s3t-create-table-kms-alias-arn-rejected, step task#2; same cluster: s3t-create-table-kms-key-arn-length-bound#task#2, s3t-create-table-tag-key-length-bound#task#1, s3t-create-table-tag-key-length-bound#task#3).
  AWS: CreateTable on an EXISTING table bucket whose encryptionConfiguration.kmsKeyArn names something that is not a usable key ARN (e.g. an alias ARN, or an ARN outside the modeled bound) is refused with HTTP 400 and the x-amzn-errortype of the modeled client error for a malformed request; the recorded response carries message 'The specified KMS key ARN does not exist.' Smithy: EncryptionConfiguration.kmsKeyArn @length min 1 max 2048, @pattern ^(arn:aws[-a-z0-9]*:kms:[-a-z0-9]*:[0-9]{12}:key/.+)$; Tags key TagKey @length min 1 max 128, value TagValue @length min 0 max 256; CreateTable errors are BadRequestException(400), ConflictException(409), ForbiddenException(403), NotFoundException(404), TooManyRequestsException(429), InternalServerErrorException(500). NotFoundException is documented 'The request was rejected because the specified resource could not be found' - the table bucket in these steps DOES exist (it was created earlier in the same fixture), so 404 is not an available answer. In the message 'The specified KMS key ARN does not exist.' the whole sentence is fixed text; nothing in it comes from the request.
  Emulator: answers HTTP 404 with x-amzn-errortype NotFoundException and message 'The specified bucket does not exist.' - i.e. it reports the existing table bucket as missing instead of reporting the offending parameter. Replay: 'status: expected 400, got 404; $.message value_mismatch (expected "The specified KMS key ARN does not exist.", got "The specified bucket does not exist."); $headers.x-amzn-errortype shape_mismatch (got NotFoundException)'.
  Why: a client that distinguishes 4xx classes sees 'bucket missing' and retries bucket creation or aborts the whole workflow, instead of correcting the KMS key / tag it actually got wrong; SDK error-shape dispatch binds NotFoundException handlers rather than BadRequestException ones. Hypothesis: the handler resolves the tableBucketARN only after (or instead of) validating these members, so any request it cannot place falls into the not-found branch.
  Fix: CreateTable's request validation and its error mapping - validate encryptionConfiguration.kmsKeyArn and tags before/independently of bucket lookup, and return BadRequestException (400) with the parameter-specific message; reserve NotFoundException for a bucket/namespace that genuinely is not in state.
  Traces: s3t-create-table-kms-alias-arn-rejected#task#2 (representative), s3t-create-table-kms-key-arn-length-bound#task#2, s3t-create-table-tag-key-length-bound#task#1, s3t-create-table-tag-key-length-bound#task#3.

Cause 2 of 3 - an out-of-enum storage class is refused with a generic constraint message and an unmodeled error type (fixture s3t-create-table-unknown-storage-class-rejected, step task#1; same cluster: s3tables-table-tag-value-length-bounds-at-create#task#4).
  AWS: storageClassConfiguration.storageClass is a required enum whose only values are STANDARD and INTELLIGENT_TIERING (Smithy: StorageClassConfiguration.storageClass -> StorageClass enum [STANDARD, INTELLIGENT_TIERING]). A value outside that set is refused with HTTP 400 and the service's own message 'The specified storage class is not valid.' - the entire sentence is fixed text, with no request value interpolated - carrying one of the modeled CreateTable errors (BadRequestException is the 400 one; ValidationException is not bound to this service).
  Emulator: returns HTTP 400 but with x-amzn-errortype ValidationException and the generic framework message "1 validation error detected: Value at 'storageClassConfiguration.storageClass' failed to satisfy constraint: Member must satisfy enum value set: [INTELLIGENT_TIERING, STANDARD]".
  Why: the error code ValidationException does not exist in the S3 Tables model, so SDK/typed-exception dispatch cannot match it and the error surfaces as an unmodeled/unknown service error; message-matching clients and any text assertion also break. The status is right, so the fault is purely code+wording.
  Fix: CreateTable's validation layer for s3tables must not emit the shared generic constraint-violation shape - map enum/length violations onto this service's modeled 400 error with its own wording.
  Traces: s3t-create-table-unknown-storage-class-rejected#task#1 (representative), s3tables-table-tag-value-length-bounds-at-create#task#4.

Cause 3 of 3 - a missing/empty table name is reported as an invalid name rather than an absent one (fixture s3tables-table-name-length-bounds-at-create, step task#6).
  AWS: name is a required member of CreateTableRequest, TableName @length min 1 max 255, @pattern ^[0-9a-z_]*$. AWS distinguishes 'no name supplied' from 'name supplied but not acceptable': the recorded 400 for the absent/empty-name request is 'A table name is not specified', which is fixed text for that error class, while 'The specified table name is not valid.' is the message for a name that is present but violates the pattern/length.
  Emulator: returns HTTP 400 (correct) but with message 'The specified table name is not valid.' for the absent/empty name, collapsing the two distinct refusals onto the name-invalid wording.
  Why: a client (or a user-facing console/CLI built on it) is told to fix the characters of a name it never sent, so the actual defect - the omitted required member - is not surfaced; message assertions and localized error mapping both mis-route.
  Fix: CreateTable's validation ordering - emit the 'not specified' refusal when the required name member is absent or empty, before applying the TableName pattern/length check that produces the 'not valid' refusal.
  Traces: s3tables-table-name-length-bounds-at-create#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up true, 719 steps, 712 passed, 7 mismatched, score 99.0%). All 7 mismatches are s3tables CreateTable, clustering into the 3 causes above.

Cause 1 (divergence_key service=s3tables|CreateTable|status=400->404|keys=$.message,$headers.x-amzn-errortype,status), fixture s3t-create-table-kms-alias-arn-rejected step task#2:
  expected: HTTP 400, $.message 'The specified KMS key ARN does not exist.'
  actual:   HTTP 404, $.message 'The specified bucket does not exist.', $headers.x-amzn-errortype 'NotFoundException'
  affected_count 4: s3t-create-table-kms-alias-arn-rejected#task#2, s3t-create-table-kms-key-arn-length-bound#task#2, s3t-create-table-tag-key-length-bound#task#1, s3t-create-table-tag-key-length-bound#task#3

Cause 2 (divergence_key service=s3tables|CreateTable|status=400->400|keys=$.message,$headers.x-amzn-errortype), fixture s3t-create-table-unknown-storage-class-rejected step task#1:
  expected: HTTP 400, $.message 'The specified storage class is not valid.'
  actual:   HTTP 400, $.message "1 validation error detected: Value at 'storageClassConfiguration.storageClass' failed to satisfy constraint: Member must satisfy enum value set: [INTELLIGENT_TIERING, STANDARD]", $headers.x-amzn-errortype 'ValidationException' (a shape NOT bound to com.amazonaws.s3tables)
  affected_count 2: s3t-create-table-unknown-storage-class-rejected#task#1, s3tables-table-tag-value-length-bounds-at-create#task#4

Cause 3 (divergence_key service=s3tables|CreateTable|status=400->400|keys=$.message), fixture s3tables-table-name-length-bounds-at-create step task#6:
  expected: HTTP 400, $.message 'A table name is not specified'
  actual:   HTTP 400, $.message 'The specified table name is not valid.'
  affected_count 1.

Model evidence (services/service-com-amazonaws-s3tables-s3tablebuckets/smithy-model/com-amazonaws-s3tables-s3tablebuckets.json): CreateTable PUT /tables/{tableBucketARN}/{namespace}; errors BadRequestException(400), ConflictException(409), ForbiddenException(403), NotFoundException(404), TooManyRequestsException(429), InternalServerErrorException(500) - no ValidationException; name -> TableName @length 1..255 @pattern ^[0-9a-z_]*$; StorageClass enum [STANDARD, INTELLIGENT_TIERING]; EncryptionConfiguration.kmsKeyArn @length 1..2048 @pattern ^(arn:aws[-a-z0-9]*:kms:[-a-z0-9]*:[0-9]{12}:key/.+)$; Tags key TagKey @length 1..128, value TagValue @length 0..256.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and look at the s3tables CreateTable steps.
3. Cause 1: replay fixture s3t-create-table-kms-alias-arn-rejected to step task#2 - CreateTable on the table bucket created earlier in the fixture with encryptionConfiguration {sseAlgorithm: aws:kms, kmsKeyArn: <a KMS *alias* ARN>}. Observe HTTP 404 / NotFoundException / 'The specified bucket does not exist.' where 400 with 'The specified KMS key ARN does not exist.' is expected. Same with s3t-create-table-kms-key-arn-length-bound#task#2 (key ARN at the length bound) and s3t-create-table-tag-key-length-bound#task#1 / #task#3 (tag key at the 1/128-char bounds).
4. Cause 2: replay s3t-create-table-unknown-storage-class-rejected to step task#1 - CreateTable with storageClassConfiguration.storageClass set to a value outside [STANDARD, INTELLIGENT_TIERING]. Observe 400 with x-amzn-errortype ValidationException and the generic '1 validation error detected: ...' message instead of the modeled 400 error with 'The specified storage class is not valid.' Same cluster: s3tables-table-tag-value-length-bounds-at-create#task#4.
5. Cause 3: replay s3tables-table-name-length-bounds-at-create to step task#6 - CreateTable with the required name member absent/empty. Observe 400 with 'The specified table name is not valid.' instead of 'A table name is not specified'.
6. After fixing, re-replay all three fixtures (the representative plus both trace_ids bindings) - each cause must close independently.
