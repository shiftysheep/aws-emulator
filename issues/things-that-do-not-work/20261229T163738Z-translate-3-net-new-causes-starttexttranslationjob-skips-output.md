Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: translate.start-text-translation-job-eleven-target-languages-rejected translate.start-text-translation-job-second-parallel-data-rejected translate.translate-text-two-terminologies-applies-only-one
Issue-Shape-Id: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Key: translate.start-text-translation-job-eleven-target-languages-rejected|_refused#22|AssertionError|raise AssertionError(f"StartTextTranslationJob was expected to refuse, it answered {answer!r}")
Issue-Key: translate.start-text-translation-job-second-parallel-data-rejected|run#24|AssertionError|assert single == (
Issue-Key: translate|TranslateText|InvalidRequestException
Issue-Finder-Service: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Trace-Services: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# translate: 3 net-new causes — StartTextTranslationJob skips output-bucket and parallel-data validation, and TranslateText refuses any request naming a terminology

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTextTranslationJob

## Description
Three net-new root causes in the Translate control- and data-plane paths. (Related but NOT covering: open issue 20261229T145018Z-s3-translate-translate-batch-jobs-wrong-output-location-no-terminology.md files the output-folder convention, the missing terminology output object, the bucket-root input and the role pre-flight for the same operation; none of the three causes below is among them. Open issue 20261029T184304Z-translate-success-payloads-carry-wrong-terminology-arn-and.md covers terminology ARNs/text on SUCCESS payloads, not the refusal in Cause 3.)

Cause 1 of 3: StartTextTranslationJob accepts a job whose output bucket does not exist.
AWS: StartTextTranslationJob pre-flights OutputDataConfig.S3Uri and refuses a URI whose bucket does not exist with HTTP 400 InvalidRequestException (Smithy: StartTextTranslationJob errors InvalidRequestException, errorKind client, httpError 400; OutputDataConfig required). The recorded message is 'OUTPUT_BUCKET_NOT_FOUND: The provided output S3 bucket does not exist.' — this text is entirely fixed, it interpolates nothing from the request. No job is created: ListTextTranslationJobs filtered on the JobName returns nothing.
Emulator: the request is accepted with HTTP 200 and a body of {"JobId": <32-hex>, "JobStatus": "SUBMITTED"}, and the job is created.
Why: a client that names a mistyped or not-yet-created output bucket is told the job started; it then polls a job that can never write its results, instead of getting the 400 that tells it to fix the URI. The same request against AWS never creates a job, so the client's cleanup and retry logic diverges too.
Fix: the StartTextTranslationJob handler's pre-flight validation of OutputDataConfig (bucket existence), which must run before any job record is written.
Traces: translate.start-text-translation-job-eleven-target-languages-rejected (the check's first assertion; its later assertion — eleven TargetLanguageCodes must be refused 400 InvalidRequestException with 'INVALID_REQUEST: The provided input has 11 target languages. Only 10 target languages can be used in a job.', where the two numbers are the request's target count and the fixed limit of 10 — was never reached because the ten-target request was accepted, so a fix must satisfy both).

Cause 2 of 3: the refusal for an unknown ParallelDataNames entry carries the generic not-found sentence instead of Translate's parallel-data sentence.
AWS: StartTextTranslationJob naming a ParallelDataNames entry that does not exist is refused with HTTP 404 ResourceNotFoundException whose message is the fixed text 'INVALID_REQUEST: Parallel Data does not exist.' (Smithy: ParallelDataNames target ResourceNameList; errors include ResourceNotFoundException, httpError 404). No job is created under the JobName.
Emulator: the code is right (ResourceNotFoundException) but the message is the service's generic sentence "The resource you are looking for has not been found. Review the resource you're looking for and see if a different resource will accomplish your needs before retrying the revised request."
Why: a client (or an operator reading the error) cannot tell which referenced resource was missing, and anything matching on the documented message text fails.
Fix: the StartTextTranslationJob handler's ParallelDataNames resolution, which must word its own not-found sentence rather than falling through to the crate's generic ResourceNotFoundException text.
Traces: translate.start-text-translation-job-second-parallel-data-rejected (the check's later assertion — naming two parallel-data resources must be refused 400 InvalidRequestException with the fixed text 'INVALID_REQUEST: The provided input has multiple Parallel Data. Only 1 Parallel Data can be used in a job.', before either name is resolved — was not reached, so a fix must satisfy it as well).

Cause 3 of 3: TranslateText refuses outright any request that names a custom terminology.
AWS: TranslateText accepts TerminologyNames (Smithy: TranslateText.TerminologyNames target ResourceNameList) and answers HTTP 200, applying one terminology per request and reporting it in AppliedTerminologies as [{Name: <the glossary named in the request>, Terms: [{SourceText: <the glossary's source term>, TargetText: <its target term>}]}], with the target term present in TranslatedText. A request naming more than one existing glossary still succeeds and reports exactly one applied.
Emulator: the call is refused with HTTP 400 InvalidRequestException, message "The request that you made is not valid. Check your request to determine why it's not valid and then retry the request." — the service's generic invalid-request sentence — for a well-formed en->fr request whose single TerminologyNames entry was just imported successfully by ImportTerminology.
Why: the whole custom-terminology feature of the data plane is unusable: a client that imports a glossary and translates with it gets a 400 for a request AWS answers 200, and never receives AppliedTerminologies at all.
Fix: the TranslateText handler's TerminologyNames handling — resolving the named terminology, applying its terms and populating AppliedTerminologies — instead of rejecting the member.
Traces: translate.translate-text-two-terminologies-applies-only-one.

## Evidence
start-text-translation-job-eleven-target-languages-rejected: AssertionError: StartTextTranslationJob was expected to refuse, it answered {'JobId': 'c9973bb73b638aec23fc1bc1eb142513', 'JobStatus': 'SUBMITTED', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}} — expected ('InvalidRequestException', 'OUTPUT_BUCKET_NOT_FOUND: The provided output S3 bucket does not exist.') for a job whose OutputDataConfig.S3Uri names a bucket the check never created.

start-text-translation-job-second-parallel-data-rejected: AssertionError: one unknown parallel data name was refused as ('ResourceNotFoundException', "The resource you are looking for has not been found. Review the resource you're looking for and see if a different resource will accomplish your needs before retrying the revised request.") — expected ('ResourceNotFoundException', 'INVALID_REQUEST: Parallel Data does not exist.').

translate-text-two-terminologies-applies-only-one: botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the TranslateText operation: The request that you made is not valid. Check your request to determine why it's not valid and then retry the request. — raised for TranslateText(Text='Vornalis repaired the old wagon yesterday.', SourceLanguageCode='en', TargetLanguageCode='fr', TerminologyNames=[<one freshly imported CSV glossary>]), where AWS returns 200 with AppliedTerminologies naming that glossary and its single term pair.

## Steps to Reproduce
1. Create an S3 bucket with an input prefix holding a .txt object, and an IAM role trusted by translate.amazonaws.com with read/write on it. Call StartTextTranslationJob with InputDataConfig.S3Uri = s3://<bucket>/source/, OutputDataConfig.S3Uri = s3://<bucket>-unmade/results/ (a bucket that was never created), SourceLanguageCode 'en' and ten TargetLanguageCodes. Observe HTTP 200 {JobId, JobStatus: SUBMITTED} instead of 400 InvalidRequestException 'OUTPUT_BUCKET_NOT_FOUND: The provided output S3 bucket does not exist.'. Repeat with eleven target languages and observe whether the 400 naming the count and the limit of ten is produced.
2. Call StartTextTranslationJob with ParallelDataNames=[<a name no parallel data was ever created under>]. Observe ResourceNotFoundException carrying the generic not-found sentence instead of 'INVALID_REQUEST: Parallel Data does not exist.'. Then repeat with two such names and observe whether InvalidRequestException 'INVALID_REQUEST: The provided input has multiple Parallel Data. Only 1 Parallel Data can be used in a job.' is produced, and that neither request leaves a job listed under its JobName.
3. ImportTerminology with a CSV body 'en,fr\nVornalis,Brelquine\n' and MergeStrategy OVERWRITE, then TranslateText(Text='Vornalis repaired the old wagon yesterday.', SourceLanguageCode='en', TargetLanguageCode='fr', TerminologyNames=[<that name>]). Observe the 400 InvalidRequestException instead of a 200 reporting AppliedTerminologies.
