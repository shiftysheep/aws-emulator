Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__resource-groups.stack-query-naming-the-connect-traffic-distribution-group-type-rejected
Issue-Key: cloudformation__resource-groups|CreateGroup|BadRequestException
Issue-Finder-Service: com.amazonaws.resourcegroups#Ardi
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.resourcegroups#Ardi
Issue-Commit: d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351

# cloudformation__resource-groups: CreateGroup refuses a TAG_FILTERS_1_0 query naming AWS::Connect::TrafficDistributionGroup with BadRequestException instead of storing it

> _Note: this issue was identified against the code base at commit `d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGroup

## Description
Cause 1 of 1: resource-groups CreateGroup applies stack-query resource-type validation to a TAG_FILTERS_1_0 query, so a tag-based group naming a type that only CLOUDFORMATION_STACK_1_0 queries reject is refused.

AWS: CreateGroup with ResourceQuery {Type: TAG_FILTERS_1_0, Query: {"ResourceTypeFilters":[<type>],"TagFilters":[...]}} succeeds with HTTP 200 and stores the query verbatim; GetGroupQuery then returns the same Type and the same Query JSON. AWS only refuses a resource type for a CLOUDFORMATION_STACK_1_0 query, where stack-based groups support a narrower type set; AWS::Connect::TrafficDistributionGroup is one such type — accepted in a tag-based query, refused in a stack-based one. Smithy (resourcegroups): CreateGroup input ResourceQuery -> ResourceQuery, success code 200, modeled client error BadRequestException (httpError 400). Recorded refusal wording for the stack-query case is BadRequestException with message "Query not valid: One or more resource types are not valid: <resourceType>" — fixed text "Query not valid: One or more resource types are not valid: " followed by the offending type name taken verbatim from the request's ResourceTypeFilters.

Emulator: the TAG_FILTERS_1_0 CreateGroup is refused 400 BadRequestException "Query not valid: One or more resource types are not valid: AWS::Connect::TrafficDistributionGroup" (botocore.errorfactory.BadRequestException raised from the CreateGroup call), so the group is never created and the later legitimate stack-query refusal is never reached. The emulator's allow-list of resource types is both too narrow and applied to the wrong query type.

Why: a client that builds tag-based groups over any taggable resource type cannot create them at all — a 200-returning call becomes a hard 400 — and the real contract (the same type is legal for tag queries, illegal for stack queries) is inverted into a blanket refusal, so tests of that distinction cannot run.

Fix: resource-groups CreateGroup/UpdateGroupQuery query validation: restrict the "resource types are not valid" check to CLOUDFORMATION_STACK_1_0 queries, and widen the supported-resource-type registry so taggable types such as AWS::Connect::TrafficDistributionGroup are accepted in TAG_FILTERS_1_0 queries and stored unchanged for GetGroupQuery.

Traces: cloudformation__resource-groups.stack-query-naming-the-connect-traffic-distribution-group-type-rejected (the check creates an SNS-topic stack, a working CLOUDFORMATION_STACK_1_0 group over AWS::SNS::Topic, then the tag-based group that the emulator refuses).

## Evidence
Expected: CreateGroup(Name=<...>-bytag, ResourceQuery={Type: TAG_FILTERS_1_0, Query: {"ResourceTypeFilters":["AWS::Connect::TrafficDistributionGroup"],"TagFilters":[{"Key":"sim2real","Values":[<marker>]}]}}) -> HTTP 200, group created, GetGroupQuery echoes the query; only the later CLOUDFORMATION_STACK_1_0 CreateGroup naming the same type is refused 400 BadRequestException "Query not valid: One or more resource types are not valid: AWS::Connect::TrafficDistributionGroup".
Actual: the tag-based CreateGroup itself is refused — botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the CreateGroup operation: Query not valid: One or more resource types are not valid: AWS::Connect::TrafficDistributionGroup

## Steps to Reproduce
1. CreateStack with a single AWS::SNS::Topic resource; wait CREATE_COMPLETE.
2. resource-groups CreateGroup with ResourceQuery Type=CLOUDFORMATION_STACK_1_0 naming AWS::SNS::Topic and the stack id -> succeeds.
3. resource-groups CreateGroup with ResourceQuery Type=TAG_FILTERS_1_0, Query {"ResourceTypeFilters":["AWS::Connect::TrafficDistributionGroup"],"TagFilters":[{"Key":"sim2real","Values":["<marker>"]}]} -> emulator answers 400 BadRequestException instead of 200.
