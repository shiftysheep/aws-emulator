Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: securityagent.threat-update-visible-in-job-listing-and-batch-get
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent.threat-update-visible-in-job-listing-and-batch-get|run#52|AssertionError|assert (other.get("severity"), other.get("status")) == ("MEDIUM", None), (
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 5acc19508d24afed3ef7b28e4ded47bab8f13bbd

# securityagent CreateThreat assigns status=OPEN to a new threat, so ListThreats/BatchGetThreats report a status AWS leaves unset

> _Note: this issue was identified against the code base at commit `5acc19508d24afed3ef7b28e4ded47bab8f13bbd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateThreat

## Description
1 net-new cause in the securityagent Threat resource, grounded in behavioral check securityagent.threat-update-visible-in-job-listing-and-batch-get.

Cause 1 of 1: a threat created by CreateThreat is persisted with an emulator-invented status of OPEN, so every later read of a threat that was never updated reports `status: "OPEN"` where AWS reports no status member at all.

AWS: Smithy (services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json) — `CreateThreat` input declares NO `status` member; `CreateThreatOutput.status`, `ThreatSummary.status` and `UpdateThreatOutput.status` all target `com.amazonaws.securityagent#ThreatStatus` (enum values OPEN | RESOLVED | DISMISSED), optional, with NO `@default` and no `@required`. Beyond the model this is recorded behavior only: the replayed check shows that a customer-created threat whose status has never been set carries NO `status` member — ListThreats' summary for it and BatchGetThreats' full record for it both omit `status` (the check asserts `other.get("status") is None` for the untouched threat in ListThreats, and `(comments, status, severity) == (None, None, "MEDIUM")` for it in BatchGetThreats). A status appears only once UpdateThreat sets one; the same check's updated threat correctly reports `status: "DISMISSED"` after `UpdateThreat(status=DISMISSED)`. The general rule: `status` is unset until a caller sets it, and an unset enum member is omitted from the JSON body rather than serialized with a service-chosen value.

Emulator: `CreateThreat` writes a hard-coded status onto the stored record — `status: crate::state::THREAT_STATUS_OPEN.to_string()` — and projects it straight back out. The replay shows the untouched threat listed by ListThreats as `{'threatId': 't-…', 'threatJobId': 'tj-…', 'title': 'refund-tampering', …, 'severity': 'MEDIUM', 'status': 'OPEN', 'stride': ['TAMPERING','REPUDIATION'], 'createdBy': 'CUSTOMER', 'updatedBy': 'CUSTOMER', …}` — i.e. `status` present with value `OPEN` where AWS omits the member. Because CreateThreat, ListThreats and BatchGetThreats all answer from the same `ThreatRecord::modelled()` projection, the invented value is reported identically by all three; the check fails at the ListThreats assertion before it reaches BatchGetThreats, but the BatchGetThreats assertion on the same threat (`status` must be None) is unreachable for the same reason.

Why: a client that uses the presence of `status` to tell a triaged threat from an untriaged one (the natural reading of an optional status on this API — nothing has resolved or dismissed the threat yet) sees every newly created threat as already OPEN/triaged. Clients that count threats by `status`, filter on "has a status", or render "no status yet" placeholders all get wrong answers, and a round trip through the emulator cannot reproduce AWS's distinction between "status never set" and "status set to OPEN".

Fix: the Threat record's status field and the projection that serializes it — the status assignment in the CreateThreat handler (the `status:` field of the `ThreatRecord` it builds) must leave the threat's status unset, the stored `ThreatRecord.status` must be able to hold "unset", and the shared record-to-wire projection must omit the member when it is unset so CreateThreat, ListThreats and BatchGetThreats agree. UpdateThreat remains the only writer of a status.

Not covered by any open securityagent issue: 20261223T102615Z-securityagent-createthreat-batchgetthreats-omit-threat-identity-fields-and.md covers MISSING identity members (numericId/mitigationIds/agentInstanceId/agentSpaceId) and the unknown-threat-job 404 wording, and explicitly treats the status it saw as the UpdateThreat stub's downstream effect, not as a create-time default; 20261224T055937Z-securityagent-listthreats-threat-summaries-omit-the-recorded-numericid.md covers an omitted numericId in ListThreats; 20261225T212942Z-securityagent-updatethreat-response-omits-the-threat-identity-and.md covers UpdateThreat's response members. None of them says a created threat must have no status.

Traces: behavioral check securityagent.threat-update-visible-in-job-listing-and-batch-get.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service `securityagent` (33/35 passed), check `threat-update-visible-in-job-listing-and-batch-get` — verdict: mismatch.

Assertion (check line 244, after UpdateThreat was applied to the OTHER threat of the same job):
  assert (other.get("severity"), other.get("status")) == ("MEDIUM", None)
AssertionError: the threat that was not updated now lists as
  {'threatId': 't-<uuid>', 'threatJobId': 'tj-<uuid>', 'title': 'refund-tampering',
   'statement': 'A staff member edits a refund amount after approval.',
   'severity': 'MEDIUM', 'status': 'OPEN', 'stride': ['TAMPERING', 'REPUDIATION'],
   'createdBy': 'CUSTOMER', 'updatedBy': 'CUSTOMER',
   'createdAt': <ts>, 'updatedAt': <ts>}
(ids/titles/timestamps above are this run's values; the requirement is the ABSENCE of the `status` member, not any particular id.)

Expected (AWS): the ListThreats summary for a threat created with `CreateThreat(title=…, severity=MEDIUM, stride=[…])` and never updated carries severity MEDIUM and NO `status` member.
Actual (emulator): the same summary carries `status: "OPEN"`.

The same check also requires, further down, `BatchGetThreats` to return that threat with `(comments, status, severity) == (None, None, "MEDIUM")` — unreachable in this run, and failing for the same single cause since both reads project the same stored record.

Source: services/service-com-amazonaws-securityagent-securityagent/src/ops/create_threat.rs:278-280 builds the record with `status: crate::state::THREAT_STATUS_OPEN.to_string()` (comment: "the create takes no status member, so it is the service's to assign"), and lines 301-327 project it into CreateThreatOutput via `record.modelled()`, the same projection BatchGetThreats/ListThreats answer from.

Smithy: CreateThreatInput has no `status`; CreateThreatOutput.status / ThreatSummary.status target ThreatStatus (OPEN|RESOLVED|DISMISSED), optional, no @default.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Create an agent space, a threat model, start and stop a threat model job, then CreateThreat under that job with a title, a statement, severity MEDIUM and a stride list, sending NO status.
3. Call ListThreats(agentSpaceId, threatJobId) and inspect the summary for that threat: the emulator returns `status: "OPEN"`; AWS omits `status` entirely.
4. Call BatchGetThreats(agentSpaceId, threatIds=[that id]) and inspect the returned threat: `status` is again `OPEN` instead of absent.
5. For contrast, UpdateThreat(threatId, status=DISMISSED) on a second threat of the same job: that one must (and does) report `DISMISSED` — only the never-set case diverges.
6. Re-replay check `securityagent.threat-update-visible-in-job-listing-and-batch-get` to confirm the fix; it asserts both the ListThreats and the BatchGetThreats reads of the untouched threat.
