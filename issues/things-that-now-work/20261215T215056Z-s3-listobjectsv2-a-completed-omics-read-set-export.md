Issue-Source: trace-sweep-divergence
Issue-Trace: omics-read-set-import-export-activation-jobs-complete
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-read-set-import-export-activation-jobs-complete
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.KeyCount
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: 7bd4c61f43ea0e3882262bc9b6f58970ab88c4d1

# s3 ListObjectsV2: a COMPLETED omics read-set export writes no object to the destination bucket

> _Note: this issue was identified against the code base at commit `7bd4c61f43ea0e3882262bc9b6f58970ab88c4d1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectsV2

## Description
Cause 1 of 1: a read-set export job that the emulator reports as COMPLETED delivers nothing into the destination S3 bucket, so a ListObjectsV2 of that bucket comes back empty.

AWS: Smithy (omics) StartReadSetExportJob POST /sequencestore/{sequenceStoreId}/exportjob takes a required `destination` of shape S3Destination (pattern ^s3://([a-z0-9][a-z0-9-.]{1,61}[a-z0-9])/?((.{1,1024})/)?$, i.e. a bucket plus an optional key prefix) and a required `sources` list of read sets; GetReadSetExportJob GET /sequencestore/{sequenceStoreId}/exportjob/{id} reports `status` of ReadSetExportJobStatus and a `readSets` detail list. The export job is the thing that moves bytes: when it reaches the terminal COMPLETED status, each exported read set's source files exist as real S3 objects under the destination prefix, keyed <prefix>/<readSetId>/<sourceName>/<fileName> (the recording shows key 'exported/3000000000/source1/flowcell9.fastq.gz' for prefix 'exported/', read set id 3000000000, source 'source1' and the read set's source file name). A subsequent S3 ListObjectsV2 of that bucket therefore returns one Contents entry per exported file and a matching KeyCount — recorded behavior for the per-object metadata: ChecksumAlgorithm CRC64NVME, ChecksumType FULL_OBJECT, StorageClass STANDARD and a Size equal to the exported file's byte length. Status is 200 on both the export poll and the listing; no error is involved.

Emulator: the export job settles and GetReadSetExportJob answers the expected terminal status (that step passes), but the destination bucket is never written. ListObjectsV2 answers 200 with `$.ListBucketResult.KeyCount` = '0' and NO `$.ListBucketResult.Contents` element at all, where the recording has KeyCount '1' and one Contents entry for the exported object. Nothing diverges in the status line; the response body is simply an empty listing of a bucket AWS has an object in.

Why: a client that uses HealthOmics read-set export as an extract step — poll GetReadSetExportJob until COMPLETED, then read the exported FASTQ/BAM objects out of its own bucket with ListObjectsV2/GetObject — is told the export succeeded and then finds the bucket empty. Every downstream read fails (an empty page from the listing, or 404 NoSuchKey on a direct GetObject of the documented key), and the failure is indistinguishable from the client having pointed at the wrong prefix, because the job itself reported success. Pipelines that gate on 'export completed' therefore silently process zero records instead of erroring.

Fix: the omics read-set export job's completion path — the StartReadSetExportJob/GetReadSetExportJob handler's job-settling state transition must, when it moves a job to the terminal COMPLETED status, materialise one object per exported source file in the destination bucket's S3 state at <prefix>/<readSetId>/<sourceName>/<fileName>, with the read set's stored bytes so that Size, the CRC64NVME FULL_OBJECT checksum and StorageClass STANDARD are derived from real object state rather than synthesised. The S3 ListObjectsV2 serializer itself is not at fault: it is reporting the bucket it actually has, which is empty. No issue currently open covers this — the nearest omics entries ('omics sequence-store job listings emit an empty job list where AWS omits the member', 'omics GetReadSetMetadata names imported read-set files by read-set instead of source file', 'omics: the S3 access point a sequence store announces is not addressable at the endpoint the emulator is reached on') are about response shaping, file naming and endpoint addressability, not about the export never depositing bytes; 's3 ListObjectsV2 of a dataset-export destination reports CRC32 and writes the export object at a flat key' is a different producer and there the object at least exists.

Traces: omics-read-set-import-export-activation-jobs-complete#task#14.

## Evidence
Fixture omics-read-set-import-export-activation-jobs-complete, step task#14, operation ListObjectsV2 (service s3), verdict mismatch, expected status 200 / actual status 200.

Expected (recorded AWS):
  $.ListBucketResult.KeyCount = '1'
  $.ListBucketResult.Contents = {'Key': 'exported/3000000000/source1/flowcell9.fastq.gz', 'LastModified': <shaped-not-asserted>, 'ETag': <shaped-not-asserted>, 'ChecksumAlgorithm': 'CRC64NVME', 'ChecksumType': 'FULL_OBJECT', 'Size': '102', 'StorageClass': 'STANDARD'}

Actual (emulator):
  $.ListBucketResult.KeyCount = '0'
  $.ListBucketResult.Contents absent (missing, got None)

Replay detail verbatim: "$.ListBucketResult.KeyCount: value_mismatch (expected '1', got '0')\n$.ListBucketResult.Contents: missing (expected {'Key': 'exported/3000000000/source1/flowcell9.fastq.gz', 'LastModified': '<shaped-not-asserted>', 'ETag': '<shaped-not-asserted>', 'ChecksumAlgorithm': 'CRC64NVME', 'ChecksumType': 'FULL_OBJECT', 'Size': '102', 'StorageClass': 'STANDARD'}, got None)".

The invariant, not the recorded values: after a read-set export job reaches its terminal COMPLETED status, the destination bucket contains exactly one object per exported source file, keyed <destination prefix>/<readSetId>/<sourceName>/<source file name>, and KeyCount equals that object count. The bucket name, read-set id 3000000000, source name 'source1', file name 'flowcell9.fastq.gz', prefix 'exported/', Size 102, LastModified and ETag are this run's values filling that template — only the key structure, the non-empty Contents, the CRC64NVME/FULL_OBJECT checksum pair, StorageClass STANDARD and KeyCount matching the number of exported files are requirements.

Smithy consulted: omics StartReadSetExportJob (input destination: S3Destination required, pattern ^s3://([a-z0-9][a-z0-9-.]{1,61}[a-z0-9])/?((.{1,1024})/)?$; sources: ExportReadSetList required, length 1..100; http POST /sequencestore/{sequenceStoreId}/exportjob) and GetReadSetExportJob (output status: ReadSetExportJobStatus required, readSets: ExportReadSetDetailList; http GET /sequencestore/{sequenceStoreId}/exportjob/{id}). The model does not state the destination key layout; that layout and the per-object checksum/storage-class metadata are recorded behavior only.

## Steps to Reproduce
1. Replay fixture omics-read-set-import-export-activation-jobs-complete against the emulator (replay_wire_corpus); the divergence surfaces at step task#14.
2. Equivalently, by hand: create an omics sequence store and import a read set into it so the read set reaches ACTIVE; create an S3 bucket to export into.
3. Call omics StartReadSetExportJob POST /sequencestore/<sequenceStoreId>/exportjob with destination 's3://<bucket>/exported/', a roleArn, and sources naming the read set id.
4. Poll omics GetReadSetExportJob GET /sequencestore/<sequenceStoreId>/exportjob/<jobId> until status is the terminal COMPLETED value.
5. Call s3 ListObjectsV2 on <bucket>.
   Expected: 200 with KeyCount equal to the number of exported source files and one Contents entry per file at exported/<readSetId>/<sourceName>/<fileName>, each with ChecksumAlgorithm CRC64NVME, ChecksumType FULL_OBJECT, StorageClass STANDARD and the file's Size.
   Actual: 200 with KeyCount '0' and no Contents element — the bucket is empty even though the export job reported COMPLETED. A GetObject of the documented key likewise finds nothing.
