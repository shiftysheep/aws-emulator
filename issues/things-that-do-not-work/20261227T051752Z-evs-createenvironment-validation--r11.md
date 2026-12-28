Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: fe4c42cfe97d010ffe8e54133793bc7ab3691694

# CreateEnvironment never checks the VPC's DHCP option set, although it enforces every other requirement of the same vpcId sentence

_Filed: 2026-12-27T05:17:52Z_
_Operation: CreateEnvironment | Class: validation_

> _Note: this issue was identified against the code base at commit `fe4c42cfe97d010ffe8e54133793bc7ab3691694`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `vpcId` member documentation states three requirements on the VPC an environment is deployed into, all three of them facts of the account's own Amazon EC2 store. `CreateEnvironment` enforces two of them and silently skips the third.

Enforced: "Amazon EVS requires that all VPC subnets exist in a single Availability Zone" (`ec2_resources::network_failures` -> `multi_zone_vpc_clause`) and "The VPC cannot be used with any other deployed Amazon EVS environment" (`state::vpc_is_in_use` -> the `vpcId` clause in the handler).

Not enforced anywhere in the crate: "The VPC that you specify must have a valid DHCP option set with domain name, at least two DNS servers, and an NTP server." A request naming a VPC whose associated DHCP option set states none of those is accepted and the environment is created, so the handler admits a VPC the member doc says it must not.

This is not a gap the crate declines to attempt. `network_failures` already takes the EC2 store lock, looks the VPC record up by id (`store.vpcs.contains_key(vpc_id)`) and then reads further EC2 facts about that VPC in the same pass; the module header says that store "is also what decides whether the network a request names is one an environment can be deployed into AT ALL". The EC2 crate models the option set the check needs: every VPC record names its `DhcpOptionsId` and the sets themselves live in `ComAmazonawsEc2Amazonec2State::dhcp_options` as `DhcpConfiguration` key/value entries (`domain-name`, `domain-name-servers`, and `ntp-servers` for a set `CreateDhcpOptions` wrote), with a Region default minted by `default_dhcp_options_id`. So the fact is both reachable and decidable from the one store this helper already reads; nothing in the crate explains why this one clause of the three is left out — the DHCP sentence appears in the handler's own header and nowhere else in `src/`.

Effect: the emulator reports an environment as created (and goes on to provision ten VLAN subnets and launch four bare-metal hosts) in a VPC whose DHCP settings, by the member's own words, are what "configure your VCF appliances and hosts", so a caller that depends on the service to catch a misconfigured VPC gets a 200 instead of the modelled `ValidationException`.

## Evidence

Smithy, `CreateEnvironmentRequest$vpcId` (smithy_query query="doc", shape="CreateEnvironmentRequest", member="vpcId"), one paragraph, three sentences:
> "Amazon EVS requires that all VPC subnets exist in a single Availability Zone in a Region where the service is available."
> "The VPC that you specify must have a valid DHCP option set with domain name, at least two DNS servers, and an NTP server. These settings are used to configure your VCF appliances and hosts."
> "The VPC cannot be used with any other deployed Amazon EVS environment."

The same DHCP sentence is quoted in the handler's own header and then never acted on:
- services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment.rs:335-337 — "//!   available. The VPC that you specify must have a valid DHCP option set with domain name, //!   at least two DNS servers, and an NTP server. These settings are used to configure your //!   VCF appliances and hosts."
- `grep -i dhcp` over the whole crate's `src/` matches only that header line; no helper, clause or constant exists for it.

The two sibling sentences ARE enforced, through the helper that already holds the VPC record:
- src/ops/create_environment.rs:514-518 — `failures.extend(crate::state::ec2_resources::network_failures(&*self.engine, &input.vpc_id, &input.service_access_subnet_id,));`
- src/state/ec2_resources.rs:212-214 (the helper's own census of what it checks) — "/// Every failure of the preconditions that the network a `CreateEnvironment` request /// names is one an environment can be deployed into: the VPC exists, all of ITS subnets /// exist in a single Availability Zone, and the service access subnet is one of them."
- src/state/ec2_resources.rs:235-242 — `if !store.vpcs.contains_key(vpc_id) { return vec![invalid_vpc_clause(vpc_id)]; } ... if zones.len() > 1 { failures.push(multi_zone_vpc_clause(vpc_id, &zones)); }`
- src/ops/create_environment.rs:688-695 — `let vpc_carries_another_environment = state.vpc_is_in_use(&region, &input.vpc_id); if vpc_carries_another_environment { failures.push(crate::state::field_failure("vpcId", "is already used by another deployed Amazon EVS environment, which Amazon EVS does not support",)); }`
- src/state/ec2_resources.rs:16-20 (module header) — "That store is also what decides whether the network a request names is one an environment can be deployed into AT ALL ... so it is read there and nowhere else ([`network_failures`])."

The fact is modelled in the store this helper reads:
- services/service-com-amazonaws-ec2-amazonec2/src/state.rs:187-193 — "The DHCP option set a VPC reports is a RESOURCE of its own, not a fact of the VPC, so it lives in [`ComAmazonawsEc2Amazonec2State::dhcp_options`] keyed by `DhcpOptionsId` and the VPC record only names it."
- services/service-com-amazonaws-ec2-amazonec2/src/state/store.rs:1959 — `pub dhcp_options: BTreeMap<String, DhcpOptions>,`
- services/service-com-amazonaws-ec2-amazonec2/src/state/vpcs_and_security_groups.rs:341-357 — the Region default set, carrying only `DHCP_OPTION_DOMAIN_NAME` and `DHCP_OPTION_DOMAIN_NAME_SERVERS` at `AMAZON_PROVIDED_DNS` (no NTP server, one DNS entry).
- services/service-com-amazonaws-ec2-amazonec2/src/ops/create_dhcp_options.rs:276 and ops/associate_dhcp_options.rs:219 — a caller-created set with any configurations is stored and associated onto `vpc.dhcp_options_id`, so a conforming set is expressible.

Test coverage of the two sibling clauses (which a fix must leave passing): tests/all/vpc_single_availability_zone.rs:128 `a_vpc_whose_subnets_span_two_availability_zones_is_refused`, tests/all/create_environment_network_membership.rs:153 and :400. No test in the suite mentions DHCP options; the VPCs they register through `register_vpc` inherit the Region default set above, so a fix has to give those fixtures a conforming option set.

## Steps to Reproduce

1. Read the `vpcId` member doc: smithy_query(query="doc", shape="CreateEnvironmentRequest", member="vpcId") — note the sentence "The VPC that you specify must have a valid DHCP option set with domain name, at least two DNS servers, and an NTP server."
2. Open services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment.rs and read the precondition block (lines 456-853): the `vpcId` clauses applied are `network_failures` (line 514) and `vpc_is_in_use` (line 688); nothing reads a DHCP option set.
3. grep -i dhcp over services/service-com-amazonaws-evs-amazonelasticvmwareservice/src — the only match is the quoted doc line at create_environment.rs:335; there is no clause, constant or helper for the requirement.
4. Read src/state/ec2_resources.rs:226-251: `network_failures` already locks EC2's store and resolves the VPC record, which carries `dhcp_options_id`, and the sets are in `ComAmazonawsEc2Amazonec2State::dhcp_options` (ec2 state/store.rs:1959).
5. Through the emulator: create an EC2 VPC and one subnet in it, create a DHCP option set whose configurations are empty (or leave the VPC on the Region default, which has one DNS server and no NTP server), then call CreateEnvironment naming that `vpcId`. The call answers 200 with an `environment` in CREATING instead of the modelled `ValidationException` naming `vpcId`.
