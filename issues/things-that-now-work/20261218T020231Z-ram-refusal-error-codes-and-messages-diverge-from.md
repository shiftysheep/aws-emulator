Issue-Source: trace-sweep-divergence
Issue-Trace: ram-get-resource-share-associations-status-outside-enum
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ram-get-resource-share-associations-status-outside-enum ram-get-resource-shares-owner-outside-enum ram-get-resource-shares-status-outside-enum ram-list-pending-invitation-resources-scope-outside-enum ram-list-permission-associations-feature-set-values ram-list-permissions-type-filter-values ram-permission-name-charset ram-permission-name-length-bounds ram-resource-policies-page-size-bounds
Issue-Shape-Id: com.amazonaws.ram#AmazonResourceSharing
Issue-Key: ram|GetResourceShareAssociations|4xx->4xx|$.__type
Issue-Key: ram|GetResourceShareAssociations|4xx->4xx|$.message
Issue-Key: ram|GetResourceShareAssociations|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: ram|GetResourceShares|4xx->4xx|$.__type
Issue-Key: ram|GetResourceShares|4xx->4xx|$.message
Issue-Key: ram|GetResourceShares|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: ram|ListPendingInvitationResources|4xx->4xx|$.__type
Issue-Key: ram|ListPendingInvitationResources|4xx->4xx|$.message
Issue-Key: ram|ListPendingInvitationResources|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: ram|ListPermissionAssociations|4xx->4xx|$.__type
Issue-Key: ram|ListPermissionAssociations|4xx->4xx|$.message
Issue-Key: ram|ListPermissionAssociations|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: ram|ListPermissions|4xx->4xx|$.__type
Issue-Key: ram|ListPermissions|4xx->4xx|$.message
Issue-Key: ram|ListPermissions|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: ram|CreatePermission|4xx->4xx|$.__type
Issue-Key: ram|CreatePermission|4xx->4xx|$.message
Issue-Key: ram|CreatePermission|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: ram|GetPermission|4xx->4xx|$.message
Issue-Key: ram|GetResourcePolicies|4xx->4xx|$.__type
Issue-Key: ram|GetResourcePolicies|4xx->4xx|$.message
Issue-Key: ram|GetResourcePolicies|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 3321d0783e287e3bf1f6186d7da3ebc354f9b1fb

# ram refusal error codes and messages diverge from AWS wording

> _Note: this issue was identified against the code base at commit `3321d0783e287e3bf1f6186d7da3ebc354f9b1fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceShareAssociations

## Description
RAM refuses bad input with the generic Smithy constraint response (__type ValidationException, x-amzn-errortype: ValidationException, '1 validation error detected: Value '<v>' at '<member>' failed to satisfy constraint: ...') instead of each operation's modeled RAM error shape and AWS's own sentence. Every RAM operation below models InvalidParameterException (awsQueryError InvalidParameter, httpError 400) / MalformedArnException / UnknownResourceException and no ValidationException at all, so both the error code a client switches on and the human text diverge. 8 causes.

Cause 1 of 8 — GetResourceShareAssociations associationStatus outside the enum (fixture ram-get-resource-share-associations-status-outside-enum, step task#2).
AWS: Smithy GetResourceShareAssociations.associationStatus targets ResourceShareAssociationStatus (values ASSOCIATING, ASSOCIATED, FAILED, DISASSOCIATING, DISASSOCIATED, SUSPENDED, SUSPENDING, RESTORING); the operation's modeled errors are InvalidParameterException, MalformedArnException, UnknownResourceException, InvalidNextTokenException, OperationNotPermittedException (no ValidationException). A value outside the accepted set is refused 400 with __type InvalidParameterException and the message '<value> is not a valid association status. Valid values are ASSOCIATING, ASSOCIATED, DISASSOCIATING, DISASSOCIATED, and FAILED.' — fixed text '<X> is not a valid association status. Valid values are ASSOCIATING, ASSOCIATED, DISASSOCIATING, DISASSOCIATED, and FAILED.', with only the leading token taken from the request's associationStatus. Note AWS's accepted-value sentence lists the five client-settable statuses, not the model's full eight.
Emulator: 400 with __type 'ValidationException', x-amzn-errortype 'ValidationException' and "1 validation error detected: Value 'ACTIVE' at 'associationStatus' failed to satisfy constraint: Member must satisfy enum value set: [ASSOCIATING, ASSOCIATED, FAILED, DISASSOCIATING, DISASSOCIATED, SUSPENDED, SUSPENDING, RESTORING]".
Why: an SDK client catches RAM's InvalidParameterException (or inspects x-amzn-errortype) to distinguish a bad filter from an unknown share; it sees an unmodeled ValidationException, so the catch does not fire and the retry/branch logic built on RAM's error taxonomy is dead code.
Fix: the GetResourceShareAssociations handler's input validation — reject the member before the generic constraint layer runs and raise RAM's InvalidParameterException with the operation's sentence.

Cause 2 of 8 — GetResourceShares resourceOwner outside the enum (fixture ram-get-resource-shares-owner-outside-enum, step task#2; same cluster also covers task#3 and ram-get-resource-shares-status-outside-enum#task#2).
AWS: Smithy GetResourceShares.resourceOwner is required and targets ResourceOwner (values SELF, OTHER-ACCOUNTS); modeled errors include InvalidParameterException. A value outside the set (including a correctly spelled but lower-cased one) is refused 400 InvalidParameterException with '<value> is not a valid resource owner. Specify either SELF or OTHER-ACCOUNTS and try again.' — fixed text after the echoed request value.
Emulator: 400 ValidationException with "1 validation error detected: Value 'self' at 'resourceOwner' failed to satisfy constraint: Member must satisfy enum value set: [SELF, OTHER-ACCOUNTS]".
Why: as cause 1 — the modeled error is never raised, and the message no longer tells the caller which two values to use in AWS's words.
Fix: the GetResourceShares handler's input validation.

Cause 3 of 8 — ListPendingInvitationResources resourceRegionScope outside the enum (fixture ram-list-pending-invitation-resources-scope-outside-enum, step task#1).
AWS: Smithy ListPendingInvitationResources.resourceRegionScope targets ResourceRegionScopeFilter (values ALL, REGIONAL, GLOBAL); modeled errors include InvalidParameterException and MalformedArnException. An out-of-set value is refused 400 InvalidParameterException with '<value> is not a valid resource region scope value. Specify a valid value and try again.'
Emulator: 400 ValidationException with "1 validation error detected: Value 'EVERYWHERE' at 'resourceRegionScope' failed to satisfy constraint: Member must satisfy enum value set: [ALL, REGIONAL, GLOBAL]".
Why: as cause 1.
Fix: the ListPendingInvitationResources handler's input validation.

Cause 4 of 8 — ListPermissionAssociations featureSet outside the enum (fixture ram-list-permission-associations-feature-set-values, step task#9).
AWS: Smithy ListPermissionAssociations.featureSet targets PermissionFeatureSet (values CREATED_FROM_POLICY, PROMOTING_TO_STANDARD, STANDARD); modeled errors include InvalidParameterException. An out-of-set value is refused 400 InvalidParameterException with '<value> is not a valid feature set. Valid values are STANDARD, PROMOTING_TO_STANDARD, and CREATED_FROM_POLICY.'
Emulator: 400 ValidationException with "1 validation error detected: Value 'PROMOTED' at 'featureSet' failed to satisfy constraint: Member must satisfy enum value set: [CREATED_FROM_POLICY, PROMOTING_TO_STANDARD, STANDARD]".
Why: as cause 1.
Fix: the ListPermissionAssociations handler's input validation.

Cause 5 of 8 — ListPermissions permissionType outside the enum (fixture ram-list-permissions-type-filter-values, step task#6).
AWS: Smithy ListPermissions.permissionType targets PermissionTypeFilter (values ALL, AWS_MANAGED, CUSTOMER_MANAGED); modeled errors include InvalidParameterException. An out-of-set value — notably a case variant of a real value — is refused 400 InvalidParameterException with '<value> is not a valid permissionType. Must be one of: ALL, AWS_MANAGED, CUSTOMER_MANAGED.' (fixed text, the member name spelled permissionType, the value echoed from the request).
Emulator: 400 ValidationException with "1 validation error detected: Value 'customer_managed' at 'permissionType' failed to satisfy constraint: Member must satisfy enum value set: [ALL, AWS_MANAGED, CUSTOMER_MANAGED]".
Why: as cause 1.
Fix: the ListPermissions handler's input validation.

Cause 6 of 8 — CreatePermission name grammar and length refusals (fixture ram-permission-name-charset, step task#1; cluster also covers ram-permission-name-charset#task#2, #task#3 and ram-permission-name-length-bounds#task#1, #task#2).
AWS: Smithy CreatePermission.name is required, @length min 1 max 36, @pattern ^[\w.-]*$; modeled errors include InvalidParameterException. A name containing any other character is refused 400 InvalidParameterException with the fixed sentence 'Permission name can contain only alphabetic characters, numbers, periods, and dashes.' — no value is interpolated at all, so nothing in the message comes from the request.
Emulator: 400 ValidationException with "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\w.-]*$" — it leaks the model's raw regex and echoes the offending name, neither of which AWS emits.
Why: callers that surface RAM's guidance to an operator get a regex instead of the rule, and the error code again is not the modeled one.
Fix: CreatePermission's name validation in the ram crate's permission handler.

Cause 7 of 8 — GetPermission's unknown-permission message is emulator-authored (fixture ram-permission-name-length-bounds, step task#5).
AWS: Smithy GetPermission models UnknownResourceException ('The operation failed because a specified resource couldn't be found', awsQueryError InvalidResourceShareArn.NotFound, httpError 400). For a permission ARN that does not exist AWS answers 400 with the message 'The permission <permissionArn> does not exist.' — fixed text 'The permission ' + the ARN exactly as supplied in the request + ' does not exist.'
Emulator: the same error type and 400 status but the message 'Permission <permissionArn> could not be found.' — different fixed text.
Why: the status and code match, so only the operator-visible text is wrong; clients and tests that match RAM's documented sentence (or operators reading it) see a message AWS never produces.
Fix: the GetPermission handler's not-found error construction (message template only).

Cause 8 of 8 — GetResourcePolicies validates maxResults before the resourceArns it was given (fixture ram-resource-policies-page-size-bounds, step task#8).
AWS: Smithy GetResourcePolicies.resourceArns is required and maxResults is MaxResults @range min 1 max 500; modeled errors include MalformedArnException and ResourceArnNotFoundException. For this request AWS answers 400 __type MalformedArnException with 'You cannot share the selected resource type.' — i.e. the resource ARN named in resourceArns is judged first, and the page-size bound is never reached.
Emulator: 400 ValidationException with "1 validation error detected: Value '501' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 500" — the generic page-size refusal pre-empts the ARN check, so both the error class (MalformedArnException) and the reason are lost.
Why: a caller is told to fix its page size when the real defect is an unshareable resource type; fixing maxResults and retrying then fails again with a different error, and no code path ever sees MalformedArnException.
Fix: GetResourcePolicies' handler — resolve/classify resourceArns before the generic constraint layer applies the maxResults range, and raise MalformedArnException with AWS's sentence.

Related open issues do not cover these: '20261103T042821Z-ram-tagging-operations-reject-managed-permission-arns-so.md' covers the permission tagging lifecycle, '20261216T231525Z-ram-6-net-new-divergences-in-parameterized-managed.md' and '20261217T215252Z-ram-ssm-2-net-new-divergences-createpermission-drops.md' cover parameterized managed permissions. None of them carries these replay keys.

Traces: ram-get-resource-share-associations-status-outside-enum#task#2; ram-get-resource-shares-owner-outside-enum#task#2; ram-list-pending-invitation-resources-scope-outside-enum#task#1; ram-list-permission-associations-feature-set-values#task#9; ram-list-permissions-type-filter-values#task#6; ram-permission-name-charset#task#1; ram-permission-name-length-bounds#task#5; ram-resource-policies-page-size-bounds#task#8.

## Evidence
Cause 1 — ram-get-resource-share-associations-status-outside-enum#task#2, GetResourceShareAssociations, 400 vs 400: $.__type expected 'InvalidParameterException', got 'ValidationException'; $.message expected 'ACTIVE is not a valid association status. Valid values are ASSOCIATING, ASSOCIATED, DISASSOCIATING, DISASSOCIATED, and FAILED.', got "1 validation error detected: Value 'ACTIVE' at 'associationStatus' failed to satisfy constraint: Member must satisfy enum value set: [ASSOCIATING, ASSOCIATED, FAILED, DISASSOCIATING, DISASSOCIATED, SUSPENDED, SUSPENDING, RESTORING]"; header x-amzn-errortype 'ValidationException'.
Cause 2 — ram-get-resource-shares-owner-outside-enum#task#2 (+ #task#3, ram-get-resource-shares-status-outside-enum#task#2), GetResourceShares, 400 vs 400: $.__type expected 'InvalidParameterException', got 'ValidationException'; $.message expected 'self is not a valid resource owner. Specify either SELF or OTHER-ACCOUNTS and try again.', got "1 validation error detected: Value 'self' at 'resourceOwner' failed to satisfy constraint: Member must satisfy enum value set: [SELF, OTHER-ACCOUNTS]".
Cause 3 — ram-list-pending-invitation-resources-scope-outside-enum#task#1, ListPendingInvitationResources, 400 vs 400: $.__type expected 'InvalidParameterException', got 'ValidationException'; $.message expected 'EVERYWHERE is not a valid resource region scope value. Specify a valid value and try again.', got "1 validation error detected: Value 'EVERYWHERE' at 'resourceRegionScope' failed to satisfy constraint: Member must satisfy enum value set: [ALL, REGIONAL, GLOBAL]".
Cause 4 — ram-list-permission-associations-feature-set-values#task#9, ListPermissionAssociations, 400 vs 400: $.__type expected 'InvalidParameterException', got 'ValidationException'; $.message expected 'PROMOTED is not a valid feature set. Valid values are STANDARD, PROMOTING_TO_STANDARD, and CREATED_FROM_POLICY.', got "1 validation error detected: Value 'PROMOTED' at 'featureSet' failed to satisfy constraint: Member must satisfy enum value set: [CREATED_FROM_POLICY, PROMOTING_TO_STANDARD, STANDARD]".
Cause 5 — ram-list-permissions-type-filter-values#task#6, ListPermissions, 400 vs 400: $.__type expected 'InvalidParameterException', got 'ValidationException'; $.message expected 'customer_managed is not a valid permissionType. Must be one of: ALL, AWS_MANAGED, CUSTOMER_MANAGED.', got "1 validation error detected: Value 'customer_managed' at 'permissionType' failed to satisfy constraint: Member must satisfy enum value set: [ALL, AWS_MANAGED, CUSTOMER_MANAGED]".
Cause 6 — ram-permission-name-charset#task#1 (+ #task#2, #task#3, ram-permission-name-length-bounds#task#1, #task#2), CreatePermission, 400 vs 400: $.__type expected 'InvalidParameterException', got 'ValidationException'; $.message expected 'Permission name can contain only alphabetic characters, numbers, periods, and dashes.', got "1 validation error detected: Value 'sim2real-probe/ram-5fd78486' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\w.-]*$".
Cause 7 — ram-permission-name-length-bounds#task#5, GetPermission, 400 vs 400: $.message expected 'The permission <arn> does not exist.', got 'Permission <arn> could not be found.' (same ARN in both; only the surrounding fixed text differs).
Cause 8 — ram-resource-policies-page-size-bounds#task#8, GetResourcePolicies, 400 vs 400: $.__type expected 'MalformedArnException', got 'ValidationException'; $.message expected 'You cannot share the selected resource type.', got "1 validation error detected: Value '501' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 500".

## Steps to Reproduce
1. POST /getresourceshareassociations with associationType=RESOURCE and associationStatus='ACTIVE' -> emulator answers ValidationException instead of InvalidParameterException '<v> is not a valid association status...' (ram-get-resource-share-associations-status-outside-enum#task#2).
2. POST /getresourceshares with resourceOwner='self' -> ValidationException instead of InvalidParameterException 'self is not a valid resource owner...' (ram-get-resource-shares-owner-outside-enum#task#2).
3. POST /listpendinginvitationresources with resourceRegionScope='EVERYWHERE' -> ValidationException instead of InvalidParameterException '... is not a valid resource region scope value...' (ram-list-pending-invitation-resources-scope-outside-enum#task#1).
4. POST /listpermissionassociations with featureSet='PROMOTED' -> ValidationException instead of InvalidParameterException '... is not a valid feature set...' (ram-list-permission-associations-feature-set-values#task#9).
5. POST /listpermissions with permissionType='customer_managed' -> ValidationException instead of InvalidParameterException '... is not a valid permissionType...' (ram-list-permissions-type-filter-values#task#6).
6. POST /createpermission with a name containing '/' -> ValidationException quoting ^[\w.-]*$ instead of InvalidParameterException 'Permission name can contain only alphabetic characters, numbers, periods, and dashes.' (ram-permission-name-charset#task#1).
7. POST /getpermission with a permission ARN that does not exist -> message 'Permission <arn> could not be found.' instead of 'The permission <arn> does not exist.' (ram-permission-name-length-bounds#task#5).
8. POST /getresourcepolicies with resourceArns naming an unshareable resource type and maxResults=501 -> ValidationException about maxResults instead of 400 MalformedArnException 'You cannot share the selected resource type.' (ram-resource-policies-page-size-bounds#task#8).
