Issue-Source: trace-sweep-divergence
Issue-Trace: ram-list-permissions-type-filter-values
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ram-list-permissions-type-filter-values
Issue-Shape-Id: com.amazonaws.ram#AmazonResourceSharing
Issue-Key: ram|ListPermissions|2xx->2xx|$.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-516eb4a5"].resourceOwner
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 4f74b5c2d8512e27bdfae2202f2d3b14f4196ca0

# ram ListPermissions omits resourceOwner on permission summaries

> _Note: this issue was identified against the code base at commit `4f74b5c2d8512e27bdfae2202f2d3b14f4196ca0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPermissions

## Description
1 cause.

Cause 1 of 1: ListPermissions projects each managed permission without the resourceOwner member, so a client cannot tell an account-owned permission from one shared in by another account (fixture ram-list-permissions-type-filter-values, step task#3).

AWS: Smithy ListPermissions (POST /listpermissions, output ListPermissionsResponse.permissions: ResourceSharePermissionList of ResourceSharePermissionSummary) — ResourceSharePermissionSummary.resourceOwner targets the ResourceOwner enum (values SELF, OTHER-ACCOUNTS), documented 'The owner of the permission. This can be one of the following values: SELF - The permission is owned by the current account; OTHER-ACCOUNTS - The permission is owned by another account and shared with the current account.' For a customer-managed permission the calling account created, every entry in the permissions list carries resourceOwner = 'SELF'. The value is derived from state (the permission's owning account versus the caller's account), not a literal from any one recording.

Emulator: answers 200 with the permission entry present, but the entry has no resourceOwner member at all — replay reports $.permissions[arn="...:permission/<name>"].resourceOwner: missing (expected 'SELF', got None).

Why: resourceOwner is the member that tells a client whether it owns a managed permission, which is precisely what decides whether it may create a new version of it, make it the resource-type default, or only consume it. With the member absent, an SDK deserializes resourceOwner as null/None and a client filtering or branching on ownership either treats every permission as foreign or crashes on the missing field, even though the permissions it just created in its own account are all SELF.

Fix: the ListPermissions response serializer / ResourceSharePermissionSummary projection in the ram crate — populate resourceOwner from the permission record's owning account (SELF when it equals the request's account, OTHER-ACCOUNTS otherwise), in the same place the summary's arn/name/permissionType/status are projected.

Related open issue 20261218T020231Z-ram-resource-type-catalog-resourceowner-projection-and-mutually.md describes the same omission (its Cause 6) but carries a replay key naming a DIFFERENT permission ARN (...permission/sim2real-probe-ram-lp-1b24c4a5), so it does not own this step's key and this divergence replays unowned.

Traces: ram-list-permissions-type-filter-values#task#3.

## Evidence
Cause 1 — fixture ram-list-permissions-type-filter-values, step task#3, operation ListPermissions, expected status 200 / actual status 200 (verdict mismatch).
Divergence detail: $.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-516eb4a5"].resourceOwner: missing (expected 'SELF', got None).
The recorded response lists the customer-managed permission with resourceOwner 'SELF'; the emulator's listing entry has no resourceOwner key. The arn in the key is a per-run generated value; the requirement is that EVERY projected ResourceSharePermissionSummary carries resourceOwner, valued SELF for a permission owned by the calling account.
Smithy: com.amazonaws.ram#ResourceSharePermissionSummary member resourceOwner -> com.amazonaws.ram#ResourceOwner (enum values: SELF, OTHER-ACCOUNTS); ListPermissions output ListPermissionsResponse.permissions -> ResourceSharePermissionList.

## Steps to Reproduce
1. POST /listpermissions (X-Amz-Target ListPermissions) after creating a CUSTOMER_MANAGED permission in the calling account (the fixture creates one on ssm:Parameter).
2. Inspect the returned permissions list entry for that permission.
3. Observed: 200, the entry carries arn/name/permissionType/status/version but no resourceOwner member. Expected: the entry carries resourceOwner = 'SELF' because the calling account owns the permission.
Replay: fixture ram-list-permissions-type-filter-values, step task#3.
