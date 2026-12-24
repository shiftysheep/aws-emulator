Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides|_inv#5|Timeout|return ssm.get_command_invocation(CommandId=command_id, InstanceId=instance_id)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: ab451926bfd9e39d98cd660d6e3e6a2e4cfe83e5

# ssm: one in-guest `python3` program costs this host ~3.2 s, nearly all of it inside SendCommand — so a scenario that observes a data plane from inside its machines runs out of budget

> _Filed from measurement while fixing
> `20261215T112326Z-ec2-the-two-sided-vpc-peering-data-plane--r2.md`: the fixture that issue
> blamed settles in about a second, and THIS is what its check spends its budget on. It carries
> that check's replay key, because this is what makes the check time out._

## Operation
SendCommand

## Description
Cause 1 of 1: every in-guest observation a client makes through Run Command whose script ends in
an inline `python3` program — the universal idiom for reading in-guest state, and what every
recorded data-plane scenario of this corpus uses to print its one JSON line — costs about 3.2 s of
this host's own time, paid INSIDE the `SendCommand` request because the script is performed there.
A scenario that starts a listener on each of two machines, confirms each one and then probes a
dozen legs across them therefore spends most of a 60 s budget waiting for this emulator to stand up
and tear down one Python execution environment per observation, and is killed before it reports a
leg. A leg that fetches from a peer whose listener is itself a served program pays it twice.

AWS: recorded behavior only (how long an agent takes to run a script is not modelled). What the
recording shows is every such invocation completing and the scenario reaching its assertions.

Emulator: the invocation completes and its answer is correct — what is wrong is what it costs. Per
program, measured on an idle host with the program itself being `print(1)`:

| phase | cost |
|---|---|
| building the contained interpreter | 0.10 s |
| installing the host surface (`python::prepare`) | 0.25 s |
| evaluating the runtime source (`bootstrap::RUNTIME_SOURCE`) | 0.88 s |
| handing over the runtime's library | 0.10 s |
| initialization | 0.11 s |
| the guest kernel's own run | 1.62 s, of which **0.65 s puts the machine's files in the run's filesystem and 0.91 s diffs them back out** |
| teardown | 0.11 s |
| the program itself | 0.003 s |

A shell-only observation (no `python3`) costs one clock-owed span and nothing else, which is how
the same scenario's shell probes answer in about a second.

Why: a client that reads a machine the documented way — Run Command, with a program that prints
what it found — cannot observe more than a handful of things before any budget it gives itself is
gone, and every recorded in-guest scenario of this corpus is driven exactly that way. The answers
are right; there are just not enough of them per minute for a client to use.

Fix: two pieces, both in the shared execution engine rather than in any one service.

1. REUSE a stood-up execution environment for guest programs. One is built and torn down per
   program today
   (`services/service-com-amazonaws-ssm-amazonssm/src/state/guest_python.rs` calls
   `python::run_against_rooted_in` once per invocation of the interpreter), while
   `services/service-com-amazonaws-lambda-awsgirapiservice/src/state/execution/warm_pool.rs`
   already keeps BLANK environments — interpreters stood up with the runtime source evaluated and
   no caller's code in them — for a function's invocations. A blank has never run guest code, so
   adopting one for a guest program leaks nothing between machines. That is the 1.44 s of build
   above.
2. Serve the MACHINE's storage to a run as a LIVE TREE — the seam the Amazon EFS mounts already
   use (`python::Run::file_systems`) — instead of copying every file and directory of it into the
   run's filesystem and diffing it back out through the kernel on every program
   (`services/service-com-amazonaws-ssm-amazonssm/src/state/guest_machine_files.rs`, and
   `_held`/`_left` in that module's `KERNEL_SOURCE`). That is the 1.56 s above, and serving it live
   is also more faithful: a program would see the machine's files as they stand and its writes
   would land as it makes them.

The same two pieces are paid by every other guest-program path built on this engine (the Amazon ECS
container kernel and the Elastic Beanstalk application kernel supply the same serving layer and the
same crossing), so both are shared wins rather than this scenario's.

Traces: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides (mismatch; "Check timed
out after 60.0s"). The sibling checks
ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides and
ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted are killed at the same budget and are
driven the same way.

## Evidence
Measured on this checkout through the service's own front door — `SendCommand` with
`AWS-RunShellScript`, then `GetCommandInvocation` until the invocation is terminal:

    python3 -c 'print(1)'                        send 3.52 s, poll 0.01 s
    python3 -c 'import os; print(...)'           send 3.25 s, poll 0.01 s
    python3 -c 'import json; print(json.dumps…)' send 3.24 s, poll 0.01 s   (the import adds nothing)
    the same again                               send 3.25 s   (nothing is reused between programs)
    echo hi                                      send 0.01 s

The whole cost is the environment, not the program: the poll that follows the send finds the
invocation already finished, because the run is performed inside the send.

## Steps to Reproduce
1. Launch one instance with an instance profile carrying AmazonSSMManagedInstanceCore and wait for
   `DescribeInstanceInformation` to report it `Online`.
2. `SendCommand` with `AWS-RunShellScript` and the script `python3 -c 'print(1)'`, and time the
   call: it holds for about three seconds, and the invocation it answers with is already finished.
3. Send `echo hi` the same way and time it: about ten milliseconds.
4. Repeat step 2: the second program pays the same three seconds as the first.
