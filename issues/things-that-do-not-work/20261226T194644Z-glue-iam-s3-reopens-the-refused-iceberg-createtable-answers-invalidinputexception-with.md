Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__iam__s3.iceberg-create-table-by-a-caller-without-s3-put-object-rejected-until-granted
Issue-Key: glue__iam__s3.iceberg-create-table-by-a-caller-without-s3-put-object-rejected-until-granted|run#28|AssertionError|assert (code, msg) == (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3
Issue-Commit: 893cbf52920053bbd542bb0278c8711c1bc8162f

# REOPENS: the refused Iceberg CreateTable answers InvalidInputException with a raw S3 AccessDenied dump instead of AccessDeniedException "Access denied while creating metadata file in s3"

> _Note: this issue was identified against the code base at commit `893cbf52920053bbd542bb0278c8711c1bc8162f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
REOPENS 20261216T225108Z-glue-iam-s3-glue-createtable-for-an-iceberg-table-succeeds-for.md: its fix left the call refused.

That issue reported Glue CreateTable with OpenTableFormatInput/IcebergInput answering HTTP 200 for a caller without s3:PutObject on the table location. The create is now refused, but with the wrong error class and a message AWS never emits, so the check still fails on the refusal.

Cause 1 of 1 — AWS: creating an Iceberg table through Glue CreateTable writes the table's first metadata file under its S3 location with the CALLER's credentials, so a caller holding glue:CreateTable/GetTable/GetDatabase and s3:GetObject/s3:ListBucket but NOT s3:PutObject is refused with HTTP 400 `AccessDeniedException` and the message "Access denied while creating metadata file in s3" — the whole sentence is fixed text, with no identifier, ARN, key, request id or service name interpolated into it. The refused create registers no table (a following GetTable answers `EntityNotFoundException` with message "Entity Not Found") and leaves no object under the table location prefix; once s3:PutObject is granted, the identical CreateTable succeeds and the table's `metadata_location` parameter names an object under <location>/metadata/. (Smithy: CreateTable binds InvalidInputException, EntityNotFoundException, AlreadyExistsException, ResourceNotReadyException and others, but not AccessDeniedException — the AccessDeniedException code and its sentence are recorded behavior only.)

Emulator: refuses with HTTP 400 `InvalidInputException` and, as the message, a verbatim dump of the underlying S3 denial — "Exception occurred while writing metadata file to S3: User: <assumed-role ARN> is not authorized to perform: s3:PutObject on resource: \"<object ARN>\" because no identity-based policy allows the s3:PutObject action (Service: Amazon S3; Status Code: 403; Error Code: AccessDenied; Request ID: <uuid>; Proxy: null)". The variable parts there (the assumed-role ARN, the metadata object key with its generated UUID, and the request id) are per-run values that AWS does not put in this message at all; the fixed text itself is also not AWS's.

Why: a client branching on the refusal gets `InvalidInputException` — a bad-request class — where AWS reports an authorization failure, so least-privilege validation and any retry/escalation logic keyed on AccessDeniedException never fires; and anything matching or displaying Error.Message sees an un-stable, nested S3 exception dump instead of AWS's single fixed sentence.

Fix: the CreateTable handler's open-table-format (Iceberg) path — map the caller-credential S3 PutObject denial onto AccessDeniedException with the fixed message above rather than wrapping the S3 exception text in InvalidInputException. Traces: glue__iam__s3.iceberg-create-table-by-a-caller-without-s3-put-object-rejected-until-granted.

## Evidence
glue__iam__s3.iceberg-create-table-by-a-caller-without-s3-put-object-rejected-until-granted — CreateTable(DatabaseName=<db>, TableInput={'Name': 'visits_by_region', 'TableType': 'EXTERNAL_TABLE', 'StorageDescriptor': {'Location': 's3://<bucket>/warehouse/visits_by_region', 'Columns': [region_code string, visits bigint]}}, OpenTableFormatInput={'IcebergInput': {'MetadataOperation': 'CREATE', 'Version': '2'}}), called as a role without s3:PutObject, answered:
  ('InvalidInputException', 'Exception occurred while writing metadata file to S3: User: arn:aws:sts::000000000000:assumed-role/sim2real-xsvc-iceput-e9bd908382ef/iceberg-writer is not authorized to perform: s3:PutObject on resource: "arn:aws:s3:::sim2real-xsvc-ice-put-77cf917a3b16/warehouse/visits_by_region/metadata/00000-1882ef4f-afb5-7652-421c-00c83f72ba66.metadata.json" because no identity-based policy allows the s3:PutObject action (Service: Amazon S3; Status Code: 403; Error Code: AccessDenied; Request ID: 376ea2da-34ef-4231-aebc-445db4a72cbb; Proxy: null)')
Expected: ('AccessDeniedException', 'Access denied while creating metadata file in s3'). The role ARN, bucket/database/table names, metadata object UUID and request id above are this run's values and are not part of the required message — AWS's message carries none of them.
The check asserts the refusal first, so the later steps (GetTable answering EntityNotFoundException 'Entity Not Found', no objects under the prefix, and the create succeeding once s3:PutObject is granted with metadata_location under <location>/metadata/) were not reached and are unverified.

## Steps to Reproduce
1. Create an S3 bucket and a Glue database.
2. Create a role trusted by the account root with an inline policy allowing glue:GetDatabase/glue:GetTable/glue:CreateTable on the catalog, database and table, plus s3:GetObject and s3:ListBucket on the bucket — and NOT s3:PutObject. Assume it.
3. As that role call glue.create_table(DatabaseName=<db>, TableInput={'Name': 'visits_by_region', 'TableType': 'EXTERNAL_TABLE', 'StorageDescriptor': {'Location': 's3://<bucket>/warehouse/visits_by_region', 'Columns': [{'Name':'region_code','Type':'string'},{'Name':'visits','Type':'bigint'}]}}, OpenTableFormatInput={'IcebergInput': {'MetadataOperation': 'CREATE', 'Version': '2'}}) and print response['Error']['Code'] and ['Message'].
   AWS: AccessDeniedException / 'Access denied while creating metadata file in s3'. Emulator: InvalidInputException / the nested S3 AccessDenied dump.
4. Then grant s3:PutObject on arn:aws:s3:::<bucket>/* and repeat the identical call — it must succeed and GetTable's Parameters['metadata_location'] must name an existing object under s3://<bucket>/warehouse/visits_by_region/metadata/.
