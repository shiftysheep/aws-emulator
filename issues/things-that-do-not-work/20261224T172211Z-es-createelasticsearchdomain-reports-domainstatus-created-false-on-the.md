Issue-Source: trace-sweep-divergence
Issue-Trace: es-create-domain-autotune-desired-state-enum
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-create-domain-autotune-desired-state-enum
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|CreateElasticsearchDomain|2xx->2xx|$.DomainStatus.Created
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: 3faed7bb079f337a01235d22688dbf44a4972331

# es CreateElasticsearchDomain reports DomainStatus.Created=false on the create response

> _Note: this issue was identified against the code base at commit `3faed7bb079f337a01235d22688dbf44a4972331`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateElasticsearchDomain

## Description
Cause 1 of 1: CreateElasticsearchDomain's response body reports the new domain's creation flag as false instead of true.

AWS: Smithy (com.amazonaws.elasticsearchservice, ElasticsearchDomainStatus$Created, target Boolean): "The domain creation status. True if the creation of an Elasticsearch domain is complete. False if domain creation is still in progress." Amazon ES sets DomainStatus.Created=true on the CreateElasticsearchDomain response itself — the create request has been accepted and the domain resource exists; the fact that the cluster is still being built is reported by DomainStatus.Processing=true, not by Created. The recorded response for this step confirms it: HTTP 200 with $.DomainStatus.Created = true.

Emulator: the same HTTP 200 response carries $.DomainStatus.Created = false. Replay verdict: mismatch, expected 200 / actual 200, detail "$.DomainStatus.Created: value_mismatch (expected True, got False)". No other member of DomainStatus diverged in this step, so this is an isolated projection of the creation flag and not a wider shape problem.

Why: a client that keys off Created to decide whether the create call landed — the documented meaning of the member — concludes the domain was not created and either retries CreateElasticsearchDomain (which then collides with the existing domain name) or polls DescribeElasticsearchDomain waiting for a flag that was already supposed to be set. Infrastructure tooling and waiters that gate on Created/Processing therefore stall or loop on the emulator where they complete against AWS. Because the status is 200 and every other member matches, nothing else signals the problem.

Fix: the CreateElasticsearchDomain handler's DomainStatus projection in the elasticsearchservice service crate (the code that builds ElasticsearchDomainStatus for the create response from the newly stored domain record). It must emit Created=true for a domain whose create request has been accepted, and express in-progress build state through Processing, rather than defaulting Created to the boolean's zero value / to "not finished yet".

Traces: es-create-domain-autotune-desired-state-enum#task#3 (CreateElasticsearchDomain, 200 vs 200, $.DomainStatus.Created true vs false).

Note: this step is not covered by any open es issue — the open es issues in the folder cover the package catalog (20261224T014916Z), GetPackageVersionHistory CreatedAt (20261220T061313Z), the UpdateClone cutover refusal (20261224T040729Z), service-software update reporting (20261224T144315Z) and the engine-version catalog (20261224T144315Z), none of which touches the create response's Created flag.

## Evidence
Fixture es-create-domain-autotune-desired-state-enum, step task#3, operation CreateElasticsearchDomain.
Expected (recorded AWS): HTTP 200, $.DomainStatus.Created = true.
Actual (emulator): HTTP 200, $.DomainStatus.Created = false.
Replay detail, verbatim: "$.DomainStatus.Created: value_mismatch (expected True, got False)"; verdict mismatch; divergence_key service=es|CreateElasticsearchDomain|status=200->200|keys=$.DomainStatus.Created.
Smithy citation: ElasticsearchDomainStatus$Created — "The domain creation status. True if the creation of an Elasticsearch domain is complete. False if domain creation is still in progress."

## Steps to Reproduce
1. Replay fixture es-create-domain-autotune-desired-state-enum against the emulator.
2. At step task#3 the client issues CreateElasticsearchDomain for the domain under test (the Auto-Tune DesiredState scenario's domain).
3. Read $.DomainStatus.Created in the 200 response body.
4. Observed: false. Expected: true, as in the recorded AWS response for the same step.
