Issue-Source: trace-sweep-divergence
Issue-Trace: glue-crawler-stop-not-running
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-crawler-stop-not-running glue-user-defined-function-database-scope-and-not-found
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|StopCrawler|4xx->4xx|$.Message
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[FunctionName="sim2real-probe-glue-udf-fn-bc3d7998"].FunctionType
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[FunctionName="sim2real-probe-glue-udf-fn-bc3d7998"].GovernanceMode
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 2b23a5692ae6dedc27ec4538746421a159300b9c

# glue StopCrawler and GetUserDefinedFunctions answers drop request-derived values and modeled members

> _Note: this issue was identified against the code base at commit `2b23a5692ae6dedc27ec4538746421a159300b9c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopCrawler

## Description
2 net-new causes in two different operations of the same service, both of which answer the right status/shape but drop values AWS derives from the request or the stored record.

Cause 1 of 2 — StopCrawler on a crawler that is not running. AWS: Smithy StopCrawler (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) models CrawlerNotRunningException (errorKind client, HTTP 400) with a single Message member documented as 'A message describing the problem.' The recorded response is 400 CrawlerNotRunningException whose Message names the crawler: the fixed text is 'Crawler with name ' ... ' is not running' and the variable part is the Name taken verbatim from the request. Emulator: answers 400 CrawlerNotRunningException with the constant 'Crawler is not running.' — the crawler name is dropped and the sentence is reworded (different wording and a trailing period AWS does not emit). Why: a client that stops several crawlers in one pass cannot tell from the message which crawler refused, and message-matching clients see text AWS never produces. Fix: the StopCrawler handler's not-running refusal — word the message from the shared crawler-refusal sentence and interpolate the requested Name. Traces: glue-crawler-stop-not-running#task#7.

Cause 2 of 2 — GetUserDefinedFunctions omits two members of every returned function. AWS: Smithy UserDefinedFunction models FunctionType (enum, 'The type of the function.') and GovernanceMode (enum; IAM_ONLY means access is controlled by IAM permissions only, LAKE_FORMATION means Lake Formation permissions also apply), and the recorded response carries both on each entry of UserDefinedFunctions ('RegularFunction' and 'IAM_ONLY' for a function created without Lake Formation governance). Emulator: answers 200 with the function present but both members absent. Why: a client cannot tell whether a function is Lake-Formation-governed, so it cannot decide whether Lake Formation permissions are needed to run or alter it, and ArtifactLocation (returned only for LAKE_FORMATION functions) cannot be interpreted. Fix: the GetUserDefinedFunctions reader/serializer — project FunctionType and GovernanceMode from the stored function record (defaulting as the create path recorded them) instead of omitting them. Note: the open issue 20261228T182657Z-glue-getuserdefinedfunctions-omits-functiontype-and-governancemode-from-each.md describes the same omission but does not carry this replay key, so this step is not covered by it. Traces: glue-user-defined-function-database-scope-and-not-found#task#5.

## Evidence
Cause 1 — glue-crawler-stop-not-running#task#7: expected 400 / actual 400, $.Message expected 'Crawler with name <the Name sent in the request> is not running', got 'Crawler is not running.' (the recorded run's value was the crawler sim2real-probe-glue-crawler-snr-9fa06066; the name is a request value, not part of the template).
Cause 2 — glue-user-defined-function-database-scope-and-not-found#task#5: expected 200 / actual 200, $.UserDefinedFunctions[FunctionName="<the created function>"].FunctionType expected 'RegularFunction', got None; .GovernanceMode expected 'IAM_ONLY', got None.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay glue-crawler-stop-not-running step task#7: create a crawler, then call StopCrawler on it while it is not running; the 400 CrawlerNotRunningException Message omits the crawler name and is reworded.
3. Replay glue-user-defined-function-database-scope-and-not-found step task#5: create a user-defined function in a database, then call GetUserDefinedFunctions with that DatabaseName and Pattern; the returned entry carries neither FunctionType nor GovernanceMode.
