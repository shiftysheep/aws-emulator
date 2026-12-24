Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ec2instanceconnect#AWSEC2InstanceConnectService
Issue-Commit: 0cbc1017944499eeaeac5d02cd63eae8e46e1273

# An error EC2 itself answered the DescribeInstances hop with is classified as "EC2 could not be asked at all", so the four seeded fixture instances decide the push

_Filed: 2026-12-14T22:26:54Z_
_Operation: SendSSHPublicKey | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0cbc1017944499eeaeac5d02cd63eae8e46e1273`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both pushes resolve the instance they are served against through `crate::state::ec2::instance`, and its error arm classifies the EC2 hop's outcome into `InstanceLookup::Absent` (EC2 holds no such instance) or `InstanceLookup::Unanswered` (nothing is known, so the caller falls back to this service's own seeded registry).

The classification is done on `refusal_code(&error)` — the SDK error's `code()` — and ONLY the two `InvalidInstanceID.*` codes are treated as an answer. Every OTHER code falls into the `_` arm and becomes `Unanswered`, under a comment asserting "Anything else means the hop never reached a service that could answer for an instance". That assertion is contradicted by the very helper the match scrutinises: `refusal_code`'s own doc says it is "The error code EC2 answered a refusal with" — a code exists precisely BECAUSE a service answered the hop with an error envelope. So any EC2 answer that refuses the `DescribeInstances` call rather than the id (a throttling refusal, an authorization refusal, a dry-run refusal, or the 501 `NotImplemented` a scaffolded EC2 operation answers) is filed as "EC2 could not be asked at all".

The consequence is that `InstanceLookup::resolve` then reads `super::seed_instances()` — four hardcoded fixture instances (`i-0a1b2c3d4e5f60718`, `i-0b2c3d4e5f6071829`, `i-0c3d4e5f607182930`, `i-0d4e5f60718293041`) — and the push is decided against them. A `SendSSHPublicKey` at `i-0a1b2c3d4e5f60718` then answers HTTP 200 `Success: true` and stores a key (and lands it on a guest) in an emulator where EC2 answered and holds no instance under that id at all. That is the exact outcome both the registry's own doc and the crate's EC2-mounted suite state must not happen: "in an emulator that mounts EC2 these records are not what decides a push".

This is a different code site, a different comment and a different trigger from the already-open `SendSerialConsoleSSHPublicKey`/wrong-behavior issue (20261206T065734Z), which is about a SUCCESSFUL `DescribeInstances` answer whose `Instance$State` name this service cannot read (`ec2.rs:166-178`). Here the hop ends in an EC2 *error* answer and never reaches that code at all.

## Evidence

The rule the module states for when the fallback registry is read — services/service-com-amazonaws-ec2instanceconnect-awsec2instanceconnectservice/src/state/ec2.rs:15-20:
```
//! What EC2 answers decides the push: an instance it reports is the instance the push is
//! served against, and an id it does not hold is `EC2InstanceNotFoundException`. Only when
//! EC2 cannot be asked AT ALL — an emulator with no EC2 mounted, where no service can
//! answer for an instance — is nothing known
//! ([`InstanceLookup::Unanswered`]), and the caller falls back to this service's own
//! registry ([`super::seed_instances`]) rather than inventing an answer here.
```
and the variant it names, src/state/ec2.rs:36-39:
```
    /// EC2 answered, and holds no instance with that id.
    Absent,
    /// EC2 could not be asked at all, so nothing is known about the id.
    Unanswered,
```

The code that breaks it — src/state/ec2.rs:135-151:
```
            // EC2 refusing the id — an id it does not hold, or one it reads as malformed —
            // IS an answer: it holds no such instance. Anything else means the hop never
            // reached a service that could answer for an instance.
            return match refusal_code(&error).as_deref() {
                Some("InvalidInstanceID.NotFound") | Some("InvalidInstanceID.Malformed") => {
                    InstanceLookup::Absent
                }
                _ => {
                    ::tracing::debug!(
                        %region,
                        %instance_id,
                        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                        "Amazon EC2 could not be asked about the instance a key push named"
                    );
                    InstanceLookup::Unanswered
                }
            };
```

The same file refuting that comment's premise — src/state/ec2.rs:294-301:
```
/// The error code EC2 answered a refusal with, when the failure carries one at all.
fn refusal_code<E, R>(error: &::aws_sdk_ec2::error::SdkError<E, R>) -> Option<String>
...
    error.code().map(str::to_string)
```
(a `Some(code)` is by this crate's own words "the error code EC2 ANSWERED a refusal with", so for every `Some(other_code)` the `_` arm's "the hop never reached a service that could answer" is false).

What the `Unanswered` branch then hands the push — src/state/ec2.rs:61-65:
```
            Self::Owned(instance) => Some(instance),
            Self::Absent => None,
            Self::Unanswered => fallback.lock().instance(instance_id).cloned(),
```
reading the hardcoded fixtures, src/state.rs:611-619 and :623-658:
```
/// The instances this service falls back on when EC2 cannot be asked.
///
/// An instance is EC2's resource and a push asks EC2 about the id it names ([`ec2`]), so in
/// an emulator that mounts EC2 these records are not what decides a push. They exist for
/// the emulator that mounts this service ALONE, where no service can answer for an
/// instance ...
pub fn seed_instances() -> Vec<Instance> {
    vec![
        // Nitro, running: both operations succeed against this one.
        Instance::new(
            "i-0a1b2c3d4e5f60718",
            "us-east-1a",
            "m5.large",
            InstanceState::Running,
            true,
        ),
```

The handler that consumes the result and answers 200 off it — src/ops/send_ssh_public_key.rs:301-302 and :406-431:
```
        let owner_says = crate::state::ec2::instance(ctx, &region, &input.instance_id).await;
        let found = owner_says.resolve(&input.instance_id, &store);
```
```
        let request_id = state.next_request_id();
        state.push_ssh_key(
            &input.instance_id,
            &input.instance_os_user,
            &input.ssh_public_key,
            &request_id,
            now,
        );
```

Test coverage: the EC2-mounted suite pins the opposite outcome for exactly these seeded ids, but only for an EC2 that answers `DescribeInstances` successfully — tests/all/ec2_owned_instances.rs:382-398:
```
    // Rows: an id nothing ever launched, and the id of an instance of this account's own
    // Region that EC2 was never asked to create (the seeded fixture ids of this service,
    // which EC2 does not hold either — with EC2 mounted, its answer is what decides).
    let seeded = ec2ic::state::seed_instances();
    ...
        assert_eq!(
            error_code(&body),
            "EC2InstanceNotFoundException",
```
No test drives an EC2 that answers the hop with a refusal code other than `InvalidInstanceID.*`, so the `_` arm's classification is unpinned; no comment or test in the crate justifies treating an answered EC2 refusal as "could not be asked at all".

## Steps to Reproduce

1. Read src/state/ec2.rs:15-20 and :36-39: `InstanceLookup::Unanswered` is defined as "EC2 could not be asked at all" / "an emulator with no EC2 mounted", and it is the ONLY case in which the seeded fallback registry decides a push.
2. Read src/state/ec2.rs:135-151: the error arm maps only `InvalidInstanceID.NotFound` and `InvalidInstanceID.Malformed` to `Absent`; every other outcome of `refusal_code(&error)` — including `Some(other_code)` — becomes `Unanswered`.
3. Read src/state/ec2.rs:294 in the same file: `refusal_code` is documented as "The error code EC2 answered a refusal with", i.e. a `Some(code)` exists only because EC2 answered — contradicting the `_` arm's comment "Anything else means the hop never reached a service that could answer for an instance".
4. Mount both EC2 Instance Connect and Amazon EC2 on one engine (as tests/all/ec2_owned_instances.rs:70-78 does) and make EC2's `DescribeInstances` answer the in-process hop with any service error carrying a code other than `InvalidInstanceID.*` (a throttling/authorization refusal, or route the hop at an EC2 operation that answers the scaffold's 501 `NotImplemented`).
5. Call `SendSSHPublicKey` with `InstanceId: "i-0a1b2c3d4e5f60718"` (a `seed_instances()` fixture id EC2 holds no instance under), a valid `InstanceOSUser` and `SSHPublicKey`.
6. Observe HTTP 200 with `Success: true` and a key stored under that id in `pushed_keys` (read it with `active_ssh_key`), instead of the `EC2InstanceNotFoundException` that tests/all/ec2_owned_instances.rs:382-398 pins for every seeded id once EC2 is mounted — the push was decided by four hardcoded fixtures after EC2 had in fact answered.
