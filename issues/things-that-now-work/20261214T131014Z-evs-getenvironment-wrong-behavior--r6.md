Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 3541a511c38e54c20fef4055fb16af7b65d4735a

# An environment created without kmsKeyId reports none, although the member's own documentation names the default key aws/secretsmanager

_Filed: 2026-12-14T13:10:14Z_
_Operation: GetEnvironment | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3541a511c38e54c20fef4055fb16af7b65d4735a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Environment$kmsKeyId` documents BOTH the key the caller may name and the key Amazon EVS uses when the caller names none: "By default, Amazon EVS use the Amazon Web Services Secrets Manager managed key `aws/secretsmanager`." This crate stores the request member verbatim as an `Option` and projects it straight back, so an environment created without `kmsKeyId` reports the member as ABSENT from `CreateEnvironment`, `GetEnvironment` and `DeleteEnvironment` — the caller is never told which key the service used, and cannot tell "no key" from "the Secrets Manager managed key".

The same handler, four lines earlier in the very same struct literal, resolves the documented default of the SIBLING member: `serviceAccessSecurityGroups` is passed through `resolved_service_access_security_groups` precisely so that "every `Environment` projection of the record below reports the group the service actually used". `kmsKeyId` is the one member of that struct whose documented default is dropped instead of resolved, and `StoredEnvironment`'s own field doc concedes it ("when given").

This is NOT the already-open CreateEnvironment/wrong-behavior gap (no VCF credential secrets, no automatic SDDC_MANAGER connector). That issue observes that `kmsKeyId` "is stored and echoed but encrypts nothing"; this one is that a request that names NO key reports no key at all, where the member documents the exact value Amazon EVS uses — a defect that survives whether or not any secret is ever created.

## Evidence

Smithy, `Environment$kmsKeyId` (smithy_query query="doc" shape="Environment" member="kmsKeyId"):
> "The Amazon Web Services KMS key ID that Amazon Web Services Secrets Manager uses to encrypt secrets that are associated with the environment. … By default, Amazon EVS use the Amazon Web Services Secrets Manager managed key `aws/secretsmanager`. You can also specify a customer managed key."

Handler — the member is stored exactly as the request sent it, with no default resolved:
`services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment.rs:971`
```
            kms_key_id: input.kms_key_id,
```

The SIBLING member of the same struct literal, in the same handler, DOES resolve its documented default:
`services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment.rs:944-954`
```
        // "The default security group is used if a custom security group isn't specified"
        // (this operation's doc): a request that names no group is served by the VPC's own
        // default group, resolved ONCE here so every `Environment` projection of the record
        // below reports the group the service actually used
        // ([`crate::state::ec2_resources::resolved_service_access_security_groups`]).
        let service_access_security_groups =
            crate::state::ec2_resources::resolved_service_access_security_groups(
```

The stored record states the asymmetry in its own field docs — `services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:1794-1795` and `:1804-1809`:
```
    /// The KMS key the VCF credential secrets are encrypted with, when given.
    pub kms_key_id: Option<String>,
...
    /// The security groups guarding control-plane access: the ones the create named, or —
    /// when it named none — the VPC's own default group, which "Amazon EVS uses … for
    /// service access" in that case
```

The projection every read goes through echoes the stored `Option` unchanged — `services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:2756-2757`:
```
            kms_key_id: self.kms_key_id.clone(),
            service_access_security_groups: self.service_access_security_groups.clone(),
```

Test coverage: no test in `tests/all/` asserts anything about an environment's `kmsKeyId` — the only `kms` match in the whole test tree is `tests/all/environment_lifecycle.rs:443-445`, which sets `kms_key_id: None` on a Secrets Manager FIXTURE secret, not on an environment. So nothing pins the current absence with a stated reason. The analogous sibling gap was filed and fixed as `20261209T210830Z-evs-getenvironment-wrong-behavior--r5` ("An environment created without serviceAccessSecurityGroups reports none, although the member's own documentation says the VPC's default security group…").

## Steps to Reproduce

1. Seed the account's EC2 store with a VPC and a service access subnet in a single Availability Zone (as tests/all/environment_lifecycle.rs does).
2. Call CreateEnvironment with termsAccepted=true, vcfVersion=VCF-5.2.1, the ten initialVlans blocks, licenseInfo, vcfHostnames, connectivityInfo, four hosts — and NO kmsKeyId member.
3. Read `environment.kmsKeyId` on the CreateEnvironment response, then call GetEnvironment for the same environmentId and read it again.
4. Observe the member is absent in both responses, although `Environment$kmsKeyId` documents the default as the Secrets Manager managed key `aws/secretsmanager` — while `environment.serviceAccessSecurityGroups` in the same response DOES report the VPC's default group for a request that named none.
