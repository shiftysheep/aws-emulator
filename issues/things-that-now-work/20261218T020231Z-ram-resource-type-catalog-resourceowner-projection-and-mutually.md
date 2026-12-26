Issue-Source: trace-sweep-divergence
Issue-Trace: ram-catalog-list-resource-types
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ram-catalog-list-resource-types ram-customer-managed-permission-deprecation ram-list-permissions-type-filter-values ram-resource-policies-page-size-bounds ram-list-permission-associations-feature-set-values ram-permission-name-charset ram-permission-name-length-bounds ram-get-resource-share-associations-status-outside-enum ram-get-resource-shares-status-outside-enum
Issue-Shape-Id: com.amazonaws.ram#AmazonResourceSharing
Issue-Key: ram|ListResourceTypes|2xx->2xx|$.resourceTypes[*]
Issue-Key: ram|CreatePermission|2xx->4xx|$.clientToken
Issue-Key: ram|CreatePermission|2xx->4xx|$.permission
Issue-Key: ram|CreatePermission|2xx->4xx|status
Issue-Key: ram|ListPermissions|2xx->4xx|$.permissions
Issue-Key: ram|ListPermissions|2xx->4xx|status
Issue-Key: ram|GetResourcePolicies|2xx->4xx|$.policies
Issue-Key: ram|GetResourcePolicies|2xx->4xx|status
Issue-Key: ram|GetPermission|2xx->2xx|$.permission.resourceOwner
Issue-Key: ram|ListPermissions|2xx->2xx|$.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-1b24c4a5"].resourceOwner
Issue-Key: ram|GetResourceShareAssociations|4xx->2xx|$.__type
Issue-Key: ram|GetResourceShareAssociations|4xx->2xx|$.message
Issue-Key: ram|GetResourceShareAssociations|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: ram|GetResourceShareAssociations|4xx->2xx|status
Issue-Key: ram|GetResourceShares|4xx->2xx|$.__type
Issue-Key: ram|GetResourceShares|4xx->2xx|$.message
Issue-Key: ram|GetResourceShares|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: ram|GetResourceShares|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 3321d0783e287e3bf1f6186d7da3ebc354f9b1fb

# ram resource-type catalog, resourceOwner projection and mutually-exclusive filter guards diverge

> _Note: this issue was identified against the code base at commit `3321d0783e287e3bf1f6186d7da3ebc354f9b1fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResourceTypes

## Description
Three independent gaps in RAM's read and filter paths: the shareable-resource-type catalog the service publishes (and validates against) does not match AWS's, managed-permission projections omit resourceOwner, and the two mutually-exclusive-filter guards AWS enforces are missing so invalid requests succeed. 8 causes.

Cause 1 of 8 — ListResourceTypes publishes a different catalog from AWS (fixture ram-catalog-list-resource-types, step task#1).
AWS: Smithy ListResourceTypes returns resourceTypes: ServiceNameAndResourceTypeList, each ServiceNameAndResourceType carrying resourceType ('service-code:resource-code'), serviceName and resourceRegionScope; the recording shows the shareable-type catalog AWS publishes for the region, and RAM also carries restrictToServiceLinkedShares on each entry. The catalog includes entries the emulator never returns — among them network-firewall:FirewallRulegroup, ram:Permission, mediaconnect:DestinationEndpoint, mediaconnect:SourceEndpoint, apiportal:Products and kms:Key.
Emulator: 200 with a catalog whose membership and ordering differ — at the positions where AWS publishes those entries the emulator serves unrelated types (codebuild:Project, ec2:Subnet, ec2:VerifiedAccessGroup, network-firewall:ContainerAssociation, odb:OdbNetwork, rds:Cluster), i.e. the listed types are a different, synthesized set rather than RAM's published one.
Why: ListResourceTypes is the discovery call a client uses to decide what it may share; a client enumerating it cannot find types RAM really supports (and is offered types at the wrong positions), so share/permission creation is planned against the wrong surface. The same catalog gates the refusals in causes 2-4.
Fix: the ram crate's shareable-resource-type catalog (the static table ListResourceTypes projects and the create/validate paths consult), plus the ListResourceTypes projection order.

Cause 2 of 8 — CreatePermission refuses a resource type RAM supports (fixture ram-customer-managed-permission-deprecation, step setup#1).
AWS: Smithy CreatePermission (name, resourceType, policyTemplate required) answers 200 with permission: ResourceSharePermissionSummary (arn, name, resourceType, version '1', defaultVersion true, isResourceTypeDefault false, status ATTACHABLE, creationTime, lastUpdatedTime) and the request's clientToken echoed, for a customer-managed permission on a shareable type such as ec2:IpamPool.
Emulator: 400 — no permission and no clientToken in the body; the create never happens, so the whole deprecation scenario that depends on it cannot start.
Why: a supported resource type cannot have a customer-managed permission created for it at all, which blocks every downstream operation on that permission. Hypothesis: the resourceType is rejected because it is absent from the catalog of cause 1.
Fix: CreatePermission's resourceType validation (accept every type the published catalog contains) in the ram permission handler.

Cause 3 of 8 — ListPermissions refuses a resourceType filter naming a supported type (fixture ram-list-permissions-type-filter-values, step task#4).
AWS: Smithy ListPermissions.resourceType is a free String filter; the operation answers 200 with permissions: ResourceSharePermissionList — here the single customer-managed permission on ssm:Parameter (permissionType CUSTOMER_MANAGED, resourceOwner SELF, status ATTACHABLE, version '1', defaultVersion true, restrictToServiceLinkedShares false).
Emulator: 400 with no permissions member — the filtered list is refused instead of returned.
Why: filtering a permission listing by resource type, the normal way to find the permission governing a type, fails outright; a client cannot page or filter RAM permissions. Hypothesis: same catalog-membership check as cause 2.
Fix: ListPermissions' resourceType filter handling (filter, do not validate against a synthesized catalog).

Cause 4 of 8 — GetResourcePolicies refuses an in-range request that AWS answers with an empty policy list (fixture ram-resource-policies-page-size-bounds, step task#6; cluster also covers #task#7).
AWS: Smithy GetResourcePolicies.resourceArns is required and maxResults is @range min 1 max 500; for a resource with no resource-based policy AWS answers 200 with policies: [] (an empty list, not an error) at any in-range page size.
Emulator: 400 with no policies member for page sizes AWS accepts.
Why: a caller probing whether a resource carries a RAM policy gets an error instead of the empty result, so 'no policy' is indistinguishable from 'bad request' and pagination boundaries cannot be exercised.
Fix: GetResourcePolicies' handler — accept the full modeled maxResults range and return an empty policies list for a resource with no policy.

Cause 5 of 8 — GetPermission omits permission.resourceOwner (fixture ram-list-permission-associations-feature-set-values, step task#4; cluster also covers ram-list-permissions-type-filter-values#task#2, ram-permission-name-charset#task#5, ram-permission-name-length-bounds#task#4).
AWS: Smithy ResourceSharePermissionDetail.resourceOwner targets ResourceOwner, documented 'The owner of the permission... SELF — the permission is owned by the current account; OTHER-ACCOUNTS — the permission is owned by another account and shared with the current account'. For a permission created by the calling account GetPermission reports resourceOwner 'SELF'.
Emulator: 200 but $.permission.resourceOwner is absent from the detail.
Why: a client cannot tell an own permission from one shared in by another account, which is exactly the distinction that decides whether it may create a new version or modify the permission.
Fix: the GetPermission serializer / permission state projection — populate resourceOwner from the permission's owning account.

Cause 6 of 8 — ListPermissions omits permissions[].resourceOwner (fixture ram-list-permissions-type-filter-values, step task#3).
AWS: Smithy ResourceSharePermissionSummary.resourceOwner targets ResourceOwner with the same documentation; each entry of ListPermissions' permissions list carries it ('SELF' for a permission owned by the calling account).
Emulator: 200 but the listed permission entry has no resourceOwner member.
Why: as cause 5, on the list path — ownership cannot be determined without a per-permission GetPermission, and that omits it too.
Fix: the ListPermissions serializer / ResourceSharePermissionSummary projection.

Cause 7 of 8 — GetResourceShareAssociations accepts resourceShareArns together with associationStatus (fixture ram-get-resource-share-associations-status-outside-enum, step task#3; cluster also covers #task#4).
AWS: these two filters are mutually exclusive; RAM refuses the combination 400 InvalidParameterException (modeled on this operation, awsQueryError InvalidParameter) with 'You cannot use ResourceShareArns and AssociationStatus in one request. Specify one parameter and try again.' — fixed text naming the two conflicting members, nothing interpolated.
Emulator: 200 with a normal association listing — no __type, no message, no x-amzn-errortype; the guard does not exist.
Why: the caller believes both filters were applied when only one can be, so it treats an unfiltered (or differently filtered) result as authoritative — a silent wrong answer rather than an error it could handle.
Fix: GetResourceShareAssociations' input validation — add the mutually-exclusive-parameter guard before the listing executes.

Cause 8 of 8 — GetResourceShares accepts resourceShareArns together with resourceShareStatus (fixture ram-get-resource-shares-status-outside-enum, step task#5).
AWS: likewise mutually exclusive; RAM refuses 400 InvalidParameterException with 'You cannot use ResourceShareArns and ResourceShareStatus in one request. Specify one parameter and try again.'
Emulator: 200 with a share listing and no error body at all.
Why: as cause 7 — a request AWS rejects returns results, so a client filtering shares by status while naming specific ARNs silently gets a set AWS would never have returned.
Fix: GetResourceShares' input validation — same guard for resourceShareArns vs resourceShareStatus.

Related open issues do not cover these: '20261103T042821Z-ram-tagging-operations-reject-managed-permission-arns-so.md' owns the permission-tagging steps of this corpus, '20261216T231525Z-ram-6-net-new-divergences-in-parameterized-managed.md' and '20261217T215252Z-ram-ssm-2-net-new-divergences-createpermission-drops.md' cover parameterized managed permissions; none carries these replay keys.

Traces: ram-catalog-list-resource-types#task#1; ram-customer-managed-permission-deprecation#setup#1; ram-list-permissions-type-filter-values#task#4; ram-resource-policies-page-size-bounds#task#6; ram-list-permission-associations-feature-set-values#task#4; ram-list-permissions-type-filter-values#task#3; ram-get-resource-share-associations-status-outside-enum#task#3; ram-get-resource-shares-status-outside-enum#task#5.

## Evidence
Cause 1 — ram-catalog-list-resource-types#task#1, ListResourceTypes, 200 vs 200: $.resourceTypes[10] expected {network-firewall:FirewallRulegroup, network-firewall, REGIONAL, restrictToServiceLinkedShares false}, got {codebuild:Project, codebuild, ...}; [23] expected ram:Permission, got ec2:Subnet; [27] expected mediaconnect:DestinationEndpoint, got ec2:VerifiedAccessGroup; [40] expected apiportal:Products, got network-firewall:ContainerAssociation; [47] expected mediaconnect:SourceEndpoint, got odb:OdbNetwork; [50] expected kms:Key, got rds:Cluster; further divergences at [51], [70], [92].
Cause 2 — ram-customer-managed-permission-deprecation#setup#1, CreatePermission: status expected 200, got 400; $.permission missing (expected the ec2:IpamPool permission summary: version '1', defaultVersion true, isResourceTypeDefault false, status ATTACHABLE) and $.clientToken missing.
Cause 3 — ram-list-permissions-type-filter-values#task#4, ListPermissions: status expected 200, got 400; $.permissions missing (expected the single CUSTOMER_MANAGED ssm:Parameter permission with resourceOwner SELF, status ATTACHABLE, version '1').
Cause 4 — ram-resource-policies-page-size-bounds#task#6 (+ #task#7), GetResourcePolicies: status expected 200, got 400; $.policies missing (expected []).
Cause 5 — ram-list-permission-associations-feature-set-values#task#4 (+ ram-list-permissions-type-filter-values#task#2, ram-permission-name-charset#task#5, ram-permission-name-length-bounds#task#4), GetPermission, 200 vs 200: $.permission.resourceOwner missing (expected 'SELF').
Cause 6 — ram-list-permissions-type-filter-values#task#3, ListPermissions, 200 vs 200: $.permissions[arn=...].resourceOwner missing (expected 'SELF').
Cause 7 — ram-get-resource-share-associations-status-outside-enum#task#3 (+ #task#4), GetResourceShareAssociations: status expected 400, got 200; $.__type missing (expected 'InvalidParameterException'); $.message missing (expected 'You cannot use ResourceShareArns and AssociationStatus in one request. Specify one parameter and try again.'); x-amzn-errortype absent.
Cause 8 — ram-get-resource-shares-status-outside-enum#task#5, GetResourceShares: status expected 400, got 200; $.__type missing (expected 'InvalidParameterException'); $.message missing (expected 'You cannot use ResourceShareArns and ResourceShareStatus in one request. Specify one parameter and try again.').

## Steps to Reproduce
1. POST /listresourcetypes and compare the resourceTypes list with RAM's published shareable types -> entries such as network-firewall:FirewallRulegroup, ram:Permission, mediaconnect:DestinationEndpoint/SourceEndpoint, apiportal:Products and kms:Key are absent and the ordering differs (ram-catalog-list-resource-types#task#1).
2. POST /createpermission with resourceType='ec2:IpamPool' and a valid policyTemplate -> 400 instead of 200 with the permission summary (ram-customer-managed-permission-deprecation#setup#1).
3. Create a CUSTOMER_MANAGED permission on ssm:Parameter, then POST /listpermissions with resourceType='ssm:Parameter' -> 400 instead of 200 with that permission (ram-list-permissions-type-filter-values#task#4).
4. POST /getresourcepolicies with a valid resourceArns list and an in-range maxResults -> 400 instead of 200 with policies: [] (ram-resource-policies-page-size-bounds#task#6, #task#7).
5. POST /getpermission on a permission this account created -> 200 but permission.resourceOwner is absent (expected 'SELF') (ram-list-permission-associations-feature-set-values#task#4).
6. POST /listpermissions -> 200 but no entry carries resourceOwner (ram-list-permissions-type-filter-values#task#3).
7. POST /getresourceshareassociations with both resourceShareArns and associationStatus -> 200 listing instead of 400 InvalidParameterException 'You cannot use ResourceShareArns and AssociationStatus in one request. Specify one parameter and try again.' (ram-get-resource-share-associations-status-outside-enum#task#3).
8. POST /getresourceshares with both resourceShareArns and resourceShareStatus -> 200 listing instead of 400 InvalidParameterException 'You cannot use ResourceShareArns and ResourceShareStatus in one request. Specify one parameter and try again.' (ram-get-resource-shares-status-outside-enum#task#5).
