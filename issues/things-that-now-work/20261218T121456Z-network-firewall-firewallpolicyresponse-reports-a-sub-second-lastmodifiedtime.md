Issue-Source: trace-sweep-divergence
Issue-Trace: network-firewall-firewall-policy-managed-stateful-reference
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: network-firewall-firewall-policy-managed-stateful-reference
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Key: network-firewall|CreateFirewallPolicy|2xx->2xx|$.FirewallPolicyResponse.ConsumedStatefulRuleCapacity
Issue-Key: network-firewall|CreateFirewallPolicy|2xx->2xx|$.FirewallPolicyResponse.LastModifiedTime
Issue-Key: network-firewall|DescribeFirewallPolicy|2xx->2xx|$.FirewallPolicyResponse.ConsumedStatefulRuleCapacity
Issue-Key: network-firewall|DescribeFirewallPolicy|2xx->2xx|$.FirewallPolicyResponse.LastModifiedTime
Issue-Key: network-firewall|DeleteFirewallPolicy|2xx->2xx|$.FirewallPolicyResponse.ConsumedStatefulRuleCapacity
Issue-Key: network-firewall|DeleteFirewallPolicy|2xx->2xx|$.FirewallPolicyResponse.LastModifiedTime
Issue-Key: network-firewall|DeleteFirewallPolicy|2xx->2xx|$.FirewallPolicyResponse.Tags[*]
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: 15c3959eefcab857af591a807fa272b245d96486

# network-firewall: FirewallPolicyResponse reports a sub-second LastModifiedTime, a flat managed-reference capacity, and Tags on delete

> _Note: this issue was identified against the code base at commit `15c3959eefcab857af591a807fa272b245d96486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFirewallPolicy

## Description
Every V1 firewall-policy operation that projects a FirewallPolicyResponse for a policy referencing an Amazon Web Services published (managed) stateful rule group returns the same three response defects: LastModifiedTime is emitted as the emulator's raw process clock with a sub-second fraction, ConsumedStatefulRuleCapacity is a flat constant instead of the referenced rule group's own capacity, and DeleteFirewallPolicy additionally echoes the deleted policy's Tags. 3 net-new causes, all in the network-firewall service, spanning Create/Describe/DeleteFirewallPolicy. (The open issue 20261217T020654Z-network-firewall-firewallpolicyv2response-is-built-from-the-v1.md covers the SAME symptoms on the V2 FirewallPolicyV2Response projection only — it asserts the V1 FirewallPolicyResponse replays clean, and the replay keys below report owned_by empty for all three clusters, so it does not cover these.)

Cause 1 of 3 — CreateFirewallPolicy reports a flat 1000-unit ConsumedStatefulRuleCapacity and a sub-second LastModifiedTime (fixture network-firewall-firewall-policy-managed-stateful-reference, step task#3).
AWS: Smithy: CreateFirewallPolicy output carries FirewallPolicyResponse @required. Its ConsumedStatefulRuleCapacity targets RuleCapacity (integer) — "The number of capacity units currently consumed by the policy's stateful rules" — and CreateRuleGroupRequest$Capacity documents the reservation: "When you reference a rule group from a firewall policy, Network Firewall reserves this capacity for the rule group." So the member is the sum of the capacities of the rule groups the policy actually references, i.e. for a single managed stateful reference it is THAT rule group's published capacity, which differs per published rule group (the fixture binds it from the referenced rule group's own metadata and asserts the policy reports the same number). LastModifiedTime targets LastUpdateTime (timestamp) — "The last time that the firewall policy was changed" — and on this service's awsJson wire form is an epoch-seconds timestamp at whole-second resolution; the recording asserts that form, not the instant.
Emulator: answers 200 but reports ConsumedStatefulRuleCapacity as a single hardcoded constant for every published rule group regardless of which one the policy references, and LastModifiedTime as an unrounded epoch reading carrying a microsecond fraction, which does not match the recorded timestamp form. Hypothesis: the published-rule-group catalog gives every row one capacity constant (MANAGED_RULE_GROUP_CAPACITY) rather than the capacity Amazon Web Services publishes for that row, and the record's instant is serialized straight from the stored SystemTime including its sub-second part.
Why: a client that sizes a firewall policy against the stateful capacity limit, or that reconciles a policy's consumed capacity with the capacity of the rule groups it references, reads a number that does not follow from the policy's own references — a policy that references a small managed group looks as if it had reserved the maximum, and one that references a larger one looks under-reserved. A client parsing LastModifiedTime against the modeled timestamp sees a precision AWS never emits and cannot compare it with timestamps from other members.
Fix: the FirewallPolicyResponse projection and the published-rule-group capacity lookup it consumes (the service's state projection: consumed_policy_capacity / the managed-rule-group catalog, and the timestamp rendering used by that projection).
Traces: network-firewall-firewall-policy-managed-stateful-reference#task#3.

Cause 2 of 3 — DescribeFirewallPolicy reports the same two wrong members (fixture network-firewall-firewall-policy-managed-stateful-reference, step task#4).
AWS: Smithy: DescribeFirewallPolicy output carries UpdateToken @required, FirewallPolicyResponse @required and FirewallPolicy. The described policy must report the same consumed stateful capacity its references reserve and the same whole-second LastModifiedTime form as the create response.
Emulator: 200 with ConsumedStatefulRuleCapacity at the same flat constant and LastModifiedTime again carrying a sub-second fraction.
Why: read-back validation of a policy — the usual way an IaC tool or an operator confirms what was created — reports a reserved capacity that does not match the referenced rule group, so capacity reconciliation against AWS fails.
Fix: the same shared FirewallPolicyResponse projection, reached from the DescribeFirewallPolicy handler.
Traces: network-firewall-firewall-policy-managed-stateful-reference#task#4.

Cause 3 of 3 — DeleteFirewallPolicy returns the deleted policy's Tags, which AWS omits, alongside the same capacity and timestamp defects (fixture network-firewall-firewall-policy-managed-stateful-reference, step task#7).
AWS: Smithy: DeleteFirewallPolicy output carries FirewallPolicyResponse @required and nothing else; FirewallPolicyResponse.Tags is an optional TagList (length 1..200). Recorded behavior only: the delete response for a tagged firewall policy carries no Tags member at all — the delete response reports the policy's identity and status, not its tag set.
Emulator: 200 with $.FirewallPolicyResponse.Tags populated from the deleted policy's tag set (extra, expected absent), plus the same flat ConsumedStatefulRuleCapacity and sub-second LastModifiedTime.
Why: a client that diffs a delete response against a describe response, or that treats the presence of Tags in the delete response as evidence that tags are still held, reads state from the emulator that AWS does not report on this operation.
Fix: the DeleteFirewallPolicy handler's response projection, which must not populate Tags.
Traces: network-firewall-firewall-policy-managed-stateful-reference#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (score 83.5%, 27 mismatched steps). All three clusters report stub_path empty and owned_by empty, so none is already filed.

Cause 1 — network-firewall-firewall-policy-managed-stateful-reference#task#3, CreateFirewallPolicy, status 200 vs 200:
  $.FirewallPolicyResponse.ConsumedStatefulRuleCapacity: type_mismatch (expected the capacity bound from the referenced managed rule group, got 1000)
  $.FirewallPolicyResponse.LastModifiedTime: value_mismatch (expected a shaped timestamp, got 1797595788.4344535)

Cause 2 — network-firewall-firewall-policy-managed-stateful-reference#task#4, DescribeFirewallPolicy, status 200 vs 200: same two keys; LastModifiedTime got 1797595788.4344535.

Cause 3 — network-firewall-firewall-policy-managed-stateful-reference#task#7, DeleteFirewallPolicy, status 200 vs 200:
  $.FirewallPolicyResponse.ConsumedStatefulRuleCapacity: type_mismatch (got 1000)
  $.FirewallPolicyResponse.LastModifiedTime: value_mismatch (got 1797595788.4711366)
  $.FirewallPolicyResponse.Tags[0]: extra (expected None, got {'Key': 'sim2real', 'Value': 'managed-rule-group-reference'})

In the checkout, services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/src/state/managed_rule_groups.rs declares MANAGED_RULE_GROUP_CAPACITY = 1_000 and ManagedRuleGroup::capacity() returns it for every one of the catalog's 45 rows; src/state.rs consumed_policy_capacity() adds entry.capacity() into the stateful total, and FirewallPolicyRecord's projection sets last_modified_time from as_date_time(self.last_modified_time), which preserves the stored sub-second nanoseconds.

(The epoch numbers and the tag key/value above are that run's clock reading and the fixture's own request values. The requirements are: the capacity the referenced rule group reserves, a whole-second epoch timestamp form, and no Tags member on the delete response.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture network-firewall-firewall-policy-managed-stateful-reference, which creates a firewall policy whose StatefulRuleGroupReferences name an AWS-published (aws-managed) stateful rule group.
3. Cause 1: step task#3 (CreateFirewallPolicy) — inspect $.FirewallPolicyResponse.ConsumedStatefulRuleCapacity (a flat 1000 for any published reference) and $.FirewallPolicyResponse.LastModifiedTime (an epoch value with a sub-second fraction).
4. Cause 2: step task#4 (DescribeFirewallPolicy) — the same two members are reported the same way on read-back.
5. Cause 3: step task#7 (DeleteFirewallPolicy) on the tagged policy — the response carries $.FirewallPolicyResponse.Tags, which the recording omits, plus the same capacity and timestamp divergences.
