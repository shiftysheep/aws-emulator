Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
Issue-Key: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful|_wait_terminated#5|Timeout|return
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: a32f948afc90d47aa7afdf32746503337ccc1e1b

# ec2__ssm: the stateless-NACL vs stateful-SG data-plane scenario still serves no admission decision — the check is killed at its budget with no packet-path verdict

> _Note: this issue was identified against the code base at commit `a32f948afc90d47aa7afdf32746503337ccc1e1b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkAclEntry

## Description
Cause 1 of 1: the scenario that proves a network ACL is STATELESS while a security group is STATEFUL produces no answer at all. The replay's entire detail is `Check timed out after 60.0s`: not one leg of the reachability matrix is ever observed.

AWS: Smithy (com.amazonaws.ec2#AmazonEC2): CreateNetworkAclEntry requires NetworkAclId, RuleNumber, Protocol, RuleAction (allow|deny) and Egress, with optional CidrBlock/PortRange, and returns an empty body; DeleteNetworkAclEntry and ReplaceNetworkAclAssociation likewise answer immediately. The model describes the entry's shape only, so the data-plane requirement is AWS's documented VPC behaviour (vpc-network-acls / vpc-security-groups) plus recorded behavior only: with the server group allowing tcp/8080 from the VPC CIDR, (1) an in-guest HTTP GET from the client node to the server's private address returns HTTP 200 and the server's body, and the server's access log gains a hit; (2) once a NACL EGRESS deny covering the client CIDR and the guest's ephemeral source-port range is added to the server subnet's ACL at a rule number BELOW the allow, the same GET dies as a silent DROP — the guest client reports the timeout class (curl exit 28), never a refusal (exit 7) — and the server logs no new hit, because an ACL is stateless and the inbound allow does not cover the return path; (3) deleting that entry restores the 200; (4) an ingress deny at a lower rule number than the allow blocks, and an identical allow at a still lower number wins, because entries are first-match-wins by RuleNumber ascending; (5) narrowing only the security group's egress still returns the body, because a security group is stateful. The CIDRs (10.71.0.0/16 and its subnets), rule numbers, port 8080 and instance ids are the recording's values filling that template; the requirements are the drop-vs-refuse distinction, the RuleNumber ordering, and the stateless/stateful asymmetry.

Emulator: no assertion in the check is ever reached. The only thing the replay carries is `Check timed out after 60.0s` — the scenario neither settles nor fails. Hypothesis: the emulator serves no ENI-to-ENI admission decision for network-ACL entries or security-group rules, and the managed node's guest has no program that can serve or dial a TCP port, so every reachability poll (each re-driving SendCommand AWS-RunShellScript and waiting for a terminal invocation) spins until the harness kills the run.

Why: a client that uses a managed node as its observation point into the VPC — the standard way to verify that a NACL deny really blocks traffic statelessly while a narrowed security-group egress does not — gets no answer at all rather than a wrong one. The user cannot tell "the rule has not converged" from "the emulator cannot evaluate rules", and any infrastructure test asserting that a deny blocks, or that rule order beats specificity, hangs instead of failing.

Fix: the EC2 VPC data-plane model — an ENI-to-ENI admission decision that evaluates security-group rules statefully and network-ACL entries statelessly per direction in ascending RuleNumber order, first match wins — fed by the CreateNetworkAclEntry / DeleteNetworkAclEntry / ReplaceNetworkAclAssociation / AuthorizeSecurityGroup{Ingress,Egress} handlers and their state, plus the guest-side programs that exercise it (a bounded TCP/HTTP listener and a client whose exit status distinguishes a DROP from a REFUSAL). Every leg must settle inside the harness budget instead of blocking.

Note on existing issues: this replay did NOT mark the check OWNED by any open issue, so it is filed here and the near issues are named rather than assumed to cover it — 20261213T090604Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg.md, 20261213T125056Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg-b312d6.md and 20261215T002618Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg-c95590.md describe this same scenario, and 20261115T000000Z-ec2-ssm-a-managed-nodes-guest-has-no-network-programs.md covers the sibling MTU/transit-gateway/VPC-peering capability gap. A fixer closing this one should close those together.

Traces: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful (verdict mismatch, whole detail `Check timed out after 60.0s`).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout; service token `ec2__ssm` 62/82 (76%), 20 failed, of which this is the only one marked neither ALREADY FILED nor OWNED.

Check: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
Verdict: mismatch
Detail (the whole of it): `Error: Check timed out after 60.0s`

The check declares SERVICES = ["ec2", "ssm"], GROUP "data-plane", VPC 10.71.0.0/16 with client 10.71.10.0/24, server 10.71.11.0/24 and endpoint 10.71.20.0/24 subnets, server 10.71.11.10 on tcp/8080, t3.micro nodes from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore, and records that every blocked leg must be curl exit 28 ("Operation timeout", a DROP) and never exit 7 ("Failed to connect", a REFUSAL).

Expected (AWS / the recording): allowed legs return HTTP 200 with the server's body and a new access-log hit; the NACL-egress-denied leg times out (exit 28) with no new log hit; deleting the entry restores the 200; a lower-numbered allow beats a higher-numbered deny; narrowing only the SG egress still returns the 200.
Actual (emulator): none of those legs is observed. No HTTP status, no error code and no refusal is produced at all — the harness kills the check at its budget with no admission decision served. The 60 s budget is a per-run harness value, not a requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. ec2 CreateVpc 10.71.0.0/16; CreateSubnet for a client CIDR and a server CIDR in two different AZs (plus one for interface endpoints).
3. CreateSecurityGroup for client and server; AuthorizeSecurityGroupIngress tcp/8080 from the VPC CIDR on the server's group.
4. CreateNetworkAcl in the VPC with allow-all entries at RuleNumber 100 in both directions; ReplaceNetworkAclAssociation to put it on each subnet in place of the default.
5. Create an IAM role/instance profile carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore; RunInstances one t3.micro per subnet with that profile and an AL2023 AMI; poll ssm DescribeInstanceInformation until both report PingStatus Online.
6. ssm SendCommand AWS-RunShellScript on the server to serve a known body on tcp/8080; SendCommand on the client to GET http://<server private ip>:8080/. Expected: HTTP 200 with that body and a new server access-log hit.
7. CreateNetworkAclEntry on the server subnet's ACL with Egress=true, Protocol="6", RuleAction="deny", a RuleNumber below the allow, CidrBlock=<client CIDR> and PortRange=<the guest's ephemeral port range>; re-run the GET. Expected: the client TIMES OUT (curl exit 28), is not refused (exit 7), and the server logs no new request.
8. DeleteNetworkAclEntry for that rule; re-run the GET. Expected: HTTP 200 again.
9. Add an ingress deny at a rule number below the allow, then an identical allow at a still lower number; re-run the GET after each. Expected: blocked, then allowed.
10. Remove the ACL entries and instead narrow the server group's egress; re-run the GET. Expected: still HTTP 200 (stateful security group).
11. Actual: steps 6-10 never return a verdict. Re-replay check ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful.
