Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__dataexchange.api-stage-import-into-s3-snapshot-data-set-rejected
Issue-Key: apigateway__dataexchange|CreateDataSet|AmbiguousService
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.dataexchange#DataExchange
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# Every dataexchange call is refused AmbiguousService because the apigateway emulated service also claims the dataexchange endpoint

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataSet

## Description
Cause 1 of 1: the emulator's endpoint router finds two emulated services claiming the 'dataexchange' endpoint and refuses the request instead of serving it.

AWS: dataexchange requests go to the dataexchange service and CreateDataSet answers 200/201 with the new data set, or one of its modeled errors (ValidationException, AccessDeniedException, ThrottlingException, ServiceLimitExceededException, InternalServerException). AmbiguousService is not an AWS error code at all — no AWS request can ever be answered with it.

Emulator: CreateDataSet is refused with ClientError (AmbiguousService) '2 emulated services all claim requests for 'dataexchange': apigateway, dataexchange; the request is rejected rather than served by an arbitrary one', retried to exhaustion (reached max retries: 3). Because the refusal happens in routing, every dataexchange operation is affected, not just CreateDataSet; the check dies before it can reach the behaviour it is about (that importing an API Gateway stage into an S3-snapshot data set is refused with ValidationException 'Cannot create job with incompatible asset type. ...').

Why: a client calling dataexchange gets a non-AWS error code and no service at all; nothing that touches dataexchange can work while the apigateway emulated service claims the same endpoint prefix.

Fix: the endpoint/service resolution table — the apigateway service must not claim 'dataexchange' requests, so the dataexchange service resolves uniquely.

Traces: the failing check below.

## Evidence
Expected: CreateDataSet(AssetType='API_GATEWAY_API'|'S3_SNAPSHOT', Name=..., Description=...) -> the data set, and the later CreateJob refusal ('ValidationException', 'Cannot create job with incompatible asset type. The given data set's asset type: ...').
Actual: botocore.exceptions.ClientError: An error occurred (AmbiguousService) when calling the CreateDataSet operation (reached max retries: 3): 2 emulated services all claim requests for 'dataexchange': apigateway, dataexchange; the request is rejected rather than served by an arbitrary one.

## Steps to Reproduce
1. Point a dataexchange client at the emulator.
2. Call CreateDataSet with any valid input.
3. Observe the AmbiguousService refusal naming apigateway and dataexchange as competing claimants, retried to exhaustion.
