Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codestar-notifications__resource-groups__resourcegroupstaggingapi.tagging-api-missing-rule-fails-beside-live-rule-joining-group
Issue-Key: codestar-notifications__resource-groups__resourcegroupstaggingapi|CreateGroup|BadRequestException
Issue-Finder-Service: com.amazonaws.resourcegroups#Ardi
Issue-Trace-Services: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015 com.amazonaws.resourcegroups#Ardi com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351

# codestar-notifications__resource-groups__resourcegroupstaggingapi: CreateGroup refuses a TAG_FILTERS_1_0 query naming AWS::CodeStarNotifications::NotificationRule

> _Note: this issue was identified against the code base at commit `d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGroup

## Description
Cause 1 of 1: resource-groups CreateGroup rejects AWS::CodeStarNotifications::NotificationRule in a tag-based query, so the mixed TagResources check never reaches its FailedResourcesMap assertions.

AWS: CreateGroup with ResourceQuery {Type: TAG_FILTERS_1_0, Query: {"ResourceTypeFilters":["AWS::CodeStarNotifications::NotificationRule"],"TagFilters":[{"Key":<k>,"Values":[<v>]}]}} returns HTTP 200 and stores the query verbatim; a rule carrying that tag (written through resourcegroupstaggingapi TagResources) then shows up in ListGroupResources. Smithy (resourcegroups): CreateGroup success code 200, modeled client error BadRequestException (httpError 400). The message "Query not valid: One or more resource types are not valid: <type>" — fixed text plus the offending type copied from the request's ResourceTypeFilters — is AWS's answer for a CLOUDFORMATION_STACK_1_0 query naming a type stack-based groups do not support, not for a tag query.

Emulator: the tag-based CreateGroup is refused 400 BadRequestException "Query not valid: One or more resource types are not valid: AWS::CodeStarNotifications::NotificationRule" (botocore.errorfactory.BadRequestException from CreateGroup), aborting the check before TagResources is called.

Why: a client cannot scope a tag group to notification rules at all, and the cross-plane behaviour it is used to observe (a tag written by the Tagging API moving a live rule into a group while an absent rule ARN is reported in FailedResourcesMap) is unreachable.

Fix: resource-groups CreateGroup/UpdateGroupQuery query validation — limit the "resource types are not valid" check to CLOUDFORMATION_STACK_1_0 queries and add notification rules to the supported-resource-type registry.

Traces: codestar-notifications__resource-groups__resourcegroupstaggingapi.tagging-api-missing-rule-fails-beside-live-rule-joining-group.

## Evidence
Expected: CreateGroup(ResourceQuery={Type: TAG_FILTERS_1_0, Query: {"ResourceTypeFilters":["AWS::CodeStarNotifications::NotificationRule"], "TagFilters":[{"Key":<key>,"Values":[<marker>]}]}}) -> HTTP 200 with the group created.
Actual: botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the CreateGroup operation: Query not valid: One or more resource types are not valid: AWS::CodeStarNotifications::NotificationRule

## Steps to Reproduce
1. codestar-notifications CreateNotificationRule for a CodeDeploy application resource.
2. resource-groups CreateGroup with ResourceQuery Type=TAG_FILTERS_1_0 and Query {"ResourceTypeFilters":["AWS::CodeStarNotifications::NotificationRule"],"TagFilters":[{"Key":"<key>","Values":["<marker>"]}]} -> emulator answers 400 BadRequestException instead of 200.
