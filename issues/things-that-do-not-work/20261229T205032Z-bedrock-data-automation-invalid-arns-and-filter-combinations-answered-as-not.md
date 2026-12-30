Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-data-automation-ingestion-job-arn-length-get-rejected
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-data-automation-ingestion-job-arn-length-get-rejected bedrock-data-automation-ingestion-job-arn-pattern bedrock-data-automation-project-arn-length-delete-rejected bedrock-data-automation-project-list-filter-enum-validation
Issue-Shape-Id: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Key: bedrock-data-automation|GetDataAutomationLibraryIngestionJob|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-data-automation|GetDataAutomationLibraryIngestionJob|4xx->4xx|status
Issue-Key: bedrock-data-automation|DeleteDataAutomationProject|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-data-automation|DeleteDataAutomationProject|4xx->4xx|status
Issue-Key: bedrock-data-automation|ListDataAutomationProjects|4xx->2xx|$.message
Issue-Key: bedrock-data-automation|ListDataAutomationProjects|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-data-automation|ListDataAutomationProjects|4xx->2xx|status
Issue-Related: 20261229T205032Z-bedrock-data-automation-validationexception-messages-diverge-from-aws-constraint-violation-wording.md
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Trace-Services: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: c4ec7fcaa46f129d363f8b7edf38c6f587d078f2

# Invalid ARNs and filter combinations answered as not-found or accepted

> _Note: this issue was identified against the code base at commit `c4ec7fcaa46f129d363f8b7edf38c6f587d078f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataAutomationLibraryIngestionJob

## Description
This issue bundles FOUR causes in which bedrock-data-automation answers a request AWS rejects with the wrong outcome: three times a malformed or region-inadmissible input is resolved as an absent resource (404 ResourceNotFoundException instead of 400 ValidationException), and once a request AWS rejects outright is served a 200. A fixer must close all four before submitting.

Cause 1 of 4 - GetDataAutomationLibraryIngestionJob with a syntactically invalid jobArn (fixture bedrock-data-automation-ingestion-job-arn-length-get-rejected, step task#3; cluster also covers bedrock-data-automation-ingestion-job-arn-pattern#task#3).
AWS: Smithy: GetDataAutomationLibraryIngestionJob.jobArn -> DataAutomationLibraryIngestionJobArn, @pattern ^arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:data-automation-library-ingestion-job/[a-zA-Z0-9-]{12,36}$; the operation models both ValidationException (httpError 400) and ResourceNotFoundException (httpError 404). An ARN that is within the length bound but does not match the ARN form is an INPUT fault, answered 400 ValidationException with message "Request has invalid Data Automation Library Ingestion Job Arn" (recorded behavior; the whole sentence is fixed text, there is no variable part).
Emulator: answers 404 with x-amzn-errortype: ResourceNotFoundException and message "Ingestion Job Arn not found." - it skips the ARN-shape check and goes straight to a store lookup, so a malformed ARN simply misses.
Why: an SDK raises ResourceNotFoundException where AWS raises ValidationException, so a client's catch for malformed input never fires, retry/fallback logic that treats 404 as "create it" is triggered on what is really a bad request, and the 4xx class a caller keys on for alarms differs.
Fix: GetDataAutomationLibraryIngestionJob's input validation - validate the jobArn against the modelled ARN pattern and raise ValidationException before any state lookup.
Traces: bedrock-data-automation-ingestion-job-arn-length-get-rejected#task#3.

Cause 2 of 4 - DeleteDataAutomationProject with an ARN the endpoint's region does not admit (fixture bedrock-data-automation-project-arn-length-delete-rejected, step task#4).
AWS: Smithy: DeleteDataAutomationProject.projectArn -> DataAutomationProjectArn, @pattern ^arn:aws(|-cn|-us-gov):bedrock:[a-zA-Z0-9-]*:(aws|[0-9]{12}):data-automation-project/[a-zA-Z0-9-]{12,36}$; errors include ValidationException (400) and ResourceNotFoundException (404). An ARN whose region is not the endpoint's is rejected 400 ValidationException with message "The provided ARN is invalid for the service region" (recorded behavior; fixed text, no variable part).
Emulator: answers 404 ResourceNotFoundException with message "Project Arn not found.", i.e. the region-admission check is not applied on delete and the ARN is treated as merely absent.
Why: a client deleting a project it holds an ARN for cannot tell "you are calling the wrong Region" from "already gone", so an idempotent-delete path silently reports success-equivalent absence for a request AWS refuses.
Fix: DeleteDataAutomationProject's input validation - apply the crate's region-admission check to projectArn and raise ValidationException. The open issue 20261220T122822Z-bedrock-data-automation-createdataautomationproject-error-response.md reports the same class on project create/update (libraryArn) and does NOT cover Delete; the same admission check is missing here.
Traces: bedrock-data-automation-project-arn-length-delete-rejected#task#4.

Cause 3 of 4 - GetDataAutomationLibraryIngestionJob for a well-formed but absent job (fixture bedrock-data-automation-ingestion-job-arn-length-get-rejected, step task#4; cluster also covers bedrock-data-automation-ingestion-job-arn-pattern#task#5).
AWS: Smithy: ResourceNotFoundException (httpError 404, "thrown when a resource referenced by the operation does not exist"). Status and type are right here; the message AWS returns is "Library ingestion job not found." (recorded behavior; fixed text, no variable part).
Emulator: 404 ResourceNotFoundException with message "Ingestion Job Arn not found." - it names the ARN rather than the resource, and it is the SAME message the emulator returns for a malformed ARN in cause 1.
Why: the message is a requirement of the error class, and reusing one string for both "bad ARN" and "no such job" removes the only remaining signal a client has to tell the two apart once cause 1 is fixed.
Fix: the not-found branch of GetDataAutomationLibraryIngestionJob's handler - use the resource-named message for a genuine miss, distinct from the invalid-ARN message.
Traces: bedrock-data-automation-ingestion-job-arn-length-get-rejected#task#4.

Cause 4 of 4 - ListDataAutomationProjects with an invalid filter combination (fixture bedrock-data-automation-project-list-filter-enum-validation, step task#6).
AWS: Smithy: ListDataAutomationProjects takes projectStageFilter, blueprintFilter, resourceOwner and libraryFilter, and models ValidationException (httpError 400). The filters are not mutually exclusive in the model, so the combination rule is recorded behavior only: AWS rejects the recorded combination with 400 ValidationException and message "Invalid List filter combination." (fixed text, no variable part).
Emulator: answers 200 with a normal project listing and no error body at all - the combination is never checked.
Why: a client that mistakenly sends mutually exclusive filters gets a result set AWS would never return, so it silently acts on a listing filtered by only one of the filters it asked for instead of being told its request is invalid.
Fix: ListDataAutomationProjects' input validation - reject the disallowed filter combination with ValidationException before listing.
Traces: bedrock-data-automation-project-list-filter-enum-validation#task#6. Note the open issue 20261228T013248Z-bedrock-data-automation-listdataautomationprojects-wrong-behavior.md concerns library-removal settling in this same operation and does not cover filter-combination validation.

## Evidence
Cause 1 - expected 400 with $.message 'Request has invalid Data Automation Library Ingestion Job Arn'; actual 404 with $.message 'Ingestion Job Arn not found.' and $headers.x-amzn-errortype 'ResourceNotFoundException' (cluster: bedrock-data-automation-ingestion-job-arn-length-get-rejected#task#3, bedrock-data-automation-ingestion-job-arn-pattern#task#3).
Cause 2 - expected 400 with $.message 'The provided ARN is invalid for the service region'; actual 404 with $.message 'Project Arn not found.' and x-amzn-errortype 'ResourceNotFoundException'.
Cause 3 - status 404 matched; expected $.message 'Library ingestion job not found.', actual 'Ingestion Job Arn not found.' (cluster: bedrock-data-automation-ingestion-job-arn-length-get-rejected#task#4, bedrock-data-automation-ingestion-job-arn-pattern#task#5).
Cause 4 - expected 400 with $.message 'Invalid List filter combination.' and an x-amzn-errortype header; actual 200 with no message and no errortype header.

## Steps to Reproduce
Replay the wire corpus against the emulator:
1. GetDataAutomationLibraryIngestionJob with a jobArn under 128 characters that does not match the ingestion-job ARN pattern (fixture bedrock-data-automation-ingestion-job-arn-length-get-rejected, step task#3) - observe 404/ResourceNotFoundException instead of 400/ValidationException.
2. DeleteDataAutomationProject with a project ARN carrying a region the endpoint does not serve (bedrock-data-automation-project-arn-length-delete-rejected#task#4) - observe 404 'Project Arn not found.' instead of 400 'The provided ARN is invalid for the service region'.
3. GetDataAutomationLibraryIngestionJob with a well-formed jobArn that was never created (bedrock-data-automation-ingestion-job-arn-length-get-rejected#task#4) - observe the message 'Ingestion Job Arn not found.' instead of 'Library ingestion job not found.'.
4. ListDataAutomationProjects with the recorded invalid filter combination (bedrock-data-automation-project-list-filter-enum-validation#task#6) - observe 200 with a project listing instead of 400 'Invalid List filter combination.'.
