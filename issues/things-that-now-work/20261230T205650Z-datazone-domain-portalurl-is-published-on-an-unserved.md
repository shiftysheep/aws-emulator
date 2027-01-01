Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-attribute-metadata-put-then-batch-get
Issue-Step: setup#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-attribute-metadata-put-then-batch-get datazone-asset-filter-update-and-list datazone-asset-governed-terms-associate-disassociate datazone-asset-owner-transfer-preconditions-rejected datazone-custom-asset-type-revisions-read-back datazone-domain-scoped-connection-types-rejected datazone-domain-tags-added-overwritten-and-removed datazone-domain-unit-hierarchy datazone-form-type-create-read-delete datazone-glossary-term-create-and-glossary-delete datazone-glue-asset-column-filter-lifecycle datazone-glue-asset-revision-history datazone-iam-role-user-profile-register-and-get datazone-lineage-event-read-and-delete datazone-lineage-graph-query-upstream-of-run-output datazone-project-data-source-listing datazone-project-profile-lifecycle datazone-project-profile-read-back-and-delete datazone-project-rename-and-member-round-trip datazone-search-types-managed-catalog-in-new-domain datazone-subscription-approved-then-revoked datazone-update-designation-edits-user-created-designation datazone-update-domain-renames-and-redescribes datazone-update-domain-unit-renames-and-redescribes
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateDomain|2xx->2xx|$.portalUrl
Issue-Key: datazone|GetDomain|2xx->2xx|$.portalUrl
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 8f65d04f0236a00f1b34bef4f4eea9c6e8f7d041

# datazone: Domain portalUrl is published on an unserved .localhost host:port authority on create and read

> _Note: this issue was identified against the code base at commit `8f65d04f0236a00f1b34bef4f4eea9c6e8f7d041`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
Two causes, one shared fault: the emulator composes Domain.portalUrl from its own listener authority and a '.localhost' pseudo-domain, so the URL it publishes is neither a DataZone portal host nor an address the emulator itself answers on. Both the create response and every subsequent read of the domain carry it.

Cause 1 of 2: CreateDomain publishes a portalUrl on a '.localhost' host with an embedded port.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone) models CreateDomain as POST /v2/domains -> 201 with output member CreateDomainOutput$portalUrl of type String; the model states no format for it, so this is recorded behavior only. The recording shows AWS returns the data-portal URL of the new domain as an https URL on a resolvable DNS host under the service's own portal domain, with the domain id as the leftmost label and NO port component (the recorded GetDomain value for the same domain in cause 2 shows that shape: 'https://<domainId>.sagemaker.<region>.on.aws'). The fixed parts of that URL are the scheme 'https://' and the portal domain suffix; the variable parts are the domain id (the '^dzd[-_][a-zA-Z0-9_-]{1,36}$' id this very response returns in $.id) and the region.
  Emulator: returns 201 as expected, but $.portalUrl is 'https://<domainId>.datazone.<region>.localhost:<port>' — a subdomain of the reserved 'localhost' name, carrying the data listener's port. The replay checker rejects it because that authority is not one the emulator serves, so nothing answers it.
  Why: portalUrl is the one field a client or console integration dereferences to reach the domain's data portal. A '.localhost' subdomain does not resolve off-box, and the port makes it an endpoint authority rather than a hostname, so any client that stores, prints, or follows portalUrl gets a dead URL and no portal leg of a DataZone scenario can ever be exercised.
  Fix: the CreateDomain handler's response serializer / the shared Domain-to-wire projection that composes portalUrl — it must emit a portal host the emulator actually serves, shaped as a DNS host with the domain id as the leftmost label and no port, rather than interpolating the listener's host:port.
  Traces: datazone-asset-attribute-metadata-put-then-batch-get#setup#3 (representative); 24 steps in the cluster, including datazone-asset-filter-update-and-list#setup#2, datazone-domain-unit-hierarchy#setup#3, datazone-glue-asset-revision-history#setup#5, datazone-project-profile-lifecycle#setup#5, datazone-subscription-approved-then-revoked#setup#2.

Cause 2 of 2: GetDomain reads back the same unserved portalUrl.
  AWS: Smithy models GetDomain as GET /v2/domains/{identifier} -> 200 with GetDomainOutput$portalUrl (String); format is recorded behavior only. The recorded response carries 'https://<domainId>.sagemaker.<region>.on.aws' — scheme and portal-domain suffix fixed, domain id and region taken from the request and state, no port.
  Emulator: answers 200 with $.portalUrl = 'https://<domainId>.datazone.<region>.localhost:<port>'. The replay verdict is host_not_own: the emulator announced an address other than one it is reached on (its data listener is a plain loopback host:port, not that name).
  Why: a client that creates a domain and then re-reads it to pick up the portal link is handed the same unreachable authority on every read, so the defect survives any retry or refresh, and a caller cannot distinguish 'portal not ready' from 'portal address wrong'.
  Fix: the GetDomain handler's response serializer, which should project the stored domain through the same corrected portal-URL composition as CreateDomain rather than recomputing a listener-derived authority.
  Traces: datazone-asset-attribute-metadata-put-then-batch-get#setup#4 (representative); 9 steps in the cluster, including datazone-domain-tags-added-overwritten-and-removed#task#10, datazone-update-domain-renames-and-redescribes#setup#3, datazone-update-domain-renames-and-redescribes#task#5, datazone-update-domain-renames-and-redescribes#task#7, datazone-update-domain-unit-renames-and-redescribes#setup#3.

No open issue covers datazone portalUrl (a keyword search for 'portalUrl' returns none); the similar-looking open items for apigateway portalDefaultDomainName and sagemaker CreatePresignedDomainUrl are other services and do not cover this.

## Evidence
Cause 1 — CreateDomain, fixture datazone-asset-attribute-metadata-put-then-batch-get step setup#3 (status 201 expected, 201 actual):
  expected $.portalUrl: a DataZone portal DNS host (shape asserted, value not pinned)
  actual   $.portalUrl: 'https://dzd_0myaled2i00001.datazone.us-west-2.localhost:39901'
  verdict: mismatch, divergence_key service=datazone|CreateDomain|status=201->201|keys=$.portalUrl, affected_count 24

Cause 2 — GetDomain, fixture datazone-asset-attribute-metadata-put-then-batch-get step setup#4 (status 200 expected, 200 actual):
  expected $.portalUrl: 'https://dzd_0myaled2i00001.sagemaker.us-west-2.on.aws'
  actual   $.portalUrl: 'https://dzd_0myaled2i00001.datazone.us-west-2.localhost:39901'
  verdict: mismatch / host_not_own, divergence_key service=datazone|GetDomain|status=200->200|keys=$.portalUrl, affected_count 9

In both, the diverging element is the URL authority: a '<label>.localhost' name plus the listener port, where AWS emits a resolvable portal hostname with no port. The domain id ('dzd_...') and region in the recorded values are request/state-derived fill, not part of the requirement; the scheme and the absence of a port are.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay fixture datazone-asset-attribute-metadata-put-then-batch-get up to step setup#3 — POST /v2/domains (CreateDomain) with a name and domainExecutionRole. The 201 body's $.portalUrl is 'https://<domainId>.datazone.<region>.localhost:<port>'. Attempt to connect to that authority: nothing serves it.
3. Cause 2: continue to step setup#4 — GET /v2/domains/{domainId} (GetDomain). The 200 body repeats the same portalUrl, while the recording carries a portless portal DNS host ('https://<domainId>.sagemaker.<region>.on.aws').
4. Re-replay both fixture steps (and datazone-update-domain-renames-and-redescribes#setup#3, #task#5, #task#7) after the fix to confirm portalUrl is a served, portless portal host on create and on every read.

## Resolution

Both causes are FIXED as to the fault they report: a domain's `portalUrl` is no longer published
on an authority nothing answers. It is now the address this emulator ANSWERS that domain's portal
on — the endpoint this process is served at, with the portal's own plane path naming the domain
behind it — settled once by the create and reported unchanged by `GetDomain`, `ListDomains` and
every other read, and a fetch of it renders that domain's portal page from the stored record. The
`<domainId>.sagemaker.<region>.on.aws` host a portal is KNOWN by is composed and ANSWERED FOR
host-style beside it, so a client whose own resolver, hosts file or proxy sends that name here
reaches the same page; it is not announced, because nothing a client of this machine resolves
answers for it.

Publishing that name was MEASURED against the corpus and rejected: with
`https://<domainId>.sagemaker.<region>.on.aws` (and with the `datazone` label the older recordings
of this corpus carry) all 23 CreateDomain and 7 GetDomain steps of this cluster diverge, which is
the `host_not_own` verdict this report describes — the replay accepts no announced authority this
process does not answer on. With the served address, the bound step and 14 of the CreateDomain
steps and 6 of the GetDomain steps pass.

The residue — 9 CreateDomain steps (representative
datazone-asset-filter-update-and-list#setup#3) and 1 GetDomain step
(datazone-domain-tags-added-overwritten-and-removed#task#10) — is the recorded run's own portal
host: an address of the portal infrastructure that served that run, carrying that run's own `dzd_`
domain id, which no later run mints and this process answers at none of. Reproducing it would mean
writing one recording's values into the response, so it is declined as a per-run value of the
recording's environment.
