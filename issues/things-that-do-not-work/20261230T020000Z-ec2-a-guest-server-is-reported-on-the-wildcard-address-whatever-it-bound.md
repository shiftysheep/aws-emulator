Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.srcdest-check-enforcement-gates-appliance-forwarded-traffic
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.srcdest-check-enforcement-gates-appliance-forwarded-traffic|_payload_json#6|JSONDecodeError|return json.loads(lines[-1])
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 703394315db992658fa3655c7294781949852d6c

# ec2 guest data plane: a server a guest's program started is reported on the wildcard address whatever address it bound, so an appliance cannot be told apart from the machine it runs on

> _Provenance: this is the `ec2.srcdest-check-enforcement-gates-appliance-forwarded-traffic` replay key of
> `20261121T113443Z-ec2-guest-data-plane-aws-runshellscript-stdout-is.md`, re-filed on its own so it is not
> recorded as working. What that report named for this check — the stdout of an `AWS-RunShellScript`
> invocation not being what the script printed — was fixed for this check: the guest now has `sysctl` and
> publishes the tunable parameters its kernel publishes under `/proc/sys`, and the `ip` utility performs the
> command words of its own grammar (`replace`, `change`, `flush`, `link set … up`) instead of reading them as
> the operand of a `show`, so the arming script's lines are performed and its JSON payload parses
> (`services/service-com-amazonaws-ec2-amazonec2/src/state/guest_kernel_parameters.rs`,
> `…/src/state/guest_network_configuration.rs`). What the check now fails on is the layer behind that,
> described below. The note on the original report about the code base having drifted applies here too._

## Operation
DescribeInstances

## Description
Cause 1 of 2: a server one of a guest's own programs started is reported as listening on EVERY address of the
machine, whatever address that program bound.

AWS: an appliance that answers for a virtual address binds that address, and the machine reports exactly
that: `ss -ltn` inside the guest shows the bound address and port (`192.0.2.10:8080`), not `0.0.0.0:8080`,
and a connection to the machine's OWN private address on the same port is refused because nothing is
listening there. That difference is what lets a client attribute an answer to the virtual address rather
than to the machine serving it.

Emulator: the guest records only the PORT a program bound. `GuestServer`
(`services/service-com-amazonaws-ec2-amazonec2/src/state/guest_services.rs`) carries `port` and no bound
address; `BoundServedProgram` (`services/common/src/posix_shell_session/served_programs.rs`) carries only
`port`, and the Python serving layer's `bound_ports()` reads `server.server_address[1]` and drops
`server_address[0]`; `guest_sockets::listening_sockets`
(`…/src/state/guest_sockets.rs`) then writes the wildcard address for every server row. So every listener of
every guest is reported on `0.0.0.0`, and a connection to any address of the machine on that port is
answered by it.

Why: a client that stands an appliance up on a virtual address and then probes both addresses to prove WHICH
one answered is told both answered. Every in-guest verification that depends on attribution — a virtual
address, a per-address service, a health check bound to one interface — proves nothing.

Fix: the bound ADDRESS has to travel with the port, from the program that bound it through to what the
machine reports and what a connection to it reaches: the Python serving layer's reading of
`server_address`, `BoundServedProgram`, `GuestServer`, `guest_sockets::listening_sockets`, and the
reachability decision in `…/src/state/guest_network_paths.rs` (a connection to an address a server did not
bind is refused by the machine).

Cause 2 of 2: nothing of the account's network sends a packet for a prefix to an INSTANCE, and
`SourceDestCheck` gates nothing.

AWS: a route whose target is a network interface sends the subnet's traffic for that prefix to the instance
holding it, and that instance forwards it only while source/destination checking is DISABLED on the
interface — "the SourceDestCheck attribute controls whether source/destination checking is enabled on the
instance" — so the same probe succeeds with the check off and is dropped with it on.

Emulator: `source_dest_check` is stored and reported (`ModifyInstanceAttribute`,
`DescribeNetworkInterfaceAttribute`) and nothing reads it. `guest_network_paths::ReachableHost` resolves a
destination to a machine by the addresses its INTERFACES hold, so an address a guest configured on its
loopback names no machine at all, and no route of the account's own table points traffic at an instance for
it. A probe to the virtual address therefore reaches nothing however the appliance is armed.

Why: source/destination checking is the one control that decides whether a NAT instance, a firewall
appliance or a router instance works at all, and a client that disables it cannot observe any difference.

Fix: the guest data plane's resolution of a destination — an address a guest CONFIGURED on one of its
devices is an address its machine answers for when the sending subnet's route table sends that prefix to
that machine's interface — and the gate on it: the interface the packet arrives at or leaves by must have
source/destination checking disabled for traffic whose address is not the instance's own.

## Evidence
Expected (AWS): `ss -ltn` in the armed appliance's guest reports `192.0.2.10:8080` and nothing else; the
control probe to the forwarder's own private address on 8080 is refused; the probe to the virtual address
succeeds while `SourceDestCheck` is disabled and is dropped once it is enabled.
Actual (emulator): `AssertionError: the appliance must be bound to 192.0.2.10:8080 and nothing else;
`ss -ltn` inside the guest reported '0.0.0.0:8080'. Binding the wildcard address would make the control
probe to the forwarder's own address succeed and destroy the attribution`. The addresses and the port in
that message are this check's own values; the requirement is that a server is reported at the address its
program bound.

## Steps to Reproduce
1. Launch two instances in a VPC subnet with instance profiles carrying
   `arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore`; wait for both to become Online managed nodes.
2. `ssm.SendCommand` to one of them (the appliance) with a script that enables IPv4 forwarding, configures
   `192.0.2.10/32` on `lo`, starts a program that binds `192.0.2.10:8080`, and prints one JSON object
   carrying `ss -ltn`'s report of what the machine is listening on.
3. Read `StandardOutputContent` and parse its last non-blank line.
4. Expected: `listening` is `192.0.2.10:8080`. Actual: `0.0.0.0:8080`.
5. Disable `SourceDestCheck` on the appliance's interface, add a route for `192.0.2.10/32` to that
   interface in the client's subnet route table, and probe `192.0.2.10:8080` from the other instance:
   expected an answer from the appliance, actual nothing of the account's network carries the packet.
6. Replay `ec2.srcdest-check-enforcement-gates-appliance-forwarded-traffic`.
