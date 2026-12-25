Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3tables.approved-glue-migration-commits-the-source-rows
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables|GetObject|NoSuchBucket
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 465d4e6746c301d65a54f8d33f49597e806ee8ef

# s3tables: a succeeded table migration leaves no objects in S3 — the metadataLocation GetTableMetadataLocation reports names a bucket that does not exist, so the migrated Iceberg table cannot be read

> _Note: this issue was identified against the code base at commit `465d4e6746c301d65a54f8d33f49597e806ee8ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTableMetadataLocation

## Description
One root cause, grounded in the single failing s3tables check.

Cause 1 of 1: the S3 Tables migration commit updates only the in-memory table record; it never materialises the table's warehouse storage in S3. Failing check id: s3tables.approved-glue-migration-commits-the-source-rows.

AWS: GetTableMetadataLocation is modelled (Smithy: GET /tables/{tableBucketARN}/{namespace}/{name}/metadata-location; output members versionToken (required), warehouseLocation (required), metadataLocation (MetadataLocation, len 1..2048, optional); errors BadRequestException 400, ConflictException 409, ForbiddenException 403, InternalServerErrorException 500, NotFoundException 404, TooManyRequestsException 429). The model does not state what stands at that location, so for the storage itself this is recorded behavior only: in AWS, a table bucket's warehouse location is real S3 storage (bucket name '<table-id>--table-s3'), and after a table migration reaches state 'succeeded' the objects that describe and hold the destination table are actually present there and readable with the ordinary S3 API — the '<version>-<id>.metadata.json' document at the reported metadataLocation, the snapshot's manifest-list Avro object, its manifest objects, and the Parquet data file(s) the manifests point at, all under the table's own location. That is exactly how an Iceberg engine reads an S3 Tables table: GetTableMetadataLocation, then S3 GetObject down the metadata chain. The recorded run performs s3:GetObject on the returned metadataLocation and succeeds.

Emulator: StartTableMigration/UpdateTableMigration drive the migration to 'succeeded' with migrationStats (objectsMigrated, objectsFailedMigration, objectsPendingMigration) = (1, 0, 0) and GetTableMetadataLocation then answers 200 with a well-formed metadataLocation of the form s3://<table-id>--table-s3/metadata/<nnnnn>-<metadata-id>.metadata.json. But nothing was ever written: the commit path (services/service-com-amazonaws-s3tables-s3tablebuckets/src/state/migration_commit.rs, commit_migrated_data) only sets table.metadata_location and table.iceberg on the in-memory record and mints a manifest-list path (manifest_list_location, line 222), and the warehouse location is only a formatted string (src/state.rs, warehouse_location() at line 1749: "s3://{table_id}--table-s3"). No bucket named '<table-id>--table-s3' is created in the S3 emulator and no metadata, manifest, manifest-list or data object is put anywhere. The first S3 read of the reported location therefore fails:
  botocore.errorfactory.NoSuchBucket: An error occurred (NoSuchBucket) when calling the GetObject operation: The specified bucket does not exist
That is HTTP 404 with error code NoSuchBucket and the message 'The specified bucket does not exist' — fixed text for S3's no-such-bucket class, with the bucket name carried in the response's BucketName element; here the bucket is the warehouse bucket the emulator itself just named, which is the divergence: AWS answers 200 with the metadata document's bytes.

Why: a client that does what every Iceberg/Spark/Athena reader does — take metadataLocation from GetTableMetadataLocation and read it from S3 — cannot read the migrated table at all. It cannot reach the schema, cannot reach the current snapshot, cannot reach the manifest list, and cannot reach the migrated rows, so a migration the control plane reports as 'succeeded' with one object migrated has produced nothing readable. Code that treats NoSuchBucket as 'the table bucket was deleted' will mis-handle it, and any end-to-end pipeline that migrates a Glue table into S3 Tables and then queries it breaks after an apparently successful migration.

Fix: the s3tables table-migration commit and the table's warehouse-storage backing — the commit path in the s3tables service crate's migration state, together with whatever stands up the table bucket's warehouse bucket in S3. On a commit the emulator must materialise, in the S3 emulator, the warehouse bucket for the table and the objects the metadata it mints refers to: the Iceberg metadata JSON document at the metadataLocation it reports, the manifest-list Avro object at the snapshot's manifest-list path, the manifest object(s) it lists, and the migrated data file(s) under the table's own location, with the record contents read from the source objects (the migration source reader already counts them). Equally acceptable is serving those objects through S3 on demand for the warehouse bucket; what must not happen is reporting a location at which nothing exists.

Traces: s3tables.approved-glue-migration-commits-the-source-rows (the check's GetObject on the reported metadataLocation, after it has already asserted state 'succeeded', stats (1,0,0) and a report object present in the caller's own bucket). Emulator code: services/service-com-amazonaws-s3tables-s3tablebuckets/src/state/migration_commit.rs lines 48-134 and 222-224; services/service-com-amazonaws-s3tables-s3tablebuckets/src/state.rs lines 1747-1761; services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/get_table_metadata_location.rs lines 178-199.

## Evidence
Expected (AWS): after the migration reaches 'succeeded', GetTableMetadataLocation returns 200 with metadataLocation s3://<table-id>--table-s3/metadata/<nnnnn>-<metadata-id>.metadata.json, and s3:GetObject on that URL returns 200 with the Iceberg metadata document; the document's current snapshot's manifest-list, its manifests, and the Parquet data file under the table's location are all readable the same way, and the data file holds the source table's rows [(1,'red'),(2,'green'),(3,'blue')] for the recorded source.

Actual (emulator): GetTableMigration reports state 'succeeded' with migrationStats objectsMigrated=1, objectsFailedMigration=0, objectsPendingMigration=0; GetTableMetadataLocation returns 200 with a well-formed s3:// ... .metadata.json location; s3:GetObject on that exact location fails with
  HTTP 404, Code NoSuchBucket, Message 'The specified bucket does not exist'
(botocore.errorfactory.NoSuchBucket: An error occurred (NoSuchBucket) when calling the GetObject operation: The specified bucket does not exist)
because the warehouse bucket '<table-id>--table-s3' the emulator itself named was never created and no metadata/manifest/data object was ever written. Only the in-memory table record was updated (commit_migrated_data in src/state/migration_commit.rs).

## Steps to Reproduce
1. Create an S3 bucket and put a Parquet object under rows/ holding columns id:int, label:string.
2. Create a Glue database and an EXTERNAL_TABLE whose StorageDescriptor.Location is s3://<bucket>/rows/ with the Parquet input/output formats and columns id:int, label:string.
3. Create an S3 Tables table bucket and a namespace in it; create an IAM role trusted by migration.s3tables.amazonaws.com with glue:GetTable/GetPartitions and read access to the source bucket.
4. Call s3tables StartTableMigration with sourceType=glueTable, the Glue table as source, reviewMigrationPlan=true, a destinationTable in the new namespace, and migrationOutput pointing at the bucket with report prefixes.
5. Poll GetTableMigration until state=pendingReview, then UpdateTableMigration(tableARN=<tableARN from the migration>, requestedState='queued'); poll until state='succeeded'.
6. Call GetTableMetadataLocation(tableBucketARN, namespace, name) for the destination table and note the returned metadataLocation.
7. Call s3 GetObject with Bucket=<netloc of metadataLocation>, Key=<path of metadataLocation>. The emulator answers 404 NoSuchBucket 'The specified bucket does not exist'; AWS returns the Iceberg metadata document.
