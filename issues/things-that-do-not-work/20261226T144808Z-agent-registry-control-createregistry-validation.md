Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: 0c1dd8696d135829e799cf8d571d9a3760cd7fe2

# Union-member @length/@pattern are applied only to Identifier$domain, so CreateRegistry/UpdateRegistry store claim and lattice values the model refuses

_Filed: 2026-12-26T14:48:08Z_
_Operation: CreateRegistry | Class: validation_

> _Note: this issue was identified against the code base at commit `0c1dd8696d135829e799cf8d571d9a3760cd7fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate carries a dedicated module whose whole purpose is to apply the modelled constraints the framework's validating walk skips because they sit at a UNION member, and whose doc states the rule for EVERY such member "wherever in the request that member sits". The table it is built around has exactly one entry — `Identifier$domain` — and `identifier_refusal` is the module's only public function, called from `CreatePublisher` and nowhere else.

Three union members of this model declare `@length`/`@pattern` directly, and two of them are reachable from `CreateRegistry`'s (and `UpdateRegistry`'s) input:

* `ClaimMatchValueType$matchValueString` — `@length(1, 255)`, `@pattern(^[A-Za-z0-9_.:/-]+$)`
* `ClaimMatchValueType$matchValueStringList` — `@length(min: 1)`
* `SelfManagedLatticeResource$resourceConfigurationIdentifier` — `@length(20, 2048)`, `@pattern(^((rcfg-[0-9a-z]{17})|(arn:...resourceconfiguration/rcfg-[0-9a-z]{17}))$)`

Path into the request: `CreateRegistryRequest$discoveryConfiguration` -> `DiscoveryConfiguration$authorizerConfiguration` (union) -> `customJWTAuthorizer` -> `customClaims` -> `CustomClaimValidationType$authorizingClaimMatchValue` -> `claimMatchValue` (the `ClaimMatchValueType` union); and `customJWTAuthorizer$privateEndpoint` -> `selfManagedLatticeResource` -> `resourceConfigurationIdentifier`.

Because no check runs for those members, an empty `matchValueString`, one holding characters outside the declared class, an empty `matchValueStringList`, or a `resourceConfigurationIdentifier` that is neither an `rcfg-` id nor a VPC Lattice ARN travels into the handler, is persisted verbatim by `effective_discovery_configuration` and is reported back by `GetRegistry`/`UpdateRegistry`/`ListRegistries` — a 202 for a request the module itself says must be refused with the modelled `ValidationException` before any state is read or written. The same input shape is reachable through `UpdateRegistry`'s `UpdatedDiscoveryConfiguration$authorizerConfiguration`.

## Evidence

The crate states the rule for every constrained union member — services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/src/service/union_member_constraints.rs:7-20:
```
//! A member's `@length` and `@pattern` are rules about the REQUEST: a value outside one is
//! refused with the modelled `ValidationException` (HTTP 400) in the one constraint envelope
//! this service states every such refusal in ([`crate::service::stated_refusal`]), before any
//! state this service holds is read or written. That holds for every member a model declares
//! one at, wherever in the request that member sits.
...
//! the schema generated for a UNION's member carries none: a union member is emitted as a
//! bare member schema with no trait map at all ... So every requirement the model states at a
//! union member reaches no request
```
The table has ONE entry — union_member_constraints.rs:66-76:
```
/// What `Identifier$domain` declares — the one member the publisher identifier union carries,
const DOMAIN_NAME: Declared = Declared { min_length: Some(1), max_length: Some(253), pattern: Some(DOMAIN_NAME_PATTERN) };
/// The Smithy member name the publisher identifier union carries its domain at.
const DOMAIN_MEMBER: &str = "domain";
```
and union_member_constraints.rs:92-98 matches only that union:
```
    let (at, declared, value) = match identifier {
        Identifier::Domain(domain) => (
            path::join(&[path::member(member), path::member(DOMAIN_MEMBER)]),
            DOMAIN_NAME,
            domain,
        ),
    };
```
Its only caller is src/ops/create_publisher.rs:208-212 (`grep union_member_constraints|identifier_refusal` matches nothing else under src/).

The model declares constraints at the other union members (smithy_query query=shape shape=ClaimMatchValueType / SelfManagedLatticeResource):
`"ClaimMatchValueType": {"type": "union", "members": {"matchValueString": {"target": "MatchValueString", "length": {"min": 1, "max": 255}, "pattern": "^[A-Za-z0-9_.:/-]+$"}, "matchValueStringList": {"target": "MatchValueStringList", "length": {"min": 1}, ...}}}`
`"SelfManagedLatticeResource": {"type": "union", "members": {"resourceConfigurationIdentifier": {"length": {"min": 20, "max": 2048}, "pattern": "^((rcfg-[0-9a-z]{17})|(arn:[a-z0-9\\-]+:vpc-lattice:...))$"}}}`
and `smithy_query(query="closure", operation="CreateRegistry")` lists both shapes inside CreateRegistry's input closure, reached through `DiscoveryConfiguration$authorizerConfiguration` -> `CustomJWTAuthorizerConfiguration$customClaims` / `$privateEndpoint`.

The handler runs no such check and persists the configuration — src/ops/create_registry.rs:302-304:
```
            discovery_configuration: Some(crate::state::effective_discovery_configuration(
                input.discovery_configuration,
            )),
```
and src/ops/get_registry.rs:205 reports it back: `discovery_configuration: registry.discovery_configuration.clone(),`.

Test coverage: tests/all/publisher_identifier_constraints.rs:7-20 drives this rule for the publisher identifier only ("a value outside what the model declares for the member of `Identifier` the request sets ... is refused"); no test drives a constrained member of `ClaimMatchValueType` or `SelfManagedLatticeResource`, so nothing pins today's acceptance.

## Steps to Reproduce

1. POST /registries with {"name":"jwt","discoveryConfiguration":{"authorizerType":"CUSTOM_JWT","authorizerConfiguration":{"customJWTAuthorizer":{"discoveryUrl":"https://idp.example.com/.well-known/openid-configuration","customClaims":[{"inboundTokenClaimName":"dept","inboundTokenClaimValueType":"STRING","authorizingClaimMatchValue":{"claimMatchValue":{"matchValueString":""},"claimMatchOperator":"EQUALS"}}]}}}}
2. Observe HTTP 202 and a minted registryArn instead of the modelled 400 ValidationException for a value under `MatchValueString`'s @length(min: 1).
3. GET /registries/{registryId} once it is READY and see the empty `matchValueString` reported back in discoveryConfiguration.
4. Repeat with "matchValueString":"has spaces & punctuation" (outside ^[A-Za-z0-9_.:/-]+$), with "matchValueStringList":[] (@length min 1), and with {"privateEndpoint":{"selfManagedLatticeResource":{"resourceConfigurationIdentifier":"not-an-rcfg"}}} — each is accepted and stored.
5. Contrast with POST /publishers {"value":{"domain":"localhost"}}, which the same crate refuses with the constraint envelope, showing the rule is applied for one union member only.
