Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.delete-resource-policy-right-after-put-refused-until-the-hold-lapses dynamodb.delete-resource-policy-right-after-put-rejected dynamodb.put-resource-policy-again-inside-settle-window-rejected dynamodb.resource-policy-delete-inside-its-update-block-rejected dynamodb.resource-policy-replaced-inside-its-update-block-rejected dynamodb.second-put-resource-policy-inside-update-window-rejected dynamodb.delete-table-with-pending-policy-update-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.delete-resource-policy-right-after-put-refused-until-the-hold-lapses|_refusal#9|AssertionError|raise AssertionError(f"the request was expected to be refused, yet it returned {answer!r}")
Issue-Key: dynamodb.delete-resource-policy-right-after-put-rejected|_error_of#9|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: dynamodb.put-resource-policy-again-inside-settle-window-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: dynamodb.resource-policy-delete-inside-its-update-block-rejected|_refused_with#10|AssertionError|raise AssertionError(f"expected a refusal, the call returned {out!r}")
Issue-Key: dynamodb.resource-policy-replaced-inside-its-update-block-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: dynamodb.second-put-resource-policy-inside-update-window-rejected|_rejection#12|AssertionError|raise AssertionError(f"the request should have been refused; it returned {out!r}")
Issue-Key: dynamodb.delete-table-with-pending-policy-update-rejected|_code_and_message#13|AssertionError|raise AssertionError(f"the call was expected to fail but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: f5df0a6e2e9d15140fe65fdf5373a4012dd038d4

# dynamodb: a table's resource-based policy write never enters a pending state — policy re-writes and DeleteTable inside the update window are accepted instead of refused ResourceInUseException (2 causes)

> _Note: this issue was identified against the code base at commit `f5df0a6e2e9d15140fe65fdf5373a4012dd038d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutResourcePolicy

## Description
The emulator treats PutResourcePolicy as an instantaneous, fully-settled write. AWS applies a table resource-based policy asynchronously/eventually-consistently and holds the table in a 'pending previous resource-based policy update' state for the duration (the DynamoDB Constraints guide documents ~15 s); while that hold is in effect every further change to the policy, and the table's own deletion, is refused with ResourceInUseException. Because the emulator keeps no such pending-policy state, every one of those refusals is missing. 2 causes.

Cause 1 of 2: PutResourcePolicy / DeleteResourcePolicy are accepted inside the pending-policy-update window.
  AWS:      Smithy (dynamodb-2012-08-10): PutResourcePolicy and DeleteResourcePolicy both model ResourceInUseException (client error, HTTP 400); PutResourcePolicy's documentation states the policy application is eventually consistent and that it is an asynchronous operation. A second policy write (put or delete) sent against the same table while the previous successful PutResourcePolicy is still settling is refused 400 ResourceInUseException with message 'Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: <table-name>'. Fixed text: 'Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: '; the only variable part is <table-name>, the table named by the request's ResourceArn. Once the hold lapses the same call succeeds, and until then GetResourcePolicy keeps serving the RevisionId of the policy the refused call targeted.
  Emulator: the follow-up call is served HTTP 200. DeleteResourcePolicy right after a successful PutResourcePolicy returns {'RevisionId': '<n>'}; a second PutResourcePolicy (same or replacement document) likewise returns 200 with a fresh RevisionId. No ResourceInUseException is ever produced, and there is no window in which the previous policy is protected.
  Why:      a client that implements AWS's documented retry loop around policy writes (resend while ResourceInUseException, then verify) never observes the conflict, so it cannot distinguish 'my second write won' from 'my second write was dropped'. Worse, the emulator lets a delete silently destroy a policy AWS would have protected until the first write settled, so policy-bootstrap code that puts then immediately corrects/removes a policy behaves differently here than in AWS.
  Fix:      the PutResourcePolicy / DeleteResourcePolicy handlers and the table state they share in the dynamodb service crate: a successful policy write must mark the table as having a pending resource-based policy update (with the settle deadline), and every subsequent policy write must be refused 400 ResourceInUseException with the message above until that mark clears.
  Traces:   dynamodb.delete-resource-policy-right-after-put-rejected, dynamodb.delete-resource-policy-right-after-put-refused-until-the-hold-lapses, dynamodb.put-resource-policy-again-inside-settle-window-rejected, dynamodb.resource-policy-delete-inside-its-update-block-rejected, dynamodb.resource-policy-replaced-inside-its-update-block-rejected, dynamodb.second-put-resource-policy-inside-update-window-rejected.

Cause 2 of 2: DeleteTable is accepted while the table has a pending resource-based policy update.
  AWS:      Smithy (dynamodb-2012-08-10): DeleteTable models ResourceInUseException (client error, HTTP 400). A DeleteTable issued while a just-put resource policy is still pending is refused 400 ResourceInUseException with message 'Attempt to change a resource which is still in use: Table: <table-name> has a pending resource-based policy update.' — fixed head 'Attempt to change a resource which is still in use: Table: ', fixed tail ' has a pending resource-based policy update.', with <table-name> taken from the request's TableName. The table stays ACTIVE and keeps serving reads; once the update settles DeleteTable goes through and DescribeTable then answers ResourceNotFoundException ('Requested resource not found: Table: <table-name> not found').
  Emulator: DeleteTable answers HTTP 200 with TableDescription.TableStatus 'DELETING', immediately tearing the table down while its policy write is still nominally in flight.
  Why:      a caller that relies on AWS's guard — e.g. a provisioning step that attaches a policy and a concurrent teardown — sees the teardown win here, destroying a table (and its items) that AWS would have kept and refused to delete; the caller's ResourceInUseException back-off path is never exercised.
  Fix:      the DeleteTable handler in the dynamodb service crate must consult the same pending-resource-policy mark introduced for cause 1 and refuse with 400 ResourceInUseException and the message above while it is set.
  Traces:   dynamodb.delete-table-with-pending-policy-update-rejected.

No open issue covers either cause: the open dynamodb resource-policy issues concern refusal wording, principal validation and document canonicalization, not the pending-update hold.

## Evidence
Cause 1 — dynamodb.delete-resource-policy-right-after-put-rejected:
  expected: ('ResourceInUseException', 'Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: <table>')
  actual:   AssertionError: expected a refusal, the call returned {'RevisionId': '1797962247536', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
dynamodb.put-resource-policy-again-inside-settle-window-rejected:
  expected: ('ResourceInUseException', 'Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: <table>')
  actual:   AssertionError: the call was expected to be refused but returned {'RevisionId': '1797962176143', ... 'HTTPStatusCode': 200 ...}
dynamodb.resource-policy-delete-inside-its-update-block-rejected / .resource-policy-replaced-inside-its-update-block-rejected / .second-put-resource-policy-inside-update-window-rejected / .delete-resource-policy-right-after-put-refused-until-the-hold-lapses: same shape — a 200 with a RevisionId where a 400 ResourceInUseException is required.

Cause 2 — dynamodb.delete-table-with-pending-policy-update-rejected:
  expected: ('ResourceInUseException', 'Attempt to change a resource which is still in use: Table: <table> has a pending resource-based policy update.')
  actual:   AssertionError: the call was expected to fail but returned {'TableDescription': {'TableName': '<table>', 'TableStatus': 'DELETING', ...}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

(The RevisionId, request-id and table-name values above are one run's values; the requirement is the status, the error code and the message template, whose only variable part is the table name taken from the request.)

## Steps to Reproduce
Cause 1:
1. CreateTable (PAY_PER_REQUEST, single HASH key 'id'); wait table_exists.
2. PutResourcePolicy(ResourceArn=<table ARN>, Policy=<a valid account-root Allow document>) — note the returned RevisionId.
3. Immediately (inside the settle window) call either DeleteResourcePolicy(ResourceArn=<table ARN>) or PutResourcePolicy with a second document.
   Expected: 400 ResourceInUseException, 'Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: <table-name>'; GetResourcePolicy still serves the RevisionId from step 2.
   Actual: HTTP 200 with a new RevisionId.
4. After the hold lapses the same call must succeed (and a delete must leave GetResourcePolicy answering PolicyNotFoundException).

Cause 2:
1. CreateTable as above, wait table_exists, PutItem one item.
2. PutResourcePolicy(ResourceArn=<table ARN>, Policy=<valid document>).
3. Immediately call DeleteTable(TableName=<table>).
   Expected: 400 ResourceInUseException, 'Attempt to change a resource which is still in use: Table: <table> has a pending resource-based policy update.'; DescribeTable still reports ACTIVE and the item still reads back.
   Actual: HTTP 200, TableStatus 'DELETING'.
