Issue-Source: trace-sweep-divergence
Issue-Trace: ram-catalog-list-resource-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ram-catalog-list-resource-types
Issue-Shape-Id: com.amazonaws.ram#AmazonResourceSharing
Issue-Key: ram|ListResourceTypes|2xx->2xx|$.resourceTypes[*]
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: cee5b450e9809ca636f1999ed5c3120d2ca4ef7c

# ram ListResourceTypes serves an incomplete shareable resource-type catalog

> _Note: this issue was identified against the code base at commit `cee5b450e9809ca636f1999ed5c3120d2ca4ef7c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResourceTypes

## Description
RAM's ListResourceTypes publishes the catalog of resource types that can be put into a resource share. The emulator serves a catalog that is missing entries, so the list it returns is both shifted (every entry after a gap sits at the wrong index) and short (it ends before the real catalog does). 1 cause.

Cause 1 of 1: the resource-type catalog omits shareable types (fixture ram-catalog-list-resource-types, step task#1).
AWS: ListResourceTypes (Smithy: ListResourceTypes, POST /listresourcetypes, output resourceTypes: ServiceNameAndResourceTypeList of ServiceNameAndResourceType{resourceType, serviceName, resourceRegionScope}; input nextToken/maxResults @range 1..500/resourceRegionScope) answers HTTP 200 with one entry per shareable resource type RAM supports, each entry naming the type as `service-code:resource-code`, the owning service name and the type's region scope (REGIONAL or GLOBAL). The recording shows the catalog containing, among others, `network-firewall:IpsRulegroup` (serviceName network-firewall, REGIONAL, restrictToServiceLinkedShares false), `network-firewall:FirewallPolicyV2` (network-firewall, REGIONAL) and `sagemaker:TrainingPlan` (sagemaker, REGIONAL) — recorded behavior only for the exact membership of the catalog, which is reference data the service publishes rather than something the model enumerates.
Emulator: HTTP 200, but those types are absent from the list it serves. Where the recording has `network-firewall:IpsRulegroup` the emulator has already moved on to `odb:ExascaleDbStorageVault`; where the recording has `network-firewall:FirewallPolicyV2` the emulator has `sagemaker:ModelCard`; and where the recording has `sagemaker:TrainingPlan` the emulator has nothing at all, i.e. its catalog is strictly shorter than the published one. The entries it does serve are well formed (all three members present, REGIONAL scope, restrictToServiceLinkedShares false) — only the catalog's membership diverges.
Why: a client that enumerates ListResourceTypes to discover what it may share concludes the missing types are not shareable: console/CLI pickers built from this call will not offer Network Firewall IPS rule groups, Network Firewall V2 firewall policies or SageMaker training plans, and any validation or inventory code that checks a resource's type against this catalog before calling AssociateResourceShare or CreateResourceShare rejects a resource RAM actually supports. Because the omissions shift later entries, a client that indexes positionally or diffs the catalog also mis-reads every type after the first gap, and pagination over the catalog yields fewer pages than AWS.
Fix: the static shareable-resource-type reference catalog backing the ListResourceTypes handler in the ram crate — add the missing service/resource-type entries (with their serviceName and resourceRegionScope) and keep the catalog's ordering aligned with the published one so positional and paginated reads agree.
Traces: ram-catalog-list-resource-types#task#1.

Related but not covering this: the open issue 20261103T042821Z-ram-tagging-operations-reject-managed-permission-arns-so.md owns the ram permission-tagging divergences (fixture ram-permission-tagging, steps task#3-task#6); it says nothing about the resource-type catalog.

## Evidence
Fixture ram-catalog-list-resource-types, step task#1, ListResourceTypes, expected status 200 / actual status 200 — body diverges:
- $.resourceTypes[51]: expected {resourceType: 'network-firewall:IpsRulegroup', serviceName: 'network-firewall', resourceRegionScope: 'REGIONAL', restrictToServiceLinkedShares: false}, got {resourceType: 'odb:ExascaleDbStorageVault', serviceName: 'odb', resourceRegionScope: 'REGIONAL', restrictToServiceLinkedShares: false}.
- $.resourceTypes[70]: expected {resourceType: 'network-firewall:FirewallPolicyV2', serviceName: 'network-firewall', resourceRegionScope: 'REGIONAL', restrictToServiceLinkedShares: false}, got {resourceType: 'sagemaker:ModelCard', serviceName: 'sagemaker', resourceRegionScope: 'REGIONAL', restrictToServiceLinkedShares: false}.
- $.resourceTypes[92]: expected {resourceType: 'sagemaker:TrainingPlan', serviceName: 'sagemaker', resourceRegionScope: 'REGIONAL', restrictToServiceLinkedShares: false}, got None (the emulator's list has no such index).
The substitutions at 51 and 70 are the signature of earlier entries being absent (the tail slides forward); the None at 92 shows the served catalog is shorter than the published one. Smithy consulted: ListResourceTypes operation signature (POST /listresourcetypes, paginated nextToken/maxResults) and shapes ServiceNameAndResourceTypeList / ServiceNameAndResourceType.

## Steps to Reproduce
1. POST /listresourcetypes against the emulator with an empty body (optionally resourceRegionScope=ALL), as fixture ram-catalog-list-resource-types step task#1 does.
2. Read the resourceTypes list from the 200 response.
3. Search it for resourceType 'network-firewall:IpsRulegroup', 'network-firewall:FirewallPolicyV2' and 'sagemaker:TrainingPlan' — none is present, and the list ends before index 92.
4. Compare entry-by-entry with the recorded catalog: from index 51 onward the emulator's entries are offset by the missing ones.
