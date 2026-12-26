Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-settled-domain-software-rollback-and-scheduled-actions
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-settled-domain-software-rollback-and-scheduled-actions
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|ListScheduledActions|2xx->2xx|$.ScheduledActions[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: a49f7fd69dc1d87ce8a5dd47e91cf4026d4e60bf

# opensearch ListScheduledActions fabricates a SERVICE_SOFTWARE_UPDATE action for a settled, up-to-date domain

> _Note: this issue was identified against the code base at commit `a49f7fd69dc1d87ce8a5dd47e91cf4026d4e60bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListScheduledActions

## Description
1 net-new cause on the `opensearch` (2021-01-01) scheduled-change surface. The replay reports this cluster with `stub_path` empty and `owned_by` empty, so nothing already filed carries its replay key.

Cause 1 of 1: ListScheduledActions answers 200 with a synthesized SERVICE_SOFTWARE_UPDATE entry on a domain that has no scheduled change at all, where AWS returns an empty ScheduledActions list.

  AWS: Smithy (services/service-com-amazonaws-opensearch-amazonopensearchservice) ListScheduledActions GET /2021-01-01/opensearch/domain/{DomainName}/scheduledActions, success code 200, input {DomainName (httpLabel, required, @length 3..28, @pattern ^[a-z][a-z0-9\-]+$), MaxResults (@range max 100), NextToken}, output ListScheduledActionsResponse{ScheduledActions: ScheduledActionsList, NextToken}; paginated (inputToken/outputToken NextToken, pageSize MaxResults); modeled errors BaseException (client, httpError 400, defaulted), ValidationException (400), InvalidPaginationTokenException (400), ResourceNotFoundException (409), InternalException (500). ScheduledAction is documented as "Information about a scheduled configuration change for an OpenSearch Service domain" with required members Id, Type (ActionType, includes SERVICE_SOFTWARE_UPDATE), Severity (ActionSeverity) and ScheduledTime (Long), plus Description, ScheduledBy (CUSTOMER|SYSTEM), Status (ActionStatus), Mandatory and Cancellable. The listing is therefore a projection of real scheduled-change records: a domain with no pending or scheduled change has NO entries. Recorded behavior confirms it — for a settled domain whose service software is current (the same fixture's DescribeDomain rests with ServiceSoftwareOptions.UpdateAvailable=false / UpdateStatus=COMPLETED / Description="There is no software update available for this domain."), the recorded 200 carries ScheduledActions as an empty list, so index 0 does not exist.

  Emulator: answers HTTP 200 whose ScheduledActions list has one extra element at index 0 — a SERVICE_SOFTWARE_UPDATE action that no request ever scheduled. Its shape is entirely emulator-authored: Type=SERVICE_SOFTWARE_UPDATE, Severity=MEDIUM, ScheduledBy=SYSTEM, Status=ELIGIBLE, Mandatory=false, Cancellable=false, Id set to the service-software release label the emulator invents for the domain, Description the sentence "Service software update <release> is available." (the release label is the variable part taken from the emulator's own service-software state; the rest of the sentence is fixed text) and ScheduledTime a derived epoch-millis instant. It is the same phantom "an update is available" state the emulator's domain reads report, now leaking into the scheduled-change listing: the entry is derived from the emulator's fabricated UpdateAvailable/ELIGIBLE service-software record instead of from an actual scheduled-change record, so ELIGIBLE (merely "an update could be applied") is published as a SCHEDULED action.

  Why: a client discovers pending service-software and blue/green work through ListScheduledActions — it is the documented way to obtain the ActionID that UpdateScheduledAction then reschedules. Against the emulator every domain, including one that is fully up to date, reports an outstanding SYSTEM-scheduled SERVICE_SOFTWARE_UPDATE. Maintenance tooling, drift and compliance reporting and change-freeze gates therefore see work that does not exist and will never complete; an operator or automation that reacts to the listing reschedules or escalates a phantom change, and a client that cross-checks the listing against DescribeDomain gets two contradictory answers for one domain. Any test asserting that a settled domain has no scheduled actions passes against AWS and fails against the emulator. Note this is the INVERSE of the earlier behavioral finding 20261224T134041Z-opensearch-2-net-new-service-software-causes-a.md (ListScheduledActions omitting the action for a domain the emulator reported update-available) — that issue argues the listing must agree with the domain's service-software record, and it carries no replay key for this fixture step; the remaining defect is that both reads agree on a service-software update that AWS does not report at all, so the listing now over-reports.

  Fix: the ListScheduledActions handler and the scheduled-action state it reads. The listing must project only real scheduled-change records; an ELIGIBLE/available service-software state is not a scheduled action and must not synthesize an entry. The upstream half belongs in the domain's service-software state, which must not mint an available update for a freshly created, settled domain (sibling cause filed for the `es` surface as 20261224T144315Z-es-domain-reads-report-an-available-service-software.md, which covers the `es` service token only and carries no replay key for this opensearch step).

  Traces: opensearch-settled-domain-software-rollback-and-scheduled-actions#task#3, opensearch-settled-domain-software-rollback-and-scheduled-actions#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, "/__admin/health answered 200 and the :45905 data listener accepts"; 135 fixtures replayed, 811 steps, 667 passed, 141 mismatched, 3 errored, 0 blocked, score 82.2%, 26 divergence clusters).

Cluster (index 23): verdict `mismatch`, divergence_key `service=opensearch|ListScheduledActions|status=200->200|keys=$.ScheduledActions[0]`, fixture `opensearch-settled-domain-software-rollback-and-scheduled-actions`, step `task#3`, affected_count 2 (also `opensearch-settled-domain-software-rollback-and-scheduled-actions#task#7`), expected_status 200, actual_status 200, stub_path empty, owned_by empty.

detail:
  $.ScheduledActions[0]: extra (expected None, got {'Id': 'OpenSearch_2_19_R20270727', 'Type': 'SERVICE_SOFTWARE_UPDATE', 'Severity': 'MEDIUM', 'ScheduledTime': 1798264800000, 'Description': 'Service software update OpenSearch_2_19_R20270727 is available.', 'ScheduledBy': 'SYSTEM', 'Status': 'ELIGIBLE', 'Mandatory': False, 'Cancellable': False})

Expected vs actual: AWS returns HTTP 200 with ScheduledActions empty for this settled domain (no element at index 0). The emulator returns HTTP 200 with one SERVICE_SOFTWARE_UPDATE element. The release label in Id/Description and the ScheduledTime instant are per-run/emulator-authored values and are not themselves the requirement — the requirement is that NO entry is listed for a domain with no scheduled change.

Smithy consulted: ListScheduledActions GET /2021-01-01/opensearch/domain/{DomainName}/scheduledActions, code 200, input ListScheduledActionsRequest{DomainName httpLabel required @length 3..28 @pattern ^[a-z][a-z0-9\-]+$, MaxResults httpQuery maxResults @range max 100, NextToken httpQuery nextToken}, output ListScheduledActionsResponse{ScheduledActions, NextToken}, errors BaseException (400, defaulted) / ValidationException (400) / InvalidPaginationTokenException (400) / ResourceNotFoundException (409) / InternalException (500); shape ScheduledAction{Id req, Type req (ActionType incl. SERVICE_SOFTWARE_UPDATE), Severity req, ScheduledTime req, Description, ScheduledBy, Status, Mandatory, Cancellable} documented as "Information about a scheduled configuration change for an OpenSearch Service domain". The model classes the member set and the action type; that a change-free domain lists nothing is recorded behavior.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout, then replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Replay fixture `opensearch-settled-domain-software-rollback-and-scheduled-actions` through step `task#3`: the earlier steps create a domain and settle it (Processing=false, Created=true) with its service software current, then task#3 issues GET /2021-01-01/opensearch/domain/<domain>/scheduledActions.
3. Observe the response body: ScheduledActions contains one element with Type=SERVICE_SOFTWARE_UPDATE / Status=ELIGIBLE / ScheduledBy=SYSTEM and Description "Service software update <release> is available.". The recording's ScheduledActions list is empty.
4. Cross-check the same domain with DescribeDomain in the same fixture: the recording rests with DomainStatus.ServiceSoftwareOptions.UpdateAvailable=false, UpdateStatus=COMPLETED and Description "There is no software update available for this domain.", so no scheduled service-software change exists to list.
5. Confirm the fix by re-replaying opensearch-settled-domain-software-rollback-and-scheduled-actions#task#3 and #task#7 — both must answer 200 with an empty ScheduledActions list.
