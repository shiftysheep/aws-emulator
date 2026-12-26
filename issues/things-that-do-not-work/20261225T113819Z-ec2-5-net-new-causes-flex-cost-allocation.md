Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.delete-flex-cost-allocation-policies-bound-at-fifty-ids-rejects-fifty-one ec2.fca-pcx-policy-takes-peering-id-granularity-and-only-data-transfer ec2.flex-cost-allocation-policy-refuses-prefixes-type-outside-its-two-values ec2.tpm-endorsement-key-of-an-instance-without-nitrotpm-rejected ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.delete-flex-cost-allocation-policies-bound-at-fifty-ids-rejects-fifty-one|run#9|AssertionError|assert got == want, f"{len(over)} policy ids gave {got!r}"
Issue-Key: ec2.fca-pcx-policy-takes-peering-id-granularity-and-only-data-transfer|run#21|AssertionError|assert (code, msg) == ("InvalidParameterValue", want), (
Issue-Key: ec2.flex-cost-allocation-policy-refuses-prefixes-type-outside-its-two-values|run#14|AssertionError|assert short == ("InvalidParameterValue", _NOT_ALLOWED), f"PrefixesType 'destination' gave {short!r}"
Issue-Key: ec2.tpm-endorsement-key-of-an-instance-without-nitrotpm-rejected|run#22|AssertionError|assert refused == expected, f"the instance without NitroTPM answered {refused!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: d6b79342021b0963a6f8431c5124b35c616838c3

# ec2: 5 net-new causes — flex-cost-allocation policy refusals carry emulator-invented codes and messages, GetInstanceTpmEkPub misclassifies a non-NitroTPM instance, and an m8i-flex.2xlarge ENA-queue flow never settles

> _Note: this issue was identified against the code base at commit `d6b79342021b0963a6f8431c5124b35c616838c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkingFlexCostAllocationPolicy

## Description
Five distinct net-new root causes in service ec2, none marked ALREADY FILED or OWNED by an open issue in the replay report. Five causes must be closed before submitting.

Cause 1 of 5: DeleteNetworkingFlexCostAllocationPolicies refuses an over-long FcaPolicyIds list with the generic framework ValidationError instead of EC2's InvalidParameterValue list-size refusal.
AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2) — DeleteNetworkingFlexCostAllocationPolicies.FcaPolicyIds targets FlexCostAllocationPolicyIdList, @required, @length min 1 max 50; the operation models no errors (ec2Query carries untyped error codes), so the refusal shape is recorded behavior only. EC2 answers HTTP 400 with error code InvalidParameterValue and the message template "Value (list size <n> exceeds maximum of <limit>) for parameter FcaPolicyIds is invalid." — fixed text apart from <n>, the number of ids in the request, and <limit>, the modeled maximum (50). Nothing is deleted.
Emulator: answers error code ValidationError with the framework's generic constraint prose "1 validation error detected: Value '<n> items' at 'fcaPolicyIds' failed to satisfy constraint: Member must have length less than or equal to 50" — the wrong code class, the wire member name lower-cased, and a message shape EC2 never emits for an ec2Query list bound.
Why: a caller cannot distinguish an over-size batch from any other validation failure, and SDK/CLI error handlers that branch on InvalidParameterValue for EC2 batch bounds see an unrecognised code.
Fix: the DeleteNetworkingFlexCostAllocationPolicies handler's input validation — enforce the FcaPolicyIds @length bound in the operation's own validation and answer EC2's InvalidParameterValue list-size message rather than letting the generic shape-constraint path answer.
Traces: ec2.delete-flex-cost-allocation-policies-bound-at-fifty-ids-rejects-fifty-one.

Cause 2 of 5: CreateNetworkingFlexCostAllocationPolicy's refusal of an unsupported dimension on a pcx policy document is re-worded.
AWS: Smithy — CreateNetworkingFlexCostAllocationPolicy takes NetworkResourceType (@required enum) plus the per-type document members NatFcaPolicyDocument/InstanceFcaPolicyDocument/PcxFcaPolicyDocument; it models no errors, so the refusal text is recorded behavior only. For NetworkResourceType=pcx with a dimension outside the one VPC-peering supports, EC2 answers HTTP 400 InvalidParameterValue with "Value for parameter 'PcxFcaPolicyDocument' is not valid. Reason: Invalid dimension for VPC Peering: '<dimension>'. Allowed: [data-transfer]" — fixed text apart from <dimension>, the rejected value echoed from the request, and the bracketed allowed set.
Emulator: answers the right code but an emulator-authored sentence, "Value for parameter 'PcxFcaPolicyDocument' is not valid. Reason: dimensions data-processing is not valid for network resource type pcx. Valid values are data-transfer" — different Reason prose, the member named as a plural wire field, the allowed set rendered without AWS's bracket form.
Why: the Reason clause is what tells a caller WHICH rule it broke; re-worded text breaks message matching and prints prose no AWS console or SDK ever shows.
Fix: the CreateNetworkingFlexCostAllocationPolicy handler's pcx-document validation — state AWS's Reason clause, echoing the rejected dimension and rendering the allowed set as AWS does.
Traces: ec2.fca-pcx-policy-takes-peering-id-granularity-and-only-data-transfer.

Cause 3 of 5: CreateNetworkingFlexCostAllocationPolicy's refusal of an out-of-set PrefixesType names the wrong parameter and invents a Reason clause.
AWS: recorded behavior only (same operation, no modeled errors). For an InstanceFcaPolicyDocument whose CidrRangeSpecifications.PrefixesType is anything other than source-prefixes or destination-prefixes — a short value, a 64-character value and a 65-character value alike — EC2 answers HTTP 400 InvalidParameterValue with the single FIXED sentence "Value for parameter 'PrefixesType' is not valid. Allowed: source-prefixes, destination-prefixes": the parameter named is PrefixesType itself, the rejected value is NOT echoed, and there is no "Reason:" clause.
Emulator: answers InvalidParameterValue but with "Value for parameter 'InstanceFcaPolicyDocument' is not valid. Reason: prefixesType destination is not valid. Valid values are source-prefixes, destination-prefixes" — it names the enclosing document instead of the offending member, adds a Reason clause AWS does not use, and echoes the rejected value AWS withholds (so an over-long value leaks a 65-character string into the message).
Why: the parameter name in the message is how a client locates the bad member in a nested document; naming the wrapper sends it to the wrong field, and the echoed value makes the message unmatchable.
Fix: the CreateNetworkingFlexCostAllocationPolicy handler's CIDR-range-specification validation — name PrefixesType as the parameter and emit AWS's single fixed sentence for every out-of-set value, whatever its length.
Traces: ec2.flex-cost-allocation-policy-refuses-prefixes-type-outside-its-two-values.

Cause 4 of 5: GetInstanceTpmEkPub on an instance without NitroTPM answers the wrong error code and an invented message.
AWS: Smithy — GetInstanceTpmEkPub takes InstanceId, KeyType and KeyFormat (all @required) and returns KeyValue (@sensitive); it models no errors, so the refusal shape is recorded behavior only. For an instance whose AMI did not enable NitroTPM, EC2 answers HTTP 400 with error code InvalidInstanceType and the FIXED sentence "Instance does not have NitroTPM support" — no variable parts, no instance id — and the instance's TpmSupport stays absent.
Emulator: answers error code InvalidParameterValue with "NitroTPM is not enabled for instance '<instance-id>'" — the wrong code class (an instance-type capability refusal reported as a bad parameter) and a re-worded message that echoes the instance id AWS's text does not name.
Why: InvalidInstanceType tells a caller the capability is absent from the instance's type/AMI configuration, which is a different remediation from a malformed parameter; a client branching on the code retries or reports the wrong thing, and message matching fails.
Fix: the GetInstanceTpmEkPub handler's NitroTPM-support validation — answer InvalidInstanceType with AWS's fixed sentence and interpolate nothing.
Traces: ec2.tpm-endorsement-key-of-an-instance-without-nitrotpm-rejected.

Cause 5 of 5: the m8i-flex.2xlarge per-interface ENA-queue refusal flow never settles — the emulator reaches no verdict inside the check's whole budget.
AWS: recorded behavior only — the check launches an m8i-flex.2xlarge from the Amazon Linux 2023 SSM AMI alias and expects RunInstances/ModifyNetworkInterfaceAttribute to refuse an EnaQueueCount above that type's published per-interface maximum and to accept the maximum, each answered promptly. Every call on the path is a control-plane call AWS answers in well under a second.
Emulator: the check process outlives its entire 60s budget and is killed, so no response is ever asserted. Sibling ENA-queue checks on other instance types in the same suite do answer (they fail on assertions, not on time), so the stall is specific to this path rather than to the harness. Hypothesis: a launch or a describe on this instance type never settles, so the check's wait loop never completes.
Why: a client calling the same sequence hangs instead of receiving either the refusal or the accepted launch; a stall is indistinguishable from a lost request and no timeout tuning on the client side recovers a response.
Fix: the RunInstances / ModifyNetworkInterfaceAttribute ENA-queue path and the instance-state settling it depends on for m8i-flex.2xlarge — make the call answer (refuse or accept) without waiting on a state that never arrives.
Traces: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (bootstrap_signal false, 2404/3271 checks passed overall). Per-service line: ec2 1493/2004 (75%) 511 failed — 506 of those are marked ALREADY FILED or OWNED by an open issue and are skipped; the five below are not.

Cause 1 — ec2.delete-flex-cost-allocation-policies-bound-at-fifty-ids-rejects-fifty-one:
  expected ('InvalidParameterValue', 'Value (list size 51 exceeds maximum of 50) for parameter FcaPolicyIds is invalid.')
  got      ('ValidationError', "1 validation error detected: Value '51 items' at 'fcaPolicyIds' failed to satisfy constraint: Member must have length less than or equal to 50")
  (51 and 50 are the request's id count and the modeled maximum; they are the message's only variable parts.)

Cause 2 — ec2.fca-pcx-policy-takes-peering-id-granularity-and-only-data-transfer:
  expected ('InvalidParameterValue', "Value for parameter 'PcxFcaPolicyDocument' is not valid. Reason: Invalid dimension for VPC Peering: 'data-processing'. Allowed: [data-transfer]")
  got      ('InvalidParameterValue', "Value for parameter 'PcxFcaPolicyDocument' is not valid. Reason: dimensions data-processing is not valid for network resource type pcx. Valid values are data-transfer")
  (request: NetworkResourceType='pcx', PcxFcaPolicyDocument={'ReportingGranularity': ['peering-id'], 'Dimensions': ['data-processing']}.)

Cause 3 — ec2.flex-cost-allocation-policy-refuses-prefixes-type-outside-its-two-values:
  expected ('InvalidParameterValue', "Value for parameter 'PrefixesType' is not valid. Allowed: source-prefixes, destination-prefixes") for PrefixesType='destination', for a 64-character value and for a 65-character value alike
  got      ('InvalidParameterValue', "Value for parameter 'InstanceFcaPolicyDocument' is not valid. Reason: prefixesType destination is not valid. Valid values are source-prefixes, destination-prefixes")

Cause 4 — ec2.tpm-endorsement-key-of-an-instance-without-nitrotpm-rejected:
  expected ('InvalidInstanceType', 'Instance does not have NitroTPM support')
  got      ('InvalidParameterValue', "NitroTPM is not enabled for instance 'i-0117614e02475a504'")
  (the instance id is a per-run value; AWS's message names none. The NitroTPM-enabled twin in the same check WAS served a DER endorsement key, so only the negative path diverges.)

Cause 5 — ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected:
  Error: the check timed out: its process outlived its 60s budget and was killed
  (check constants: _TYPE = "m8i-flex.2xlarge", _IMAGE = "resolve:ssm:/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64". No response was recorded, so there is no status or code to quote; the divergence is that none arrived.)

Model evidence (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json):
  DeleteNetworkingFlexCostAllocationPolicies — FcaPolicyIds -> FlexCostAllocationPolicyIdList, required, length {min: 1, max: 50}; errors: [].
  CreateNetworkingFlexCostAllocationPolicy — NetworkResourceType required enum, NatFcaPolicyDocument/InstanceFcaPolicyDocument/PcxFcaPolicyDocument; errors: [].
  GetInstanceTpmEkPub — InstanceId/KeyType/KeyFormat required, KeyValue sensitive; errors: [].

Related but not covering: open 20261224T112456Z-ec2-networking-flex-cost-allocation-policy-versions-do.md (policy versions do not track document updates) and open 20261225T004945Z-ec2-2-net-new-causes-a-flex-cost.md (a policy never reads back through DescribeNetworkingFlexCostAllocationPolicies, plus an ENA-queue launch/read cause) concern read-back and versioning, not these refusal codes and messages; no open issue names GetInstanceTpmEkPub or the m8i-flex.2xlarge stall.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite simparity-behavioral-aws-v1 and read the ec2 section.
3. Cause 1: create 50 flex-cost-allocation policies, then call DeleteNetworkingFlexCostAllocationPolicies with those 50 ids plus one more (51 total). Expect HTTP 400 InvalidParameterValue 'Value (list size 51 exceeds maximum of 50) for parameter FcaPolicyIds is invalid.' and all 50 policies still described; observe ValidationError with the generic '1 validation error detected: ...' prose.
4. Cause 2: CreateNetworkingFlexCostAllocationPolicy with NetworkResourceType='pcx' and PcxFcaPolicyDocument={'ReportingGranularity':['peering-id'],'Dimensions':['data-processing']}. Expect InvalidParameterValue with the "Reason: Invalid dimension for VPC Peering: '<dimension>'. Allowed: [data-transfer]" clause; observe the re-worded Reason clause.
5. Cause 3: CreateNetworkingFlexCostAllocationPolicy with an InstanceFcaPolicyDocument whose CidrRangeSpecifications.PrefixesType is 'destination' (repeat with a 64- and a 65-character value). Expect InvalidParameterValue "Value for parameter 'PrefixesType' is not valid. Allowed: source-prefixes, destination-prefixes" each time; observe the message naming InstanceFcaPolicyDocument and echoing the rejected value.
6. Cause 4: launch one instance from a NitroTPM-enabled AMI and one from a plain AMI, then call GetInstanceTpmEkPub on each. The NitroTPM instance is served a DER key; for the plain instance expect HTTP 400 InvalidInstanceType 'Instance does not have NitroTPM support' and TpmSupport still absent; observe InvalidParameterValue with the id-echoing sentence.
7. Cause 5: launch an m8i-flex.2xlarge from the AL2023 SSM AMI alias and request an EnaQueueCount above that type's published per-interface maximum, then the maximum itself. Expect each call to be answered (refused, then accepted) promptly; observe that the sequence never completes inside a 60s budget.
