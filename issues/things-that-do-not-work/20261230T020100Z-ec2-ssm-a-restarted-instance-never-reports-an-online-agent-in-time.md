Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.cpuopts-topology-survives-a-stop-start-cycle
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.cpuopts-topology-survives-a-stop-start-cycle|_poll#29|TimeoutError|raise TimeoutError(f"{what or 'condition'}: the run budget ended first; not graded")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 703394315db992658fa3655c7294781949852d6c

# ec2/ssm: a client that stops an instance, starts it again and waits for its SSM agent to come back Online never gets there inside the budget a client gives the whole flow

> _Provenance: this is cause 2 of 2 of
> `20261121T113443Z-ec2-guest-data-plane-aws-runshellscript-stdout-is.md` and its
> `ec2.cpuopts-topology-survives-a-stop-start-cycle` replay key, re-filed on its own so it is not recorded
> as working. Cause 1 of that report — the stdout of an `AWS-RunShellScript` invocation not being what the
> script printed — was addressed for the checks that read a guest's own programs
> (`services/service-com-amazonaws-ec2-amazonec2/src/state/guest_kernel_parameters.rs`,
> `…/src/state/guest_network_configuration.rs`); this cause was not, for the reason under "What was ruled
> out" below. The note on the original report about the code base having drifted applies here too._

## Operation
DescribeInstanceInformation

## Description
Cause 1 of 1: after a `StopInstances`/`StartInstances` cycle, a client polling for the instance's SSM agent
to report `PingStatus=Online` again never observes it inside the budget it gives the flow, so every in-guest
step after the restart hangs rather than failing.

AWS: a running instance whose instance profile carries `AmazonSSMManagedInstanceCore` registers as a managed
node and `DescribeInstanceInformation` reports it with `PingStatus=Online`; after a stop and a start the same
instance id becomes Online again within the normal boot time, and `SendCommand` against it is accepted. The
whole cycle — launch, read the guest, stop, start, read the guest again — is what a client does to change an
instance's CPU options, its type or its volumes, and it completes well inside the minute a client allows it.

Emulator: polling for the agent to come back Online ends the check's budget:
`TimeoutError: the SSM agent on i-… coming Online: the run budget ended first; not graded`. The instance id
in that message is the run's own value; the requirement is that a started instance returns to Online in time
for the client to go on using it.

Why: a client that stops an instance to change it and then resumes managing it through Run Command or
Session Manager finds the node unreachable with no error to act on — only a hang.

## What was ruled out (as of the commit above)
The registration itself is re-decided on every read and does come back: `settle_registrations`
(`services/service-com-amazonaws-ssm-amazonssm/src/state/node_registration.rs`) registers a node again for an
instance that registered before once Amazon EC2 holds it `running` or `pending`, and
`services/service-com-amazonaws-ssm-amazonssm/tests/all/managed_node_restart_repair.rs` drives a stop, a
start and the read that must report `Online` through the front door and passes, as does
`…/tests/all/node_views_follow_the_instance_lifecycle.rs`. So this is not "no node is registered"; it is that
the flow does not finish in time. The cost to look at first is what one IN-GUEST OBSERVATION costs a client:
a command whose script runs a program of the guest's Python interpreter reports
`ExecutionElapsedTime` of about four seconds (measured on a script with no wait of its own), on top of the
span the clock owes the invocation's move off `Pending`
(`crate::state::commands::INVOCATION_COMPLETES_AFTER`) and the span a send spends on its own deliveries
(`…::SEND_WAITS_FOR_DELIVERIES`) — so a check that reads a machine half a dozen times before and after a
restart spends most of a minute on those alone. Whoever picks this up should measure the whole flow
(launch → Online → read → stop → stopped → start → running → Online → read) against a client's own budget,
and look at the interpreter's per-run cost before looking at the registration.

## Evidence
Expected (AWS): after `StartInstances` on a previously Online managed node, `DescribeInstanceInformation`
lists that instance with `PingStatus=Online` again and `SendCommand` succeeds.
Actual (emulator): the poll never observes Online inside the budget:
`TimeoutError: the SSM agent on i-… coming Online: the run budget ended first; not graded`.

## Steps to Reproduce
1. Launch an Amazon Linux 2023 instance in a VPC subnet with an instance profile carrying
   `arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore` and CPU options of its own
   (`CpuOptions.CoreCount`, `CpuOptions.ThreadsPerCore`).
2. Poll `ssm.DescribeInstanceInformation` until that instance reports `PingStatus=Online`, then read its CPU
   topology in the guest with `ssm.SendCommand` (`lscpu`) and `ssm.GetCommandInvocation`.
3. `StopInstances`, poll `DescribeInstances` until `stopped`, `StartInstances`, poll until `running`.
4. Poll `ssm.DescribeInstanceInformation` for that instance id again.
5. Expected: `PingStatus=Online` within the boot budget, and the guest reports the same topology. Actual:
   the poll runs to the end of the budget.
6. Replay `ec2.cpuopts-topology-survives-a-stop-start-cycle`.
