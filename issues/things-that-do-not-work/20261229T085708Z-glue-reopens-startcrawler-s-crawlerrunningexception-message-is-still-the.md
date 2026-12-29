Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.start-crawler-already-running-fails
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.start-crawler-already-running-fails|run#10|AssertionError|assert message == f"Crawler with name {crawler_name} has already started", message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 48afc4ef46e72fbc4a97164c08eb596420982905

# REOPENS: StartCrawler's CrawlerRunningException message is still the constant 'Crawler is already running.' and never names the crawler

> _Note: this issue was identified against the code base at commit `48afc4ef46e72fbc4a97164c08eb596420982905`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCrawler

## Description
REOPENS 20261213T144150Z-glue-startcrawler-s-crawlerrunningexception-message-is-a-fixed.md: its fix left the call refused. This is not a new defect — the refusal that issue described is being served again, verbatim.

Cause 1 of 1: StartCrawler against a crawler whose crawl is already in progress is refused with the right error class and status but with a constant, request-independent message. Failing check id: glue.start-crawler-already-running-fails.
AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) binds StartCrawler with one required member Name (NameString, @length 1..255) and models CrawlerRunningException as a client error, HTTP 400, carrying a single Message member ('A message describing the problem.'), documented 'The operation cannot be performed because the crawler is already running.' The model does not fix the message text, so the text is recorded behavior only: this check pins the refusal to 'Crawler with name <Name> has already started'. Its FIXED text is the two literals 'Crawler with name ' and ' has already started'; its only VARIABLE part is <Name>, taken verbatim from the request's StartCrawlerRequest.Name. Nothing from the state, the clock or the run appears in it, and there is no terminal period.
Emulator: HTTP 400 and Error.Code CrawlerRunningException (both correct), with Error.Message 'Crawler is already running.' — a constant sentence with no interpolation, naming no crawler.
Why: CrawlerRunningException carries no structured crawler field, so a client fanning StartCrawler out over many crawlers, or a log/alert pipeline parsing the refusal, cannot tell WHICH crawler was already running; every concurrent start in the account produces one indistinguishable sentence, and code or runbooks matching AWS's wording never match.
Conflict a fixer must resolve: the resolved WIRE issue 20261227T170335Z-glue-crawler-start-stop-refusals-replace-aws-s.md pins the OPPOSITE text for this same refusal (its recording has Message exactly 'Crawler is already running.' and it asked for the name to be removed). Satisfying it reverted the fix made for 20261213T144150Z, which is why this behavioral check fails again. The two recorded sources disagree, so the handler cannot satisfy both as written; the divergence is reported here against what this behavioral check records, and the fixer must reconcile the two recordings rather than flip the sentence back and forth.
Fix: the StartCrawler handler's already-running refusal construction — both refusal sites (the pre-walk check and the re-check under the guard) must emit the same sentence, built from the requested crawler name. The code (CrawlerRunningException) and the status (400) are already correct and must not change.
Traces: glue.start-crawler-already-running-fails.

## Evidence
Check: glue.start-crawler-already-running-fails (verdict: mismatch).

Expected (this check's recording): HTTP 400, Error.Code = CrawlerRunningException, Error.Message = 'Crawler with name <Name> has already started', where <Name> is the StartCrawlerRequest.Name of the crawler whose crawl is in progress and the rest of the sentence is fixed text.

Actual (emulator): HTTP 400, Error.Code = CrawlerRunningException (correct), Error.Message = 'Crawler is already running.'

Replay output:
  File "check_glue_start_crawler_already_running_fails.py", line 140, in run
    assert message == f"Crawler with name {crawler_name} has already started", message
  AssertionError: Crawler is already running.

The preceding assertion code == 'CrawlerRunningException' passed, isolating the divergence to the message text. The surrounding lifecycle assertions (StopCrawler moving the crawler out of RUNNING, the crawler settling back at READY, and exactly one crawl in ListCrawls) were not reached. The crawler name in the message template is the request's value in any run and is not itself part of the requirement.

## Steps to Reproduce
1. Create a Glue-assumable IAM role and a database.
2. glue.create_crawler(Name=<crawler>, Role=<role>, DatabaseName=<db>, Targets={'S3Targets': [{'Path': 's3://example-bucket/data/'}]}).
3. glue.start_crawler(Name=<crawler>), then poll glue.get_crawler(Name=<crawler>)['Crawler']['State'] until it reads RUNNING.
4. Call glue.start_crawler(Name=<crawler>) a second time while it is RUNNING.
5. Read the ClientError: Error.Code is CrawlerRunningException (correct) but Error.Message is 'Crawler is already running.' instead of 'Crawler with name <crawler> has already started'.
