Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: network-firewall__resourcegroupstaggingapi.get-resources-follows-firewall-policy-and-rule-group-tags network-firewall__resourcegroupstaggingapi.tag-resources-partial-failure-names-only-the-missing-rule-group-rejected
Issue-Key: network-firewall__resourcegroupstaggingapi.get-resources-follows-firewall-policy-and-rule-group-tags|_until#20|AssertionError|assert time.monotonic() < deadline, f"{what} did not settle: last read {value!r}"
Issue-Key: network-firewall__resourcegroupstaggingapi.tag-resources-partial-failure-names-only-the-missing-rule-group-rejected|run#12|AssertionError|assert sorted(failed) == [missing], (
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112 com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# network-firewall__resourcegroupstaggingapi: 2 causes — GetResources never lists tagged Network Firewall resources, and TagResources reports no FailedResourcesMap entry for an ARN that names nothing

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources

## Description
Two net-new root causes in the Resource Groups Tagging API's view of Network Firewall resources. Both must be closed before submitting.

Cause 1 of 2: GetResources lists no Network Firewall resource at all.
AWS: GetResources (https://docs.aws.amazon.com/resourcegroupstagging/latest/APIReference/API_GetResources.html) returns, for `TagFilters=[{Key, Values}]`, a ResourceTagMappingList entry per matching resource carrying its ResourceARN and the FULL tag set of that resource, and narrows that list to a resource type when `ResourceTypeFilters` is given. Network Firewall rule groups and firewall policies are taggable resources that the tagging index follows (https://docs.aws.amazon.com/network-firewall/latest/developerguide/tagging.html). The recorded behavior: creating a stateful rule group and a firewall policy that both carry tags `{sim2real: <check>, sim2real-run: <value>}` makes GetResources with that TagFilter list exactly those two ARNs, each with both tags; `ResourceTypeFilters=['network-firewall:firewall-policy']` narrows the answer to the firewall-policy ARN alone; and after `nfw.untag_resource(ResourceArn=<policy>, TagKeys=['sim2real-run'])` the policy drops out of the filtered listing while the rule group stays.
Emulator: the listing is permanently empty — paginating get_resources with that TagFilter yields no ResourceTagMappingList entries for minutes (the check polls to a 600 s/budget deadline and the last read is `{}`), although the same tags are readable on the resources themselves through Network Firewall's own ListTagsForResource. Network Firewall resources are simply absent from the tagging index.
Why: every cross-service inventory, cost-allocation and "find all resources with tag X" workflow returns nothing for this service — a caller cannot discover firewall policies or rule groups by tag, and cannot observe a Network Firewall untag through the tagging API, even though the tags exist.
Fix: the tagging index the GetResources handler reads (the resourcegroupstaggingapi crate's state, fed by the taggable resources of service-com-amazonaws-networkfirewall-networkfirewall-20201112) must register Network Firewall rule groups, firewall policies and firewalls with their ARN, their resource type (`network-firewall:stateful-rulegroup`, `network-firewall:firewall-policy`, …) and their current tag set, and follow tag/untag writes made through either service.
Traces: network-firewall__resourcegroupstaggingapi.get-resources-follows-firewall-policy-and-rule-group-tags.

Cause 2 of 2: TagResources does not report an ARN that names no resource.
AWS: TagResources (https://docs.aws.amazon.com/resourcegroupstagging/latest/APIReference/API_TagResources.html) is a partial-success operation: it tags the resources it can and returns `FailedResourcesMap` keyed by every ARN it could not tag. The recorded behavior for a ResourceARNList of one existing stateful rule group ARN plus one ARN of the same form that names nothing: HTTP 200, FailedResourcesMap naming ONLY the missing ARN, with `StatusCode` 400, `ErrorCode` `ResourceNotFoundException` and `ErrorMessage` `No object with the provided name or resource identifier was found` (fixed text — the key of the map is the ARN from the request); the existing rule group IS tagged and Network Firewall's ListTagsForResource then reports the new tag beside its original ones; DescribeRuleGroup of the failed ARN still answers ResourceNotFoundException with that same sentence.
Emulator: FailedResourcesMap comes back EMPTY — the missing ARN is reported as neither failed nor, by omission, distinguishable from the one that succeeded (`FailedResourcesMap named 0 ARN(s); the missing one among them: False, the own one among them: False`). The handler never resolves the ARNs it is handed, so a request naming nothing is answered as wholly successful.
Why: a caller that bulk-tags from an inventory relies on FailedResourcesMap to learn which ARNs were stale or mistyped; against the emulator every such call reads as a complete success, so stale ARNs are silently dropped and the caller believes resources are tagged that are not.
Fix: the TagResources handler (and its UntagResources sibling) in the resourcegroupstaggingapi crate must resolve each ResourceARNList entry against the owning service's state and, for one that names no resource, emit a FailedResourcesMap entry keyed by that ARN with StatusCode 400, ErrorCode ResourceNotFoundException and the service's fixed not-found sentence, while still applying the tags to the entries that do resolve.
Traces: network-firewall__resourcegroupstaggingapi.tag-resources-partial-failure-names-only-the-missing-rule-group-rejected.

## Evidence
Cause 1 — Expected: after creating a tagged stateful rule group and a tagged firewall policy, rgt.get_resources(TagFilters=[{'Key': 'sim2real-run', 'Values': [<run value>]}]) lists both ARNs, each with the full tag set, and ResourceTypeFilters=['network-firewall:firewall-policy'] narrows it to the policy ARN.
Actual: AssertionError: the listing of both resources did not settle: last read {} — ResourceTagMappingList stays empty for the whole 600 s budget while Network Firewall's own ListTagsForResource reports the tags.

Cause 2 — Expected: rgt.tag_resources(ResourceARNList=[<existing stateful-rulegroup arn>, <that arn + '-absent'>], Tags={'sim2real-team': 'blue'}) → FailedResourcesMap == {<missing arn>: {'StatusCode': 400, 'ErrorCode': 'ResourceNotFoundException', 'ErrorMessage': 'No object with the provided name or resource identifier was found'}} and the existing group tagged.
Actual: AssertionError: FailedResourcesMap named 0 ARN(s); the missing one among them: False, the own one among them: False — the map is empty and the missing ARN is not reported.

## Steps to Reproduce
Cause 1: 1. nfw.create_rule_group(RuleGroupName=<g>, Type='STATEFUL', Capacity=10, RuleGroup={'RulesSource': {'RulesString': 'drop udp 192.0.2.0/24 any -> any 69 (msg:"blocked"; sid:7301; rev:1;)'}}, Tags=[{'Key':'sim2real','Value':<check>},{'Key':'sim2real-run','Value':<run>}]). 2. nfw.create_firewall_policy(FirewallPolicyName=<p>, FirewallPolicy={'StatelessDefaultActions':['aws:forward_to_sfe'],'StatelessFragmentDefaultActions':['aws:forward_to_sfe'],'StatefulRuleGroupReferences':[{'ResourceArn':<group arn>}]}, Tags=<same>). 3. Paginate rgt.get_resources(TagFilters=[{'Key':'sim2real-run','Values':[<run>]}]) — observe an empty ResourceTagMappingList. 4. Repeat with ResourceTypeFilters=['network-firewall:firewall-policy'] — also empty.
Cause 2: 1. Create a tagged stateful rule group and note its ARN. 2. rgt.tag_resources(ResourceARNList=[<arn>, f'{<arn>}-absent'], Tags={'sim2real-team': 'blue'}). 3. Inspect FailedResourcesMap — it is {} instead of naming the '-absent' ARN with StatusCode 400 / ResourceNotFoundException / 'No object with the provided name or resource identifier was found'.
