Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ec2instanceconnect#AWSEC2InstanceConnectService
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# The instance-type catalog hop is the one EC2 hop whose answered refusal is swallowed instead of going through hop_refused

_Filed: 2026-12-24T20:00:35Z_
_Operation: SendSerialConsoleSSHPublicKey | Class: error-response_

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/ec2.rs` states, as the rule the whole module is held to, that a hop EC2 answered with an error ENVELOPE is an ANSWER — read from the error code EC2 put on it — and that an answer refusing the CALL (the rate, the caller, anything else EC2 would not serve) must refuse the push with that failure through `super::push_refusal::hop_refused`, never be stood in for by anything this service reads itself. Two of the three hops in the file implement that rule explicitly: `instance` classifies its failure through `refused_lookup(refusal_code(&error))`, and `serial_console_access_enabled` classifies its failure through `answered_refusal(refusal_code(&error))` and answers `Err(HopRefusal)`, which the handler turns into the modelled ThrottlingException / AuthException / ServiceException.

The third hop, `instance_type_is_nitro`, skips that classification entirely: it is written `…send().await.ok()?`, so EVERY failure — including one EC2 answered with an error code, which the module's own rule and its own unit table call an answer — collapses into the same `None` the file reserves for "the capability is not established". `Instance::serial_console_unsupported_type` then refuses nothing for an unestablished capability (which is correct for an answer carrying no hypervisor), so the serial-console push is SERVED: HTTP 200, `Success: true`, and the key stored against (instance id, serial port).

The result is twofold, and both halves contradict the crate's own stated rule: (a) a call EC2 refused — throttled, refused for the caller, or answered with any other code — is answered with a success rather than with the shape `hop_refused` states for that refusal, which is the exact answer the two sibling hops in the same file give for the same refusal; and (b) for an instance whose type is in fact NOT Nitro, a refused catalog hop turns the documented `EC2InstanceTypeInvalidException` into `Success: true`. The doc on the accessor itself states only one of the two cases it answers `None` for ("`None` when EC2 did not answer"), so the code and its own doc disagree as well.

This is a different accessor and a different conflation from the open issue on this operation (`20261216T235052Z-…-wrong-behavior--r3`, which is about `serial_console_access_enabled` answering a hop EC2 ANSWERED WITHOUT A VALUE for the grant): that one is about a missing VALUE in a successful answer, this one is about a REFUSAL that is never classified at all, on the one hop the refusal classification was never wired into.

## Evidence

The rule the module states for a hop EC2 refused — services/service-com-amazonaws-ec2instanceconnect-awsec2instanceconnectservice/src/state/ec2.rs:24-32:
```
//! A FAILED hop is read by the same rule, from the error code EC2 answered it with
//! ([`refusal_code`]): a code exists only because a service answered the hop with an error
//! envelope, so a refusal carrying one is an ANSWER. A refusal of the ID is an answer about
//! the id — EC2 holds no such instance ([`InstanceLookup::Absent`]). A refusal of the CALL —
//! the rate it was made at, the caller making it, anything else EC2 would not serve — is an
//! answer that establishes nothing about the id ([`InstanceLookup::Refused`]), so this
//! service's own registry does not decide the push either: the push is refused with that
//! failure ([`super::push_refusal::hop_refused`]). Only a failure carrying NO code at all is
//! a hop nothing answered.
```

The claim that the classification covers every hop — src/state/ec2.rs:452-454:
```
/// Taking the CODE rather than the error keeps this classification one body for every hop and
/// every SDK error type that reaches it, which the workspace's single integration-test binary
/// links unoptimised, and leaves it a function of nothing but EC2's answer.
```

The hop that does NOT use it — src/state/ec2.rs:322-341:
```
/// Whether `instance_type` runs on the AWS Nitro System, as EC2's instance-type catalog
/// reports it (`InstanceTypeInfo$Hypervisor`); `None` when EC2 did not answer, so the
/// capability is not established — a type nothing reported at all included.
...
pub async fn instance_type_is_nitro(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    instance_type: Option<&str>,
) -> Option<bool> {
    let instance_type = instance_type.filter(|instance_type| !instance_type.is_empty())?;
    let described = client(ctx, region)
        .describe_instance_types()
        .instance_types(::aws_sdk_ec2::types::InstanceType::from(instance_type))
        .send()
        .await
        .ok()?;
```
(`.ok()?` discards the error without ever reaching `refusal_code`/`answered_refusal`.)

The two sibling hops in the SAME file that do use it — src/state/ec2.rs:192 (the instance hop):
```
            let established = refused_lookup(refusal_code(&error).as_deref());
```
and src/state/ec2.rs:361-384 (the account-grant hop):
```
pub async fn serial_console_access_enabled(
...
) -> Result<Option<bool>, HopRefusal> {
...
        Err(error) => {
            let established = answered_refusal(refusal_code(&error).as_deref());
...
            match established {
                Some(refusal) => Err(refusal),
                None => Ok(None),
            }
```

What the handler does with each — src/ops/send_serial_console_ssh_public_key.rs:347-348 (the two classified hops are refused with the hop's own failure):
```
        let owner_access = owner_access.map_err(crate::state::push_refusal::hop_refused)?;
        let found = found.map_err(crate::state::push_refusal::hop_refused)?;
```
while the unclassified catalog hop's swallowed failure reaches src/ops/send_serial_console_ssh_public_key.rs:405:
```
        if let Some(instance_type) = instance.serial_console_unsupported_type() {
```
which is `None` for an unestablished capability (src/state.rs:483-487: `self.instance_type.as_deref().filter(|_| self.serial_console_supported == Some(false))`), so the push falls through to `state.push_serial_console_key(...)` at src/ops/send_serial_console_ssh_public_key.rs:423 and answers `success: true` at :434.

The handler's own comment claiming the hop rule is shared — src/ops/send_serial_console_ssh_public_key.rs:296-302:
```
        // The instance and the account's serial-console status are both EC2's to report, so
        // EC2 is asked for them BEFORE this service's store is locked ... a hop EC2 REFUSED is an answer, and
        // one neither of them stands in for — same rule, and the same helper, as
        // `SendSSHPublicKey` (`crate::state::ec2::InstanceLookup::resolve`).
```

Test coverage: `a_refused_hop_is_read_from_the_code_ec2_answered_it_with` (src/state/ec2.rs:794-866) pins the refusal reading for the INSTANCE hop only — twelve rows including `("an operation no EC2 of this emulator serves yet", Some("NotImplemented"), InstanceLookup::Refused(HopRefusal::Failed))` at :837-841 — and `a_serial_console_push_is_refused_only_for_a_hypervisor_ec2_reports_as_not_nitro` (tests/all/ec2_owned_instances.rs:445) spans only the three answers the catalog GIVES (nitro, not nitro, no hypervisor). No test in the crate exercises a catalog hop EC2 refused, so the divergence is unpinned in either direction.

## Steps to Reproduce

1. Read src/state/ec2.rs:24-32: a hop EC2 answered with an error code is an ANSWER, and an answer refusing the CALL must refuse the push through `super::push_refusal::hop_refused`.
2. Read src/state/ec2.rs:192 and :361-384: the instance hop and the account-grant hop each pass their failure through `refusal_code`/`answered_refusal`, and the handler refuses the push with it (src/ops/send_serial_console_ssh_public_key.rs:347-348).
3. Read src/state/ec2.rs:330-341: `instance_type_is_nitro` writes `…send().await.ok()?`, so an EC2 answer carrying a refusal code and a hop nothing answered both become the same `None`.
4. Mount an emulator with both Amazon EC2 and EC2 Instance Connect, launch an instance of a type EC2's catalog reports as NOT Nitro (e.g. the `m3.medium` row of tests/all/ec2_owned_instances.rs), and grant the account serial-console access.
5. Have EC2 answer `DescribeInstanceTypes` with any error envelope (a throttling code such as `RequestLimitExceeded`, a caller refusal such as `AuthFailure`, or any other code) while `DescribeInstances` keeps answering normally.
6. Call `SendSerialConsoleSSHPublicKey` with that `InstanceId`, `SerialPort: 0` and an 80-character `SSHPublicKey`.
7. Observe HTTP 200 with `Success: true` and the key stored in `serial_console_keys`: the refusal EC2 answered the catalog hop with was discarded, where the same refusal on either sibling hop is answered with ThrottlingException / AuthException / ServiceException — and the instance's type, which EC2 does not support for the serial console, is never reported as `EC2InstanceTypeInvalidException`.
