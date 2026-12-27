Issue-Source: trace-sweep-divergence
Issue-Trace: glue-data-quality-statistic-annotation-and-batch-run-reads
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-data-quality-statistic-annotation-and-batch-run-reads glue-crawler-stop-not-running glue-data-quality-ruleset-evaluation-run-cancel-unknown-run glue-get-data-quality-rule-recommendation-run-not-found glue-get-recommendation-run-run-id-length-edge glue-test-connection-rejections glue-dynamodb-connection-test-and-delete
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchGetDataQualityRulesetEvaluationRun|4xx->2xx|$.__type
Issue-Key: glue|BatchGetDataQualityRulesetEvaluationRun|4xx->2xx|status
Issue-Key: glue|StopCrawler|4xx->4xx|$.Message
Issue-Key: glue|CancelDataQualityRulesetEvaluationRun|4xx->4xx|$.Message
Issue-Key: glue|CancelDataQualityRulesetEvaluationRun|4xx->4xx|$.__type
Issue-Key: glue|GetDataQualityRuleRecommendationRun|4xx->4xx|$.Message
Issue-Key: glue|GetDataQualityRuleRecommendationRun|4xx->4xx|$.__type
Issue-Key: glue|TestConnection|4xx->4xx|$.Message
Issue-Key: glue|TestConnection|4xx->4xx|$.__type
Issue-Key: glue|GetConnection|2xx->2xx|$.Connection.CompatibleComputeEnvironments[*]
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 8df5d3d1cd6b97fa956170faefea318b739434cf

# Glue crawler, connection and data-quality refusals are misclassified or absent, and GetConnection over-reports compute environments

> _Note: this issue was identified against the code base at commit `8df5d3d1cd6b97fa956170faefea318b739434cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetDataQualityRulesetEvaluationRun

## Description
Six net-new wire causes in glue, all in how a refusal is classified/worded or how a read-path body is composed. They are bundled because all six live in the same family of per-operation validation and response composition. None of them is carried by an open issue (the replay reports no owner for any of these steps); the closest open issues are 20261222T175235Z-glue-4-causes-testconnection-refuses-non-unified-connections.md, 20261222T175235Z-ec2-glue-testconnection-on-a-network-connection-placed.md, 20261209T190429Z-glue-input-validation-refusals-answer-validationexception-instead-of.md and 20261216T225108Z-glue-accepts-unissued-pagination-tokens-never-resolves-resource.md, and those cover neither these fixtures nor these steps. SIX CAUSES, numbered below.

Cause 1 of 6: BatchGetDataQualityRulesetEvaluationRun does not refuse a malformed RunId at all.
AWS: Smithy: BatchGetDataQualityRulesetEvaluationRun.RunIds is @required, target DataQualityRulesetEvaluationRunIdList @length min 1 max 100; modeled errors InvalidInputException (client, HTTP 400), OperationTimeoutException, InternalServiceException. There is no RunsNotFound-style tolerance for an id that is not a run id at all: the recorded response is HTTP 400 with __type 'InvalidInputException'. A run id AWS issues always carries the 'dqrun-' prefix (see causes 2 and 3, where AWS states that rule in its own message), so an id off that prefix is rejected as input, not looked up.
Emulator: answers HTTP 200 with a normal batch body — '$.__type: missing (expected InvalidInputException, got None)', 'status: expected 400, got 200'.
Why: a client that relies on AWS validating ids before the batch read sees success for a request AWS rejects, so a typo'd or foreign run id silently yields an empty/partial batch result instead of a 400, and error-handling paths for InvalidInputException are never exercised.
Fix: the BatchGetDataQualityRulesetEvaluationRun handler's input validation — the RunIds entries must be shape-checked before the batch lookup runs.
Traces: glue-data-quality-statistic-annotation-and-batch-run-reads#task#2.

Cause 2 of 6: CancelDataQualityRulesetEvaluationRun reports a malformed RunId as a missing entity instead of invalid input.
AWS: Smithy: CancelDataQualityRulesetEvaluationRun.RunId @required, target HashString @length min 1 max 255; modeled errors include both InvalidInputException and EntityNotFoundException (both client, HTTP 400). The recording pins HTTP 400 with __type 'InvalidInputException' and Message "Invalid RunId: must start with 'dqrun-'". The whole message is fixed text — it names the required prefix and quotes no value from the request — so the prefix check runs before any state lookup.
Emulator: HTTP 400 but __type 'EntityNotFoundException' and Message 'Cannot find Data Quality Run in account <account-id> with id <run-id>' (the account id and run id being spliced in from the request/state are themselves evidence that the emulator went to the lookup path).
Why: a client distinguishing 'you gave me a bad id' from 'that run is gone' branches the wrong way — a malformed id is retried as a not-found, and InvalidInputException handling never fires.
Fix: the CancelDataQualityRulesetEvaluationRun handler's validation — validate the RunId prefix and raise InvalidInputException with AWS's fixed sentence before the run lookup.
Traces: glue-data-quality-ruleset-evaluation-run-cancel-unknown-run#task#1.

Cause 3 of 6: GetDataQualityRuleRecommendationRun has the same inverted ordering.
AWS: Smithy: GetDataQualityRuleRecommendationRun.RunId @required, target HashString; modeled errors include InvalidInputException and EntityNotFoundException. Recorded: HTTP 400, __type 'InvalidInputException', Message "Invalid RunId: must start with 'dqrun-'" — again entirely fixed text.
Emulator: HTTP 400 with __type 'EntityNotFoundException' and 'Cannot find Data Quality Run in account <account-id> with id <run-id>'.
Why: same as cause 2, on the recommendation-run read path; this one is observed on two separate fixtures, so it is the operation and not one recording.
Fix: the GetDataQualityRuleRecommendationRun handler's validation, same ordering as cause 2 — the two share whatever helper resolves a data-quality run id.
Traces: glue-get-data-quality-rule-recommendation-run-not-found#task#1 and glue-get-recommendation-run-run-id-length-edge#task#3 (same cluster).

Cause 4 of 6: StopCrawler's not-running refusal drops the crawler name from the message.
AWS: Smithy: StopCrawler.Name @required, target NameString @length min 1 max 255; modeled error CrawlerNotRunningException (client, HTTP 400). Recorded message: 'Crawler with name <name> is not running' — fixed text 'Crawler with name ' + ' is not running', with the crawler name taken verbatim from the request's Name, and no terminal period.
Emulator: HTTP 400 with the right error class but Message 'Crawler is not running.' — the Name variable is dropped and a terminal period is added.
Why: operators and tests that key on the crawler named in the failure (common when stopping several crawlers concurrently) cannot tell which crawler was not running, and any assertion on AWS's sentence fails.
Fix: the StopCrawler handler's error construction — build CrawlerNotRunningException's message from the request's Name using AWS's template.
Traces: glue-crawler-stop-not-running#task#7.

Cause 5 of 6: TestConnection refuses a non-unified connection with the wrong error class and message.
AWS: Smithy: TestConnection modeled errors include both ValidationException and InvalidInputException (both client, HTTP 400). Recorded: HTTP 400 with __type 'ValidationException' and Message 'TestConnection is only supported for the Unified Connections' — the whole sentence is fixed text and names no connection type.
Emulator: HTTP 400 with __type 'InvalidInputException' and Message 'TestConnection is not supported for the ConnectionType: JDBC', i.e. the wrong class plus a re-worded sentence that echoes the request's ConnectionType.
Why: a client catching ValidationException for an unsupported connection shape gets an uncaught InvalidInputException, and the echoed type makes the message vary per request where AWS's does not.
Fix: the TestConnection handler's refusal path — classify as ValidationException and emit AWS's fixed sentence.
Traces: glue-test-connection-rejections#task#2.

Cause 6 of 6: GetConnection reports a compute environment the connection does not support.
AWS: Smithy: GetConnection output Connection; recorded behavior only for the member's contents — the recording for a DynamoDB connection lists CompatibleComputeEnvironments with exactly the environments that connection type supports, and 'ATHENA' is not among them.
Emulator: adds a second entry — '$.Connection.CompatibleComputeEnvironments[1]: extra (expected None, got ATHENA)'.
Why: a client that picks a compute environment off CompatibleComputeEnvironments, or that calls GetConnection with ApplyOverrideForComputeEnvironment, is told an unsupported environment is usable and will configure a job that AWS would reject.
Fix: the GetConnection serializer/state for connection metadata — derive CompatibleComputeEnvironments from the connection's type rather than emitting a fixed superset.
Traces: glue-dynamodb-connection-test-and-delete#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200). Per cause, expected (recorded AWS) vs actual (emulator):
1. BatchGetDataQualityRulesetEvaluationRun, glue-data-quality-statistic-annotation-and-batch-run-reads#task#2 — expected status 400 with $.__type 'InvalidInputException'; actual status 200, $.__type absent.
2. CancelDataQualityRulesetEvaluationRun, glue-data-quality-ruleset-evaluation-run-cancel-unknown-run#task#1 — expected 400 $.__type 'InvalidInputException', $.Message "Invalid RunId: must start with 'dqrun-'"; actual 400 $.__type 'EntityNotFoundException', $.Message 'Cannot find Data Quality Run in account 000000000000 with id sim2real-probe-glue-dqrun-47bd43ac'.
3. GetDataQualityRuleRecommendationRun, glue-get-data-quality-rule-recommendation-run-not-found#task#1 (cluster also covers glue-get-recommendation-run-run-id-length-edge#task#3) — expected 400 $.__type 'InvalidInputException', $.Message "Invalid RunId: must start with 'dqrun-'"; actual 400 $.__type 'EntityNotFoundException', $.Message 'Cannot find Data Quality Run in account 000000000000 with id sim2real-probe-glue-dqrun-missing-392633ea'.
4. StopCrawler, glue-crawler-stop-not-running#task#7 — expected $.Message 'Crawler with name sim2real-probe-glue-crawler-snr-024ea2d9 is not running'; actual 'Crawler is not running.' (status 400 both sides).
5. TestConnection, glue-test-connection-rejections#task#2 — expected $.__type 'ValidationException', $.Message 'TestConnection is only supported for the Unified Connections'; actual $.__type 'InvalidInputException', $.Message 'TestConnection is not supported for the ConnectionType: JDBC' (status 400 both sides).
6. GetConnection, glue-dynamodb-connection-test-and-delete#task#3 — expected $.Connection.CompatibleComputeEnvironments to have no second entry; actual extra entry 'ATHENA' (status 200 both sides).
The account ids, run ids and crawler names quoted above are this run's values; the requirement is the template and the fixed text, not those values.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Inspect these steps, each of which is reported as a mismatch cluster for service glue:
   - glue-data-quality-statistic-annotation-and-batch-run-reads#task#2 (BatchGetDataQualityRulesetEvaluationRun: 400 expected, 200 served)
   - glue-data-quality-ruleset-evaluation-run-cancel-unknown-run#task#1 (CancelDataQualityRulesetEvaluationRun: error class/message)
   - glue-get-data-quality-rule-recommendation-run-not-found#task#1 (GetDataQualityRuleRecommendationRun: error class/message)
   - glue-crawler-stop-not-running#task#7 (StopCrawler: message loses the crawler name)
   - glue-test-connection-rejections#task#2 (TestConnection: ValidationException vs InvalidInputException)
   - glue-dynamodb-connection-test-and-delete#task#3 (GetConnection: extra ATHENA compute environment)
4. Compare each response's HTTP status, $.__type and $.Message (and, for GetConnection, $.Connection.CompatibleComputeEnvironments) against the recorded response.
