Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.put-resource-policy-revision-id-conflict-rejected dynamodb.resource-policy-revision-mismatch
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.put-resource-policy-revision-id-conflict-rejected|run#17|AssertionError|assert code == "PolicyNotFoundException", (code, message)
Issue-Key: dynamodb.resource-policy-revision-mismatch|run#15|AssertionError|assert code == ERR_POLICY_NOT_FOUND, f'expected {ERR_POLICY_NOT_FOUND}, got {code}'
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: c6907a0c85de63b6e875b376a29c8575a663d7f2

# dynamodb: REOPENS — a stale/unknown ExpectedRevisionId on PutResourcePolicy is refused ResourceInUseException for a pending policy update instead of PolicyNotFoundException, and the pending hold never lapses

> _Note: this issue was identified against the code base at commit `c6907a0c85de63b6e875b376a29c8575a663d7f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutResourcePolicy

## Description
REOPENS 20261222T181422Z-dynamodb-a-table-s-resource-based-policy-write.md: its fix left the call refused.

THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before this issue is submitted. Neither failing check is marked ALREADY FILED or OWNED.

Cause 1 of 1: the pending-resource-policy hold introduced by that fix now swallows the ExpectedRevisionId check. A PutResourcePolicy carrying an ExpectedRevisionId that is not the current revision is refused 400 ResourceInUseException ('Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: <table>') instead of being evaluated against the stored revision and refused 400 PolicyNotFoundException. The optimistic-concurrency surface of PutResourcePolicy is therefore unreachable: a caller can never learn that its revision is stale, only that the table is busy — and that busy state does not lapse within the budget any client would allow (see the companion issue filed for the same hold blocking DeleteTable minutes later).
Failing check ids: dynamodb.put-resource-policy-revision-id-conflict-rejected, dynamodb.resource-policy-revision-mismatch.

AWS: Smithy (com-amazonaws-dynamodb-dynamodb-20120810) models PutResourcePolicy with ExpectedRevisionId (PolicyRevisionId, @length 1..255) and binds both PolicyNotFoundException (client, HTTP 400) and ResourceInUseException (client, HTTP 400). PolicyNotFoundException is documented as 'The operation tried to access a nonexistent resource-based policy. If you specified an ExpectedRevisionId, it's possible that a policy is present for the resource but its revision ID didn't match the expected value.' — i.e. the revision mismatch is explicitly PolicyNotFoundException's job, and the recording shows it is decided BEFORE the pending-update hold: a PutResourcePolicy issued immediately after a successful one, carrying a wrong ExpectedRevisionId, answers 400 PolicyNotFoundException with message 'Resource-based policy not found for the provided ResourceArn: Requested update for policy with revision id <ExpectedRevisionId>, but the policy associated to target table <table-name> has revision id <current-revision-id>.' Fixed text: 'Resource-based policy not found for the provided ResourceArn: Requested update for policy with revision id ', ', but the policy associated to target table ', ' has revision id ', and the closing '.'; the variable parts are the ExpectedRevisionId taken from the request, the table name taken from the request's ResourceArn, and the current RevisionId taken from the stored policy. The rejected write leaves the stored policy and its RevisionId untouched, and the same update resubmitted with the CURRENT revision is accepted and advances the RevisionId.
Emulator: both calls answer 400 ResourceInUseException with 'Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: <table>'. The ExpectedRevisionId is never compared, so neither the PolicyNotFoundException class nor its message is ever produced; and because the hold is evaluated first and does not clear, the accepted-with-current-revision leg is unreachable too.
Why: AWS's documented retry contract for policy writes distinguishes 'resend, the previous write is still settling' (ResourceInUseException) from 'reread, someone else won' (PolicyNotFoundException). A client given ResourceInUseException for a lost race retries forever with its stale revision and never rereads; conversely a bootstrap step that puts a policy and immediately corrects it is blocked rather than told its revision is stale. Optimistic concurrency on table resource policies is unusable.
Fix: the PutResourcePolicy handler in the dynamodb service crate — order the admission checks so ExpectedRevisionId is compared against the stored RevisionId first (mismatch, or no policy at all, => 400 PolicyNotFoundException with the message above), and only then consult the pending-resource-policy mark; and make that mark lapse, so the ResourceInUseException path is a transient hold (the DynamoDB constraints guide documents ~15 s) rather than a permanent one.
Related: no OPEN issue carries either replay key or names this precedence; fixed issue 20261222T181422Z introduced the hold these two checks now collide with.
Traces: the 2 failing check ids above, as examples.

## Evidence
Behavioral suite replay against the emulator built from this checkout: 2759/2829 (97.5%); dynamodb 1791/1824 (98%). Both checks carry verdict 'mismatch'; neither is marked ALREADY FILED or OWNED.

[mismatch] dynamodb.put-resource-policy-revision-id-conflict-rejected (check line 79)
  Setup: CreateTable(PAY_PER_REQUEST, KeySchema pk HASH); wait ACTIVE; writer A does PutResourcePolicy(<account-root Allow document, Sid WriterAInitial>) and keeps its RevisionId; writer B replaces the policy with no revision check, producing a new current RevisionId (both of these legs PASSED, using a retry loop over the in-use refusal). Writer A then resubmits with ExpectedRevisionId=<A's now-stale revision>.
  expected: ('PolicyNotFoundException', 'Resource-based policy not found for the provided ResourceArn: Requested update for policy with revision id <stale-revision>, but the policy associated to target table <table> has revision id <current-revision>.')
  actual:   AssertionError: ('ResourceInUseException', 'Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: sim2real-behav-rpr-43b2b6f28512')
  Not reached: GetResourcePolicy still showing B's revision, and the retry with the CURRENT revision advancing the RevisionId and landing.

[mismatch] dynamodb.resource-policy-revision-mismatch (check line 98)
  Setup: CreateTable(PAY_PER_REQUEST, KeySchema pk HASH); wait table_exists; PutResourcePolicy(<valid document>) succeeds and returns a RevisionId (PASSED). Immediately: PutResourcePolicy(<same document with GetItem in place of DescribeTable>, ExpectedRevisionId='bogus-revision-id-xyz').
  expected: ('PolicyNotFoundException', 'Resource-based policy not found for the provided ResourceArn: Requested update for policy with revision id bogus-revision-id-xyz, but the policy associated to target table <table> has revision id <real-revision>.')
  actual:   AssertionError: expected PolicyNotFoundException, got ResourceInUseException
  Not reached: the unchanged-policy read, and the identical update resubmitted with the correct revision succeeding.

The table names, RevisionIds and request ids above are one run's values filling the template; the requirements are the HTTP 400, the error code PolicyNotFoundException, and the message whose only variable parts are the request's ExpectedRevisionId, the table name from ResourceArn and the stored RevisionId.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateTable(TableName=<t>, BillingMode=PAY_PER_REQUEST, KeySchema=[{pk,HASH}], AttributeDefinitions=[{pk,S}]); wait table_exists; read TableArn.
3. PutResourcePolicy(ResourceArn=<arn>, Policy=<valid account-root Allow document>) — note RevisionId R1.
4. Immediately call PutResourcePolicy(ResourceArn=<arn>, Policy=<a second valid document>, ExpectedRevisionId='bogus-revision-id-xyz').
   Expected: 400 PolicyNotFoundException, 'Resource-based policy not found for the provided ResourceArn: Requested update for policy with revision id bogus-revision-id-xyz, but the policy associated to target table <t> has revision id R1.'
   Actual: 400 ResourceInUseException, 'Attempt to change a resource which is still in use: Table is pending previous resource-based policy update: <t>'.
5. Variant with a genuinely stale revision: put document A (revision R1), then put document B with no ExpectedRevisionId (revision R2, retrying the in-use refusal until it lands), then put document C with ExpectedRevisionId=R1 — same expectation as step 4 with R1/R2 in the message, same actual.
6. Then resubmit the step-4/5 update with the CURRENT revision: it must be accepted and advance the RevisionId, and GetResourcePolicy must show the new document.
7. Separately confirm the hold lapses: after a successful PutResourcePolicy, a further policy write (and DeleteTable) must be refused ResourceInUseException only for the settle window and succeed afterwards; today it is still refused long after.
8. Or replay the 2 check ids in trace_ids.
