Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__osis__s3.ingest-signed-by-role-without-osis-ingest-denied
Issue-Key: iam__osis__s3.ingest-signed-by-role-without-osis-ingest-denied|run#44|AssertionError|assert (status, text) == (403, "403 Forbidden"), (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.osis#AmazonOpenSearchIngestionService com.amazonaws.s3#AmazonS3
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# OpenSearch Ingestion pipeline ingest accepts a POST from a role without osis:Ingest

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Ingest

## Description
Cause 1 of 1: the pipeline ingest endpoint does not authorize osis:Ingest, so a request signed by a role that holds no ingest permission is accepted with 200.

AWS: recorded behavior only — data-plane authorization is not expressed in the Smithy model. A SigV4-signed POST to an OSIS pipeline's ingest endpoint is authorized against osis:Ingest on the pipeline ARN (https://docs.aws.amazon.com/opensearch-service/latest/developerguide/pipeline-security-overview.html); a signer without that permission receives a 403 AccessDeniedException naming the caller, osis:Ingest and the pipeline ARN, and no document is ingested.

Emulator: the POST answers 200 with an empty body for a role whose policy does not grant osis:Ingest.

Why: the pipeline's data plane is open to any principal that can sign a request for the account — the ingest permission is unenforceable, and a client testing its least-privilege ingest role sees a false pass.

Fix: the OSIS ingest endpoint handler's authorization step, before the payload is accepted.

Traces: iam__osis__s3.ingest-signed-by-role-without-osis-ingest-denied.

## Evidence
"a POST signed by a role without osis:Ingest answered 200: ''" — expected a 403 AccessDeniedException naming osis:Ingest and the pipeline ARN.

## Steps to Reproduce
1. Create an OSIS pipeline and a role whose policy does not include osis:Ingest.
2. Sign a POST to the pipeline's ingest endpoint with that role's credentials.
3. The request answers 200 instead of being refused.
