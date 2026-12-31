Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer
Issue-Key: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them|_poll#5|Timeout|return last
Issue-Key: ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer|<lambda>#5|Timeout|sent = _call_with_retry(lambda: ssm.send_command(
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 0aca573bb0aa42d604fdcec1cccf4b110d6fa462

# EC2/SSM: the two in-guest network data-plane flows never settle inside a client's budget — every in-guest `python3` program costs about four seconds

> _Note: this cause was filed as cause 2 of
> `20261221T061940Z-ec2-ssm-2-net-new-causes-an-aws.md`, whose cause 1 (the step failure
> classification) is fixed. It is recorded here on its own, with the measurements below, because
> it is NOT fixed: its root cause is the execution engine's per-program cost, not a handler of
> either service._

## Operation
SendCommand

## Description
Cause 1 of 1: in-guest network data-plane flows that read packet delivery across a transit gateway and across security-group/prefix-list resolution never settle.
AWS: recorded behavior only — both flows launch managed nodes, send traffic between them with SSM Run Command, and read the result; AWS answers every call and the traffic either arrives or is dropped within the flow's own polling windows.
Emulator: neither check reaches an assertion — each is killed at the 60 s budget. The BEHAVIOUR both flows read is implemented and pinned in the owning crate
(`services/service-com-amazonaws-ssm-amazonssm/tests/all/transit_gateway_forwarded_guest_traffic.rs`
and `.../security_group_resolution_through_run_command.rs` both pass, and the EC2 guest data
plane answers a dropped packet as the sender's own timeout). What fails is ELAPSED TIME.

Measured on this workspace in the `dev` profile (the profile the suite's emulator is built in),
one in-guest `python3` program — the idiom both flows read every observation through, a script
ending in `python3 - <<'EOF' … print(json.dumps(...))` — costs about **4.0 s**:

* 0.10 s building the contained interpreter,
* 1.25 s evaluating the engine's own runtime source
  (`services/service-com-amazonaws-lambda-awsgirapiservice/src/state/execution/python.rs`,
  `stand_up`),
* 0.14 s importing the guest kernel,
* 2.40 s crossing the machine's storage (43 files and 65 directories on a bare node) into the
  interpreter's Python-implemented filesystem and back — `_held`/`_left` in
  `services/service-com-amazonaws-ssm-amazonssm/src/state/guest_python.rs`'s `KERNEL_SOURCE`,
  over `.../execution/guest_ephemeral.rs`, which is Python source evaluated per environment, so
  each `open`/`makedirs`/`listdir` of the crossing costs ~3–23 ms,
* 0.10 s tearing the interpreter down.

For comparison, a guest command that runs NO interpreter costs 10 ms and a node's whole bring-up
28 ms, so nothing else in these flows is slow. Each flow makes a dozen or more in-guest
observations (the transit-gateway flow grades seven legs, each a probe and a far-end log read), so
about 50 s of the 60 s budget is spent standing interpreters up and crossing the machine's storage.

Why: every scenario that reads state INSIDE a guest more than a handful of times is unanswerable
on this emulator, whatever the data plane under it does — the two flows here, and the neighbouring
guest-data-plane checks filed beside them.

Fix: the per-program cost in the execution engine, not the handlers. Two changes carry it:
(1) serve a guest program in a STANDING environment instead of building and tearing one down per
program — the engine already keeps blank environments standing for Lambda invocations
(`.../execution/warm_pool.rs`, `.../execution/python/blank.rs`), but `Blank::adopt` hardcodes the
Lambda storage root and no guest environment, so a guest run cannot adopt one; and (2) carry the
machine's storage into a run HOST-side rather than as base64 in the run's event document, so the
crossing is not a hundred interpreted filesystem calls per program.

Traces: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them; ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer.

## Evidence
Both checks were killed before any assertion ran:
  ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them: 'Error: Check timed out after 60.0s'
  ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer: 'Error: Check timed out after 60.0s'
The recording settles both flows; the emulator never does, so no expected-vs-actual value pair
exists — the non-settling is the divergence.

## Steps to Reproduce
1. Replay ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them and ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer. Each provisions two VPCs (or a security group resolved through a managed prefix list), launches managed nodes, and uses SSM Run Command in the guest to send traffic and read whether it arrives. Observe that the flow never completes within the 60 s budget.
2. By hand: register a managed node, then `SendCommand` `AWS-RunShellScript` with `echo hello` and again with a `python3 -c "print(1)"` script, and read each invocation back. The first answers in about 10 ms, the second in about 4 s — repeatably, and whatever the program is.
