Issue-Source: trace-sweep-divergence
Issue-Trace: create-function-timeout-ceiling-standard-and-managed-instances
Issue-Step: teardown#30
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-function-timeout-ceiling-standard-and-managed-instances lam-err-capacity-provider-duplicate-create lambda-capacity-provider-propagated-tag-key-length-bound lambda-capacity-provider-scaling-value-precision-round-trip list-capacity-providers-state-filter-enum-values
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: ec2|DeleteSecurityGroup|2xx->4xx|status
Issue-Key: ec2|DeleteSubnet|2xx->4xx|status
Issue-Key: ec2|DeleteVpc|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 828ec297093f83c93e4c484249a94c6234ea0655

# ec2: the security group, subnet and VPC a Lambda capacity-provider scenario created cannot be deleted (3 causes)

> _Note: this issue was identified against the code base at commit `828ec297093f83c93e4c484249a94c6234ea0655`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteSecurityGroup

## Description
Three net-new causes from the wire replay of trace set simparity-wire-aws-v1, all under the `ec2` service token, none marked ALREADY FILED (empty stub_path) and none OWNED (empty owned_by) by the replay report. They share one fault: after a Lambda Managed-Instances capacity provider has been created in (and deleted from) a caller-created VPC, EC2 refuses every delete of the networking the scenario built — the security group, then the subnet, then the VPC — with HTTP 400 where AWS answers HTTP 200 to each. Each of the three operations is its own divergence cluster and its own cause; a fixer must close ALL THREE before submitting. Every one of the three clusters is reproduced by five independent fixtures (the five Lambda capacity-provider scenarios), so this is the ordinary teardown of that estate and not one recording's accident.

Cause 1 of 3: DeleteSecurityGroup refuses the caller-created group of the scenario's VPC.
AWS:      recorded behavior only for the status (the EC2 Query model declares no operation-specific errors for DeleteSecurityGroup, so the model states nothing about this path). Smithy: ec2 DeleteSecurityGroup, output DeleteSecurityGroupResult{Return, GroupId}, success HTTP 200; its documentation says the delete fails with DependencyViolation only when the group "is associated with an instance or network interface, is referenced by another security group in the same VPC, or has a VPC association". Recorded behavior: at the end of each capacity-provider fixture — after the Lambda capacity provider that was configured with this subnet and this security group has been deleted — DeleteSecurityGroup on that group answers HTTP 200 with Return=true, because nothing holds the group any more.
Emulator: HTTP 400 for the same request. The status line is the whole recorded divergence (detail: "status: expected 200, got 400"); the replay report carries no body for this cluster, so the error code and message are not quotable from it. Hypothesis (label it as such, it is not asserted by the model or the recording): the only 400 the implemented handler can produce for a group that exists is its DependencyViolation branch, guarded by `security_group_dependencies(&group_id)` (services/service-com-amazonaws-ec2-amazonec2/src/ops/delete_security_group.rs lines 188-192), i.e. a hold registered for the capacity provider's network interface that is never released when the provider is deleted; the other candidate is the InvalidGroup.NotFound branch at line 167.
Why:      a client cannot tear down the networking it created. Every scripted cleanup, CloudFormation-style deleter or test harness that creates a VPC/subnet/security group, runs a Managed-Instances function in it and then deletes its resources fails at the first delete and leaves the whole estate behind; on a long-lived emulator those leaks accumulate until the account's VPC/security-group limits refuse new scenarios.
Fix:      whatever registers the Lambda capacity provider's hold on EC2 networking must drop it when the provider is deleted — i.e. the capacity-provider teardown path and the EC2 security-group dependency bookkeeping it writes into (`ComAmazonawsEc2Amazonec2State::security_group_dependencies`), read by the DeleteSecurityGroup handler's dependency check. If instead the group is being reported absent, the defect is in the create/record path that stored it. Either way the delete of a group no live resource references must answer 200 Return=true.
Traces:   create-function-timeout-ceiling-standard-and-managed-instances#teardown#30, and the same cluster in lam-err-capacity-provider-duplicate-create#teardown#13, lambda-capacity-provider-propagated-tag-key-length-bound#teardown#14, lambda-capacity-provider-scaling-value-precision-round-trip#teardown#15, list-capacity-providers-state-filter-enum-values#teardown#18.

Cause 2 of 3: DeleteSubnet refuses the caller-created subnet of the same VPC.
AWS:      recorded behavior only for the status; Smithy: ec2 DeleteSubnet, empty output, success HTTP 200, documented to require that all instances in the subnet be terminated first. Recorded behavior: after the capacity provider is gone, DeleteSubnet on the scenario's subnet answers HTTP 200.
Emulator: HTTP 400 for the same request (detail: "status: expected 200, got 400"); again status-only, with no body in the replay report. Hypothesis: the `subnet_dependencies` refusal in services/service-com-amazonaws-ec2-amazonec2/src/ops/delete_subnet.rs lines 173-182 ("The subnet '<subnet-id>' has dependencies and cannot be deleted."), i.e. a network interface the deleted capacity provider left registered in the subnet.
Why:      same as cause 1 — the subnet is unreleasable, so the VPC it belongs to can never be emptied and the caller's address space is permanently consumed.
Fix:      the same release path as cause 1, for the subnet-side dependency set the DeleteSubnet handler consults.
Traces:   create-function-timeout-ceiling-standard-and-managed-instances#teardown#31, plus lam-err-capacity-provider-duplicate-create#teardown#14, lambda-capacity-provider-propagated-tag-key-length-bound#teardown#15, lambda-capacity-provider-scaling-value-precision-round-trip#teardown#16, list-capacity-providers-state-filter-enum-values#teardown#19.

Cause 3 of 3: DeleteVpc refuses the caller-created VPC.
AWS:      recorded behavior only for the status; Smithy: ec2 DeleteVpc, empty output, success HTTP 200 — and "when you delete the VPC, it deletes the default security group", so the VPC's own default group is not a dependency. Recorded behavior: after the group and subnet above are deleted, DeleteVpc answers HTTP 200.
Emulator: HTTP 400 for the same request (detail: "status: expected 200, got 400"). This cause is downstream of causes 1 and 2 in the recorded order (a VPC that still holds a subnet and a non-default security group is legitimately a DependencyViolation), but it is a distinct cluster and must be re-verified once they are fixed: the delete of a VPC whose only remaining member is its default security group must answer 200.
Why:      the scenario's VPC survives its own teardown, so the next run of the same scenario builds another one; CIDR and VPC-per-Region limits are exhausted by repeated replays.
Fix:      the DeleteVpc handler's dependency check and the state that feeds it, after the releases in causes 1 and 2 are in place.
Traces:   create-function-timeout-ceiling-standard-and-managed-instances#teardown#32, plus lam-err-capacity-provider-duplicate-create#teardown#15, lambda-capacity-provider-propagated-tag-key-length-bound#teardown#16, lambda-capacity-provider-scaling-value-precision-round-trip#teardown#17, list-capacity-providers-state-filter-enum-values#teardown#20.

Related: the open issue 20261227T195714Z-ec2-lambda-createcapacityprovider-refuses-a-deleted-subnet-with.md concerns the WORDING of CreateCapacityProvider's refusal of an already-deleted subnet, not the EC2 deletes themselves; it does not cover these clusters and the replay report does not mark them owned by it.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 342 fixtures, 3501 steps, 3453 passed, 48 mismatched, 0 errored, 0 blocked, score 98.6%, emulator_up=true, bootstrap_signal=false, 24 divergence clusters. ec2 is reported bootstrapped (get_bootstrap_status pending list is empty).

Cause 1 — fixture create-function-timeout-ceiling-standard-and-managed-instances, step teardown#30, operation DeleteSecurityGroup, verdict mismatch:
  divergence_key service=ec2|DeleteSecurityGroup|status=200->400|keys=status
  expected_status 200, actual_status 400, detail: "status: expected 200, got 400".
  affected_count 5: create-function-timeout-ceiling-standard-and-managed-instances#teardown#30, lam-err-capacity-provider-duplicate-create#teardown#13, lambda-capacity-provider-propagated-tag-key-length-bound#teardown#14, lambda-capacity-provider-scaling-value-precision-round-trip#teardown#15, list-capacity-providers-state-filter-enum-values#teardown#18.

Cause 2 — fixture create-function-timeout-ceiling-standard-and-managed-instances, step teardown#31, operation DeleteSubnet, verdict mismatch:
  divergence_key service=ec2|DeleteSubnet|status=200->400|keys=status
  expected_status 200, actual_status 400, detail: "status: expected 200, got 400". affected_count 5 (the same five fixtures, steps teardown#31/14/15/16/19).

Cause 3 — fixture create-function-timeout-ceiling-standard-and-managed-instances, step teardown#32, operation DeleteVpc, verdict mismatch:
  divergence_key service=ec2|DeleteVpc|status=200->400|keys=status
  expected_status 200, actual_status 400, detail: "status: expected 200, got 400". affected_count 5 (the same five fixtures, steps teardown#32/15/16/17/20).

The replay report records only the status for all three clusters, so the emulator's error code and message are NOT quoted above: no body keys were compared. Code consulted for the fix pointer (not a requirement, and not evidence of which branch fired): services/service-com-amazonaws-ec2-amazonec2/src/ops/delete_security_group.rs lines 167-192 and src/ops/delete_subnet.rs lines 166-182. Model consulted: services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json.

Resource ids, the account, the Region and the generated resource names in these fixtures are per-run values and are not part of the requirement; the requirement is that each of the three deletes answers HTTP 200 once nothing live references the resource.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Run any of the five Lambda capacity-provider fixtures, e.g. create-function-timeout-ceiling-standard-and-managed-instances: it creates a VPC, a subnet and a security group with EC2, creates a Lambda capacity provider bound to that subnet and security group, then deletes the capacity provider in teardown.
3. Cause 1 (step teardown#30): call ec2 DeleteSecurityGroup on the group the scenario created. Observe HTTP 400; the recording answers HTTP 200 with Return=true. Capture the response body to see which refusal the emulator serves — the replay report does not carry it.
4. Cause 2 (step teardown#31): call ec2 DeleteSubnet on the scenario's subnet. Observe HTTP 400; the recording answers HTTP 200.
5. Cause 3 (step teardown#32): call ec2 DeleteVpc on the scenario's VPC. Observe HTTP 400; the recording answers HTTP 200.
6. Re-replay create-function-timeout-ceiling-standard-and-managed-instances#teardown#30, #teardown#31 and #teardown#32, plus the same three clusters in lam-err-capacity-provider-duplicate-create, lambda-capacity-provider-propagated-tag-key-length-bound, lambda-capacity-provider-scaling-value-precision-round-trip and list-capacity-providers-state-filter-enum-values; all three must pass.
