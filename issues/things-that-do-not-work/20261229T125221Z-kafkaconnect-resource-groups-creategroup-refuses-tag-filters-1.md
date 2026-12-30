Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafkaconnect__resource-groups.custom-plugin-type-group-excludes-tagged-worker-configuration kafkaconnect__resource-groups.tag-group-tracks-worker-configuration-tags
Issue-Key: kafkaconnect__resource-groups|CreateGroup|BadRequestException
Issue-Finder-Service: com.amazonaws.resourcegroups#Ardi
Issue-Trace-Services: com.amazonaws.kafkaconnect#KafkaConnect com.amazonaws.resourcegroups#Ardi
Issue-Commit: d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351

# kafkaconnect__resource-groups: CreateGroup refuses TAG_FILTERS_1_0 queries naming AWS::KafkaConnect::CustomPlugin and AWS::KafkaConnect::WorkerConfiguration

> _Note: this issue was identified against the code base at commit `d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGroup

## Description
Cause 1 of 1: resource-groups CreateGroup rejects the KafkaConnect resource types in a tag-based query, so neither MSK Connect group check gets past group creation.

AWS: CreateGroup with ResourceQuery {Type: TAG_FILTERS_1_0, Query: {"ResourceTypeFilters":["AWS::KafkaConnect::CustomPlugin"|"AWS::KafkaConnect::WorkerConfiguration"],"TagFilters":[{"Key":<k>,"Values":[<v>]}]}} returns HTTP 200, stores the query verbatim (GetGroupQuery echoes Type and Query), and the group then resolves only resources of that type carrying the tag — a tagged worker configuration must not appear in the custom-plugin group. UpdateGroupQuery likewise accepts the same types. Smithy (resourcegroups): CreateGroup success code 200, modeled client error BadRequestException (httpError 400). The refusal "Query not valid: One or more resource types are not valid: <type>" (fixed text plus the offending type copied from ResourceTypeFilters) is AWS's answer for a CLOUDFORMATION_STACK_1_0 query naming a type stack-based groups do not support, not for a tag query.

Emulator: both CreateGroup calls are refused 400 BadRequestException — "Query not valid: One or more resource types are not valid: AWS::KafkaConnect::CustomPlugin" and "... AWS::KafkaConnect::WorkerConfiguration" — raised as botocore.errorfactory.BadRequestException, after the KafkaConnect worker configuration/custom plugin were created successfully. The emulator's supported-resource-type allow-list omits the KafkaConnect types and is applied to tag queries it should not gate.

Why: a client cannot build any tag-based group over MSK Connect resources; a 200-returning call becomes a hard 400, and the type-scoping guarantee (a worker configuration never leaking into a custom-plugin group) and tag-driven membership tracking cannot be observed at all.

Fix: resource-groups CreateGroup/UpdateGroupQuery query validation — restrict the "resource types are not valid" check to CLOUDFORMATION_STACK_1_0 queries and extend the supported-resource-type registry with AWS::KafkaConnect::CustomPlugin and AWS::KafkaConnect::WorkerConfiguration (and keep the stored query byte-identical for GetGroupQuery).

Traces: kafkaconnect__resource-groups.custom-plugin-type-group-excludes-tagged-worker-configuration, kafkaconnect__resource-groups.tag-group-tracks-worker-configuration-tags.

## Evidence
Expected: CreateGroup(Name=<...>, ResourceQuery={Type: TAG_FILTERS_1_0, Query: {"ResourceTypeFilters":["AWS::KafkaConnect::CustomPlugin"],"TagFilters":[{"Key":<key>,"Values":[<marker>]}]}}) -> HTTP 200; same for ResourceTypeFilters ["AWS::KafkaConnect::WorkerConfiguration"].
Actual: botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the CreateGroup operation: Query not valid: One or more resource types are not valid: AWS::KafkaConnect::CustomPlugin
and: botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the CreateGroup operation: Query not valid: One or more resource types are not valid: AWS::KafkaConnect::WorkerConfiguration

## Steps to Reproduce
1. kafkaconnect CreateWorkerConfiguration (and CreateCustomPlugin) with tags {<key>: <marker>}; the ARNs are returned as expected.
2. resource-groups CreateGroup with ResourceQuery Type=TAG_FILTERS_1_0, Query {"ResourceTypeFilters":["AWS::KafkaConnect::CustomPlugin"],"TagFilters":[{"Key":"<key>","Values":["<marker>"]}]} -> emulator answers 400 BadRequestException.
3. Repeat with ResourceTypeFilters ["AWS::KafkaConnect::WorkerConfiguration"] -> same 400.
