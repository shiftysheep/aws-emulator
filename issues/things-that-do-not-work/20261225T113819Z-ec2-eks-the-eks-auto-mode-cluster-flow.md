Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: d6b79342021b0963a6f8431c5124b35c616838c3

# ec2__eks: the EKS auto-mode cluster flow with a nonexistent node role never settles — the check reaches no verdict inside its whole budget

> _Note: this issue was identified against the code base at commit `d6b79342021b0963a6f8431c5124b35c616838c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the EKS auto-mode cluster lifecycle that must refuse a nonexistent node role never produces a response — the replayed check outlives its entire 60s budget and is killed, so nothing is ever asserted.

AWS: recorded behavior only — the check exercises the auto-mode lifecycle across ec2 and eks (SERVICES = ["ec2", "eks"], GROUP = "auto-mode-lifecycle") and expects CreateCluster/UpdateClusterConfig with a ComputeConfig node role ARN that names no IAM role to be REFUSED promptly, with the cluster left unchanged. Every call on that path is a control-plane call AWS answers in well under a second; the model states no timing, so the requirement recorded here is simply that each call is answered.

Emulator: no response is produced for the sequence at all. The check process outlives its 60s budget and is killed, so no status, error code or message exists to compare. Sibling ec2__eks checks in the same suite do answer (they fail on assertions, not on time), so the stall is specific to this path rather than to the harness. Hypothesis: a create or a poll on the auto-mode path waits on a cluster/nodegroup state that never arrives, so the flow never reaches the refusal it is supposed to answer.

Why: a client calling the same sequence hangs instead of receiving the refusal AWS returns. A stall is indistinguishable from a lost request: no client-side timeout tuning recovers a response, and an automation that creates an auto-mode cluster with a bad node role never learns the role is the problem.

Fix: the EKS auto-mode cluster path — CreateCluster's ComputeConfig node-role validation and the cluster-state settling that path waits on — so the node-role refusal is answered without waiting on a state that never arrives.

Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

Not covered by an open issue: the open ec2__eks entries the replay report attributes other failures to (20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md, 20261217T004949Z-ec2-eks-a-managed-node-group-s-instances.md, 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md) concern over-permissive accepts and node-group instance placement that ARE answered; none carries this check's replay key or concerns a stalled auto-mode flow.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; the emulator is serving (bootstrap_signal false). Per-service line: ec2__eks 8/22 (36%) 14 failed — 13 are marked OWNED by open issues; this one is not.

ec2__eks.auto-mode-node-role-that-does-not-exist-rejected:
  Error: the check timed out: its process outlived its 60s budget and was killed

Check header: CHECK = "auto-mode-node-role-that-does-not-exist-rejected", GROUP = "auto-mode-lifecycle", SERVICES = ["ec2", "eks"]; the check carries its own per-step budget helper (_budget), so the kill is of the whole process, not of one wait. No response was recorded, so there is no status, code or message to quote — the divergence is that none arrived while sibling ec2__eks checks in the same replay were answered.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite simparity-behavioral-aws-v1 and read the ec2__eks section.
3. Create a VPC with two subnets in different zones, then call EKS CreateCluster in auto mode (ComputeConfig enabled) naming a node role ARN for an IAM role that does not exist.
4. Expect the call to be answered promptly with a refusal naming the missing node role, and the cluster left absent/unchanged.
5. Observe that the sequence never completes: the replayed check outlives its 60s budget and is killed with no response recorded.
