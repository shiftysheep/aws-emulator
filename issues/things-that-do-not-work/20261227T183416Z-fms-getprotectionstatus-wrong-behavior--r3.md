Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: b53f5811db2c41f82f51558f7001565cd4dace15

# policy_resource_types hands the ResourceTypeList sentinel to the ARN matcher as if it were a resource type, the one value PutPolicy's own reader excludes

_Filed: 2026-12-27T18:34:16Z_
_Operation: GetProtectionStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b53f5811db2c41f82f51558f7001565cd4dace15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A `Policy` document may put its resource types in `ResourceTypeList` and set `ResourceType` to the literal sentinel `"ResourceTypeList"`. This crate has TWO readers of "which resource types does this policy document name?", and they disagree about that sentinel.

`PutPolicy`'s reader (`scoped_resource_types`) deliberately drops it: a `ResourceType` of `ResourceTypeList` is not a resource type, it is a pointer saying the types live in the other member, which is exactly why the same file refuses a sentinel with an empty `ResourceTypeList` behind it.

`crate::state::policy_resource_types` — the reader `GetProtectionStatus` uses to decide which Shield Advanced attacks are "against the resources this policy protects" — pushes `policy.resource_type` unconditionally, sentinel included. So for a stored policy written in the sentinel form, the string `ResourceTypeList` is passed to `arn_names_one_of_resource_types` as a declared resource type. Because `resource_type_service("ResourceTypeList")` finds no `AWS::<Service>::<Type>` service segment, `arn_service_names_resource_type` returns `true` unconditionally for it (state.rs:3581-3586), so the sentinel is weighed on the ARN's resource field alone: any attacked resource whose ARN resource field carries a `resource-type-list` / `resource-type-lists` keyword is classified as protected by the policy and reported in the `Data` document, even though the policy's real `ResourceTypeList` never named that type.

The same `policy_resource_types` doc claims the two members "are read the one way"; the sentinel is precisely the value for which they are not.

## Evidence

PutPolicy's reader EXCLUDES the sentinel — services/service-com-amazonaws-fms-awsfms-20180101/src/ops/put_policy.rs:323-333:

```
/// Every resource type this policy document puts in the policy's scope: the
/// `ResourceType` member unless it is the [`RESOURCE_TYPE_LIST_SENTINEL`], plus
/// every entry of `ResourceTypeList`.
fn scoped_resource_types(policy: &Policy) -> Vec<&str> {
    let mut scoped: Vec<&str> = Vec::new();
    if policy.resource_type != RESOURCE_TYPE_LIST_SENTINEL {
        scoped.push(policy.resource_type.as_str());
    }
    scoped.extend(policy.resource_type_list.iter().flatten().map(String::as_str));
    scoped
}
```

with `put_policy.rs:229`: `const RESOURCE_TYPE_LIST_SENTINEL: &str = "ResourceTypeList";` and put_policy.rs:366-382, which accepts the sentinel form so long as `ResourceTypeList` is non-empty — so the sentinel IS a storable `ResourceType`.

The protection reader INCLUDES it — services/service-com-amazonaws-fms-awsfms-20180101/src/state/shield_attack_log.rs:307-316:

```
/// Every resource type a stored policy protects: its `Policy$ResourceType`
/// together with every entry of `Policy$ResourceTypeList`, which is "an array of
/// `ResourceType` objects. Use this only to specify multiple resource types. To
/// specify a single resource type, use `ResourceType`" — so a policy that names
/// its types either way is read the one way.
pub fn policy_resource_types(policy: &Policy) -> Vec<String> {
    let mut resource_types = vec![policy.resource_type.clone()];
    resource_types.extend(policy.resource_type_list.iter().flatten().cloned());
    resource_types
}
```

and it is what selects the reported attacks — services/service-com-amazonaws-fms-awsfms-20180101/src/ops/get_protection_status.rs:290-296:

```
        // What the policy says it PROTECTS: the resource types it covers and the
        // Region it was created in, which is what decides whether an attack
        // Shield Advanced recorded was against a resource of this policy.
        let resource_types = crate::state::policy_resource_types(&policy.policy);
```

feeding shield_attack_log.rs:366-369:

```
            if !arn_in_region(&arn, region)
                || !arn_names_one_of_resource_types(&arn, resource_types)
            {
                return None;
            }
```

where the sentinel cannot be refused on the service field — services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:3581-3586:

```
fn arn_service_names_resource_type(service: &str, declared: &str) -> bool {
    let Some(declared_service) = resource_type_service(declared) else {
        return true;
    };
```

with `resource_type_service` (state.rs:3557-3561) answering `None` for any value that is not `AWS::<Service>::<Type>`.

Test coverage: `tests/all/policy_document_validation.rs:409` (`the_resource_type_list_sentinel_needs_a_resource_type_list_behind_it`) pins that the sentinel form is accepted and stored; `tests/all/protection_status.rs` exercises `GetProtectionStatus` but no row stores a policy in the sentinel form, so the divergence is never driven.

## Steps to Reproduce

1. Start the emulator with Firewall Manager and Shield Advanced mounted and call AssociateAdminAccount for the caller so the administrator gate passes.
2. PutPolicy a Shield Advanced policy in the sentinel form: Policy.SecurityServicePolicyData.Type = "SHIELD_ADVANCED", Policy.ResourceType = "ResourceTypeList", Policy.ResourceTypeList = ["AWS::EC2::EIP"]. It is accepted (policy_document_validation.rs:409 pins this).
3. In the Shield Advanced store, record an attack whose resource_arn resource field carries a `resource-type-list` keyword but whose type is NOT AWS::EC2::EIP — e.g. `arn:aws:ec2:us-east-1:123456789012:resource-type-list/abc` — in the policy's Region.
4. Call GetProtectionStatus for that PolicyId.
5. Observe the attack in the `Data` document: `policy_resource_types` passed the literal "ResourceTypeList" to the classifier, which matched the ARN's resource field and (per state.rs:3581-3586) refused nothing on the service field.
6. Compare with the same document read through `put_policy::scoped_resource_types`, which drops the sentinel, so PutPolicy never treated "ResourceTypeList" as a resource type of that policy.
