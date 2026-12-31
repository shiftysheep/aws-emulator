Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__resource-explorer-2.deploy-rex-local-index-reads-back-retags-in-place-then-deleted-with-stack
Issue-Key: cloudformation__resource-explorer-2|GetIndex|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# cloudformation__resource-explorer-2: GetIndex is still refused ResourceNotFoundException ("No index found for the account.") for an index a CloudFormation stack provisioned

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
REOPENS 20261209T124555Z-cloudformation-resource-explorer-2-resource-explorer-getindex-answers-resourcenotfoundexception-after-a-cloudformation.md: its fix left the call refused.

That issue carries Issue-Key `cloudformation__resource-explorer-2|GetIndex|ResourceNotFoundException` and lists this very check in its Issue-Trace-Ids, and it is marked fixed; the check still fails with a GetIndex refusal and the suite report does not mark it OWNED. Related but NOT covering: open issue 20261229T121328Z-neptune-resource-explorer-2-resource-explorer-getindex-the-no-index-refusal-message.md, which is about the WORDING of the no-index message for an account that genuinely has no index — here the refusal is raised for an index the account does have or did have.

Cause 1 of 1: GetIndex refuses with ResourceNotFoundException where AWS answers 200 with the index record.
AWS: once a region holds an index — whether created directly or by an AWS::ResourceExplorer2::Index resource in a stack — GetIndex answers HTTP 200 with the index's Arn, Type and State, and with its Tags. The index record stays readable across its whole life: it reads State ACTIVE while live, and after the index is deleted (including by a stack delete) GetIndex keeps answering 200 with the SAME Arn and Type and State DELETED, which is exactly how a caller distinguishes "deleted" from "never existed". Only an account/region that has never held an index is refused, and Smithy (services/service-com-amazonaws-resourceexplorer2-resourceexplorer) models that refusal as ResourceNotFoundException; the recorded message for it is the fixed text "No index found for the account." with no variable part.
Emulator: GetIndex raises `ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetIndex operation: No index found for the account.` while the check is reading back a stack-provisioned index whose existence the sibling call has just confirmed — the same run's ListIndexes assertion on that index's Arn/Region/Type (LOCAL) passed. The exception is unhandled, so the check aborts: the emulator answers "the account has no index" for an index the account holds, and/or drops the DELETED record a stack delete must leave behind instead of serving it.
Why: every Resource Explorer flow starts at GetIndex — creating a view, associating a default view, searching, and confirming a stack's index actually landed. A caller that cannot read the index it just provisioned sees CloudFormation and Resource Explorer disagree about whether the account is set up, and a caller polling for the DELETED record after a stack delete can never observe the terminal state and either loops forever or concludes the region was never indexed.
Fix: the Resource Explorer index state shared between the AWS::ResourceExplorer2::Index resource provider and the GetIndex handler. The provider must register the index in the per-region index state GetIndex reads, GetIndex must serve it while ACTIVE, and the stack delete must leave a DELETED record of the same Arn readable (and only then drop it from ListIndexes) instead of removing the record outright. The no-index refusal and its message are correct for an account that has never held an index and must stay.
Traces: cloudformation__resource-explorer-2.deploy-rex-local-index-reads-back-retags-in-place-then-deleted-with-stack.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 2402/3771 passed, 729 mismatched, 640 errored, bootstrap_signal false. Per-service: cloudformation__resource-explorer-2 — 2 failed. This check is not marked OWNED or ALREADY FILED.

[error] cloudformation__resource-explorer-2.deploy-rex-local-index-reads-back-retags-in-place-then-deleted-with-stack
  context.py, line 123 -> client.py, line 1100:
  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetIndex operation: No index found for the account.

  The check has three unguarded GetIndex polls, all AFTER a stack has created the index and after its own ListIndexes assertion on that index passed:
    line 311903: assert listed == [{"Region": ctx.region, "Arn": ref, "Type": "LOCAL"}]        # PASSED — the index exists and is listed
    line 311906: index = until(lambda: rex.get_index(), lambda i: i["State"] == "ACTIVE", timeout_s=300.0)
    line 311920: after = until(lambda: rex.get_index(), lambda i: _user_tags(i.get("Tags")).get("sim2real-label") == "second")
    line 311931: gone  = until(lambda: rex.get_index(), lambda i: i["State"] == "DELETED", timeout_s=300.0)   # after delete_stack
    line 311933: assert {k: gone.get(k) for k in ("Arn","Type","State")} == {"Arn": ref, "Type": "LOCAL", "State": "DELETED"}
  The check's own guarded helper documents the contract explicitly: `_index_state` treats ONLY the message "No index found for the account." as "the Region has never held an index". The refusal therefore arrives at a point where the region demonstrably does hold (or has held) the index.
  Expected: HTTP 200 with Arn=<the stack's index arn>, Type=LOCAL, State=ACTIVE while live and State=DELETED after the stack delete, plus the stack's tags.
  Actual:   HTTP 404 ResourceNotFoundException "No index found for the account." — fixed text, no variable part; the arn and tag values in the expectation are per-run.

The sibling check under the same heading reaches further (its guarded _index_state call accepts None/DELETED and its _deploy_index step succeeds), so the defect is on the GetIndex read path for a provisioned/deleted index, not on index creation as such.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Replay cloudformation__resource-explorer-2.deploy-rex-local-index-reads-back-retags-in-place-then-deleted-with-stack.
3. By hand: CreateStack with a single AWS::ResourceExplorer2::Index resource (Type LOCAL, tagged) and wait for CREATE_COMPLETE; confirm ListIndexes(Regions=[<region>]) lists it with the stack's Ref as Arn and Type LOCAL.
4. Call resource-explorer-2 GetIndex. It must answer 200 with that Arn, Type LOCAL, State ACTIVE and the stack's tags; the emulator refuses with ResourceNotFoundException "No index found for the account."
5. UpdateStack to change only the index tags and call GetIndex again — the same Arn and CreatedAt with the new tag value.
6. DeleteStack and poll GetIndex — it must keep answering 200 with the same Arn and Type and State DELETED (and only then stop appearing in ListIndexes), instead of reverting to the no-index refusal.
7. Confirm the scope of the fix: in a region that has never held an index, GetIndex must still answer ResourceNotFoundException with the exact message "No index found for the account."
8. Re-replay the check id in trace_ids before closing.
