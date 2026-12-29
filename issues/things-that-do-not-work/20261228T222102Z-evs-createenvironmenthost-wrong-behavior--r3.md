Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 1f078abb12baf3927683f5a2563e0cffbc78de10

# The host-name uniqueness read is introduced as "some OTHER environment", contradicting both the code it guards and the sibling comment that states the scope 100 lines below

_Filed: 2026-12-28T22:21:02Z_
_Operation: CreateEnvironmentHost | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1f078abb12baf3927683f5a2563e0cffbc78de10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateEnvironmentHost` reads the DNS-hostname uniqueness fact once, before it borrows the addressed environment mutably, and the comment above that read states the SCOPE of the fact as "some OTHER environment". The helper it calls walks EVERY environment the store holds, this one included, and the handler's own second comment — the one beside the `failures.push` that consumes the same value — says so explicitly. So the same handler states two incompatible scopes for one value, and the one stated first is the one the code does not implement.

The stated reason attached to the wrong scope makes it actively misleading: "so it is read before this environment is borrowed" is only necessary BECAUSE the walk covers this environment too — if the scope really were other environments only, the addressed environment's own hosts could be read off the mutable borrow and the pre-read would be unnecessary. A maintainer who trusts the first comment and "simplifies" the read to the borrowed environment, or who narrows the helper to exclude `self`, would silently drop cross-environment uniqueness for the very environment the request names — the rule `HostInfoForCreate$hostName` states.

No response changes today; this is a stated-rule-versus-code contradiction inside one handler of this crate.

## Evidence

The scope stated FIRST, above the read:

`services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment_host.rs:280-283`
```
        // Whether some OTHER environment already has a host of this name: the
        // uniqueness the doc states is across environments, so it is read before
        // this environment is borrowed.
        let host_name_is_taken = state.host_name_is_taken(&input.host.host_name);
```

The scope stated SECOND, in the same handler, where the same value is consumed:

`services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment_host.rs:377-386`
```
        // "DNS hostnames for hosts must be unique across Amazon EVS environments and
        // within VCF": the scope is every environment, THIS one included, which is what
        // `host_name_is_taken` walks, comparing the name as the DNS name it is.
        if host_name_is_taken {
            failures.push(crate::state::field_failure(
                "host.hostName",
                "is already used by a host of an Amazon EVS environment; host DNS hostnames \
                 must be unique across environments",
            ));
        }
```

The code, which implements the SECOND reading — it walks `self.environments.values()` with no exclusion of the addressed environment:

`services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:3895-3902`
```
    pub fn host_name_is_taken(&self, host_name: &str) -> bool {
        self.environments.values().any(|environment| {
            environment.is_live()
                && environment
                    .live_hosts()
                    .any(|host| same_dns_name(&host.host_name, host_name))
        })
    }
```

and its own doc, which agrees with the second comment and not the first:

`services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:3882-3886`
```
    /// Whether some host of some environment this service holds already carries
    /// `host_name`: "DNS hostnames for hosts must be unique across Amazon EVS
    /// environments and within VCF" (`HostInfoForCreate$hostName` doc), so the scope is
    /// every environment and not one 
```

Test coverage of the behaviour (which is correct — only the first comment is wrong): `tests/all/vcf_hostname_uniqueness.rs`, `tests/all/host_name_case.rs`, `tests/all/host_name_dns_comparison.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment_host.rs` and read the comment at lines 280-282: it says the read answers "Whether some OTHER environment already has a host of this name".
2. Read the comment at lines 377-379 of the same file, over the branch that consumes that very value: it says "the scope is every environment, THIS one included, which is what `host_name_is_taken` walks".
3. Open `src/state.rs:3895` and confirm `host_name_is_taken` iterates `self.environments.values()` with no filter excluding the addressed environment — the second comment's reading, not the first's.
4. Confirm the behavioural consequence of trusting the first comment: narrowing the walk to other environments would let a second host of the SAME environment take a DNS hostname an existing host of it already carries, which `HostInfoForCreate$hostName` forbids.
