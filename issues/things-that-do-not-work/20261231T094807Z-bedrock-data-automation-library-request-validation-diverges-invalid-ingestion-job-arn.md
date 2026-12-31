Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-data-automation-ingestion-job-arn-pattern
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-data-automation-ingestion-job-arn-pattern bedrock-data-automation-library-name-length-bound
Issue-Shape-Id: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Key: bedrock-data-automation|GetDataAutomationLibraryIngestionJob|4xx->4xx|$.message
Issue-Key: bedrock-data-automation|CreateDataAutomationLibrary|4xx->4xx|$.message
Issue-Related: 20261229T205032Z-bedrock-data-automation-invalid-arns-and-filter-combinations-answered-as-not.md
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Trace-Services: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: 2745572779866e0963309a8e877b7d114e282767

# Library request validation diverges: invalid ingestion-job ARN answered 404, ValidationException violations mis-ordered

> _Note: this issue was identified against the code base at commit `2745572779866e0963309a8e877b7d114e282767`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataAutomationLibraryIngestionJob

## Description
This issue bundles TWO causes in which bedrock-data-automation validates a library-family request differently from AWS: one answers a malformed ARN as an absent resource instead of a validation fault, and one emits the correct ValidationException but lists the member's constraint violations in the wrong order. A fixer must close BOTH causes before submitting.

Cause 1 of 2 - GetDataAutomationLibraryIngestionJob with a jobArn that is within the length bound but does not match the ingestion-job ARN form (fixture bedrock-data-automation-ingestion-job-arn-pattern, step task#3).
AWS: Smithy (com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService): GetDataAutomationLibraryIngestionJob.jobArn -> DataAutomationLibraryIngestionJobArn, @required @httpLabel, @length max 128, @pattern ^arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:data-automation-library-ingestion-job/[a-zA-Z0-9-]{12,36}$; the operation models both ValidationException (httpError 400) and ResourceNotFoundException (httpError 404). A value that satisfies the length bound but violates the @pattern is an INPUT fault, so AWS answers 400 ValidationException with the message 'Request has invalid Data Automation Library Ingestion Job Arn' (recorded behavior for this error class; the whole sentence is fixed text - there is no variable part interpolated from the request).
Emulator: answers 200-path-equivalent lookup instead - HTTP 404 with x-amzn-errortype: ResourceNotFoundException and $.message 'Library ingestion job not found.', i.e. it performs no ARN-shape check and goes straight to the store, where a malformed ARN simply misses.
Why: an SDK raises ResourceNotFoundException where AWS raises ValidationException, so a client's catch for malformed input never fires; worse, code that treats 404 as 'this resource does not exist yet' (poll-until-present, create-on-miss, idempotent retry) proceeds on a request AWS refuses outright, and the error is never surfaced to the caller that typed the bad ARN. The 4xx subclass used for alarms and retry classification also differs.
Fix: GetDataAutomationLibraryIngestionJob's input validation in the bedrock-data-automation handler - validate jobArn (and libraryArn, same shape family) against the modelled @pattern and raise ValidationException BEFORE any state lookup. Note the open issue 20261229T205032Z-bedrock-data-automation-invalid-arns-and-filter-combinations-answered-as-not.md reports this class for the sibling fixture bedrock-data-automation-ingestion-job-arn-length-get-rejected#task#3; it does NOT cover this step - the emulator now returns the resource-named not-found message here, so the replay key for this fixture/step is unowned and the pattern check is still absent.
Traces: bedrock-data-automation-ingestion-job-arn-pattern#task#3.

Cause 2 of 2 - CreateDataAutomationLibrary with a libraryName that violates two constraints at once (fixture bedrock-data-automation-library-name-length-bound, step task#4).
AWS: Smithy: CreateDataAutomationLibrary.libraryName -> DataAutomationLibraryName, @required, @length min 1 max 128, @pattern ^[a-zA-Z0-9-_]+$, @sensitive; error ValidationException (httpError 400). When one member breaks several constraints, AWS returns 400 with the standard multi-violation message: the fixed prefix '<N> validation errors detected: ' followed by one clause per violation, each 'Value at '<memberName>' failed to satisfy constraint: <constraint text>', joined by '; '. The clause order is part of the message: the @length violation ('Member must have length greater than or equal to 1') is reported BEFORE the @pattern violation ('Member must satisfy regular expression pattern: [a-zA-Z0-9-_]+'). The variable parts are N, the member name and the constraint bound/pattern taken from the model and the request; the rest is fixed text.
Emulator: returns the right status (400) and the right two clauses, but in the reverse order - '2 validation errors detected: Value at 'libraryName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-_]+; Value at 'libraryName' failed to satisfy constraint: Member must have length greater than or equal to 1' - so its validator emits violations in checker-declaration order rather than AWS's constraint order.
Why: the error message is a requirement of the error class. Clients, test suites and log scrapers that assert on or parse the ValidationException message (a very common pattern for constraint feedback shown to end users) see a string AWS never produces, and any exact-match assertion on the AWS message fails against the emulator.
Fix: the shared constraint-validation/message-assembly component used by CreateDataAutomationLibrary's input validation - order a member's violations length-before-pattern (AWS's canonical constraint order) when composing the 'N validation errors detected' message. The related issue 20261229T205032Z-bedrock-data-automation-validationexception-messages-diverge-from-aws-constraint-violation-wording.md is not open and does not cover this ordering.
Traces: bedrock-data-automation-library-name-length-bound#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (27 fixtures, 167 steps, 162 passed).

Cause 1 - fixture bedrock-data-automation-ingestion-job-arn-pattern, step task#3, GetDataAutomationLibraryIngestionJob: status expected 400, got 404; $.message expected 'Request has invalid Data Automation Library Ingestion Job Arn', got 'Library ingestion job not found.'; $headers.x-amzn-errortype expected a shaped validation error type, got 'ResourceNotFoundException'. Cluster member: bedrock-data-automation-ingestion-job-arn-pattern#task#3.

Cause 2 - fixture bedrock-data-automation-library-name-length-bound, step task#4, CreateDataAutomationLibrary: status 400 matched; $.message expected "2 validation errors detected: Value at 'libraryName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'libraryName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-_]+", got "2 validation errors detected: Value at 'libraryName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-_]+; Value at 'libraryName' failed to satisfy constraint: Member must have length greater than or equal to 1". Cluster member: bedrock-data-automation-library-name-length-bound#task#4.

## Steps to Reproduce
Replay the wire corpus against the emulator:
1. Cause 1: fixture bedrock-data-automation-ingestion-job-arn-pattern, step task#3 - call GetDataAutomationLibraryIngestionJob with a jobArn whose length is <= 128 but which does not match the ingestion-job ARN pattern. Observe 404 / x-amzn-errortype ResourceNotFoundException / message 'Library ingestion job not found.' instead of 400 / ValidationException / 'Request has invalid Data Automation Library Ingestion Job Arn'.
2. Cause 2: fixture bedrock-data-automation-library-name-length-bound, step task#4 - call CreateDataAutomationLibrary with a libraryName that is both shorter than the @length min and outside the @pattern. Observe the two constraint clauses in pattern-then-length order instead of AWS's length-then-pattern order in the '2 validation errors detected: ...' message.
