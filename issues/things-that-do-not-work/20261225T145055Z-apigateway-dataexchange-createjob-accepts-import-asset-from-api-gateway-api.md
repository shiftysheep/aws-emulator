Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__dataexchange.api-stage-import-into-s3-snapshot-data-set-rejected
Issue-Key: apigateway__dataexchange.api-stage-import-into-s3-snapshot-data-set-rejected|_refusal#15|AssertionError|raise AssertionError(f"the request was expected to be refused, but it returned {result!r}")
Issue-Finder-Service: com.amazonaws.dataexchange#DataExchange
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.dataexchange#DataExchange
Issue-Commit: d91a9ad677f3350c17e0b168c7cd1797e6001e41

# CreateJob accepts IMPORT_ASSET_FROM_API_GATEWAY_API into an S3_SNAPSHOT data set instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `d91a9ad677f3350c17e0b168c7cd1797e6001e41`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
Cause 1 of 1: DataExchange CreateJob performs no asset-type compatibility check between the requested job Type and the AssetType of the data set named in Details.

AWS: CreateJob (POST /v1/jobs, success code 201) models ValidationException (httpError 400) among its errors (Smithy: CreateJob input Details:RequestDetails required, Type:Type required; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400). A job type that imports an API Gateway stage (IMPORT_ASSET_FROM_API_GATEWAY_API) is only valid against a data set whose AssetType is API_GATEWAY_API. Pointing it at a data set of any other asset type is refused before any job is created, with HTTP 400 and error code ValidationException whose message is (fixed text, with the two asset types substituted from the request and from the data set's stored AssetType): "Cannot create job with incompatible asset type. The given data set's asset type: <data set's AssetType> does not match the required asset type for a <requested job Type> job: <the type required by that job type>." For the recorded case those variable parts are S3_SNAPSHOT, IMPORT_ASSET_FROM_API_GATEWAY_API and API_GATEWAY_API; the asset-type names and the job type name are values taken from the request and from state, not part of the template. The refusal is total: no job row is created, so ListJobs(DataSetId, RevisionId) on that revision stays empty.

Emulator: the call is accepted. It answers HTTP 201 with a full CreateJob payload — Id, Arn (arn:aws:dataexchange:<region>:<account>:jobs/<id>), Type IMPORT_ASSET_FROM_API_GATEWAY_API, State WAITING, CreatedAt/UpdatedAt and a Details.ImportAssetFromApiGatewayApi block echoing the S3_SNAPSHOT data set's DataSetId and RevisionId plus a generated ApiSpecificationUploadUrl — and persists the job against the S3_SNAPSHOT revision. The modeled ValidationException is never raised for this class of request. Confirmed on the positive side of the same check: the identical Details against an API_GATEWAY_API data set is also accepted, so the emulator is not discriminating on asset type at all.

Why: a client that relies on AWS rejecting a mismatched job gets the opposite answer. Code that probes compatibility by attempting CreateJob and catching ValidationException sees a success and proceeds; an SDK caller building an import pipeline gets a WAITING job and a pre-signed specification upload URL for a data set that can never hold an API asset, so the error surfaces (if at all) far later at StartJob time, in a different place and with a different code. Negative-path tests and guard rails keyed on the 400/ValidationException pair silently pass, and the revision is left with a bogus job that ListJobs reports.

Fix: CreateJob's request validation in the DataExchange handler — before any job is persisted, load the data set named in Details.<JobType>.DataSetId, compare its AssetType with the asset type required by the requested Type, and on a mismatch return ValidationException (HTTP 400) with the message above and create nothing. The same table drives every job type (e.g. IMPORT_ASSET_FROM_API_GATEWAY_API requires API_GATEWAY_API), so the check belongs in one place in CreateJob's validation rather than per-type.

Traces: apigateway__dataexchange.api-stage-import-into-s3-snapshot-data-set-rejected (mismatch — "the request was expected to be refused, but it returned {... 'HTTPStatusCode': 201, 'State': 'WAITING', 'Type': 'IMPORT_ASSET_FROM_API_GATEWAY_API' ...}").

## Evidence
Expected (AWS): dx.create_job(Type="IMPORT_ASSET_FROM_API_GATEWAY_API", Details={"ImportAssetFromApiGatewayApi": {... DataSetId: <an S3_SNAPSHOT data set>, RevisionId: <its revision>, ApiId, ApiName, ApiSpecificationMd5Hash, ProtocolType: "REST", Stage: "v1"}}) raises ClientError with HTTP 400, Error.Code == "ValidationException" and Error.Message == "Cannot create job with incompatible asset type. The given data set's asset type: S3_SNAPSHOT does not match the required asset type for a IMPORT_ASSET_FROM_API_GATEWAY_API job: API_GATEWAY_API." (fixed text; S3_SNAPSHOT comes from the data set's stored AssetType, IMPORT_ASSET_FROM_API_GATEWAY_API from the request's Type, API_GATEWAY_API from the asset type that job type requires). No job is created: list_jobs(DataSetId=<s3 set>, RevisionId=<its revision>) paginates to [].

Actual (emulator): HTTP 201 and a created job, no error raised:
  {'ResponseMetadata': {'HTTPStatusCode': 201, ...},
   'Arn': 'arn:aws:dataexchange:us-west-2:000000000000:jobs/<job-id>',
   'Id': '<job-id>', 'State': 'WAITING',
   'Type': 'IMPORT_ASSET_FROM_API_GATEWAY_API',
   'Details': {'ImportAssetFromApiGatewayApi': {'ApiId': '<rest-api-id>', 'ApiName': '<name>',
      'ApiSpecificationMd5Hash': '<md5>', 'ApiSpecificationUploadUrl': 'https://<host>/v1/jobs/<job-id>/api-specification?X-Amz-Algorithm=AWS4-HMAC-SHA256&...',
      'ApiSpecificationUploadUrlExpiresAt': <ts>, 'DataSetId': '<the S3_SNAPSHOT data set id>',
      'ProtocolType': 'REST', 'RevisionId': '<its revision id>', 'Stage': 'v1'}},
   'CreatedAt': <ts>, 'UpdatedAt': <ts>}
The check's assertion: AssertionError: the request was expected to be refused, but it returned {...}. (Ids, ARNs, host/port, timestamps and signature values above are per-run values, not requirements.)

The harness raised at the refusal assertion, so the follow-on assertions (empty ListJobs on the S3_SNAPSHOT revision) were never reached; the emulator's own response shows the job was created on that revision.

## Steps to Reproduce
1. Create an API Gateway REST API, give its root resource a GET method with a MOCK integration, deploy it to stage "v1", and GetExport(exportType="oas30") the specification; compute base64(md5(spec)).
2. DataExchange CreateDataSet(AssetType="S3_SNAPSHOT", Name=<unique>) and CreateRevision(DataSetId=<that id>).
3. Call CreateJob(Type="IMPORT_ASSET_FROM_API_GATEWAY_API", Details={"ImportAssetFromApiGatewayApi": {"ApiId": <rest api id>, "ApiName": <api name>, "ApiSpecificationMd5Hash": <md5>, "DataSetId": <the S3_SNAPSHOT data set id>, "ProtocolType": "REST", "RevisionId": <the revision id>, "Stage": "v1"}}).
4. Expected: ClientError, HTTP 400, Code ValidationException, Message "Cannot create job with incompatible asset type. The given data set's asset type: S3_SNAPSHOT does not match the required asset type for a IMPORT_ASSET_FROM_API_GATEWAY_API job: API_GATEWAY_API." Observed: HTTP 201 with a WAITING job.
5. Then ListJobs(DataSetId=<s3 set>, RevisionId=<revision>) — expected [], observed the job created in step 3.
6. Control (must keep working): the same Details against a data set created with AssetType="API_GATEWAY_API" is accepted, GetJob reads State WAITING with the echoed DataSetId and Stage "v1", and ListJobs on that revision lists exactly that job.
