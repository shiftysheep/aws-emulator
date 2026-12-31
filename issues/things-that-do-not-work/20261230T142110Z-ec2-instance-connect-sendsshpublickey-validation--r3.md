Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.ec2instanceconnect#AWSEC2InstanceConnectService
Issue-Commit: f6fe29250242dfd9fce32873300f4d713820e8d5

# An AvailabilityZone whose suffix contains a digit is read as naming a zone, so the zone-name refusal is skipped and the owner of the instance is asked after all

_Filed: 2026-12-30T14:21:09Z_
_Operation: SendSSHPublicKey | Class: validation_

> _Note: this issue was identified against the code base at commit `f6fe29250242dfd9fce32873300f4d713820e8d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendSSHPublicKey`'s first zone stage is documented as deciding, from the request ALONE, whether the `AvailabilityZone` the caller named NAMES a zone at all: "a zone name is `<region><letter>`, so the Region the name begins with either publishes a zone with that letter or does not". It delegates that question to `crate::state::unrecognized_zone_message` -> `::service_common::aws_availability_zones::is_availability_zone`, which splits the name with `split_zone` — and `split_zone` takes the Region part to be everything up to and including the LAST digit in the value, not the Region's own trailing number.

So for a value whose suffix after the Region number itself contains a digit — e.g. `us-east-1a2b`, which the modelled `@length 6..32` and `@pattern ^(\w+-){2,3}\d+\w+$` both admit — the split yields Region `us-east-1a2` and letter `b`. No table entry matches `us-east-1a2`, so `zone_letters` falls back to the default `a|b|c`, `b` is "published", and `is_availability_zone` answers true. The value is therefore read as NAMING a zone even though the Region the name begins with (`us-east-1`) publishes no zone with the letter `a2b` — exactly the case the crate's own test row `("us-east-1az", …)` ("A two-letter suffix, which no Region publishes") is there to refuse.

Two consequences, both contradicting rules this crate states for itself:

1. The push is no longer decided from the request alone: it falls through to the EC2 hop and the policy gate, so the owner of the instance IS asked about the instance id — which the suite's own invariant for a value that names no zone forbids ("a value that names no zone is decided from the request alone, so the owner of the instance must not be asked about …").
2. For an instance whose Availability Zone nothing reported, `Instance::launched_outside` refuses nothing, so the push is SERVED: HTTP 200, `Success: true`, and the key stored — for an `AvailabilityZone` value that names no Availability Zone at all and that the crate's stated rule prescribes `InvalidArgsException` ("Unrecognized zone us-east-1a2b") for. Where the instance's zone WAS reported the push is still refused, but with the wrong fact: it states the zone the instance was launched in instead of the zone-name refusal the first stage owns.

This is a different defect from the already-fixed case-sensitivity gap on the same member (20261208T040121Z-…-validation--r2, about the two stages disagreeing on ASCII case): the case normalisation is intact, it is the SPLIT POINT between the Region part and the zone letter that mis-reads the name.

## Evidence

The rule the handler states for this stage — services/service-com-amazonaws-ec2instanceconnect-awsec2instanceconnectservice/src/ops/send_ssh_public_key.rs:19-23:
```
//! 2. the `AvailabilityZone`, when the request names one, NAMES an Availability Zone — a
//!    zone name is `<region><letter>`, so the Region the name begins with either publishes
//!    a zone with that letter or does not — else `InvalidArgsException` naming the zone
//!    alone ([`crate::state::unrecognized_zone_message`]). Also decided from the request
//!    ALONE, so it too is answered before anything about an instance is consulted;
```

The same rule on the function that owns it — src/state.rs:241-250:
```
/// The refusal text for an `AvailabilityZone` that names no Availability Zone, or `None`
/// when the value does name one.
///
/// A zone name is `<region><letter>`, so whether a value names a zone at all is decided from
/// the name itself: the Region it begins with either publishes a zone with that letter or
/// does not ([`::service_common::aws_availability_zones::is_availability_zone`], the one
/// published zone list the services in this workspace read).
```
and src/state.rs:255-261:
```
pub fn unrecognized_zone_message(zone: &str) -> Option<String> {
    if ::service_common::aws_availability_zones::is_availability_zone(zone) {
        None
    } else {
        Some(format!("Unrecognized zone {zone}"))
    }
}
```

The reading that contradicts it — services/common/src/aws_availability_zones.rs:58-79:
```
pub fn is_availability_zone(zone: &str) -> bool {
    split_zone(zone).is_some_and(|(region, letter)| {
        zone_letters(region)
            .iter()
            .any(|published| published.eq_ignore_ascii_case(letter))
    })
}
...
/// `zone` split into its Region part and its zone letter(s): the name up to and including
/// the Region's trailing number, and the letters after it.
fn split_zone(zone: &str) -> Option<(&str, &str)> {
    let last_digit = zone.rfind(|c: char| c.is_ascii_digit())?;
    let (region, letter) = zone.split_at(last_digit + 1);
    (!letter.is_empty() && letter.chars().all(|c| c.is_ascii_alphabetic()))
        .then_some((region, letter))
}
```
`rfind` takes the LAST digit anywhere in the value, so `us-east-1a2b` splits as (`us-east-1a2`, `b`); with no table entry for `us-east-1a2`, services/common/src/aws_availability_zones.rs:124-130 falls back to `DEFAULT_ZONE_LETTERS` (:13 — `&["a", "b", "c"]`) and `b` matches, so the value is reported as naming a zone.

That the input is model-allowed — OPERATIONS.md:35: "`AvailabilityZone` (string, len 6..32, pattern ^(\w+-){2,3}\d+\w+$)"; `us-east-1a2b` is 12 characters and matches (`(\w+-){2,3}` = `us-east-`, `\d+` = `1`, `\w+` = `a2b`), so the boundary validator hands it to the handler.

What the handler then does with it — src/ops/send_ssh_public_key.rs:269-280 (stage one passes, nothing is refused) and :392-405 (stage two, reached only after the EC2 hop and the policy gate):
```
        if let Some(zone) = input.availability_zone.as_deref() {
            if let Some(launched_in) = instance.launched_outside(zone) {
```
and `launched_outside` refuses nothing for an instance whose zone nothing reported — src/state.rs:505-509:
```
    pub fn launched_outside(&self, named: &str) -> Option<&str> {
        self.availability_zone
            .as_deref()
            .filter(|launched_in| !launched_in.eq_ignore_ascii_case(named))
    }
```

The invariant the crate's own suite states for a value that names no zone — tests/all/error_status_and_input_constraints.rs:1049-1050 (the closest row, which IS refused because its suffix carries no digit):
```
        // A two-letter suffix, which no Region publishes.
        ("us-east-1az", Fixture::RunningNitro),
```
and the asserts at tests/all/error_status_and_input_constraints.rs:1074-1088:
```
        assert_eq!(
            message,
            format!("Unrecognized zone {zone}"),
...
        assert!(
            !capture.asked_about(INSTANCE_ID),
            "case {case:?}: a value that names no zone is decided from the request alone, so \
             the owner of the instance must not be asked about {INSTANCE_ID}"
        );
```
No row in that table carries a digit after the Region number, so the gap is unpinned; and tests/all/error_status_and_input_constraints.rs:1181-1187 pins that an instance whose zone nothing reported serves the push for every zone the caller names:
```
    let rows: [(Option<&str>, Option<&str>, bool); 11] = [
        (None, None, true),
        (None, Some("us-east-1a"), true),
```
which is the path on which `us-east-1a2b` is answered 200 `Success: true` instead of `InvalidArgsException`.

## Steps to Reproduce

1. Read src/ops/send_ssh_public_key.rs:19-23 and src/state.rs:241-261: a value whose Region publishes no zone with that letter must be refused `InvalidArgsException` "Unrecognized zone <value>", decided from the request alone.
2. Read services/common/src/aws_availability_zones.rs:74-79: `split_zone` takes the Region part to be everything up to the LAST digit in the value, so `us-east-1a2b` splits as Region `us-east-1a2` + letter `b`, and :124-130 then answers the default letters `a|b|c` for that unknown "Region", so `is_availability_zone("us-east-1a2b")` is true.
3. Start an emulator with this service mounted and register a running instance (e.g. `i-0a1b2c3d4e5f60718`) whose `availability_zone` is `None` — the record `ec2::instance` builds from an answer carrying no `Placement$AvailabilityZone`, as tests/all/error_status_and_input_constraints.rs:1200-1202 does.
4. Call `SendSSHPublicKey` with that `InstanceId`, `InstanceOSUser: "ec2-user"`, an 80-character `SSHPublicKey` and `AvailabilityZone: "us-east-1a2b"` (12 characters, matches the modelled pattern, so the boundary validator admits it).
5. Observe HTTP 200 with `Success: true` and the key in `pushed_keys`, although `us-east-1` publishes no zone named `us-east-1a2b` — the refusal the first stage owns was skipped.
6. Repeat with the same instance registered in `us-east-1a`: the push is refused, but with "AvailabilityZone us-east-1a2b is not the Availability Zone of instance i-…, which was launched in us-east-1a" instead of "Unrecognized zone us-east-1a2b", and the EC2 hop for the instance id has already been made — which tests/all/error_status_and_input_constraints.rs:1084-1088 asserts must not happen for a value that names no zone.
