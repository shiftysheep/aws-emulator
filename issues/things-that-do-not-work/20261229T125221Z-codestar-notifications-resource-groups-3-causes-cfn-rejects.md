Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codestar-notifications__resource-groups.stack-group-leaves-out-the-stacks-notification-rule codestar-notifications__resource-groups.stack-group-naming-the-notification-rule-type-rejected codestar-notifications__resource-groups.tag-group-membership-follows-notification-rule-tags codestar-notifications__resource-groups.deleted-notification-rule-leaves-its-tag-group
Issue-Key: codestar-notifications__resource-groups|CreateStack|ValidationError
Issue-Key: codestar-notifications__resource-groups|CreateGroup|BadRequestException
Issue-Key: codestar-notifications__resource-groups.deleted-notification-rule-leaves-its-tag-group|_settle#17|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.resourcegroups#Ardi
Issue-Trace-Services: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015 com.amazonaws.resourcegroups#Ardi
Issue-Commit: d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351

# codestar-notifications__resource-groups: 3 causes — CFN rejects AWS::CodeStarNotifications::NotificationRule as an unrecognized type, CreateGroup refuses it in a tag query, and tagged rules never join a tag-based group

> _Note: this issue was identified against the code base at commit `d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGroup

## Description
Three distinct root causes keep every CodeStar Notifications / Resource Groups cross-service check from reaching a verdict.

Cause 1 of 3: CloudFormation CreateStack refuses a template containing AWS::CodeStarNotifications::NotificationRule.
AWS: CloudFormation supports the AWS::CodeStarNotifications::NotificationRule resource type; a template holding it is accepted (CreateStack returns a StackId), the stack reaches CREATE_COMPLETE, and ListStackResources reports a StackResourceSummary whose ResourceType is "AWS::CodeStarNotifications::NotificationRule". The ValidationError "Template format error: Unrecognized resource types: [<Type>, ...]" is reserved for types CloudFormation does not know — its fixed text is "Template format error: Unrecognized resource types: " with the bracketed list taken from the template's unknown types.
Emulator: CreateStack is refused — ClientError (ValidationError) "Template format error: Unrecognized resource types: [AWS::CodeStarNotifications::NotificationRule]" — so no stack, no rule, and no stack-based group can be built.
Why: any stack that provisions a notification rule fails at submit time; a client cannot deploy CodeStar Notifications through CloudFormation at all, and nothing downstream (ListStackResources, stack-based groups, rollback behaviour) can be exercised.
Fix: the CloudFormation resource-type registry / template validation used by CreateStack, plus a provisioning handler for AWS::CodeStarNotifications::NotificationRule that creates the rule, records its physical id (the rule ARN) and reports the type in ListStackResources/DescribeStackResources.
Traces: codestar-notifications__resource-groups.stack-group-leaves-out-the-stacks-notification-rule, codestar-notifications__resource-groups.stack-group-naming-the-notification-rule-type-rejected.

Cause 2 of 3: resource-groups CreateGroup refuses a TAG_FILTERS_1_0 query whose ResourceTypeFilters names AWS::CodeStarNotifications::NotificationRule.
AWS: CreateGroup with ResourceQuery {Type: TAG_FILTERS_1_0, Query: {"ResourceTypeFilters":["AWS::CodeStarNotifications::NotificationRule"],"TagFilters":[...]}} returns HTTP 200 and stores the query verbatim (GetGroupQuery echoes Type and Query). Smithy (resourcegroups): CreateGroup success code 200, BadRequestException httpError 400. The refusal "Query not valid: One or more resource types are not valid: <type>" belongs to CLOUDFORMATION_STACK_1_0 queries naming a type stack-based groups do not support, not to tag queries.
Emulator: 400 BadRequestException "Query not valid: One or more resource types are not valid: AWS::CodeStarNotifications::NotificationRule" on the tag-based CreateGroup, so the group is never created.
Why: a client cannot create a tag-based group scoped to notification rules; a 200 call becomes a hard 400.
Fix: resource-groups CreateGroup/UpdateGroupQuery query validation — apply the type check only to CLOUDFORMATION_STACK_1_0, and include notification rules in the supported-type registry.
Traces: codestar-notifications__resource-groups.tag-group-membership-follows-notification-rule-tags.

Cause 3 of 3: a tagged notification rule never becomes a member of a tag-based group — ListGroupResources returns no resources.
AWS: a CreateNotificationRule call carrying Tags puts the rule in the Resource Groups tag index; a group whose query is {Type: TAG_FILTERS_1_0, Query: {"ResourceTypeFilters":["AWS::AllSupported"],"TagFilters":[{"Key":<k>,"Values":[<v>]}]}} then lists each matching rule in ListGroupResources.Resources with Identifier.ResourceArn = the rule ARN and Identifier.ResourceType = "AWS::CodeStarNotifications::NotificationRule", with QueryErrors empty; deleting one rule drops exactly that member while its tagged sibling stays listed.
Emulator: ListGroupResources on such a group keeps returning an empty Resources list for the whole 20 s settle budget ("after 20s the group lists [], expected ['deleted', 'kept']"), i.e. codestar-notifications rules are never indexed as group-queryable/taggable resources.
Why: tag-based inventory of notification rules is empty, so membership and the removal-on-delete behaviour a client relies on never happen.
Fix: the resource-groups membership resolver / shared tag index — register codestar-notifications notification rules (with their ARN and AWS::CodeStarNotifications::NotificationRule type) when CreateNotificationRule/TagResource writes tags, and de-register them on DeleteNotificationRule.
Traces: codestar-notifications__resource-groups.deleted-notification-rule-leaves-its-tag-group.

## Evidence
Cause 1 — Expected: CreateStack(TemplateBody=<template with Rule: {Type: AWS::CodeStarNotifications::NotificationRule}>) -> 200 with StackId, stack CREATE_COMPLETE, ListStackResources includes ResourceType "AWS::CodeStarNotifications::NotificationRule". Actual: botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::CodeStarNotifications::NotificationRule]
Cause 2 — Expected: CreateGroup(ResourceQuery={Type: TAG_FILTERS_1_0, Query: {"ResourceTypeFilters":["AWS::CodeStarNotifications::NotificationRule"],"TagFilters":[{"Key":<key>,"Values":[<marker>]}]}}) -> 200, GetGroupQuery echoes it. Actual: botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the CreateGroup operation: Query not valid: One or more resource types are not valid: AWS::CodeStarNotifications::NotificationRule
Cause 3 — Expected: after two rules are created with tag <key>=<marker>, ListGroupResources on the AWS::AllSupported tag group lists both rule ARNs with ResourceType AWS::CodeStarNotifications::NotificationRule, and lists only the survivor after DeleteNotificationRule. Actual: AssertionError: after 20s the group lists [], expected ['deleted', 'kept'] (Resources empty on every page, QueryErrors empty).

## Steps to Reproduce
Cause 1: cloudformation CreateStack with a template whose Resources include {"Rule": {"Type": "AWS::CodeStarNotifications::NotificationRule", "Properties": {Name, DetailType, EventTypeIds, Resource, Targets}}} -> emulator refuses with ValidationError instead of returning a StackId.
Cause 2: resource-groups CreateGroup with ResourceQuery Type=TAG_FILTERS_1_0 and ResourceTypeFilters=["AWS::CodeStarNotifications::NotificationRule"] -> emulator answers 400 BadRequestException.
Cause 3: codestar-notifications CreateNotificationRule twice on a CodeDeploy application resource with Tags {<key>: <marker>}; resource-groups CreateGroup with TAG_FILTERS_1_0 query {"ResourceTypeFilters":["AWS::AllSupported"],"TagFilters":[{"Key":<key>,"Values":[<marker>]}]}; poll ListGroupResources -> stays empty.
