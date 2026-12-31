Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptune__resource-explorer-2.neptune-parameter-group-listed-as-rds-pg-never-as-own-type
Issue-Key: neptune__resource-explorer-2.neptune-parameter-group-listed-as-rds-pg-never-as-own-type|_until#22|AssertionError|raise AssertionError(f"not settled after {timeout_s:.0f}s: {result!r}")
Issue-Finder-Service: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Trace-Services: com.amazonaws.neptune#AmazonRDSv19 com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Commit: 4885d63b83c13840b66e224042839036c76ab813

# Resource Explorer ListResources never returns a Neptune/RDS DB parameter group, so a cross-service type-aliasing read sees an empty index

> _Note: this issue was identified against the code base at commit `4885d63b83c13840b66e224042839036c76ab813`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
Cause 1 of 1: ListResources answers an empty Resources page for a filter that matches a live DB parameter group created through Neptune in an indexed region, so the resource is never discoverable through the search plane at all (and its reported type can therefore never be checked).

AWS: once a Region holds an ACTIVE Resource Explorer index, the index ingests that Region's supported resources (back-filling resources that already existed) and ListResources against a view returns them. A Neptune DB parameter group is created with the shared Amazon RDS parameter-group ARN form `arn:<partition>:rds:<region>:<account>:pg:<name>`, and Resource Explorer reports it under the type its ARN shares: ResourceType `rds:pg`, Service `rds`, Region the creating Region, OwningAccountId the owning account — never under `neptune:dbparametergroup` and never under `service:neptune` (https://docs.aws.amazon.com/resource-explorer/latest/userguide/supported-resource-types.html). Smithy (services/service-com-amazonaws-resourceexplorer2-resourceexplorer/smithy-model/com-amazonaws-resourceexplorer2-resourceexplorer.json): ListResources output is `Resources` (list of `Resource` with members Arn, OwningAccountId, Region, ResourceType, Service, CfnResourceType, LastReportedAt, Properties) plus `ViewArn` and `NextToken`; the model does not constrain WHICH resources are indexed, so the membership of the index and the `rds:pg`/`rds` labelling are recorded behavior only — the recording shows exactly one row for the group's ARN, reading (ResourceType=`rds:pg`, Service=`rds`, Region=<request region>, OwningAccountId=<account>).

Emulator: the preconditions all succeed — CreateIndex returns a well-formed index ARN that reaches ACTIVE, CreateView returns a well-formed view ARN, Neptune DescribeDBEngineVersions names one default parameter-group family, CreateDBParameterGroup/DescribeDBParameterGroups read the group back with the shared `arn:aws:rds:<region>:<account>:pg:<name>` ARN — and then ListResources(ViewArn=<the new view>, Filters={FilterString: "resourcetype:rds:pg"}, MaxResults=100) answers HTTP 200 with the correct ViewArn echoed but `Resources` empty on every page, for the whole poll budget. No row for the group's ARN is ever returned, so the check fails at its positive control (`AssertionError: not settled after 5s: []`) before it can assert that `resourcetype:neptune:dbparametergroup` and `service:neptune` list nothing. The failure is a silent empty result, not an error.

Why: a client that asks Resource Explorer what exists in the Region is told the Region is empty. An inventory sweep, a tag-compliance scan, or a cross-service discovery flow reports nothing to remediate and silently succeeds against a Region that holds the resource; a client that relies on the RDS/Neptune ARN aliasing (looking the group up as `rds:pg`) finds nothing at all, with no signal the answer is wrong.

Fix: the Resource Explorer index ingestion/state behind ListResources — the per-Region index must be populated with the Region's resources, including resources created through sibling services that share an ARN namespace (a Neptune DB parameter group must be ingested as ResourceType `rds:pg` / Service `rds`, matching its `arn:...:rds:...:pg:...` ARN, and must NOT appear under `neptune:dbparametergroup` or `service:neptune`). The ViewArn echo, paging and filter parsing are not implicated.

Related but NOT covering: open issue 20261231T024957Z-cloudformation-resource-explorer-2-listresources-under-a-view.md reports the same empty-index symptom for CloudFormation stacks and is filed against cloudformation; this check is a different service pairing and additionally covers the rds/neptune ARN-namespace aliasing of the indexed row, and the suite marks it neither ALREADY FILED nor OWNED. Open issue 20261221T221726Z-resource-explorer-2-listsupportedresourcetypes-publishes-an-incomplete-supported-type-catalogue.md covers the published catalogue of types, not whether any resource is indexed. Open issue 20261229T121328Z-neptune-resource-explorer-2-resource-explorer-getindex-the-no-index-refusal-message.md covers the GetIndex no-index refusal message, a different operation and path.

Traces: neptune__resource-explorer-2.neptune-parameter-group-listed-as-rds-pg-never-as-own-type.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 46/49 passed, 2 mismatched, 1 errored, 0 skipped, bootstrap_signal false. Per-service: neptune__resource-explorer-2 — 0/1 (0%), 1 failed.

[mismatch] neptune__resource-explorer-2.neptune-parameter-group-listed-as-rds-pg-never-as-own-type
  check_neptune__resource_explorer_2_neptune_parameter_group_listed_as_rds_pg_never_as_own_type.py, line 141:
    # Control: the shared type lists the group through the check's own view.
    rows = _until(lambda: _rows_for(rex, view_arn, f"resourcetype:{_REPORTED_TYPE}", arn), bool,
                  _budget(ctx, 420.0))
  line 29: raise AssertionError(f"not settled after {timeout_s:.0f}s: {result!r}")
  AssertionError: not settled after 5s: []

  _rows_for walks every ListResources page under the given filter and keeps the rows whose Arn equals the group's ARN:
    page = rex.list_resources(ViewArn=view_arn, Filters={"FilterString": filter_string}, MaxResults=100, **({"NextToken": token} if token else {}))
    assert page["ViewArn"] == view_arn
    rows.extend(r for r in page["Resources"] if r["Arn"] == arn)

  Expected: at least one row for the group's ARN under FilterString "resourcetype:rds:pg", reading
    {(ResourceType, Service, Region, OwningAccountId)} == {("rds:pg", "rds", <request region>, <account>)}
  (the region/account/name/uuid values in any one run fill the template; the fixed parts are the type token "rds:pg" and the service token "rds").
  Actual:   HTTP 200, ViewArn echoed correctly (the ViewArn assertion in _rows_for never fires), and Resources empty on every page for the whole poll budget — `[]`.

  Everything before this passed: CreateIndex returned arn:aws:resource-explorer-2:<region>:<account>:index/<uuid> and GetIndex reached ACTIVE; CreateView returned arn:aws:resource-explorer-2:<region>:<account>:view/<name>/<uuid>; DescribeDBEngineVersions(Engine=neptune, DefaultOnly=true) named exactly one DBParameterGroupFamily; CreateDBParameterGroup + DescribeDBParameterGroups read the group back as (arn:aws:rds:<region>:<account>:pg:<name>, <family>).
  Not reached, so not asserted here: that resourcetype:neptune:dbparametergroup and service:neptune list the group nowhere.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Replay neptune__resource-explorer-2.neptune-parameter-group-listed-as-rds-pg-never-as-own-type.
3. By hand, in a Region with no index: resource-explorer-2 CreateIndex, poll GetIndex until State is ACTIVE, then CreateView(ViewName=<any>).
4. neptune DescribeDBEngineVersions(Engine="neptune", DefaultOnly=true) to get the default DBParameterGroupFamily, then neptune CreateDBParameterGroup(DBParameterGroupName=<lowercase name>, DBParameterGroupFamily=<that family>, Description=<any>). Note the DBParameterGroupArn — it is in the shared arn:<partition>:rds:<region>:<account>:pg:<name> form.
5. Call resource-explorer-2 ListResources(ViewArn=<the view>, Filters={"FilterString": "resourcetype:rds:pg"}, MaxResults=100) and page through NextToken. The emulator echoes the right ViewArn but Resources is empty on every page; AWS returns one row for the group's ARN with ResourceType "rds:pg", Service "rds", Region the request Region and OwningAccountId the owning account.
6. Repeat with FilterString "service:rds" — AWS returns the same row; the emulator returns nothing.
7. Confirm the aliasing half too: with the group indexed, ListResources under "resourcetype:neptune:dbparametergroup" and under "service:neptune" must return NO row for that ARN.
8. Re-replay the check id in trace_ids before closing.
