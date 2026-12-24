Issue-Source: trace-sweep-divergence
Issue-Trace: ram-list-permissions-type-filter-values
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ram-list-permissions-type-filter-values
Issue-Shape-Id: com.amazonaws.ram#AmazonResourceSharing
Issue-Key: ram|ListPermissions|2xx->2xx|$.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-26b4a4fd"].resourceOwner
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 395ecf43d0b54c381acbcc4f7416cfdc1f1941bf

# ram ListPermissions omits resourceOwner on every permission summary

> _Note: this issue was identified against the code base at commit `395ecf43d0b54c381acbcc4f7416cfdc1f1941bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPermissions

## Description
ListPermissions serves permission summaries with no resourceOwner member, so a caller cannot tell a permission its own account owns from one shared in by another account. 1 cause.

Cause 1 of 1 — ListPermissions omits permissions[].resourceOwner (fixture ram-list-permissions-type-filter-values, step task#3).
AWS: Smithy ListPermissions (POST /listpermissions, output permissions: ResourceSharePermissionList of ResourceSharePermissionSummary) — ResourceSharePermissionSummary.resourceOwner targets the enum com.amazonaws.ram#ResourceOwner (values SELF, OTHER-ACCOUNTS), documented 'The owner of the permission... SELF – the permission is owned by the current account; OTHER-ACCOUNTS – the permission is owned by another account and shared with the current account'. For a managed permission created by the calling account, every listed summary carries resourceOwner 'SELF'; the recording shows exactly that on the listed customer-managed permission. The value is derived from the permission's owning account versus the caller's account — it is not a per-run constant, and the permission arn/name in the recording is a generated probe value, not part of the requirement.
Emulator: 200 with the permission listed, but the summary has no resourceOwner member at all ($.permissions[arn=...].resourceOwner missing, expected 'SELF'). Status and every other summary member match.
Why: resourceOwner is the member that decides what a client may do with a permission — an own (SELF) permission can have new versions created and can be modified, an OTHER-ACCOUNTS one cannot. With the member absent from the listing, a client enumerating permissions cannot classify them, and falling back to GetPermission does not help because that projection omits resourceOwner too (open issue '20261218T020231Z-ram-resource-type-catalog-resourceowner-projection-and-mutually.md', cause 5/6). That issue describes the same projection gap but carries the ListPermissions replay key for a different recorded permission arn, so this step is not covered by it and is filed here with its own key.
Fix: the ListPermissions handler's ResourceSharePermissionSummary projection/serializer in the ram crate — populate resourceOwner from the permission's owning account (SELF when the permission is owned by the calling account, OTHER-ACCOUNTS otherwise), the same source the GetPermission detail projection needs.
Traces: ram-list-permissions-type-filter-values#task#3.

## Evidence
Cause 1 — ram-list-permissions-type-filter-values#task#3, ListPermissions, expected status 200, actual 200: $.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-26b4a4fd"].resourceOwner: missing (expected 'SELF', got no member). The permission arn shown is the generated probe permission for this run; the requirement is that EVERY summary in permissions[] carries resourceOwner, valued SELF for a permission owned by the calling account. Replay divergence_key: service=ram|ListPermissions|status=200->200|keys=$.permissions[arn=...].resourceOwner (owned_by: none).

## Steps to Reproduce
1. POST /createpermission to create a CUSTOMER_MANAGED permission in the calling account (e.g. resourceType 'ssm:Parameter' with a valid policyTemplate).
2. POST /listpermissions (no filters, or filtered so the new permission is returned).
3. Inspect the returned permissions[] entry for that permission -> the emulator answers 200 but the summary has no resourceOwner member; AWS returns resourceOwner 'SELF' on it.
4. Replay fixture ram-list-permissions-type-filter-values step task#3 to confirm.
