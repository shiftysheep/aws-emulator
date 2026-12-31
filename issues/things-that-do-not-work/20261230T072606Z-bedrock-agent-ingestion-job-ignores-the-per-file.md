Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent.ingestion-job-refuses-oversized-metadata-file-beside-indexed-documents
Issue-Shape-Id: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda
Issue-Key: bedrock-agent.ingestion-job-refuses-oversized-metadata-file-beside-indexed-documents|run#47|AssertionError|assert first.get("failureReasons") == [reason], (
Issue-Finder-Service: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda
Issue-Trace-Services: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda
Issue-Commit: 1e18cfedaabbf3317b8255b8856a4d6925d0f165

# bedrock-agent ingestion job ignores the per-file metadata size limit: a completed job reports no failureReasons for the document whose sidecar metadata exceeds 1024 bytes

> _Note: this issue was identified against the code base at commit `1e18cfedaabbf3317b8255b8856a4d6925d0f165`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIngestionJob

## Description
Cause 1 of 1: an ingestion job over an S3 data source backed by an S3 Vectors index does not apply (or does not report) the per-file metadata size limit, so the job's IngestionJob.failureReasons is absent where AWS carries one entry naming the ignored file count and the limit.

AWS: Smithy (bedrock-agent): IngestionJob.failureReasons targets FailureReasons (list, @length max 2048) and is documented "A list of reasons that the data ingestion job failed."; IngestionJob.status targets IngestionJobStatus and IngestionJob.statistics targets IngestionJobStatistics (numberOfDocumentsScanned / numberOfMetadataDocumentsScanned / numberOfNewDocumentsIndexed / numberOfDocumentsSkipped, all PrimitiveLong default 0). The per-file metadata limit itself is recorded behavior only — the model does not state it. The recording shows: with three source objects under the inclusion prefix, two of them carrying a sidecar `<key>.metadata.json` (one of exactly the limit, one of limit+1 bytes), a single StartIngestionJob settles at status COMPLETE — one oversized metadata file does NOT fail the job — and the terminal IngestionJob carries exactly one failureReasons entry. That entry is itself a JSON-encoded array of one string. Its FIXED text is `Ignored `, ` files as the associated metadata was larger than service limit of MaximumFileSizeSupported: `, ` bytes`; its VARIABLE parts are the COUNT of source documents whose sidecar metadata file exceeded the limit (taken from the data source's scanned objects) and the LIMIT IN BYTES in force for the store (1024 for an S3 Vectors index). For the recorded shape that renders as the single-element list `["[\"Ignored 1 files as the associated metadata was larger than service limit of MaximumFileSizeSupported: 1024 bytes\"]"]` — the 1 and the 1024 are the request/state values, not part of the template. The same recording also requires that the document whose metadata was oversized is NOT indexed by that job (it is absent from ListKnowledgeBaseDocuments while the at-limit and metadata-less documents are INDEXED), that the job's statistics count the ignored document as scanned but not indexed, and that once the sidecar is shrunk to exactly the limit the NEXT job completes with an EMPTY failureReasons and indexes that document.

Emulator: the first job settles at COMPLETE (that part matches) but GetIngestionJob returns an IngestionJob with NO failureReasons member at all — the SDK surfaces it as None — so the check fails at `assert first.get("failureReasons") == [reason]` with `expected ['["Ignored 1 files as the associated metadata was larger than service limit of MaximumFileSizeSupported: 1024 bytes"]'], got None`. Because the check stops at that first assertion, the downstream requirements (ignored-document statistics, the oversized document being absent from ListKnowledgeBaseDocuments, and the second job after the sidecar is shrunk) were never exercised and are unverified — a fix must satisfy all of them, since the same check asserts them after this one.

Why: a client that ingests documents with sidecar metadata relies on failureReasons to learn that some files were silently ignored, because the job still reports COMPLETE. Against the emulator the job looks entirely clean, so pipelines that gate on failureReasons (alerting, re-upload of oversized metadata, partial-ingest reconciliation) never notice the dropped documents, and tests that assert the ignore is reported pass on AWS and fail — or worse, silently diverge — against the emulator.

Fix: the ingestion-job execution/state for bedrock-agent (the StartIngestionJob worker that scans the S3 data source and the IngestionJob record GetIngestionJob/ListIngestionJobs serialize). It must evaluate each scanned object's `<key>.metadata.json` against the store's MaximumFileSizeSupported, exclude the over-limit document from indexing while still counting it as scanned, and record the aggregated ignore message as a single failureReasons entry on the terminal COMPLETE job — and emit no failureReasons entry when nothing was ignored.

Traces: bedrock-agent.ingestion-job-refuses-oversized-metadata-file-beside-indexed-documents.

Not covered by any open issue: 20261030T000542Z-bedrock-agent-5-net-new-causes-vector-knowledge.md concerns CreateKnowledgeBase/CreatePrompt refusal wording and 20261229T143122Z-bedrock-agent-iam-bedrock-agent-createknowledgebase-no-iam-passrole-check-on.md concerns CreateKnowledgeBase PassRole; neither touches ingestion-job reporting.

## Evidence
Failing check: bedrock-agent.ingestion-job-refuses-oversized-metadata-file-beside-indexed-documents [mismatch]

Assertion (check_bedrock_agent_ingestion_job_refuses_oversized_metadata_file_beside_indexed_documents.py line 246):
  assert first.get("failureReasons") == [reason]
  AssertionError: failureReasons after job 1: expected ['["Ignored 1 files as the associated metadata was larger than service limit of MaximumFileSizeSupported: 1024 bytes"]'], got None

Expected (AWS): GetIngestionJob -> ingestionJob.status == "COMPLETE" AND ingestionJob.failureReasons == one entry, the JSON encoding of a one-element array whose string is
  "Ignored <N> files as the associated metadata was larger than service limit of MaximumFileSizeSupported: <limit> bytes"
with <N> = number of scanned source documents whose sidecar metadata file exceeded the limit and <limit> = the store's per-file metadata limit in bytes (1024 for an S3 Vectors index).

Actual (emulator): GetIngestionJob -> ingestionJob.status == "COMPLETE", failureReasons member absent (None); no indication any document was ignored.

Still unverified because the run stopped here (same check, later assertions): statistics {numberOfDocumentsScanned: 3, numberOfMetadataDocumentsScanned: 2, numberOfNewDocumentsIndexed: 2, rest 0}; ListKnowledgeBaseDocuments containing only the at-limit and metadata-less documents, both INDEXED; and a second job, after the oversized sidecar is rewritten at exactly the limit, completing with failureReasons == [] and indexing the formerly ignored document.

Model citation: Smithy bedrock-agent IngestionJob.failureReasons -> FailureReasons (list, @length max 2048); IngestionJob.statistics -> IngestionJobStatistics (PrimitiveLong members, default 0). The 1024-byte limit and the message text are recorded behavior only.

## Steps to Reproduce
1. Create an S3 bucket and put three text objects under a common inclusion prefix (e.g. library/at-limit.txt, library/over-limit.txt, library/no-metadata.txt).
2. Put sidecar metadata objects library/at-limit.txt.metadata.json of exactly 1024 bytes and library/over-limit.txt.metadata.json of 1025 bytes (valid {"metadataAttributes": {...}} JSON padded with whitespace).
3. Create an S3 Vectors bucket and a float32 index (dimension 256, euclidean), and an IAM role trusted by bedrock.amazonaws.com with InvokeModel / s3:ListBucket / s3:GetObject / s3vectors:* grants.
4. bedrock-agent CreateKnowledgeBase with knowledgeBaseConfiguration.type=VECTOR (embeddingModelArn amazon.titan-embed-text-v2:0, dimensions 256) and storageConfiguration.type=S3_VECTORS pointing at that bucket/index; wait for ACTIVE.
5. CreateDataSource of type S3 on that bucket with inclusionPrefixes=[the prefix], dataDeletionPolicy=RETAIN.
6. StartIngestionJob, then poll GetIngestionJob until status is terminal.
7. Observe: status is COMPLETE, but ingestionJob.failureReasons is absent. AWS returns COMPLETE with one failureReasons entry naming the ignored file count and the 1024-byte MaximumFileSizeSupported limit.
8. (Also required by the same check, not reached here) ListKnowledgeBaseDocuments must omit library/over-limit.txt; after rewriting its sidecar at exactly 1024 bytes a second StartIngestionJob must complete with empty failureReasons and index it.
