Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one
Issue-Key: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one|_get_resources#14|Timeout|time.sleep(poll_s)
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# resourcegroupstaggingapi: GetResources still returns no SNS topic for the tag it was created with, so a TagFilters query never settles

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources

## Description
Cause 1 of 1: a topic tagged at CreateTopic is invisible to the tagging inventory.

AWS: GetResources with TagFilters=[{'Key': k, 'Values': [v]}] returns every resource in the Region carrying that tag, SNS topics included, so a topic created with Tags=[{'Key': k, 'Value': v}] appears in ResourceTagMappingList as its topic ARN within the propagation window; a query for a value the topic was never tagged with does not return it, and after UntagResource removes the key the topic stops matching (recorded behavior only; reference cited in the check: the SNS tags guide).
Emulator: the topic never appears. The check polls GetResources for the full 60 s budget and is cut there, so nothing downstream (the negative value filter, the untag transition) is graded either.
Why: tag-based discovery is how inventory, cost-allocation and clean-up tooling finds resources; against the emulator every such sweep reports an empty estate, and a caller cannot tell an untagged resource from an unindexed one.
Fix: the Resource Groups Tagging API resource index — SNS topics tagged through SNS (CreateTopic Tags and TagResource) must be visible to GetResources' TagFilters.
Note: several resolved issues claimed this behavior (most recently 20261219T155117Z-resourcegroupstaggingapi-sns-a-getresources-tagfilters-query-for-an.md, also 20261215T170354Z-, 20261210T235141Z-, 20261205T182444Z-, 20261129T021845Z-, 20261127T235209Z-resourcegroupstaggingapi-sns-...). The behavior is unchanged in this replay; a resolved issue does not cover it, so it is filed again here.
Traces: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one (check timed out after 60.0s).

## Evidence
Verdict mismatch, detail: "Check timed out after 60.0s". The check's first step is _get_resources(rgta, key, value, budget_s=60.0), a poll of the get_resources paginator that returns as soon as any ARN matches; it consumed the whole budget without a single ResourceTagMappingList entry, so the assertion "expected to include the topic <arn>" was never reached.

## Steps to Reproduce
1. sns.create_topic(Name=<name>, Tags=[{'Key': <key>, 'Value': <value>}]).
2. rgta.get_paginator('get_resources').paginate(TagFilters=[{'Key': <key>, 'Values': [<value>]}]) — AWS lists the topic ARN; the emulator returns an empty ResourceTagMappingList indefinitely.
3. Also check: a query for a different value must not return the topic, and after sns.untag_resource(ResourceArn=<topic>, TagKeys=[<key>]) the topic must stop matching.
