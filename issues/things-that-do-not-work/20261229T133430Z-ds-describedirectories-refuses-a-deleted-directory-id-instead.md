Issue-Source: trace-sweep-divergence
Issue-Trace: ds-managed-ad-forwarder-and-computer-lifecycle
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ds-managed-ad-forwarder-and-computer-lifecycle
Issue-Shape-Id: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Key: ds|DescribeDirectories|2xx->4xx|$
Issue-Key: ds|DescribeDirectories|2xx->4xx|$.DirectoryDescriptions
Issue-Key: ds|DescribeDirectories|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Trace-Services: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Commit: af3730b7865cf87c64d904a300cd28f769a04101

# ds DescribeDirectories refuses a deleted directory id instead of serving an empty page

> _Note: this issue was identified against the code base at commit `af3730b7865cf87c64d904a300cd28f769a04101`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDirectories

## Description
ONE net-new root cause (Cause 1 of 1), grounded in the single wire divergence this replay reports (simparity-wire-aws-v1, 21 fixtures / 176 steps, 172 passed, 4 mismatched, score 97.7%). The cluster carries an EMPTY `stub_path` and an EMPTY `owned_by`, so by the report no filed issue carries its replay key.

Cause 1 of 1: after a DeleteDirectory teardown has run out, DescribeDirectories filtered by that directory's id is refused HTTP 400 EntityDoesNotExistException instead of answering HTTP 200 with an EMPTY DirectoryDescriptions list, so the delete-and-wait poll the fixture performs never terminates in the graded 200. Fixture ds-managed-ad-forwarder-and-computer-lifecycle, step task#17 (cluster member: ds-managed-ad-forwarder-and-computer-lifecycle#task#17).

AWS: Smithy (services/service-com-amazonaws-directoryservice-directoryservice-20150416/smithy-model/com-amazonaws-directoryservice-directoryservice-20150416.json) — DescribeDirectories input {DirectoryIds (list; a FILTER over the account's directories), NextToken, Limit @range min 0}; output {DirectoryDescriptions, NextToken}; paginated (items=DirectoryDescriptions); errors ClientException(400), EntityDoesNotExistException(400), InvalidNextTokenException(400), InvalidParameterException(400), ServiceException(500). DeleteDirectory input {DirectoryId @required @pattern ^d-[0-9a-f]{10}$}, output {DirectoryId} — no status member, so the END of a teardown is observable ONLY through DescribeDirectories. The model permits EntityDoesNotExistException but says nothing about WHICH ids earn it; for that boundary there is recorded behavior only, and the recording states it plainly: once the teardown of a directory this account HELD has completed, the id-filtered read is SERVED — HTTP 200 with DirectoryDescriptions == [] — and only an id the account was never issued is refused. The refusal wording itself is not in dispute: where it does apply, it is EntityDoesNotExistException with the fixed text "Invalid directory ID(s): " followed by the comma-joined unresolved ids from the request, a trailing "." and " : RequestId: " plus the response's request id; every id and request id in a recording is a per-run value filling that template, never part of it.

Emulator: the step is answered HTTP 400 with body {"__type": "EntityDoesNotExistException", "Message": "Invalid directory ID(s): <deleted-directory-id>. : RequestId: <request-id>"} — expected HTTP 200 with {"DirectoryDescriptions": []}, so `$.DirectoryDescriptions` is missing entirely (expected [], got None). The fixture's poll of that step therefore never sees the graded 200: the replay reports "poll: status 400, not the graded 200 after 10 attempt(s)" and the poll is capped at 180 s. services/service-com-amazonaws-directoryservice-directoryservice-20150416/src/ops/describe_directories.rs resolves every value of the DirectoryIds filter against the directories the store holds NOW and refuses the whole request when any one of them is absent; its own comment states the intent — once the teardown chain has run out "the account holds no directory under the id, and this service keeps no memory of an id it once minted", and the refusal "is what ENDS a delete-and-wait client's poll". It does the opposite: it ends that poll in an error instead of the served empty page.

Why: a client that tears a directory down and confirms the teardown by re-reading the id — the documented delete-and-wait flow, and what every boto3-style waiter and reconciliation loop does — gets a 400 request error where AWS gives a 200 empty page, so the teardown reads as a bad request rather than as "that directory is gone". A caller that must distinguish "an id I once held, now gone" (empty page) from "an id that was never mine" (refusal) cannot: the emulator collapses both onto the same refusal. Any client-side wait loop keyed on the empty page never terminates and fails at its own timeout.

Fix: the ds directory-retirement state (src/state/directory_deletion.rs, whose teardown ends by removing the record and leaving nothing behind) together with the DirectoryIds filter resolution in the DescribeDirectories handler (src/ops/describe_directories.rs) — the store must remember an id whose directory this account HELD and deleted (a tombstone the teardown leaves behind) and the filter must treat such an id as resolvable-but-absent, contributing no entry to the page and answering HTTP 200 with DirectoryDescriptions == []; an id the account was never issued must stay refused EntityDoesNotExistException with the existing "Invalid directory ID(s): …" wording, and the modelled Deleting/Deleted stages the teardown walks must stay observable — only the END of the chain changes, from refused to served empty.

NOTE — this REOPENS resolved issue 20261225T033750Z-ds-3-causes-reads-filtered-by-the-id.md (its Cause 1 is this exact refusal, closed as fixed; the behavior is back on the wire corpus) and 20261124T090000Z-ds-deletedirectory-never-reports-the-modelled-deleting-stage.md. Open ds issues that name the directory-lifecycle area but that the report did NOT mark as owning this step, and so do not cover it: 20261221T124041Z-ds-2-net-new-causes-deletedirectory-takes-the.md, 20261229T095738Z-ds-a-createmicrosoftad-directory-never-presents-a-settled-04ace4.md.

Traces: ds-managed-ad-forwarder-and-computer-lifecycle#task#17 (mismatch; status expected 200, got 400; $.DirectoryDescriptions missing).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against this checkout: emulator_up=true (/__admin/health 200, data listener accepting), 21 fixtures replayed, 176 steps — 172 passed, 4 mismatched, 0 errored, 0 blocked, score 97.7%, divergence_count 1, bootstrap_signal false.

The one divergence cluster:

  service: ds   operation: DescribeDirectories   verdict: mismatch
  fixture_id: ds-managed-ad-forwarder-and-computer-lifecycle
  step_key:   task#17
  affected:   ds-managed-ad-forwarder-and-computer-lifecycle#task#17
  divergence_key: service=ds|DescribeDirectories|status=200->400|keys=$,$.DirectoryDescriptions,status
  stub_path: (empty)   owned_by: (empty)
  detail:
    status: expected 200, got 400
    $: poll capped at 180s (expected {'DirectoryDescriptions': []}, got {'__type': 'EntityDoesNotExistException', 'Message': 'Invalid directory ID(s): d-003ba5fe5a. : RequestId: 00000000-0000-4000-8000-000000000015', 'RequestId': '00000000-0000-4000-8000-000000000015'})
    $.DirectoryDescriptions: missing (expected [], got None)
    $: poll: status 400, not the graded 200 after 10 attempt(s)

Expected (recording): HTTP 200, body {"DirectoryDescriptions": []} — the id-filtered read of a directory this account held and has since deleted is SERVED as an empty page.
Actual (emulator): HTTP 400, EntityDoesNotExistException, message "Invalid directory ID(s): <deleted-directory-id>. : RequestId: <request-id>". Fixed text of that message: "Invalid directory ID(s): " + the comma-joined unresolved ids + ". : RequestId: " + the request id. The directory id d-003ba5fe5a and request id 00000000-0000-4000-8000-000000000015 in this run are per-run values filling the template, not requirements; the requirement is that this read is not refused at all for a once-held id.

Model evidence (smithy_query query='operation', model_path=services/service-com-amazonaws-directoryservice-directoryservice-20150416/smithy-model/com-amazonaws-directoryservice-directoryservice-20150416.json):
  DescribeDirectories: input {DirectoryIds (list filter), NextToken, Limit @range min 0}; output {DirectoryDescriptions, NextToken}; paginated items=DirectoryDescriptions; errors ClientException(400), EntityDoesNotExistException(400), InvalidNextTokenException(400), InvalidParameterException(400), ServiceException(500).
  DeleteDirectory: input {DirectoryId @required @pattern ^d-[0-9a-f]{10}$}; output {DirectoryId @pattern ^d-[0-9a-f]{10}$}; errors ClientException(400), EntityDoesNotExistException(400), ServiceException(500) — no status member, so a teardown's completion is observable only through DescribeDirectories.

Code evidence read this run — services/service-com-amazonaws-directoryservice-directoryservice-20150416/src/ops/describe_directories.rs lines 235-273: after store.advance_clock(SystemTime::now()) (line 236) every DirectoryIds value is checked with store.holds_directory(...) in filter order and any unresolved one returns EntityDoesNotExistException via crate::state::invalid_directory_ids (lines 261-272); the comment at lines 245-253 states that once the teardown chain has run out the service "keeps no memory of an id it once minted" and that the refusal "is what ENDS a delete-and-wait client's poll". Lines 275-289 then project only the directories the store still holds, so a tombstoned id could contribute an empty page if the filter admitted it.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a botocore 'ds' client (plus 'sts'/'ec2' for the substrate) at it.
2. Ensure a VPC with one available subnet in each of two Managed-AD-capable Availability Zones exists.
3. ds.create_microsoft_ad(Name='<fqdn>', Password='<strong password>', Edition='Standard', VpcSettings={'VpcId': <vpc>, 'SubnetIds': [<subnet-az-a>, <subnet-az-b>]}) -> HTTP 200 with DirectoryId matching ^d-[0-9a-f]{10}$; poll ds.describe_directories(DirectoryIds=[<id>]) until Stage='Active'.
4. ds.delete_directory(DirectoryId=<id>) -> HTTP 200, then let the teardown chain run out (Deleting -> Deleted -> the record is removed).
5. Call ds.describe_directories(DirectoryIds=[<id>]) again, polling it the way a delete-and-wait client does.
   Observed: HTTP 400 EntityDoesNotExistException "Invalid directory ID(s): <id>. : RequestId: <request-id>" on every attempt, so the poll exhausts its budget (replay: 10 attempts, capped at 180 s) with no 200.
   Expected: HTTP 200 with DirectoryDescriptions == [] (and no NextToken).
6. Confirm the boundary is preserved after the fix: an id this account was NEVER issued must still be refused HTTP 400 EntityDoesNotExistException with the same "Invalid directory ID(s): <ids>. : RequestId: <request-id>" wording, and a MUTATION on the dead id (a second ds.delete_directory) must still be refused.
7. Keep the modelled Deleting/Deleted stages observable during the teardown — only the state AFTER the chain has run out changes, from refused to a served empty page.
8. Re-replay the wire corpus and confirm fixture ds-managed-ad-forwarder-and-computer-lifecycle step task#17 passes.
