Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer
Issue-Key: ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer|_wait_prefix_list_stable#5|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: b188f4a1b0954c29a40a760987f25eefe41e28f9

# ec2__ssm: the managed-prefix-list / Reachability-Analyzer security-group resolution flow reaches no verdict — the check is killed at its 60 s budget with nothing graded

> _Note: this issue was identified against the code base at commit `b188f4a1b0954c29a40a760987f25eefe41e28f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeNetworkInsightsAnalyses

## Description
Cause 1 of 1, grounded in the failing check ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer, which the replay reports as `[mismatch] … Error: Check timed out after 60.0s`.

AWS: the flow walks three parts over one VPC, and every state it waits on settles on AWS.
  • Managed prefix lists: Smithy — PrefixList$State targets com.amazonaws.ec2#PrefixListState (`create-in-progress | create-complete | create-failed | modify-in-progress | modify-complete | modify-failed | restore-* | delete-*`). CreateManagedPrefixList settles at `create-complete` with Version 1; ModifyManagedPrefixList answers `modify-in-progress` immediately and then settles at `modify-complete` with Version incremented by one per edit (1 -> 2 on the removal, 2 -> 3 on the re-add), and GetManagedPrefixListEntries reflects the current membership. A security-group rule sourced from a prefix list follows the LIST's current membership without the rule itself being touched, so removing the client's /32 blocks it and re-adding it admits it again.
  • Reachability Analyzer: Smithy — NetworkInsightsAnalysis$Status targets com.amazonaws.ec2#AnalysisStatus (`running | succeeded | failed`). StartNetworkInsightsAnalysis on a tcp path to the server ENI's port reaches Status `succeeded`; with no admitting rule it reports NetworkPathFound=false and carries an Explanation naming the server's security group with ExplanationCode `ENI_SG_RULES_MISMATCH` (DirectionIn=true); after one admitting CIDR rule is authorized, a re-analysis of the SAME path flips to NetworkPathFound=true.
  • The packet half is recorded behavior only: a deny-by-default security group DROPS the probe silently (the guest's curl exits 28, "Operation timeout", never 7) and the server logs no completed request, and the analyzer's verdict agrees with the real TCP attempt in every part. Ids, CIDRs, nonces and versions from any one run fill the template; the requirements are the state values, the version arithmetic, the ExplanationCode and the verdict flip.
Emulator: none of that is observable. The check's process is killed at its 60 s replay budget while still polling, so not a single assertion is reached and there is no response body, status or error code to diff. The check's waits are 2–3 s-interval polls against internal deadlines far larger than the budget (120 s for a prefix list to leave `*-in-progress`, 240 s for an analysis to reach a terminal status, 420 s for the ssm/ssmmessages/ec2messages interface endpoints to become `available`, plus the in-guest Run Command legs), so any predicate that never becomes true is indistinguishable from a hang: candidates are the three interface endpoints never reaching `available`, the prefix list never leaving `create-in-progress`/`modify-in-progress`, the analysis never leaving `running`, or the guests' Run Command probes never returning. Hypothesis: one of those clock-owed transitions is never scheduled (or is scheduled past any practical poll), so every read keeps answering 200 with an unsettled value.
Why: a client that resolves "can this ENI reach that ENI on this port" the way AWS clients do — edit a managed prefix list, then ask Reachability Analyzer, then confirm with a real packet — blocks forever with no error. Prefix-list-sourced security-group rules cannot be validated, the analyzer's blocked-vs-found verdict and its ENI_SG_RULES_MISMATCH explanation are never produced, and no refusal is emitted to branch on.
Fix: the state machines these reads project and the transitions that feed them — the managed-prefix-list state/version writer behind CreateManagedPrefixList/ModifyManagedPrefixList and its projection in DescribeManagedPrefixLists/GetManagedPrefixListEntries; the network-insights analysis state machine behind StartNetworkInsightsAnalysis and its projection (Status, NetworkPathFound, Explanations/ExplanationCode) in DescribeNetworkInsightsAnalyses; and the interface-VPC-endpoint `available` transition and in-guest Run Command path the flow's build waits on.
Traces: ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer.

Related but not covering (named per instruction): open issue 20261231T130414Z-ec2-ssm-ec2-cross-vpc-connections-arrive-with-peer-address.md lists this check id in its Issue-Trace-Ids and mentions the flow only in a closing note, and its replay key for the check (`…|_inv#5|Timeout|return ssm.get_command_invocation(...)`) is a different key from this replay's harness-level timeout, which is why the report does not mark this check OWNED. The ec2__ssm 60 s-budget issues 20261219T195849Z, 20261221T090158Z, 20261223T025706Z and 20261231T142907Z cover other scenarios (guest/inventory, source-group, NACL-vs-SG) and carry none of this check's keys.

## Evidence
Failing check, exactly as the suite report lists it under `### ec2__ssm`:

- [mismatch] ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer
  Error: Check timed out after 60.0s

Expected (AWS):
  • part 1: CreateManagedPrefixList settles State == "create-complete", Version == 1; the client /32 in the list makes the in-guest probe return the server's nonce with curl rc 0 and the server's hit counter advance. ModifyManagedPrefixList(RemoveEntries) answers State == "modify-in-progress" and settles "modify-complete" with Version == 2, GetManagedPrefixListEntries == []; the probe then times out (curl exit 28) and the hit counter does NOT advance. Re-adding the same /32 settles Version == 3 and the probe succeeds again — the security-group rule is never edited.
  • part 2: a second prefix list holding only 203.0.113.77/32 never admits the client, even beside a CIDR rule that does.
  • part 3: StartNetworkInsightsAnalysis reaches Status == "succeeded" with NetworkPathFound == false and an Explanation naming the server security group with ExplanationCode == "ENI_SG_RULES_MISMATCH"; after authorizing the one client /32 ingress rule, a re-analysis of the same path reaches Status == "succeeded" with NetworkPathFound == true.

Actual (emulator): no assertion is ever reached — the check's process is killed at the 60 s budget while polling, so no prefix-list State/Version, no analysis Status/NetworkPathFound/Explanations and no packet verdict were produced to compare. The calls answer 200 with unsettled values, so there is no status or error code either.

Smithy grounding used: com.amazonaws.ec2#PrefixListState = [create-in-progress, create-complete, create-failed, modify-in-progress, modify-complete, modify-failed, restore-in-progress, restore-complete, restore-failed, delete-in-progress, delete-complete, delete-failed]; com.amazonaws.ec2#AnalysisStatus = [running, succeeded, failed].

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite (run_behavioral_suite); the check ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer ends "Check timed out after 60.0s".
2. By hand against the emulator's ec2/ssm endpoints:
   a. CreateVpc 10.72.0.0/16 with DNS support and hostnames enabled; CreateSubnet 10.72.10.0/24 (client), 10.72.11.0/24 (server) and 10.72.20.0/24 (endpoints) across two AZs; no internet gateway and no extra route table, so only the main table's local route exists.
   b. CreateVpcEndpoint (Interface, PrivateDnsEnabled) for com.amazonaws.<region>.ssm, .ssmmessages and .ec2messages in the endpoint subnet, and poll DescribeVpcEndpoints until each reports State "available".
   c. Launch an SSM-managed t3.micro in the client subnet and one in the server subnet (pinned to 10.72.11.10, serving a nonce on tcp/8080); the server's security group starts with NO ingress on 8080.
   d. CreateManagedPrefixList(AddressFamily=IPv4, MaxEntries=2, Entries=[{Cidr: <client ip>/32}]) and poll DescribeManagedPrefixLists until State leaves "create-in-progress" — expect "create-complete" with Version 1. AuthorizeSecurityGroupIngress on the server group with IpPermissions[0].PrefixListIds=[{PrefixListId: <pl>}] for tcp/8080.
   e. Probe from the client guest (curl to 10.72.11.10:8080 via SendCommand/GetCommandInvocation): expect rc 0 and the nonce. ModifyManagedPrefixList(CurrentVersion=1, RemoveEntries=[{Cidr: <client ip>/32}]): expect "modify-in-progress" then "modify-complete" with Version 2, and the next probe to exit 28 with no new server hit. Re-add the same /32: expect Version 3 and the probe to succeed.
   f. CreateNetworkInsightsPath(Source=<client eni>, Destination=<server eni>, Protocol=tcp, DestinationPort=8080), StartNetworkInsightsAnalysis, and poll DescribeNetworkInsightsAnalyses until Status is terminal: expect "succeeded", NetworkPathFound=false and an Explanation naming the server security group with ExplanationCode "ENI_SG_RULES_MISMATCH". Authorize the one client /32 CIDR rule and re-run the analysis: expect "succeeded" with NetworkPathFound=true.
3. Observe that one of the polls in steps 2b/2d/2f never satisfies its predicate, so the scenario never reaches any of the assertions and the check is killed at the 60 s budget.
