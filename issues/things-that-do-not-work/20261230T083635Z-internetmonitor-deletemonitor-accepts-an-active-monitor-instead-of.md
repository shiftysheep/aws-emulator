Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: internetmonitor.delete-monitor-active-monitor-rejected internetmonitor.list-internet-events-pages-without-repeats internetmonitor.get-internet-event-unknown-event-id-rejected
Issue-Shape-Id: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Key: internetmonitor.delete-monitor-active-monitor-rejected|_refused#8|AssertionError|raise AssertionError(f"the call should have been refused but answered {answer!r}")
Issue-Key: internetmonitor.list-internet-events-pages-without-repeats|run#11|AssertionError|assert flat, f"no RESOLVED internet event started between {start} and {end}"
Issue-Key: internetmonitor.get-internet-event-unknown-event-id-rejected|_first_resolved_event#4|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Trace-Services: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Commit: 11182def7e94b9661fd7d4b2822bed4a0275b396

# internetmonitor: DeleteMonitor accepts an ACTIVE monitor instead of refusing it, and ListInternetEvents serves no internet events at all

> _Note: this issue was identified against the code base at commit `11182def7e94b9661fd7d4b2822bed4a0275b396`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteMonitor

## Description
Two distinct root causes in the Internet Monitor emulator, both grounded in failing behavioral checks.

Cause 1 of 2: DeleteMonitor does not refuse a monitor that is still ACTIVE.
Failing check: internetmonitor.delete-monitor-active-monitor-rejected
AWS: DeleteMonitor (DELETE /v20210603/Monitors/{MonitorName}) models ValidationException (httpError 400) among its errors, and the service requires a monitor to be disabled before it can be deleted (see the Internet Monitor 'delete a monitor' documentation referenced by the check). Deleting a monitor whose Status is ACTIVE is refused with HTTP 400 ValidationException and the message 'monitor <MonitorName> must be in inactive state before deletion' — the fixed text is 'monitor ' ... ' must be in inactive state before deletion' and the only variable part is the MonitorName taken from the request path. The monitor is left untouched and still reads back ACTIVE. Only after UpdateMonitor sets Status=INACTIVE and the monitor reaches INACTIVE does DeleteMonitor succeed. (Recorded behavior corroborates: the suite expects that exact code/message pair.)
Emulator: DeleteMonitor on a monitor whose GetMonitor Status is ACTIVE answers HTTP 200 with an empty JSON body ({}) and deletes it — the replay shows 'the call should have been refused but answered {"ResponseMetadata": {"HTTPStatusCode": 200, ... "content-length": "2"}}'. No status precondition is enforced anywhere in the delete path.
Why: a client that relies on AWS's precondition loses a monitor it expected to be protected — a destructive call that AWS rejects silently succeeds here, so error-handling branches (catch ValidationException, disable, retry delete) are never exercised and teardown/ordering bugs in client code go undetected. The subsequent read-back assertion that the monitor is still ACTIVE after a refused delete cannot hold.
Fix: the DeleteMonitor handler's precondition check / validation stage for the internetmonitor service — look up the monitor's stored Status before removing it from state and return the modeled ValidationException when it is not INACTIVE.
Traces: internetmonitor.delete-monitor-active-monitor-rejected

Cause 2 of 2: ListInternetEvents always returns an empty InternetEvents list, so no internet event exists to read or page.
Failing checks: internetmonitor.list-internet-events-pages-without-repeats, internetmonitor.get-internet-event-unknown-event-id-rejected
AWS: ListInternetEvents (GET /v20210603/InternetEvents, paginated by NextToken over the required output member InternetEvents, page size bounded by @range 1-100 on InternetEventMaxResults) reports the service's own globally observed internet events filtered by StartTime/EndTime/EventStatus/EventType; for a closed past UTC day with EventStatus=RESOLVED, AWS lists the resolved events that started in that window, and each listed event is readable by GetInternetEvent (GET /v20210603/InternetEvents/{EventId}) with EventId/EventArn/EventType/EventStatus/StartedAt/ClientLocation unchanged. GetInternetEvent for a well-formed EventId (@pattern ^[a-zA-Z0-9-]+$, @length 1-255) that no event carries is refused with the modeled ValidationException (httpError 400) and the message 'invalid internet event id' — fixed text, no variable parts. The EventArn is the caller's Region-less internet-event ARN, arn:<partition>:internetmonitor::<account>:internet-event/<EventId>, with the account from the caller and the EventId from the event.
Emulator: every ListInternetEvents call over a past window with EventStatus=RESOLVED returns an empty InternetEvents list and no NextToken ('no RESOLVED internet event started between 2026-12-28 00:00:00+00:00 and 2026-12-28 23:59:59+00:00'; 'ListInternetEvents listed no RESOLVED event that started between ... and ...' for the trailing-24h window). Because the emulator holds no internet-event data, the paging walk has nothing to page and the GetInternetEvent read path — including its ValidationException refusal of an unknown EventId — is never reachable.
Why: a client built against Internet Monitor's internet-event data plane sees an unconditionally empty world: dashboards, alerting and any code that pages RESOLVED events or resolves one by id can never be exercised, and the emulator cannot show the difference between 'no events in this window' and 'this operation is not backed by state'.
Fix: internetmonitor service state plus the ListInternetEvents and GetInternetEvent handlers — back internet events with state (seeded/synthesized events carrying EventId, EventArn, EventType, EventStatus, StartedAt/EndedAt and ClientLocation), apply the StartTime/EndTime/EventStatus/EventType filters and NextToken paging at the modeled 100-per-page cap, let GetInternetEvent read a listed event back unchanged, and refuse an unknown well-formed EventId with ValidationException 'invalid internet event id'.
Traces: internetmonitor.list-internet-events-pages-without-repeats, internetmonitor.get-internet-event-unknown-event-id-rejected

## Evidence
Cause 1 — expected: HTTP 400 ValidationException, message 'monitor <MonitorName> must be in inactive state before deletion', monitor still readable with Status ACTIVE. Actual: HTTP 200 with body '{}' (content-length 2), monitor deleted. Replay: AssertionError: the call should have been refused but answered {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}}}.

Cause 2 — expected: ListInternetEvents(StartTime, EndTime, EventStatus='RESOLVED') lists at least the resolved events that started in a closed past UTC day, pages them by NextToken at most 100 per page with no repeats, each listed event readable via GetInternetEvent, and GetInternetEvent on an unknown well-formed EventId refused with ValidationException 'invalid internet event id'. Actual: every page comes back with InternetEvents == [] and no NextToken. Replay: AssertionError: no RESOLVED internet event started between 2026-12-28 00:00:00+00:00 and 2026-12-28 23:59:59+00:00; AssertionError: ListInternetEvents listed no RESOLVED event that started between 2026-12-29 08:00:00+00:00 and 2026-12-30 08:00:00+00:00. (Dates/windows are per-run values; the requirement is that a past window of resolved events is non-empty and pageable, not these specific timestamps.)

## Steps to Reproduce
Cause 1: CreateMonitor(MonitorName=<name>, TrafficPercentageToMonitor=1); poll GetMonitor until Status == 'ACTIVE'; call DeleteMonitor(MonitorName=<name>). Expect HTTP 400 ValidationException 'monitor <name> must be in inactive state before deletion' and GetMonitor still reporting Status 'ACTIVE'; the emulator answers HTTP 200 '{}' and removes the monitor. Then UpdateMonitor(Status='INACTIVE'), wait for INACTIVE, DeleteMonitor — that delete must succeed and GetMonitor must then refuse with ResourceNotFoundException 'No resource found for account <account> and resource monitor/<name>'.

Cause 2: pick a closed past UTC day (start = midnight two days ago, end = start + 1 day - 1 s) and call ListInternetEvents(StartTime=start, EndTime=end, EventStatus='RESOLVED'), following NextToken to the end. Expect a non-empty set of RESOLVED events that started in the window, at most 100 per page, no event on two pages, and the same ids on a second walk; the emulator returns InternetEvents == [] with no NextToken. Then take a listed EventId and call GetInternetEvent(EventId=<that id>) (must echo EventId/EventArn/EventType/EventStatus/StartedAt/ClientLocation) and GetInternetEvent(EventId=<a well-formed id no event carries>) (must be refused with HTTP 400 ValidationException 'invalid internet event id').
