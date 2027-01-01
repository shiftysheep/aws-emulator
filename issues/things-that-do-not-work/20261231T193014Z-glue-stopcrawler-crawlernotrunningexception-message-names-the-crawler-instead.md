Issue-Source: trace-sweep-divergence
Issue-Trace: glue-crawler-start-stop-and-crawl-history
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-crawler-start-stop-and-crawl-history
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|StopCrawler|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: cbb4824276c62d60406243020262ec2cfd724610

# Glue StopCrawler CrawlerNotRunningException message names the crawler instead of AWS's fixed sentence

> _Note: this issue was identified against the code base at commit `cbb4824276c62d60406243020262ec2cfd724610`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopCrawler

## Description
Cause 1 of 1: StopCrawler against an existing crawler that is not currently running is refused with the right status and error class but with an emulator-authored message that interpolates the crawler name.
AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) binds StopCrawler with one required member Name (NameString, @length 1..255) and models CrawlerNotRunningException as a client error, HTTP 400, carrying a single Message member ('A message describing the problem.'), documented 'The specified crawler is not running.' The model does not fix the message text, so the text is recorded behavior only: the recorded 400 response for this refusal carries Error.Code CrawlerNotRunningException and Error.Message exactly 'Crawler is not running.' That sentence is entirely FIXED text — it has NO variable part, takes nothing from the request, the state or the clock, and ends with a terminal period.
Emulator: HTTP 400 and the error code are correct, but Error.Message is 'Crawler with name <Name> is not running' — the requested crawler name is interpolated into the sentence, the wording differs ('Crawler with name ... is not running' rather than 'Crawler is not running.') and the terminal period is dropped.
Why: a client or runbook that matches AWS's refusal text, or that compares the message against the documented sentence, never matches the emulator's; and because the sentence varies with the request, log aggregation that groups by message text sees one distinct refusal per crawler instead of one class.
Fix: the StopCrawler handler's not-running refusal construction (the message string it builds for CrawlerNotRunningException). The HTTP status 400 and the error code CrawlerNotRunningException are already correct and must not change.
Conflicting recording a fixer must reconcile: the open behavioral issue 20261229T085708Z-glue-reopens-startcrawler-s-crawlerrunningexception-message-is-still-the.md asks for the OPPOSITE shape on the sibling refusal — it pins StartCrawler's CrawlerRunningException to 'Crawler with name <Name> has already started'. The two refusals are separate messages: this issue only constrains StopCrawler's CrawlerNotRunningException, which this recording shows AWS serves as the constant 'Crawler is not running.' Do not resolve one by flipping the other.
Traces: glue-crawler-start-stop-and-crawl-history#task#12.

## Evidence
Fixture glue-crawler-start-stop-and-crawl-history, step task#12, operation StopCrawler.
Expected (recorded): HTTP 400, Error.Code CrawlerNotRunningException, Error.Message 'Crawler is not running.' (wholly fixed text, no interpolation).
Actual (emulator): HTTP 400, Error.Code CrawlerNotRunningException, Error.Message 'Crawler with name <Name> is not running' — in this recording the probe's crawler name appears in place of <Name>; that name is a per-run value, the defect is that ANY name is interpolated and the wording and terminal period differ.
Replay detail: $.Message: value_mismatch (expected 'Crawler is not running.', got 'Crawler with name sim2real-probe-glue-crh-crawler-ae7810578c is not running').
The status and the error code matched, isolating the divergence to the message text.

## Steps to Reproduce
1. Create a Glue-assumable IAM role and a database.
2. glue.create_crawler(Name=<crawler>, Role=<role>, DatabaseName=<db>, Targets={'S3Targets': [{'Path': 's3://example-bucket/data/'}]}).
3. Without starting it (or after it has settled back to READY), call glue.stop_crawler(Name=<crawler>).
4. Read the ClientError: HTTP 400 and Error.Code CrawlerNotRunningException are correct, but Error.Message is 'Crawler with name <crawler> is not running' instead of the fixed sentence 'Crawler is not running.'
