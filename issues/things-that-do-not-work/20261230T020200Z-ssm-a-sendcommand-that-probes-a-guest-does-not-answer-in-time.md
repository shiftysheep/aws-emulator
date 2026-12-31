Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets|_json_line#5|JSONDecodeError|return json.loads(lines[-1])
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 703394315db992658fa3655c7294781949852d6c

# ssm: a SendCommand of a script that probes a guest several times does not answer inside the span a client gives one call, so a client that reads a data plane through Run Command runs out of budget

> _Provenance: this is the `ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets`
> replay key of `20261121T113443Z-ec2-guest-data-plane-aws-runshellscript-stdout-is.md`, re-filed on its own
> so it is not recorded as working. What that report named for it — the stdout of an `AWS-RunShellScript`
> invocation not being what the script printed — was fixed for the sibling check
> `ec2.droute-deleted-peering-target-blackholes-the-route-and-drops-traffic`, which now passes, and the guest
> programs that check's script needs are there
> (`services/service-com-amazonaws-ec2-amazonec2/src/state/guest_kernel_parameters.rs`,
> `…/src/state/guest_network_configuration.rs`). What this check now fails on is below. The note on the
> original report about the code base having drifted applies here too._

## Operation
SendCommand

## Description
Cause 1 of 1: a `SendCommand` whose script makes several observations inside a guest does not answer inside
the span a client gives one call, so a client that probes a data plane through Run Command spends its whole
budget on the sends.

AWS: `SendCommand` answers as soon as the command is accepted — "Pending: The command hasn't been sent to the
managed node" is the status a send answers with (`CommandInvocation$StatusDetails`) — and the caller learns
what the script came to by reading the invocation afterwards. The send itself does not wait for the script,
so a client that drives a guest through a dozen observations makes a dozen cheap calls and spends its time
polling.

Emulator: the send PERFORMS the script before it answers, for as long as
`crate::state::commands::SEND_WAITS_FOR_DELIVERIES` (ten seconds of this host's clock), and the script's own
programs are what fill that span: one program of the guest's Python interpreter reports
`ExecutionElapsedTime` of about four seconds on a script with no wait of its own, and the move off `Pending`
costs `crate::state::commands::INVOCATION_COMPLETES_AFTER` on top. A check that probes several route targets
in a row therefore ends on its own deadline with a send that never answered:
`Timeout` raised from `ssm.send_command`.

Why: Run Command is how a client observes anything inside an instance. A client whose SENDS are the slow part
cannot read a data plane at all: every probe it makes costs seconds of wall clock that AWS's own send does
not, and a client with a read timeout on its API calls — every SDK has one by default — gives up on a call
AWS answers at once.

Fix: what a send does before it answers
(`services/service-com-amazonaws-ssm-amazonssm/src/state/command_deliveries.rs`,
`…/src/state/commands.rs`) and what one guest program costs
(`…/src/state/guest_python.rs`). A send answering `Pending` without performing the script, with the delivery
performed behind it, is what AWS does; whatever span is kept, the cost of ONE observation has to be far
below the span a client gives one call.

## Evidence
Expected (AWS): each `ssm.SendCommand` of the check's probe script is answered at once with
`Command.Status = Pending`, and the check reads the result out of `GetCommandInvocation`.
Actual (emulator): the check ends on `Check timed out after 60.0s`, with its first unanswered call being
`Timeout` raised from `sent = _call_with_retry(lambda: ssm.send_command(…))`.

## Steps to Reproduce
1. Launch two instances in a VPC subnet with instance profiles carrying
   `arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore`; wait for both to become Online managed nodes.
2. Send a script that runs an inline `python3` program printing one JSON object, and read it back with
   `GetCommandInvocation`; measure how long the SEND itself takes to answer.
3. Repeat it half a dozen times, as a client probing several route targets in a row does.
4. Expected: every send answers at once with `Pending`, and the elapsed time is spent polling the
   invocations. Actual: the sends themselves consume the client's budget.
5. Replay `ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets`.
