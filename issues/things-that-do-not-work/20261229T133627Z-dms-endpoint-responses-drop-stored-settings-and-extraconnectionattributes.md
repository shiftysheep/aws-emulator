Issue-Source: trace-sweep-divergence
Issue-Trace: dms-s3-target-date-partition-enum-refusals
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-s3-target-date-partition-enum-refusals dms-kinesis-target-message-format-refusal mongodb-endpoint-auth-type-outside-allowed-values s3-endpoint-encoding-type-outside-allowed-values
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.ExtraConnectionAttributes
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.S3Settings.CompressionType
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.S3Settings.CsvDelimiter
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.S3Settings.CsvRowDelimiter
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.S3Settings.DatePartitionDelimiter
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.S3Settings.DatePartitionSequence
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.S3Settings.EnableStatistics
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.ServiceAccessRoleArn
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].ServiceAccessRoleArn
Issue-Key: dms|DeleteEndpoint|2xx->2xx|$.Endpoint.ServiceAccessRoleArn
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].ExtraConnectionAttributes
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].S3Settings.CompressionType
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].S3Settings.CsvDelimiter
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].S3Settings.CsvRowDelimiter
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].S3Settings.DatePartitionDelimiter
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].S3Settings.DatePartitionSequence
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].S3Settings.EnableStatistics
Issue-Key: dms|DeleteEndpoint|2xx->2xx|$.Endpoint.ExtraConnectionAttributes
Issue-Key: dms|DeleteEndpoint|2xx->2xx|$.Endpoint.S3Settings.CompressionType
Issue-Key: dms|DeleteEndpoint|2xx->2xx|$.Endpoint.S3Settings.CsvDelimiter
Issue-Key: dms|DeleteEndpoint|2xx->2xx|$.Endpoint.S3Settings.CsvRowDelimiter
Issue-Key: dms|DeleteEndpoint|2xx->2xx|$.Endpoint.S3Settings.DatePartitionDelimiter
Issue-Key: dms|DeleteEndpoint|2xx->2xx|$.Endpoint.S3Settings.DatePartitionSequence
Issue-Key: dms|DeleteEndpoint|2xx->2xx|$.Endpoint.S3Settings.EnableStatistics
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.MongoDbSettings.AuthMechanism
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.MongoDbSettings.ExtractDocId
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.MongoDbSettings.KmsKeyId
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].MongoDbSettings.AuthMechanism
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].MongoDbSettings.ExtractDocId
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].MongoDbSettings.KmsKeyId
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.S3Settings.DatePartitionEnabled
Issue-Key: dms|DescribeEndpoints|2xx->2xx|$.Endpoints[*].S3Settings.DatePartitionEnabled
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: 8401ce031e60b4b812f646b5143698282e148bf0

# DMS endpoint responses drop stored settings and ExtraConnectionAttributes and emit settings enums in the wrong case

> _Note: this issue was identified against the code base at commit `8401ce031e60b4b812f646b5143698282e148bf0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpoint

## Description
This issue bundles TEN distinct causes, all of them defects in how the emulator projects a stored DMS endpoint back onto the wire. A fixer must close ALL TEN before submitting. They share one root shape: the `Endpoint` structure the emulator returns is a thin echo of the request rather than the fully-populated resource AWS returns — top-level `ServiceAccessRoleArn` is dropped, the per-engine settings struct is not defaulted, the server-rendered `ExtraConnectionAttributes` string is never synthesized, and settings enums are returned in the case they arrived in rather than the case AWS stores them in. Because `CreateEndpoint`, `DescribeEndpoints` and `DeleteEndpoint` all return the same `Endpoint` shape (Smithy: CreateEndpointResponse.Endpoint / DescribeEndpointsResponse.Endpoints[] / DeleteEndpointResponse.Endpoint all target `Endpoint`), each defect shows up once per operation, which is why the same field appears as three separate causes below.

NOTE: these are NOT covered by the open issue `20261224T210906Z-dms-describeendpointsettings-reports-applicability-both-and-drops-numeric.md`. That issue is about the static `DescribeEndpointSettings` catalogue; everything below is about a concrete endpoint resource created by `CreateEndpoint` and read back.

--- Cause 1 of 10: CreateEndpoint drops top-level ServiceAccessRoleArn (Kinesis target) ---
AWS: Smithy: CreateEndpointMessage.ServiceAccessRoleArn (String) and Endpoint.ServiceAccessRoleArn (String). Recorded behavior: when `ServiceAccessRoleArn` is supplied at the top level of CreateEndpoint, AWS stores it and echoes it back on the created `Endpoint` alongside the engine-specific copy inside `KinesisSettings.ServiceAccessRoleArn`.
Emulator: returns 200 with `Endpoint.ServiceAccessRoleArn` absent entirely (`missing (expected '<role arn from the request>', got None)`); only the nested `KinesisSettings.ServiceAccessRoleArn` survives.
Why: a client that reads the role off the top-level field — the field the CreateEndpoint input accepts it on — sees null and concludes the endpoint has no service-access role, so it re-issues ModifyEndpoint or refuses to start a task it believes is unauthorized.
Fix: the Endpoint projection used by the CreateEndpoint handler, plus the CreateEndpoint state writer that must persist the top-level ServiceAccessRoleArn rather than only folding it into the settings struct.
Traces: dms-kinesis-target-message-format-refusal#task#7.

--- Cause 2 of 10: DescribeEndpoints drops top-level ServiceAccessRoleArn ---
AWS: same field, read back through DescribeEndpoints (Smithy: DescribeEndpointsResponse.Endpoints targets EndpointList of `Endpoint`). AWS returns `Endpoints[0].ServiceAccessRoleArn` populated with the stored value.
Emulator: 200 with `Endpoints[0].ServiceAccessRoleArn: missing (expected the stored role arn, got None)`.
Why: the listing path and the create path are equally blind, so the client cannot recover the role by re-describing — the value is unobtainable for the life of the endpoint.
Fix: the shared Endpoint projection invoked by the DescribeEndpoints handler.
Traces: dms-kinesis-target-message-format-refusal#task#9.

--- Cause 3 of 10: DeleteEndpoint drops top-level ServiceAccessRoleArn ---
AWS: DeleteEndpoint returns the deleted resource (Smithy: DeleteEndpointResponse.Endpoint targets `Endpoint`), with ServiceAccessRoleArn still populated.
Emulator: 200 with `Endpoint.ServiceAccessRoleArn: missing (expected the stored role arn, got None)`.
Why: a client that captures the delete response as its audit record of what was torn down loses the role binding.
Fix: the shared Endpoint projection invoked by the DeleteEndpoint handler.
Traces: dms-kinesis-target-message-format-refusal#task#11.

--- Cause 4 of 10: CreateEndpoint (S3 target) omits S3Settings defaults and ExtraConnectionAttributes, and returns DatePartition enums upper-cased ---
AWS: Smithy: S3Settings.DatePartitionDelimiter targets enum DatePartitionDelimiterValue {SLASH, UNDERSCORE, DASH, NONE}; S3Settings.DatePartitionSequence targets enum DatePartitionSequenceValue {YYYYMMDD, YYYYMMDDHH, YYYYMM, MMYYYYDD, DDMMYYYY}. Recorded behavior only for the normalization and the defaulting: AWS accepts the upper-case enum token on input but READS IT BACK LOWER-CASED (`DASH` in, `dash` out; `DDMMYYYY` in, `ddmmyyyy` out); it also fills unsupplied S3 settings with their documented defaults (`CompressionType` = `NONE`, `CsvDelimiter` = `,`, `CsvRowDelimiter` = `\n`, `EnableStatistics` = true — the same defaults DescribeEndpointSettings advertises) and synthesizes a server-rendered `ExtraConnectionAttributes` string from the effective settings, as `name=value;` pairs in ascending name order terminated by `;` (e.g. `bucketFolder=...;bucketName=...;compressionType=NONE;csvDelimiter=,;csvRowDelimiter=\n;datePartitionDelimiter=DASH;datePartitionEnabled=true;datePartitionSequence=DDMMYYYY;` — the names and the ordering and the trailing `;` are the fixed template, the values come from the request and from the applied defaults).
Emulator: 200, but `Endpoint.ExtraConnectionAttributes` is absent, `S3Settings.CompressionType`/`CsvDelimiter`/`CsvRowDelimiter`/`EnableStatistics` are all absent instead of defaulted, and `S3Settings.DatePartitionDelimiter` comes back `'DASH'` where AWS returns `'dash'` and `DatePartitionSequence` comes back `'DDMMYYYY'` where AWS returns `'ddmmyyyy'`.
Why: a client that round-trips an endpoint — read it, change one field, ModifyEndpoint — loses every defaulted S3 setting on the way through, and any client that compares the readback enum against the token it sent, or parses ExtraConnectionAttributes (the only place DMS exposes the effective merged configuration), mismatches or gets nothing.
Fix: the CreateEndpoint handler's S3Settings defaulting, the Endpoint serializer's enum case normalization for the DatePartition* members, and the ExtraConnectionAttributes renderer in the Endpoint projection.
Traces: dms-s3-target-date-partition-enum-refusals#task#7.

--- Cause 5 of 10: DescribeEndpoints (S3 target) shows the same missing defaults, missing ExtraConnectionAttributes and wrong enum case ---
AWS: as Cause 4, read back through DescribeEndpoints.
Emulator: 200 with `Endpoints[0].ExtraConnectionAttributes` absent, `Endpoints[0].S3Settings.CompressionType`/`CsvDelimiter`/`CsvRowDelimiter`/`EnableStatistics` absent, `DatePartitionDelimiter` `'DASH'` (expected `'dash'`) and `DatePartitionSequence` `'DDMMYYYY'` (expected `'ddmmyyyy'`), plus `Endpoints[0].ServiceAccessRoleArn` absent.
Why: confirms the gap is in stored state / projection, not in one handler — a client cannot recover the effective configuration by re-listing.
Fix: the shared Endpoint projection reached from DescribeEndpoints.
Traces: dms-s3-target-date-partition-enum-refusals#task#9.

--- Cause 6 of 10: DeleteEndpoint (S3 target) shows the same missing defaults, missing ExtraConnectionAttributes and wrong enum case ---
AWS: as Cause 4, returned on the delete response.
Emulator: 200 with `Endpoint.ExtraConnectionAttributes` absent, the four S3 defaults absent, `DatePartitionDelimiter` `'DASH'` (expected `'dash'`), `DatePartitionSequence` `'DDMMYYYY'` (expected `'ddmmyyyy'`) and `Endpoint.ServiceAccessRoleArn` absent.
Fix: the shared Endpoint projection reached from DeleteEndpoint.
Traces: dms-s3-target-date-partition-enum-refusals#task#10.

--- Cause 7 of 10: CreateEndpoint (MongoDB source) omits MongoDbSettings defaults, KmsKeyId and ExtraConnectionAttributes ---
AWS: Smithy: MongoDbSettings.AuthMechanism targets enum AuthMechanismValue {default, mongodb_cr, scram_sha_1}; MongoDbSettings.AuthType targets enum AuthTypeValue {no, password}; MongoDbSettings.ExtractDocId is a String; CreateEndpointMessage.KmsKeyId is a String. Recorded behavior: AWS fills the unsupplied MongoDB settings with their defaults (`AuthMechanism` = `default`, `ExtractDocId` = the string `false`), assigns the account's default DMS KMS key to `MongoDbSettings.KmsKeyId` when none is supplied, and renders `ExtraConnectionAttributes` from the effective settings (`authMechanism=DEFAULT;authType=PASSWORD;extractDocId=false;` — the member names, the `;` separators and the upper-cased rendering of enum values are the fixed template; the values come from the request and the applied defaults).
Emulator: 200 with `Endpoint.ExtraConnectionAttributes` absent and `Endpoint.MongoDbSettings.AuthMechanism`, `.ExtractDocId` and `.KmsKeyId` all absent.
Why: a client reading back a MongoDB endpoint sees an unconfigured settings block and cannot tell which auth mechanism or KMS key the endpoint will actually use.
Fix: the CreateEndpoint handler's MongoDbSettings defaulting (including default-KMS-key assignment) and the ExtraConnectionAttributes renderer in the Endpoint projection.
Traces: mongodb-endpoint-auth-type-outside-allowed-values#task#3.

--- Cause 8 of 10: DescribeEndpoints (MongoDB source) shows the same missing MongoDbSettings defaults, KmsKeyId and ExtraConnectionAttributes ---
AWS: as Cause 7, read back through DescribeEndpoints.
Emulator: 200 with `Endpoints[0].ExtraConnectionAttributes`, `Endpoints[0].MongoDbSettings.AuthMechanism`, `.ExtractDocId` and `.KmsKeyId` all absent.
Fix: the shared Endpoint projection reached from DescribeEndpoints.
Traces: mongodb-endpoint-auth-type-outside-allowed-values#task#4.

--- Cause 9 of 10: CreateEndpoint (S3 target, encoding-type fixture) omits S3Settings defaults, ServiceAccessRoleArn and ExtraConnectionAttributes ---
AWS: as Cause 4 for the defaulting and rendering. Here `DatePartitionEnabled` is a Boolean that AWS defaults to false and renders into ExtraConnectionAttributes as `datePartitionEnabled=false;`.
Emulator: 200 with `Endpoint.ExtraConnectionAttributes` absent, `S3Settings.CompressionType`/`CsvDelimiter`/`CsvRowDelimiter`/`EnableStatistics`/`DatePartitionEnabled` absent, and `Endpoint.ServiceAccessRoleArn` absent. This is a second, independent fixture exercising the same projection on a different S3 request shape — notably it shows the Boolean `DatePartitionEnabled` is dropped rather than defaulted to false, which Cause 4 did not reach.
Fix: the CreateEndpoint handler's S3Settings defaulting (Boolean members included) and the Endpoint projection.
Traces: s3-endpoint-encoding-type-outside-allowed-values#task#6.

--- Cause 10 of 10: DescribeEndpoints (S3 target, encoding-type fixture) shows the same omissions ---
AWS: as Cause 9, read back through DescribeEndpoints.
Emulator: 200 with `Endpoints[0].ExtraConnectionAttributes`, the five S3 settings and `Endpoints[0].ServiceAccessRoleArn` all absent.
Fix: the shared Endpoint projection reached from DescribeEndpoints.
Traces: s3-endpoint-encoding-type-outside-allowed-values#task#7.

## Evidence
All ten causes replayed at HTTP 200 with the expected status, so the divergence is purely in the response body.

Cause 1 — dms-kinesis-target-message-format-refusal#task#7 (CreateEndpoint):
  $.Endpoint.ServiceAccessRoleArn: missing (expected an IAM role arn, got None)
Cause 2 — dms-kinesis-target-message-format-refusal#task#9 (DescribeEndpoints):
  $.Endpoints[0].ServiceAccessRoleArn: missing (expected an IAM role arn, got None)
Cause 3 — dms-kinesis-target-message-format-refusal#task#11 (DeleteEndpoint):
  $.Endpoint.ServiceAccessRoleArn: missing (expected an IAM role arn, got None)
Cause 4 — dms-s3-target-date-partition-enum-refusals#task#7 (CreateEndpoint):
  $.Endpoint.ExtraConnectionAttributes: missing (expected 'bucketFolder=...;bucketName=...;compressionType=NONE;csvDelimiter=,;csvRowDelimiter=\n;datePartitionDelimiter=DASH;datePartitionEnabled=true;datePartitionSequence=DDMMYYYY;', got None)
  $.Endpoint.S3Settings.CompressionType: missing (expected 'NONE', got None)
  $.Endpoint.S3Settings.CsvDelimiter: missing (expected ',', got None)
  $.Endpoint.S3Settings.CsvRowDelimiter: missing (expected '\n', got None)
  $.Endpoint.S3Settings.EnableStatistics: missing (expected True, got None)
  $.Endpoint.S3Settings.DatePartitionDelimiter: value_mismatch (expected 'dash', got 'DASH')
  $.Endpoint.S3Settings.DatePartitionSequence: value_mismatch (expected 'ddmmyyyy', got 'DDMMYYYY')
  $.Endpoint.ServiceAccessRoleArn: missing (expected an IAM role arn, got None)
Cause 5 — dms-s3-target-date-partition-enum-refusals#task#9 (DescribeEndpoints): identical set under $.Endpoints[0].
Cause 6 — dms-s3-target-date-partition-enum-refusals#task#10 (DeleteEndpoint): identical set under $.Endpoint.
Cause 7 — mongodb-endpoint-auth-type-outside-allowed-values#task#3 (CreateEndpoint):
  $.Endpoint.ExtraConnectionAttributes: missing (expected 'authMechanism=DEFAULT;authType=PASSWORD;extractDocId=false;', got None)
  $.Endpoint.MongoDbSettings.AuthMechanism: missing (expected 'default', got None)
  $.Endpoint.MongoDbSettings.ExtractDocId: missing (expected 'false', got None)
  $.Endpoint.MongoDbSettings.KmsKeyId: missing (expected a KMS key id, got None)
Cause 8 — mongodb-endpoint-auth-type-outside-allowed-values#task#4 (DescribeEndpoints): identical set under $.Endpoints[0].
Cause 9 — s3-endpoint-encoding-type-outside-allowed-values#task#6 (CreateEndpoint):
  $.Endpoint.ExtraConnectionAttributes: missing (expected 'bucketFolder=...;bucketName=...;compressionType=NONE;csvDelimiter=,;csvRowDelimiter=\n;datePartitionEnabled=false;', got None)
  $.Endpoint.S3Settings.CompressionType / CsvDelimiter / CsvRowDelimiter / EnableStatistics / DatePartitionEnabled: all missing (expected 'NONE', ',', '\n', True, False)
  $.Endpoint.ServiceAccessRoleArn: missing
Cause 10 — s3-endpoint-encoding-type-outside-allowed-values#task#7 (DescribeEndpoints): identical set under $.Endpoints[0].

Model citations: Smithy CreateEndpoint input/output and DescribeEndpoints/DeleteEndpoint output all carry the `Endpoint` shape; DatePartitionDelimiterValue = {SLASH, UNDERSCORE, DASH, NONE}; DatePartitionSequenceValue = {YYYYMMDD, YYYYMMDDHH, YYYYMM, MMYYYYDD, DDMMYYYY}; AuthMechanismValue = {default, mongodb_cr, scram_sha_1}; AuthTypeValue = {no, password}. The lower-cased readback of DatePartition* and the server-rendered ExtraConnectionAttributes string are recorded behavior only — the model does not state them.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus().
2. Causes 1-3: replay fixture `dms-kinesis-target-message-format-refusal`, steps task#7 (CreateEndpoint), task#9 (DescribeEndpoints) and task#11 (DeleteEndpoint). Each creates/reads a Kinesis target endpoint with a top-level ServiceAccessRoleArn; assert that field is present on the returned Endpoint.
3. Causes 4-6: replay fixture `dms-s3-target-date-partition-enum-refusals`, steps task#7, task#9, task#10. Create an S3 target endpoint with DatePartitionDelimiter=DASH and DatePartitionSequence=DDMMYYYY and no CompressionType/CsvDelimiter/CsvRowDelimiter/EnableStatistics; assert the readback lower-cases both enums, fills the four defaults, and carries a rendered ExtraConnectionAttributes.
4. Causes 7-8: replay fixture `mongodb-endpoint-auth-type-outside-allowed-values`, steps task#3 and task#4. Create a MongoDB source endpoint without AuthMechanism/ExtractDocId/KmsKeyId; assert all three are defaulted on readback and ExtraConnectionAttributes is rendered.
5. Causes 9-10: replay fixture `s3-endpoint-encoding-type-outside-allowed-values`, steps task#6 and task#7. Same as step 3 but exercising the Boolean DatePartitionEnabled default and the top-level ServiceAccessRoleArn.
6. All ten steps must pass before the fix is submitted.
