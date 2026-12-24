Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: 2b592a83cb8711f6361fe89be93d6e3f863506c4

# An AMI policy is accepted with ResourceLocations LOCAL_ZONE, a value that member's own documentation gives to custom snapshot policies only

_Filed: 2026-12-23T07:52:00Z_
_Operation: CreateLifecyclePolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `2b592a83cb8711f6361fe89be93d6e3f863506c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PolicyDetails$ResourceLocations` carries a member-level bracket ("[Custom snapshot and AMI policies only]") AND a per-VALUE bracket on its `LOCAL_ZONE` bullet alone ("[Custom snapshot policies only]"). The crate's policy-type admission table judges the MEMBER (admitting it for both the snapshot and the AMI management types) and never judges the value, so a create whose `PolicyDetails` states `PolicyType: IMAGE_MANAGEMENT` together with `ResourceLocations: ["LOCAL_ZONE"]` is accepted with HTTP 200, stored, and reported back by `GetLifecyclePolicy` — although the only documented reading of `LOCAL_ZONE` is reserved to custom snapshot policies.

Nothing else catches it. The one other rule that reads `ResourceLocations` is the creation-destination pairing, and it refuses nothing here: it is keyed off a schedule's `CreateRule.Location`, and an AMI policy may state no `CreateRule.Location` at all (that member IS in the type table as snapshot-only), so `creation_destination_violation` short-circuits on `schedule.create_rule.as_ref()?.location.as_deref()?` and returns `None`. The result is a stored AMI policy whose configuration says its source resources live in a Local Zone while the policy type that reading belongs to is the other one.

The same `WrittenConfiguration` table is run by `UpdateLifecyclePolicy`, so the replacement-configuration path accepts the same value for the same reason; the fix belongs in the shared table in `src/state/policy_type.rs` / `src/state/configuration_members.rs` and covers both write paths at once.

## Evidence

Smithy — `smithy_query(query="shape", shape="PolicyDetails")`, member `ResourceLocations`:
  "<b>[Custom snapshot and AMI policies only]</b> The location of the resources to backup. ... <li><p><b>[Custom snapshot policies only]</b> If the source resources are located in a Local Zone, specify <code>LOCAL_ZONE</code>. In this case, the policy targets all resources of the specified type with matching target tags across all Local Zones in the Region.</p></li>"
(the `CLOUD` and `OUTPOST` bullets of the same list carry no such bracket — only `LOCAL_ZONE` does.)

The handler side — the admission entry that reads only the member-level bracket, services/service-com-amazonaws-dlm-dlm-20180112/src/state/policy_type.rs:159-164:
```
    RestrictedMember {
        name: RESOURCE_LOCATIONS_MEMBER,
        admitted: SNAPSHOT_AND_IMAGE_TYPES,
        container: None,
        stated: resource_locations_stated,
    },
```
and the module doc that justifies it, policy_type.rs:46-50:
```
//! * `PolicyDetails$ResourceLocations`, `PolicyDetails$TargetTags`,
//!   `PolicyDetails$Schedules` and `PolicyDetails$Parameters` — "[Custom
//!   snapshot and AMI policies only]", so the two snapshot and AMI management
//!   types admit them ...
```
The nested `[Custom snapshot policies only]` on the `LOCAL_ZONE` bullet is never mentioned, and the table carries no value-level admission at all (`RestrictedMember` is a member name plus a `stated: fn(..) -> bool` predicate — configuration_members.rs:95-114).

The crate DOES honour that identical bracket on the paired member — policy_type.rs:177-182:
```
    RestrictedMember {
        name: "Location",
        admitted: SNAPSHOT_TYPE_ONLY,
        container: Some(SCHEDULES_MEMBER),
        stated: create_rule_location_stated,
    },
```
(`CreateRule$Location` = "[Custom snapshot policies only] Specifies the destination for snapshots created by the policy"), so the snapshot-only reading is enforced for the destination and skipped for the resource location it is paired with.

Why no other rule saves it — src/state/creation_destination.rs:139-161:
```
pub fn creation_destination_violation(
    details: Option<&PolicyDetails>,
) -> Option<InvalidRequestException> {
    let details = details?;
    let location = stated_resource_location(details.resource_locations.as_deref()?)?;
    details
        .schedules
        .as_ref()?
        .iter()
        .enumerate()
        .find_map(|(position, schedule)| {
            let destination = schedule.create_rule.as_ref()?.location.as_deref()?;
```
and the crate's own test proving an AMI policy can state no destination for that walk to read — tests/all/cross_region_copy_creation_location.rs:642-648:
```
/// A policy whose type may not state a creation destination AT ALL is refused
/// for that member ... `CreateRule$Location` is "[Custom snapshot policies only]"
async fn an_ami_policy_is_refused_for_the_member_it_may_not_state() {
```
The same module's doc also quotes the `ResourceLocations` sentence with the restricting bracket elided — creation_destination.rs:17-21:
```
//! `PolicyDetails$ResourceLocations` — "The location of the resources to backup.
//! If the source resources are located in a Region, specify `CLOUD` ... If the
//! source resources are located in a Local Zone, specify `LOCAL_ZONE` ... If the
//! source resources are located on an Outpost in your account, specify
//! `OUTPOST`" ...
```

Test coverage: tests/all/creation_destination_resource_location.rs drives the whole `ResourceLocationValues` x `LocationValues` matrix, but only on `"PolicyType": "EBS_SNAPSHOT_MANAGEMENT"` (line 250) and one `"PolicyType": "EVENT_BASED_POLICY"` case (line 679); tests/all/policy_type_configuration_members.rs exercises member-level admission only (its `LOCAL_ZONE_LOCATION` row at line 422-429 is `CreateRule.Location`, not `ResourceLocations`). No test anywhere pins an AMI policy being ACCEPTED with `ResourceLocations: ["LOCAL_ZONE"]`, so nothing in the crate justifies today's behaviour.

## Steps to Reproduce

1. POST /policies signed for us-east-1 with body: {"ExecutionRoleArn": "arn:aws:iam::<emulator account>:role/AWSDataLifecycleManagerDefaultRole", "Description": "ami local zone", "State": "ENABLED", "PolicyDetails": {"PolicyType": "IMAGE_MANAGEMENT", "ResourceTypes": ["INSTANCE"], "ResourceLocations": ["LOCAL_ZONE"], "TargetTags": [{"Key": "backup", "Value": "daily"}], "Schedules": [{"Name": "daily", "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS", "Times": ["09:00"]}, "RetainRule": {"Count": 3}}]}}
2. Observe HTTP 200 and a minted PolicyId (expected: InvalidRequestException / HTTP 400 naming PolicyDetails.ResourceLocations, because the LOCAL_ZONE bullet is documented "[Custom snapshot policies only]")
3. GET /policies/{PolicyId} and observe Policy.PolicyDetails.ResourceLocations == ["LOCAL_ZONE"] stored on a policy whose PolicyType is IMAGE_MANAGEMENT
4. Compare with the same request where the schedule also carries "CreateRule": {"Location": "LOCAL_ZONE", ...}: that one IS refused, for the member `Location`, showing the crate enforces the identical "[Custom snapshot policies only]" bracket on the paired member but not on this value
5. PATCH /policies/{PolicyId} with the same PolicyDetails and observe the replacement is accepted too, since UpdateLifecyclePolicy runs the same WrittenConfiguration table
