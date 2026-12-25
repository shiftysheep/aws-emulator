Issue-Source: trace-sweep-divergence
Issue-Trace: ram-list-permissions-type-filter-values
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ram-list-permissions-type-filter-values
Issue-Shape-Id: com.amazonaws.ram#AmazonResourceSharing
Issue-Key: ram|ListPermissions|2xx->2xx|$.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-df7f249e"].resourceOwner
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 7f39c5873efaa21b1c9b4d36b6b2911dd3882ee2

# ram ListPermissions response serializer drops the ResourceSharePermissionSummary resourceOwner member

> _Note: this issue was identified against the code base at commit `7f39c5873efaa21b1c9b4d36b6b2911dd3882ee2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPermissions

## Description
1 cause.

Cause 1 of 1: the ListPermissions response serializer projects every managed permission without the resourceOwner member, so a client cannot tell a permission its own account owns from one shared in by another account (fixture ram-list-permissions-type-filter-values, step task#3).

AWS: Smithy com.amazonaws.ram#AmazonResourceSharing, ListPermissions (POST /listpermissions, success code 200), output ListPermissionsResponse.permissions -> ResourceSharePermissionList of ResourceSharePermissionSummary. Smithy: ResourceSharePermissionSummary.resourceOwner targets the enum com.amazonaws.ram#ResourceOwner (values SELF, OTHER-ACCOUNTS), documented 'The owner of the permission. This can be one of the following values: SELF - The permission is owned by the current account; OTHER-ACCOUNTS - The permission is owned by another account and shared with the current account.' The member is therefore present on EVERY projected summary, and its value is derived from state: SELF when the permission's owning account is the calling account, OTHER-ACCOUNTS when the permission is owned by another account and shared in. The recording shows a CUSTOMER_MANAGED permission the calling account created being listed with resourceOwner 'SELF'. The permission name/ARN in the recording is a generated per-run probe value and is not part of the requirement.

Emulator: answers 200 and lists the permission with arn, name, version, defaultVersion, isResourceTypeDefault, permissionType, resourceType, restrictToServiceLinkedShares, status, creationTime and lastUpdatedTime matching, but the summary carries NO resourceOwner member at all. Replay detail: $.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-df7f249e"].resourceOwner: missing (expected 'SELF', got None). No status or error-code divergence: expected 200, actual 200.

Why: resourceOwner is the member that tells a client whether it owns a managed permission, and ownership is exactly what decides whether the client may create a new version of it, make it the resource-type default, or only consume it. With the member absent an SDK deserializes resourceOwner as null/None, so a client enumerating permissions and branching or filtering on ownership either classifies permissions it created in its own account as foreign or fails on the missing field. Falling back to GetPermission does not recover it: that detail projection omits resourceOwner too (open issue 20261218T020231Z-ram-resource-type-catalog-resourceowner-projection-and-mutually.md, which covers the GetPermission projection and whose ListPermissions replay key names a different, per-run permission ARN).

Fix: the ListPermissions handler's ResourceSharePermissionSummary projection / response serializer in the ram service crate - populate resourceOwner from the stored permission record's owning account (SELF when it equals the caller's account, OTHER-ACCOUNTS otherwise), in the same place the summary's arn, name, permissionType and status are projected. The same ownership source feeds the GetPermission detail projection.

Related open issues 20261218T052922Z-ram-listpermissions-omits-resourceowner-on-every-permission-summary.md and 20261218T185615Z-ram-listpermissions-omits-resourceowner-on-permission-summaries.md describe this same omission, but each carries an Issue-Key naming a DIFFERENT per-run generated permission ARN (...sim2real-probe-ram-lp-26b4a4fd and ...-516eb4a5) than this run's (...-df7f249e), so neither owns this step's replay key - replay reports it with owned_by: none and it is still open and unfixed. Because the divergence key embeds the generated ARN, this cause will keep replaying unowned until the serializer is fixed; a fixer closing it should close the two related issues with it.

Traces: ram-list-permissions-type-filter-values#task#3.

## Evidence
Cause 1 - fixture ram-list-permissions-type-filter-values, step task#3, service ram, operation ListPermissions, verdict mismatch, expected status 200 / actual status 200.
Replay detail: $.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-df7f249e"].resourceOwner: missing (expected 'SELF', got None).
Replay divergence_key: service=ram|ListPermissions|status=200->200|keys=$.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-df7f249e"].resourceOwner; owned_by: none; stub_path: none; affected_count 1.
The ARN in the key is the generated probe permission for this run and is NOT the requirement; the requirement is that every ResourceSharePermissionSummary in permissions[] carries resourceOwner, valued SELF for a permission owned by the calling account and OTHER-ACCOUNTS for one shared in from another account.
Smithy cited: ListPermissions input/output (input_shape ListPermissionsRequest, output_shape ListPermissionsResponse, http POST /listpermissions code 200); ResourceSharePermissionSummary member resourceOwner -> com.amazonaws.ram#ResourceOwner (enum values: SELF, OTHER-ACCOUNTS); ResourceSharePermissionList element ResourceSharePermissionSummary.

## Steps to Reproduce
1. POST /createpermission to create a CUSTOMER_MANAGED managed permission in the calling account (the fixture creates one on resourceType ssm:Parameter with a valid policyTemplate).
2. POST /listpermissions, unfiltered or filtered (e.g. permissionType CUSTOMER_MANAGED) so the new permission is returned.
3. Inspect the permissions[] entry for that permission. Observed: HTTP 200, the entry carries arn/name/version/permissionType/resourceType/status but no resourceOwner member. Expected: the entry carries resourceOwner = 'SELF', because the calling account owns the permission.
4. Replay fixture ram-list-permissions-type-filter-values, step task#3, to confirm the fix.
