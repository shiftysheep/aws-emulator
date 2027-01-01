Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer
Issue-Key: ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer|_poll#5|Timeout|return last
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 0dbc0a2702422eb8c1859bd322be0ba5bfc0903c

# ec2__ssm: the managed-prefix-list / Reachability-Analyzer security-group resolution flow still reaches no verdict — every read answers 200 with an unsettled state and the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `0dbc0a2702422eb8c1859bd322be0ba5bfc0903c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeManagedPrefixLists

## Description
Cause 1 of 1, grounded in the failing check ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer, which this replay reports under `### ec2__ssm` as `[mismatch] … Error: Check timed out after 60.0s`. This replay's key is the harness-level timeout, not the `_wait_prefix_list_stable#5` key the open issue below carries, which is why the report does not mark the check OWNED; the open issue is named under Traces as related-but-not-covering.

AWS: the scenario walks one VPC in three parts, and every state it waits on settles.
  • Managed prefix lists — Smithy: PrefixList$State targets com.amazonaws.ec2#PrefixListState (create-in-progress | create-complete | create-failed | modify-in-progress | modify-complete | modify-failed | restore-* | delete-*). CreateManagedPrefixList settles at `create-complete` with Version 1. ModifyManagedPrefixList answers `modify-in-progress` on the call itself and then settles at `modify-complete`, with Version incremented by exactly one per accepted edit, and GetManagedPrefixListEntries projects the list's current membership. A security-group rule whose IpPermissions carry PrefixListIds follows the LIST's membership, with the rule itself never edited: removing the source /32 stops admitting it, re-adding the same /32 admits it again.
  • Reachability Analyzer — Smithy: NetworkInsightsAnalysis$Status targets com.amazonaws.ec2#AnalysisStatus (running | succeeded | failed). StartNetworkInsightsAnalysis on a tcp path from the client ENI to the server ENI's destination port reaches Status `succeeded`; while no ingress rule admits the source it reports NetworkPathFound=false and carries an Explanation naming the destination ENI's security group with ExplanationCode `ENI_SG_RULES_MISMATCH` (DirectionIn=true); after one admitting CIDR rule is authorized, re-analysing the SAME path reaches `succeeded` with NetworkPathFound=true.
  • The packet half is recorded behavior only: a deny-by-default security group DROPS the probe silently (the in-guest curl exits 28, "Operation timeout", never 7) and the server logs no completed request, and the analyzer's verdict agrees with the real TCP attempt in every part. Ids, CIDRs, nonces and version numbers from any one run only fill this template; the requirements are the enum state values, the one-per-edit version arithmetic, the ExplanationCode and the verdict flip.
Emulator: none of it is observable. The check's process is killed at the 60 s replay budget while still polling, so not one assertion is reached and there is no response body, HTTP status or error code to diff — the calls answer 200 with values that never settle. Its waits are 2–3 s-interval polls against internal deadlines far larger than the budget (120 s for a prefix list to leave a `*-in-progress` state, 240 s for an analysis to leave `running`, 420 s for the ssm/ssmmessages/ec2messages interface endpoints to report `available`, plus the in-guest Run Command legs), so a predicate that never becomes true is indistinguishable from a hang. Hypothesis: one of those clock-owed transitions is never scheduled (or is scheduled past any practical poll) — candidates are the three interface endpoints never reaching `available`, the prefix list never leaving `create-in-progress`/`modify-in-progress`, the analysis never leaving `running`, or the guests' Run Command probes never returning.
Why: a client that answers "can this ENI reach that ENI on this port" the way AWS clients do — edit a managed prefix list, ask Reachability Analyzer, confirm with a real packet — blocks forever and never gets an error to branch on. Prefix-list-sourced security-group rules cannot be validated at all, and the analyzer's blocked-vs-found verdict and its ENI_SG_RULES_MISMATCH explanation are never produced; an automated remediation loop waiting on any of these states stalls instead of failing.
Fix: the state machines these reads project and the transitions that feed them — the managed-prefix-list state/version writer behind CreateManagedPrefixList/ModifyManagedPrefixList and its projection in DescribeManagedPrefixLists/GetManagedPrefixListEntries; the network-insights analysis state machine behind StartNetworkInsightsAnalysis and its projection (Status, NetworkPathFound, Explanations/ExplanationCode) in DescribeNetworkInsightsAnalyses; and the interface-VPC-endpoint `available` transition plus the in-guest Run Command path the flow's build waits on.
Traces: ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer. Related but not covering, named per instruction: open issue 20270101T053948Z-ec2-ssm-the-managed-prefix-list-reachability-analyzer.md describes the same stall but is keyed to `…|_wait_prefix_list_stable#5|Timeout|time.sleep(interval_s)`, and open issue 20261231T130414Z-ec2-ssm-ec2-cross-vpc-connections-arrive-with-peer-address.md lists this check id only beside a different key (`…|_inv#5|Timeout|return ssm.get_command_invocation(...)`) — neither carries this replay's key, so neither closes this failure.

## Evidence
Failing check, exactly as the suite report lists it under `### ec2__ssm`:

- [mismatch] ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer
  Error: Check timed out after 60.0s

Expected (AWS):
  • part 1: CreateManagedPrefixList settles State == "create-complete" with Version == 1; with the client's /32 in the list, the in-guest probe returns the server's nonce (curl rc 0) and the server's hit counter advances. ModifyManagedPrefixList(RemoveEntries) answers State == "modify-in-progress" and settles "modify-complete" with Version == 2, GetManagedPrefixListEntries == []; the probe then exits 28 and the hit counter does NOT advance. Re-adding the same /32 settles Version == 3 and the probe succeeds again — the security-group rule is never edited.
  • part 2: a second prefix list holding only an unrelated /32 (TEST-NET-3) never admits the client, even while a CIDR rule naming the client sits beside it and does.
  • part 3: StartNetworkInsightsAnalysis reaches Status == "succeeded" with NetworkPathFound == false and an Explanation naming the server security group with ExplanationCode == "ENI_SG_RULES_MISMATCH"; after authorizing the one client /32 ingress rule, re-analysing the same path reaches Status == "succeeded" with NetworkPathFound == true.

Actual (emulator): no assertion is ever reached. The check's process is killed at the 60 s budget while polling, so no prefix-list State/Version, no analysis Status/NetworkPathFound/Explanations and no packet verdict exist to compare; the reads return 200 with unsettled values, so there is no diverging status code or error code either.

Smithy grounding used (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json): com.amazonaws.ec2#PrefixListState = [create-in-progress, create-complete, create-failed, modify-in-progress, modify-complete, modify-failed, restore-in-progress, restore-complete, restore-failed, delete-in-progress, delete-complete, delete-failed]; com.amazonaws.ec2#AnalysisStatus = [running, succeeded, failed].

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite (run_behavioral_suite); the check ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer ends "Check timed out after 60.0s".
2. By hand against the emulator's ec2/ssm endpoints:
   a. CreateVpc 10.72.0.0/16 with DNS support and hostnames enabled; CreateSubnet 10.72.10.0/24 (client), 10.72.11.0/24 (server) and 10.72.20.0/24 (endpoints) across two AZs; no internet gateway and no extra route table, so only the main table's local route exists.
   b. CreateVpcEndpoint (Interface, PrivateDnsEnabled) for com.amazonaws.<region>.ssm, .ssmmessages and .ec2messages in the endpoint subnet and poll DescribeVpcEndpoints until each reports State "available".
   c. Launch an SSM-managed t3.micro in the client subnet and one in the server subnet (pinned to 10.72.11.10, serving a nonce on tcp/8080); the server's security group starts with NO ingress on 8080.
   d. CreateManagedPrefixList(AddressFamily=IPv4, MaxEntries=2, Entries=[{Cidr: <client ip>/32}]) and poll DescribeManagedPrefixLists until State leaves "create-in-progress" — expect "create-complete", Version 1. AuthorizeSecurityGroupIngress on the server group with IpPermissions[0].PrefixListIds=[{PrefixListId: <pl>}] for tcp/8080.
   e. Probe from the client guest (SendCommand AWS-RunShellScript curl to 10.72.11.10:8080, then GetCommandInvocation): expect rc 0 and the nonce. ModifyManagedPrefixList(CurrentVersion=1, RemoveEntries=[{Cidr: <client ip>/32}]): expect "modify-in-progress" then "modify-complete" with Version 2 and GetManagedPrefixListEntries == []; the next probe must exit 28 with no new server hit. Re-add the same /32: expect Version 3 and the probe to succeed.
   f. CreateNetworkInsightsPath(Source=<client eni>, Destination=<server eni>, Protocol=tcp, DestinationPort=8080), StartNetworkInsightsAnalysis, and poll DescribeNetworkInsightsAnalyses until Status is terminal: expect "succeeded", NetworkPathFound=false and an Explanation naming the server security group with ExplanationCode "ENI_SG_RULES_MISMATCH". Authorize the one client /32 CIDR rule and re-run the analysis: expect "succeeded" with NetworkPathFound=true.
3. Observe that one of the polls in 2b/2d/2f never satisfies its predicate — every read answers 200 with an unsettled state — so no assertion is reached and the check is killed at the 60 s budget.
