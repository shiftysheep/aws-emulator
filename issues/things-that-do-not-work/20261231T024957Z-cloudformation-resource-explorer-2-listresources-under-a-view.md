Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__resource-explorer-2.deploy-rex-deleted-index-create-view-rejected-until-recreated
Issue-Key: cloudformation__resource-explorer-2.deploy-rex-deleted-index-create-view-rejected-until-recreated|until#13|AssertionError|raise AssertionError(f"not settled after {timeout_s:.0f}s: {result!r}")
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# cloudformation__resource-explorer-2: ListResources under a view never returns any CloudFormation stack, so an indexed region's resources are invisible to the search plane

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
Cause 1 of 1: ListResources answers an empty Resources page for a filter that matches live CloudFormation stacks in an indexed region.
AWS: once a region holds an ACTIVE Resource Explorer index, the index ingests the region's supported resources, and ListResources against a view answers with those resources' ARNs, paging through NextToken, and echoes the view it was served from in ViewArn. A `resourcetype:cloudformation:stack` / `service:cloudformation` filter therefore returns the ARN of every live stack in the region, including a stack created before the index existed (the index back-fills existing resources). Smithy (services/service-com-amazonaws-resourceexplorer2-resourceexplorer) models ListResources' output as Resources (a list of Resource, each with Arn) plus ViewArn and NextToken, and does not constrain which resources are indexed, so WHICH resources are returned is recorded behavior only: the recording shows the stack's ARN present.
Emulator: ListResources answers 200 and echoes the right ViewArn — the view the check created under the fresh index — but its Resources list is empty on every page, for the full 420-second poll budget, while a stack created in the same region is live and readable through CloudFormation. The ViewArn half of the contract is correct; only the resource set is empty.
Why: ListResources (and Search built on it) is the whole purpose of Resource Explorer. An inventory, a tag-compliance sweep, or a cross-service discovery flow that asks Resource Explorer what exists in the region is told the region is empty, so it reports nothing to remediate, deletes nothing it was asked to reconcile, and silently succeeds against a region full of resources. The failure mode is a false negative, not an error, so a caller has no signal that the answer is wrong.
Fix: the Resource Explorer index ingestion/state behind ListResources — the per-region index must be populated with the region's resources (at minimum the resource types ListSupportedResourceTypes publishes, and with back-fill of resources that existed before the index was created) so that a view's ListResources resolves them. The ViewArn echo, the paging and the filter parsing are not implicated.
Traces: cloudformation__resource-explorer-2.deploy-rex-deleted-index-create-view-rejected-until-recreated.

Related but NOT covering: open issue 20261221T221726Z-resource-explorer-2-listsupportedresourcetypes-publishes-an-incomplete-supported-type-catalogue.md covers the published CATALOGUE of supported types, not whether any resource is actually indexed; fixed issue 20261110T225751Z-resource-explorer-2-listresources-refuses-with-401-unauthorizedexception-when-the-region... covers ListResources being refused outright, which it no longer is. This check is not marked OWNED or ALREADY FILED.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 2402/3771 passed, 729 mismatched, 640 errored, bootstrap_signal false. Per-service: cloudformation__resource-explorer-2 — 2 failed.

[mismatch] cloudformation__resource-explorer-2.deploy-rex-deleted-index-create-view-rejected-until-recreated
  check_..._deploy_rex_deleted_index_create_view_rejected_until_recreated.py, line 298:
    # positive control: under the first index a view is created and serves the marker stack
    first_id, first_arn = _deploy_index(ctx, cf, rex, "first")
    first_view = _create_view(ctx, rex, ctx.unique_name("sim2real-cfnrex-gap-v1-"))
    views, _ = until(lambda: _listed(rex, ViewArn=first_view),
                     lambda got: marker_id in got[1], timeout_s=_budget(ctx, 420.0))
  line 88: raise AssertionError(f"not settled after {timeout_s:.0f}s: {result!r}")
  AssertionError: not settled after 5s: ({'arn:aws:resource-explorer-2:us-west-2:000000000000:view/sim2real-cfnrex-gap-v1-4a18a64e3bb7/b1277560-c904-8a83-87d2-c9334b1594e4'}, set())

  _listed walks every ListResources page with the check's stack filter and returns (set of ViewArn answered, set of matching ARNs):
    def _listed(rex, **kw):
        arns, view_arns, token = set(), set(), None
        while True:
            page = rex.list_resources(Filters=_STACK_FILTER, MaxResults=100, **({"NextToken": token} if token else {}), **kw)
            arns.update(r["Arn"] for r in page["Resources"]); view_arns.add(page["ViewArn"]); token = page.get("NextToken")
            if not token: return view_arns, arns
  Expected: the ARN set contains the marker stack's StackId (a CREATE_COMPLETE stack created in the same region before the index), and the ViewArn set is exactly {first_view}.
  Actual:   the ViewArn set is exactly {first_view} (correct — the per-run view arn above is a value, not a requirement) and the ARN set is empty() on every page for the whole poll budget.
  Everything before this passed: the marker stack reached CREATE_COMPLETE with a well-formed StackId, the index stack deployed, and CreateView succeeded.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Replay cloudformation__resource-explorer-2.deploy-rex-deleted-index-create-view-rejected-until-recreated.
3. By hand, in a region with no index: CreateStack a marker stack (a single AWS::CloudFormation::WaitConditionHandle) and wait for CREATE_COMPLETE, noting its StackId.
4. CreateStack an AWS::ResourceExplorer2::Index (Type LOCAL) and wait for CREATE_COMPLETE, then CreateView in that region.
5. Call resource-explorer-2 ListResources(ViewArn=<the new view>, Filters={FilterString: a cloudformation stack filter}, MaxResults=100) and page through NextToken. The response echoes the right ViewArn but Resources is empty on every page; AWS returns the marker stack's StackId among the ARNs (the index back-fills resources that existed before it).
6. Confirm the fix does not break the refusal path the same check exercises later: after the index is deleted with its stack, reads of the view it owned must still be refused and a CreateView must still be rejected until a new index exists.
7. Re-replay the check id in trace_ids before closing.
