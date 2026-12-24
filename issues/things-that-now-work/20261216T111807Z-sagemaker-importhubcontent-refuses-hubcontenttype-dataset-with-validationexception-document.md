Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.create-job-duplicate-name-rejected-until-deleted sagemaker.data-quality-job-runs-word-count-and-deletes
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|ImportHubContent|ValidationException
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: f9385d471c2aada73a652c3ddfa9caaf5b9c1cf2

# sagemaker: ImportHubContent refuses HubContentType=DataSet with ValidationException "Document validator does not exist for content type DataSet with version 5.0.0.", so no dataset can be registered in a hub

> _Note: this issue was identified against the code base at commit `f9385d471c2aada73a652c3ddfa9caaf5b9c1cf2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportHubContent

## Description
REOPENS 20261209T113836Z-sagemaker-importhubcontent-stub.md: its fix left the call refused.

ONE net-new root cause under the `sagemaker` service heading, reached by two failing behavioral checks (Cause 1 of 1).
Failing check ids: sagemaker.create-job-duplicate-name-rejected-until-deleted, sagemaker.data-quality-job-runs-word-count-and-deletes

AWS:      Smithy: ImportHubContent requires HubContentName, HubContentType, DocumentSchemaVersion, HubName and HubContentDocument, and returns the required HubArn + HubContentArn; its modeled errors are ResourceInUse, ResourceLimitExceeded and ResourceNotFound (all HTTP 400). `HubContentType` is the enum com.amazonaws.sagemaker#HubContentType whose values are Model | Notebook | ModelReference | DataSet | JsonDoc — DataSet is a first-class content type — and `DocumentSchemaVersion` is a string @length 5..14, @pattern ^\d{1,4}.\d{1,4}.\d{1,4}$, which 5.0.0 satisfies. Recorded behavior: importing a BYOD dataset (HubContentType='DataSet', HubContentVersion='1.0.0', DocumentSchemaVersion='5.0.0', HubContentDocument={"DatasetFileFormat":"Custom","DatasetType":"BYOD","DatasetS3Bucket":<bucket>,"DatasetS3Prefix":<prefix>}) SUCCEEDS with HTTP 200 and a HubContentArn of the form arn:<partition>:sagemaker:<region>:<account>:hub-content/<HubName>/DataSet/<HubContentName>/1.0.0 — i.e. a document validator IS registered for (DataSet, 5.0.0). The message AWS reserves for an unregistered pair is recorded behavior only: `Document validator does not exist for content type <HubContentType> with version <DocumentSchemaVersion>.` — fixed text 'Document validator does not exist for content type ', ' with version ' and the terminating '.', with the two variable parts taken verbatim from the request; that refusal belongs to pairs AWS genuinely has no validator for, not to (DataSet, 5.0.0).
Emulator: the call is refused with HTTP 400, code `ValidationException`, message `Document validator does not exist for content type DataSet with version 5.0.0.` — the emulator's document-validator registry has no entry for the DataSet content type (or for its 5.0.0 schema), so a pair AWS accepts is rejected. No hub content is created, so HubArn/HubContentArn are never returned.
Why:      this is a false refusal of a modeled, AWS-accepted input, and it blocks the operation outright: a client cannot register any dataset in a hub, so every flow that stages a BYOD dataset and then runs a job over it (model-customization / data-quality evaluation jobs here) fails at its very first call and nothing downstream — the job create, its duplicate-name rejection, its completion and its delete — is reachable at all. A caller branching on ValidationException also concludes its own request was malformed when it was valid. This is the same operation whose scaffold-stub issue 20261209T113836Z-sagemaker-importhubcontent-stub.md was marked fixed; the fix implemented the Notebook/Model paths but left this call refused. It is the inverse of the open issue 20261213T161158Z-sagemaker-hub-content-import-update-version-resolution-and.md, whose Cause 1 says the validator check was MISSING (an unregistered Notebook/2.0.0 pair accepted with 200) — that issue carries wire replay keys for Notebook, not these two check ids, and over-correcting it must not leave valid pairs refused.
Fix:      the document-validator registry ImportHubContent's handler validation consults in the sagemaker service — register the DataSet content type (schema version 5.0.0, the BYOD document with DatasetFileFormat / DatasetType / DatasetS3Bucket / DatasetS3Prefix) so a valid DataSet import is accepted and stored, returning HubArn and the versioned hub-content ARN; keep the 'Document validator does not exist...' refusal only for (type, version) pairs AWS has no validator for.
Traces:   sagemaker.create-job-duplicate-name-rejected-until-deleted, sagemaker.data-quality-job-runs-word-count-and-deletes (both error).

## Evidence
Both checks abort on the same first call, with the identical exception:
  botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the ImportHubContent operation: Document validator does not exist for content type DataSet with version 5.0.0.

Request (sagemaker.create-job-duplicate-name-rejected-until-deleted):
  sm.import_hub_content(HubName=<hub>, HubContentName=<dataset>, HubContentType='DataSet', HubContentVersion='1.0.0', DocumentSchemaVersion='5.0.0', Tags=[{'Key':'sim2real','Value':'duplicate-job-name'}], HubContentDocument=json.dumps({'DatasetFileFormat':'Custom','DatasetType':'BYOD','DatasetS3Bucket':<bucket>,'DatasetS3Prefix':'input'}))
Request (sagemaker.data-quality-job-runs-word-count-and-deletes): the same call with DatasetS3Prefix='data'.

Expected: HTTP 200 whose HubContentArn matches
  ^arn:aws[a-z-]*:sagemaker:<region>:<account>:hub-content/<HubName>/DataSet/<HubContentName>/1\.0\.0$
(the check asserts exactly this regex on the returned ARN). Actual: HTTP 400 ValidationException with the sentence above and no ARN, so the subsequent CreateDataQualityJobDefinition-style job create, its duplicate-name ValidationException assertion, its run to a terminal status and its delete are never exercised. Hub name, dataset name, bucket, region and account are per-run values; the requirement is that the (DataSet, 5.0.0) import is ACCEPTED.

## Steps to Reproduce
1. CreateHub(HubName=H); poll DescribeHub until HubStatus=InService.
2. Create an S3 bucket B and put a few objects under a prefix P.
3. ImportHubContent(HubName=H, HubContentName=D, HubContentType='DataSet', HubContentVersion='1.0.0', DocumentSchemaVersion='5.0.0', HubContentDocument='{"DatasetFileFormat":"Custom","DatasetType":"BYOD","DatasetS3Bucket":"B","DatasetS3Prefix":"P"}').
4. Expected: HTTP 200 with HubArn and HubContentArn = arn:aws:sagemaker:<region>:<account>:hub-content/H/DataSet/D/1.0.0. Observed: HTTP 400 ValidationException 'Document validator does not exist for content type DataSet with version 5.0.0.'
5. After the fix, DescribeHubContent(HubName=H, HubContentType='DataSet', HubContentName=D, HubContentVersion='1.0.0') must serve the stored document and DeleteHubContent must remove it; and an import whose (HubContentType, DocumentSchemaVersion) pair really has no validator must still be refused with the same sentence naming that type and version.
