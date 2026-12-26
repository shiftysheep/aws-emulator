Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.service-software-update-lifecycle opensearch.service-software-rollback-and-domain-upgrade opensearch.scheduled-action-listing
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|CancelServiceSoftwareUpdate|ValidationException
Issue-Key: opensearch|RollbackServiceSoftwareUpdate|ValidationException
Issue-Key: opensearch.scheduled-action-listing|run#11|AssertionError|assert has_sw_update_action == update_available, (
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: b0b8f6fde847a0b0b68f4a3bb819c3dcae9d2b3f

# opensearch: 2 net-new service-software causes — a started update never rests in PENDING_UPDATE (so Cancel and Rollback are both refused), and ListScheduledActions omits the SERVICE_SOFTWARE_UPDATE action it reports UpdateAvailable for

> _Note: this issue was identified against the code base at commit `b0b8f6fde847a0b0b68f4a3bb819c3dcae9d2b3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartServiceSoftwareUpdate

## Description
Two net-new root causes in the opensearch service-software control plane, both grounded in failing behavioral checks. Neither is marked ALREADY FILED or OWNED in the replay report; the nearest open issues (20261218T192206Z-opensearch-3-net-new-causes-a-started-restart--r2.md, about domain MAINTENANCE never reaching a terminal status, and 20261219T193258Z-opensearch-2-net-new-causes-updatepackage-no-longer.md, about packages) are about other records and do not cover either cause below.

Cause 1 of 2 — StartServiceSoftwareUpdate deploys immediately instead of leaving the update PENDING_UPDATE, so both CancelServiceSoftwareUpdate and RollbackServiceSoftwareUpdate refuse the update that was just accepted.
AWS: Smithy model, StartServiceSoftwareUpdate.ScheduleAt (enum NOW | OFF_PEAK_WINDOW | TIMESTAMP, default NOW when DesiredStartTime is absent): "NOW - Immediately schedules the update to happen in the current hour if there's capacity available" — the update is SCHEDULED, not applied in the call. CancelServiceSoftwareUpdate's own modelled documentation states the window that follows: "You can only perform this operation before the AutomatedUpdateDate and when the domain's UpdateStatus is PENDING_UPDATE", and RollbackServiceSoftwareUpdate ("Rolls back a service software update for a domain to the previous version") is reachable in the same window. The recordings show exactly that: after a 200 from StartServiceSoftwareUpdate on a settled domain, CancelServiceSoftwareUpdate answers 200 with ServiceSoftwareOptions.UpdateStatus in {NOT_ELIGIBLE, COMPLETED, ELIGIBLE}, and RollbackServiceSoftwareUpdate answers 200 with RollbackServiceSoftwareOptions.CurrentVersion equal to the pre-rollback CurrentVersion.
Emulator: StartServiceSoftwareUpdate resolves ScheduleAt=NOW to the instant of the call and starts the deployment inside the call, so the record never passes through PENDING_UPDATE — ServiceSoftwareOptions.UpdateStatus reads IN_PROGRESS the moment the call returns and the domain counts as having work in flight. The two follow-up operations then refuse the update they were handed: CancelServiceSoftwareUpdate answers HTTP 400 ValidationException with message "The domain update cannot be cancelled. There is no pending update." (fixed text, no variable part), and RollbackServiceSoftwareUpdate answers HTTP 400 ValidationException with message "A change/update is in progress. Please wait for it to complete before requesting another change." (fixed text, no variable part). Both messages are refusals of a state AWS does not put the domain in; the correct responses here are 200s, not a differently-worded 400.
Why: a client that follows AWS's documented service-software flow — schedule the update, then call it off (Cancel) or undo it (Rollback) before the automated update date — cannot do either against the emulator. Every scheduled update is immediately irrevocable, so cancel/rollback tooling, runbooks and retry logic that AWS answers 200 for get a client error, and the PENDING_UPDATE branch of DeploymentStatus is unreachable in the emulator at all.
Fix: the StartServiceSoftwareUpdate handler and the ServiceSoftware record it writes (begin_update: a NOW start must be recorded as the pending update it is and only become a deployment once the service picks it up), together with the eligibility tests CancelServiceSoftwareUpdate (cancel_update) and RollbackServiceSoftwareUpdate (the work_in_flight guard ahead of begin_rollback) read. The two refusals must be reachable only outside the PENDING_UPDATE window, not immediately after an accepted start.
Traces: opensearch.service-software-update-lifecycle (CancelServiceSoftwareUpdate refusal), opensearch.service-software-rollback-and-domain-upgrade (RollbackServiceSoftwareUpdate refusal).

Cause 2 of 2 — ListScheduledActions never reports the SERVICE_SOFTWARE_UPDATE action for a domain whose own DescribeDomain says an update is available.
AWS: Smithy model, ListScheduledActions — "Retrieves a list of configuration changes that are scheduled for a domain. These changes can be service software updates or blue/green Auto-Tune enhancements"; output ScheduledActions is a list of ScheduledAction{Id, Type (ActionType, includes SERVICE_SOFTWARE_UPDATE), Severity, ScheduledTime, Status (ActionStatus), Mandatory, Cancellable, ScheduledBy}. The recording pins the invariant a client relies on: the presence of a SERVICE_SOFTWARE_UPDATE entry agrees with DescribeDomain's DomainStatus.ServiceSoftwareOptions.UpdateAvailable for the same domain — a domain with an available service software update has that action listed, and a domain without one does not.
Emulator: for a freshly created, settled domain the emulator reports DomainStatus.ServiceSoftwareOptions.UpdateAvailable=true while ListScheduledActions answers 200 with a ScheduledActions list containing no entry whose Type is SERVICE_SOFTWARE_UPDATE (the check fails with "ListScheduledActions SERVICE_SOFTWARE_UPDATE presence (False) disagrees with DescribeDomain ServiceSoftwareOptions.UpdateAvailable (True)"). Nothing in the emulator ever writes a scheduled-change record for an available or scheduled service software update — the scheduled-action store's own documentation still describes StartServiceSoftwareUpdate as a non-writer — so the listing is derived from no record at all and the two reads of one domain disagree.
Why: a client that discovers pending service software work through ListScheduledActions (the documented way to get the ActionID that UpdateScheduledAction then reschedules) sees nothing to do on a domain the same emulator reports as update-available, so the whole schedule/reschedule flow is dead and drift reporting built on the listing silently under-reports.
Fix: the ListScheduledActions handler and the scheduled-action state it reads — the SERVICE_SOFTWARE_UPDATE action must be derived from (or written alongside) the domain's ServiceSoftware record so the listing and ServiceSoftwareOptions.UpdateAvailable/UpdateStatus are one answer, with Status taken from the update's own state and Mandatory/Cancellable set for that action.
Traces: opensearch.scheduled-action-listing.

## Evidence
Cause 1 — opensearch.service-software-update-lifecycle:
  CreateDomain -> wait Processing=False -> StartServiceSoftwareUpdate(DomainName=<domain>) answers 200 with ServiceSoftwareOptions.UpdateStatus set, then:
  expected (AWS/recording): CancelServiceSoftwareUpdate(DomainName=<domain>) -> HTTP 200, ServiceSoftwareOptions.UpdateStatus in {NOT_ELIGIBLE, COMPLETED, ELIGIBLE}
  actual (emulator): HTTP 400 ValidationException, Message="The domain update cannot be cancelled. There is no pending update."
  (botocore: "An error occurred (ValidationException) when calling the CancelServiceSoftwareUpdate operation: The domain update cannot be cancelled. There is no pending update.")

Cause 1 — opensearch.service-software-rollback-and-domain-upgrade:
  CreateDomain(EngineVersion=<older release>) -> wait active -> StartServiceSoftwareUpdate -> ServiceSoftwareOptions.UpdateStatus observed as IN_PROGRESS (AWS reports PENDING_UPDATE here), then:
  expected (AWS/recording): RollbackServiceSoftwareUpdate(DomainName=<domain>) -> HTTP 200 with RollbackServiceSoftwareOptions.CurrentVersion == the CurrentVersion reported before the rollback
  actual (emulator): HTTP 400 ValidationException, Message="A change/update is in progress. Please wait for it to complete before requesting another change."
  (botocore: "An error occurred (ValidationException) when calling the RollbackServiceSoftwareUpdate operation: A change/update is in progress. Please wait for it to complete before requesting another change.")
  Emulator source corroboration: StartServiceSoftwareUpdate maps ScheduleAt=NOW to starts_at=now and ServiceSoftware::begin_update takes the starts_at<=now branch, writing a SoftwareDeployment (UpdateStatus=IN_PROGRESS) and never a PendingUpdate; CancelServiceSoftwareUpdate refuses unless pending_update is Some, and RollbackServiceSoftwareUpdate refuses while Domain::work_in_flight() is true.

Cause 2 — opensearch.scheduled-action-listing:
  CreateDomain -> wait Processing=False/Created=True -> ListScheduledActions(DomainName=<domain>) -> HTTP 200
  expected (AWS/recording): a ScheduledActions entry with Type="SERVICE_SOFTWARE_UPDATE" exactly when DescribeDomain's DomainStatus.ServiceSoftwareOptions.UpdateAvailable is true for that domain
  actual (emulator): no SERVICE_SOFTWARE_UPDATE entry in ScheduledActions while DescribeDomain reports UpdateAvailable=true
  (assertion: "ListScheduledActions SERVICE_SOFTWARE_UPDATE presence (False) disagrees with DescribeDomain ServiceSoftwareOptions.UpdateAvailable (True)")

## Steps to Reproduce
All three against the emulator's opensearch endpoint, with any valid minimal domain (e.g. EngineVersion=OpenSearch_2.11, ClusterConfig={InstanceType: t3.small.search, InstanceCount: 1}, EBSOptions={EBSEnabled: true, VolumeType: gp3, VolumeSize: 10}):

Cause 1a (Cancel):
1. CreateDomain(DomainName=<name>, ...).
2. Poll DescribeDomain until DomainStatus.Processing=false and Created=true.
3. StartServiceSoftwareUpdate(DomainName=<name>) — note it answers 200 with UpdateStatus=IN_PROGRESS (AWS: PENDING_UPDATE).
4. CancelServiceSoftwareUpdate(DomainName=<name>) — observe HTTP 400 ValidationException "The domain update cannot be cancelled. There is no pending update." instead of a 200 whose ServiceSoftwareOptions.UpdateStatus has left the in-progress path.

Cause 1b (Rollback):
1-3. As above (create on a version with an update available, wait active, StartServiceSoftwareUpdate).
4. RollbackServiceSoftwareUpdate(DomainName=<name>) immediately after — observe HTTP 400 ValidationException "A change/update is in progress. Please wait for it to complete before requesting another change." instead of a 200 carrying RollbackServiceSoftwareOptions with the unchanged CurrentVersion.

Cause 2 (ListScheduledActions):
1. CreateDomain(DomainName=<name>, ...); poll DescribeDomain until Processing=false and Created=true.
2. Read DescribeDomain(DomainName=<name>).DomainStatus.ServiceSoftwareOptions.UpdateAvailable — it is true.
3. ListScheduledActions(DomainName=<name>) — the ScheduledActions list contains no entry with Type=SERVICE_SOFTWARE_UPDATE, contradicting step 2.
