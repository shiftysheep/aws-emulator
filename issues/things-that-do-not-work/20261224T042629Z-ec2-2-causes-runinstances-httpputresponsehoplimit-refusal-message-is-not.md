Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.run-instances-metadata-hop-limit-out-of-range-rejected ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.run-instances-metadata-hop-limit-out-of-range-rejected|run#15|AssertionError|assert got == ("InvalidParameterValue",
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 8818c36c7c7ca3c25bd0ffe728772382d4e2ac29

# 2 causes: RunInstances HttpPutResponseHopLimit refusal message is not AWS's wording, and the m8i-flex.2xlarge ENA-queue launch flow never settles inside the check budget

> _Note: this issue was identified against the code base at commit `8818c36c7c7ca3c25bd0ffe728772382d4e2ac29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Two net-new root causes on EC2 instance launch, both grounded in failing behavioral checks that the replay report does not mark ALREADY FILED or OWNED. They are numbered below and a fixer must close BOTH before submitting.

Cause 1 of 2: RunInstances refuses an out-of-range MetadataOptions.HttpPutResponseHopLimit with the right code but the wrong message text.
AWS: Smithy (com.amazonaws.ec2#InstanceMetadataOptionsRequest, member HttpPutResponseHopLimit, target Integer) documents "The maximum number of hops that the metadata token can travel. Possible values: Integers from 1 to 64" — the bound is prose, not a @range trait, so the handler must enforce it. The recorded refusal for a value outside 1-64 is HTTP 400, error code InvalidParameterValue, message "A value of '<hops>' is not valid for HttpPutResponseHopLimit. Specify a value between 1 and 64 and try again." The fixed text of that template is "A value of '" ... "' is not valid for HttpPutResponseHopLimit. Specify a value between 1 and 64 and try again."; the only variable part is <hops>, the value taken verbatim from the request (the check exercises both 65 and 0, so both ends of the range must produce the same template with their own value). The refusal must launch nothing.
Emulator: the code is right but the message is the emulator's own phrasing: RunInstances with HttpPutResponseHopLimit=65 answered ('InvalidParameterValue', 'Value (65) for parameter HttpPutResponseHopLimit is invalid. Expecting 1-64.'). The same wording is presumably used for 0.
Why: a client that matches on the refusal text (operator runbooks, CDK/Terraform error surfacing, log scrapers, and tests that assert the documented sentence) does not recognise the refusal; the sentence it is given names no actionable remedy in AWS's words and the limit is formatted differently ("Expecting 1-64" vs "Specify a value between 1 and 64 and try again").
Fix: the RunInstances handler's MetadataOptions validation — the message template it emits for an HttpPutResponseHopLimit outside 1..=64, in the EC2 service crate's run_instances operation/validation module.
Traces: ec2.run-instances-metadata-hop-limit-out-of-range-rejected.

Cause 2 of 2: the m8i-flex.2xlarge ENA-queue launch/termination flow never settles, so the check is killed at its 60 s budget instead of answering.
AWS: recorded behavior only (the per-interface ENA queue maxima are published, not modelled). Against AWS this flow completes well inside the 60 s budget: DescribeInstanceTypes reports NetworkCards[0].MaximumEnaQueueCountPerInterface = 4 for m8i-flex.2xlarge; RunInstances with NetworkInterfaces[0].EnaQueueCount = 8 is refused with HTTP 400 InvalidParameterValue and the message "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4" (fixed text; the network card index and the maximum are taken from the request and the instance type's published limits) and leaves no instance; the launch at the maximum (4) is accepted, DescribeInstances becomes readable and reports the primary attachment with EnaQueueCount = 4, and TerminateInstances drives that instance to state 'terminated'.
Emulator: the check process outlived its 60 s budget and was killed — the replay reports "the check timed out: its process outlived its 60s budget and was killed", with no response to compare. The flow therefore never reaches a terminal answer. Hypothesis: one of the bounded polls in that flow never settles — DescribeInstances never returning the launched instance with a DeviceIndex 0 attachment, or the instance never leaving a non-terminated state after TerminateInstances — because each of those is polled on a timer rather than asserted once.
Why: a client driving the documented launch/read-back/terminate sequence for a flexible-ENA-queue instance type hangs instead of getting an answer; waiters never complete and nothing tells the caller the state will not arrive.
Fix: whichever settles the state this flow waits on in the EC2 service crate — the run_instances handler's recording of the primary network-interface attachment (so DescribeInstances exposes it) and/or the terminate_instances handler and the instance state machine that must reach 'terminated'. Related but NOT covering this check: the open issue 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md owns the sibling ENA-queue checks; this one fails on a timeout, not on that issue's replay key.
Traces: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Cause 1 — check ec2.run-instances-metadata-hop-limit-out-of-range-rejected [mismatch]:
  expected: ('InvalidParameterValue', "A value of '65' is not valid for HttpPutResponseHopLimit. Specify a value between 1 and 64 and try again.")
  actual:   ('InvalidParameterValue', 'Value (65) for parameter HttpPutResponseHopLimit is invalid. Expecting 1-64.')
  assertion: AssertionError: RunInstances with HttpPutResponseHopLimit=65 answered ('InvalidParameterValue', 'Value (65) for parameter HttpPutResponseHopLimit is invalid. Expecting 1-64.')
  (the check also exercises hops=0 and the DryRun positive controls at 1 and 64, which answered DryRunOperation)
  model citation: Smithy InstanceMetadataOptionsRequest.HttpPutResponseHopLimit — "Possible values: Integers from 1 to 64".

Cause 2 — check ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected [mismatch]:
  expected: the whole flow answers inside the budget — the 8-queue launch refused InvalidParameterValue "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4" with no instance left behind, the 4-queue launch readable with Attachment.EnaQueueCount = 4, and the instance terminable.
  actual:   "Error: the check timed out: its process outlived its 60s budget and was killed" — no response at all.

## Steps to Reproduce
Cause 1:
1. CreateVpc 10.73.0.0/16 and CreateSubnet 10.73.1.0/24 in a zone that offers the instance type.
2. RunInstances(DryRun=True, MetadataOptions={HttpPutResponseHopLimit: 1}) and again with 64 — both must answer DryRunOperation (they do).
3. RunInstances(ImageId=..., InstanceType=..., MinCount=1, MaxCount=1, SubnetId=..., MetadataOptions={HttpPutResponseHopLimit: 65}).
4. Observe code InvalidParameterValue but message 'Value (65) for parameter HttpPutResponseHopLimit is invalid. Expecting 1-64.' instead of "A value of '65' is not valid for HttpPutResponseHopLimit. Specify a value between 1 and 64 and try again.". Repeat with 0.
5. DescribeInstances filtered on the run's tag must list no instance.

Cause 2:
1. DescribeInstanceTypes(InstanceTypes=['m8i-flex.2xlarge']) and read NetworkCards[0].MaximumEnaQueueCountPerInterface (4).
2. CreateSecurityGroup in a subnet of a zone offering the type.
3. RunInstances with NetworkInterfaces[0]={DeviceIndex:0, SubnetId:..., Groups:[sg], EnaQueueCount: 8} — expect the InvalidParameterValue refusal and no instance.
4. RunInstances with EnaQueueCount: 4 — then poll DescribeInstances for the DeviceIndex 0 attachment and read EnaQueueCount.
5. TerminateInstances and poll DescribeInstances until State.Name == 'terminated'.
6. Observe the sequence never reaches an answer inside a 60 s budget.
