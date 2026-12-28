Issue-Source: trace-sweep-divergence
Issue-Trace: glue-crawler-start-stop-and-crawl-history
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-crawler-start-stop-and-crawl-history
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|StartCrawler|4xx->4xx|$.Message
Issue-Key: glue|StopCrawler|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 0761abd0a306ff8eae0247060a1dc3157ac6b4a7

# Glue crawler start/stop refusals replace AWS's fixed sentences with request-derived text

> _Note: this issue was identified against the code base at commit `0761abd0a306ff8eae0247060a1dc3157ac6b4a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCrawler

## Description
Both crawler lifecycle refusals answer with the right HTTP status and the right error class, but the Message is an emulator-authored sentence that interpolates the requested crawler name. AWS's messages for these two error classes are fixed text with no variable parts.

Cause 1 of 2: StartCrawler on a crawler that is already running (fixture glue-crawler-start-stop-and-crawl-history, step task#9).
AWS: Smithy: StartCrawler errors include CrawlerRunningException (client, httpError 400), documented 'The operation cannot be performed because the crawler is already running.' Recorded response: HTTP 400 with Message exactly 'Crawler is already running.' - the whole sentence is fixed text; the crawler name does not appear in it.
Emulator: HTTP 400 with Message 'Crawler with name <crawler name> has already started' - the sentence is rewritten and the requested Name is interpolated into it.
Why: clients and runbooks that branch on, log or assert this refusal text see a sentence AWS never sends, and a message that varies per crawler cannot be matched the way AWS's constant sentence can.
Fix: the StartCrawler handler's already-running refusal path - emit CrawlerRunningException with AWS's fixed Message.
Traces: glue-crawler-start-stop-and-crawl-history#task#9.

Cause 2 of 2: StopCrawler on a crawler that is not running (fixture glue-crawler-start-stop-and-crawl-history, step task#12).
AWS: Smithy: StopCrawler errors include CrawlerNotRunningException (client, httpError 400), documented 'The specified crawler is not running.' Recorded response: HTTP 400 with Message exactly 'Crawler is not running.' - again entirely fixed text.
Emulator: HTTP 400 with Message 'Crawler with name <crawler name> is not running'.
Why: same - the refusal is recognisable to a client only by its text, and the emulator's text is not AWS's.
Fix: the StopCrawler handler's not-running refusal path.
Traces: glue-crawler-start-stop-and-crawl-history#task#12.

## Evidence
Replay: verdict=mismatch on both, expected_status 400 / actual_status 400 (status and error class agree; only $.Message diverges), stub_path empty, owned_by empty.

glue-crawler-start-stop-and-crawl-history#task#9, divergence_key service=glue|StartCrawler|status=400->400|keys=$.Message:
  $.Message: value_mismatch (expected 'Crawler is already running.', got 'Crawler with name sim2real-probe-glue-crh-crawler-6353d79fe1 has already started')

glue-crawler-start-stop-and-crawl-history#task#12, divergence_key service=glue|StopCrawler|status=400->400|keys=$.Message:
  $.Message: value_mismatch (expected 'Crawler is not running.', got 'Crawler with name sim2real-probe-glue-crh-crawler-6353d79fe1 is not running')

The crawler name quoted above is this run's generated name and is not part of the requirement; the requirement is that the Message contains no name at all.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture glue-crawler-start-stop-and-crawl-history: step task#9 calls StartCrawler on a crawler already in RUNNING state; step task#12 calls StopCrawler on a crawler that is not running.
3. Compare $.Message in each 400 body against the recording.
4. Observe 'Crawler with name <name> has already started' / '<name> is not running' instead of 'Crawler is already running.' / 'Crawler is not running.'
