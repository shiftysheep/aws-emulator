Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy|run#12|AssertionError|assert acct["Principal"] == {"AWS": _SECOND_PRINCIPAL}, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7

# events: PutPermission stores an account-id principal as an IAM root ARN, so the bus policy never carries the bare 12-digit account id

> _Note: this issue was identified against the code base at commit `0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutPermission

## Description
Cause 1 of 1: the resource policy EventBridge builds from PutPermission renders an account-id Principal as an IAM root ARN instead of the bare account id.

AWS: PutPermission's `Principal` is documented in the Smithy model as "The 12-digit Amazon Web Services account ID that you are permitting to put events to your default event bus. Specify \"*\" to permit any account to put events to your default event bus." (Smithy: PutPermissionRequest.Principal). The statement EventBridge adds to the event bus resource policy — read back as the `Policy` member of DescribeEventBus — carries that value verbatim: for an account-id grant the statement is `"Principal": {"AWS": "<12-digit-account-id>"}` (the fixed text is the `AWS` key; the value is the account id taken from the request), for a `"*"` grant it is `"Principal": "*"`. Re-granting an existing `StatementId` replaces that statement in place rather than appending a second one, so the replacing grant's principal is what the policy ends up holding.

Emulator: the Sid-replacement part is right (three Sids survive: sim2real-acct, sim2real-any, sim2real-org, and the second PutPermission for sim2real-acct replaced rather than appended), but the stored principal of the account-id grant is the expanded root ARN. After PutPermission(Principal="<account-id>", StatementId="sim2real-acct"), DescribeEventBus's Policy statement for that Sid comes back as `{"AWS": "arn:aws:iam::<account-id>:root"}` where AWS serves `{"AWS": "<account-id>"}`. The check fails with: `AssertionError: the replaced statement must carry the second principal, got {'AWS': 'arn:aws:iam::444455556666:root'}` (444455556666 is the documentation account id this particular run passed as Principal — the requirement is the bare account id from the request, not that literal value).

Why: a client that reads back the bus policy to compare it against what it granted — idempotent re-grant logic, IaC drift detection, policy diffing, or any code that indexes statements by principal account id — never finds the account id it wrote, because the value the emulator returns is a different string from the one the request supplied. The grant therefore looks absent or changed on every read, and a converging controller will re-issue PutPermission forever.

Fix: in the eventbridge service's PutPermission handler, where the policy statement is constructed from the request's Principal (and/or the DescribeEventBus `Policy` serializer that renders stored statements) — store/emit the Principal exactly as the request supplied it: the bare 12-digit account id under the `AWS` key for an account grant, and the scalar `"*"` for a wildcard grant, with no ARN expansion.

Traces: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy (mismatch).

## Evidence
Check: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy [mismatch]

Request sequence (from the replayed check):
  CreateEventBus(Name=<bus>)
  PutPermission(EventBusName=<bus>, Action="events:PutEvents", Principal="*", StatementId="sim2real-any")
  PutPermission(EventBusName=<bus>, Action="events:PutEvents", Principal="*", StatementId="sim2real-org", Condition={Type: StringEquals, Key: aws:PrincipalOrgID, Value: <org-id>})
  PutPermission(EventBusName=<bus>, Action="events:PutEvents", Principal="111122223333", StatementId="sim2real-acct")
  PutPermission(EventBusName=<bus>, Action="events:PutEvents", Principal="444455556666", StatementId="sim2real-acct")
  DescribeEventBus(Name=<bus>) -> json.loads(Policy)["Statement"]

Expected (AWS): the statement with Sid "sim2real-acct" carries
  "Principal": {"AWS": "<the account id passed as Principal>"}
i.e. the bare 12-digit account id of the replacing grant.

Actual (emulator):
  "Principal": {"AWS": "arn:aws:iam::<the account id passed as Principal>:root"}

Failure text, verbatim:
  File "check_events_put_permission_same_statement_id_replaces_and_remove_all_clears_policy.py", line 42, in run
    assert acct["Principal"] == {"AWS": _SECOND_PRINCIPAL}, (
  AssertionError: the replaced statement must carry the second principal, got {'AWS': 'arn:aws:iam::444455556666:root'}

Model citation: Smithy PutPermissionRequest.Principal — "The 12-digit Amazon Web Services account ID that you are permitting to put events to your default event bus. Specify \"*\" to permit any account to put events to your default event bus."

Note: the check aborts at this assertion, so the assertions after it (wildcard principal stored as the scalar "*", the Condition parameter stored as an IAM condition block, Effect/Action/Resource on every statement, RemoveAllPermissions dropping Policy entirely and being idempotent, and a fresh grant after remove-all) were never evaluated — they may hide further divergences in the same policy representation and must be re-checked once the principal rendering is corrected.

## Steps to Reproduce
1. CreateEventBus(Name=<bus>).
2. PutPermission(EventBusName=<bus>, Action="events:PutEvents", Principal="111122223333", StatementId="sim2real-acct").
3. PutPermission(EventBusName=<bus>, Action="events:PutEvents", Principal="444455556666", StatementId="sim2real-acct") — re-grant under the same StatementId.
4. DescribeEventBus(Name=<bus>) and json-parse the Policy member; find the statement whose Sid is "sim2real-acct".
5. Observe Principal is {"AWS": "arn:aws:iam::444455556666:root"}; AWS returns {"AWS": "444455556666"} — the bare 12-digit account id exactly as the request supplied it.
