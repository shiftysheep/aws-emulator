Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-filter-update-and-list
Issue-Step: setup#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-filter-update-and-list datazone-custom-asset-type-revisions-read-back datazone-domain-tags-added-overwritten-and-removed datazone-form-type-create-read-delete datazone-glossary-term-create-and-glossary-delete datazone-iam-role-user-profile-register-and-get datazone-lineage-event-read-and-delete datazone-search-types-managed-catalog-in-new-domain datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateDomain|2xx->2xx|$.portalUrl
Issue-Key: datazone|GetDomain|2xx->2xx|$.portalUrl
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 533241018915f7e7083f5ce86727a894ce974499

# datazone: domain portalUrl advertises the emulator's own origin and /_aws portal path instead of AWS's data-portal address form

> _Note: this issue was identified against the code base at commit `533241018915f7e7083f5ce86727a894ce974499`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
Two net-new datazone wire divergences with one shared fault: every response that reports a domain's data-portal address serves a URL of the emulator's own making — the origin the request arrived on, plus the emulator's reserved /_aws/datazone-portal/{domainId} path — rather than a value of the form AWS reports for portalUrl. Both the create path and the read path diverge on that single member; the HTTP status and every other member of both bodies are correct. 2 causes.

Shared contract (cited once): Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) gives CreateDomainOutput and GetDomainOutput a portalUrl member of type String, documented "The URL of the data portal for this Amazon DataZone domain." (smithy_query query="doc" shape="GetDomainOutput" member="portalUrl"). The model puts no pattern or length on it, so the FORM is recorded behavior only: the fixtures do not assert the literal text (the recorded value is shape-asserted), they assert its shape — an AWS-served data-portal address, i.e. an https URL on a DataZone-owned portal host derived from the domain, with no port and no further path. The emulator's value does not satisfy that shape, which is what the replay reports. The concrete host, port and domain id in any one recording or run are per-run values and are not themselves the requirement; the requirement is the shape of the advertised address.

Cause 1 of 2: CreateDomain reports an emulator-origin portalUrl.
  AWS: CreateDomain is POST /v2/domains, success 201, with portalUrl among its output members and the contract above; the recording's 201 carries a portal address of AWS's own form.
  Emulator: answers the correct 201 with every other member matching, but $.portalUrl is the request's endpoint followed by /_aws/datazone-portal/{domainId} (a loopback origin with the emulator's ephemeral data port in the run observed) — minted by crate::state::data_portal_url (services/service-com-amazonaws-datazone-datazone/src/state/data_portal.rs:49-62, path at lines 34-47). The replay reports value_mismatch against the recorded value's shape.
  Why: portalUrl is handed to a caller to FOLLOW and to parse — console links, deep links and tooling that derives the portal host or checks it belongs to the service all read it. A client that validates or pattern-matches the advertised portal address rejects the emulator's value, and one that stores it persists an address tied to a single emulator process rather than to the domain.
  Fix: the data-portal address producer the domain handlers project portalUrl through (crate::state::data_portal_url) and the CreateDomain response projection. Note the crate documents a deliberate tradeoff there (data_portal.rs:1-23, 49-54): it publishes its own origin so the advertised address leads back to the emulator, which also serves that path (data_portal_route). Reconciling wire fidelity with that reachability goal is the fix's design decision; as it stands the member diverges from the recorded shape on every domain response.
  Traces: datazone-asset-filter-update-and-list#setup#2 (representative; cluster of 9 — the same CreateDomain step of datazone-custom-asset-type-revisions-read-back, datazone-domain-tags-added-overwritten-and-removed, datazone-form-type-create-read-delete, datazone-glossary-term-create-and-glossary-delete, datazone-iam-role-user-profile-register-and-get (setup#3), datazone-lineage-event-read-and-delete, datazone-search-types-managed-catalog-in-new-domain and datazone-subscription-approved-then-revoked).

Cause 2 of 2: GetDomain reports the same emulator-origin portalUrl on the read path.
  AWS: GetDomain is GET /v2/domains/{identifier}, success 200, with the same portalUrl member and contract; the recording's 200 carries the portal address of AWS's form, i.e. a read of a domain reports the same kind of address the create advertised.
  Emulator: answers 200 with every other member matching and $.portalUrl again the emulator's origin plus /_aws/datazone-portal/{domainId}, so a re-read confirms the diverging address rather than correcting it.
  Why: as above, on the path a client actually uses to resolve a domain it did not create itself.
  Fix: the same data-portal address producer, reached from the GetDomain response projection (and from every other domain projection that reports portalUrl, e.g. the DomainSummary list path), so one change covers all of them.
  Traces: datazone-domain-tags-added-overwritten-and-removed#task#10 (cluster of 1).

No open issue carries the replay key of either cluster (both report an empty owned_by and an empty stub_path).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-9370dae6c6e74b749c016af1d703034a-1798222635617): emulator_up true, 50 fixtures replayed, 818 steps, 706 passed, 88 mismatched, 24 blocked, score 86.3%, 10 divergence clusters.

Cause 1 — CreateDomain, fixture datazone-asset-filter-update-and-list, step setup#2 (verdict mismatch, affected_count 9), expected_status 201, actual_status 201:
  $.portalUrl: value_mismatch
    expected: the recorded AWS data-portal address (the fixture asserts the value's shape, not its literal text)
    actual:   'https://127.0.0.1:35243/_aws/datazone-portal/dzd_0my3bw2hq00001' — the emulator origin the request arrived on plus its reserved portal path; the host, port and domain id there are that run's values, the defect is the FORM of the advertised address
  divergence_key: service=datazone|CreateDomain|status=201->201|keys=$.portalUrl
  Other cluster members: datazone-custom-asset-type-revisions-read-back#setup#2, datazone-domain-tags-added-overwritten-and-removed#setup#2, datazone-form-type-create-read-delete#setup#2, datazone-glossary-term-create-and-glossary-delete#setup#2, datazone-iam-role-user-profile-register-and-get#setup#3, datazone-lineage-event-read-and-delete#setup#2, datazone-search-types-managed-catalog-in-new-domain#setup#2, datazone-subscription-approved-then-revoked#setup#2.

Cause 2 — GetDomain, fixture datazone-domain-tags-added-overwritten-and-removed, step task#10 (verdict mismatch, affected_count 1), expected_status 200, actual_status 200:
  $.portalUrl: value_mismatch
    expected: the recorded AWS data-portal address (shape-asserted)
    actual:   'https://127.0.0.1:39239/_aws/datazone-portal/dzd_0my3cawk000001' — same construction, different per-run origin
  divergence_key: service=datazone|GetDomain|status=200->200|keys=$.portalUrl

No status, error code or error message diverges for either cause; the only diverging JSON path is $.portalUrl. Smithy cited: CreateDomain POST /v2/domains (http code 201) and GetDomain GET /v2/domains/{identifier} (http code 200), both with output member portalUrl -> String, documented "The URL of the data portal for this Amazon DataZone domain.", unconstrained by pattern or length. Emulator source: services/service-com-amazonaws-datazone-datazone/src/state/data_portal.rs:32-62 (DATA_PORTAL_PLANE, data_portal_path, data_portal_url).

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-asset-filter-update-and-list, step setup#2 (CreateDomain). Manually: POST /v2/domains with a name, a domainExecutionRole and a serviceRole (domainVersion V2) and read $.portalUrl in the 201 body. Observed: the emulator's own origin (scheme://host:port the request arrived on) followed by /_aws/datazone-portal/{domainId}. Expected: an AWS-form data-portal address for the domain. Repeats on the same step of the eight other fixtures listed in the evidence.
4. Cause 2: fixture datazone-domain-tags-added-overwritten-and-removed, step task#10 (GetDomain). GET /v2/domains/{domainId} for that domain and read $.portalUrl in the 200 body: the same emulator-origin address is reported on the read path.
5. Re-replay both bundled bindings to confirm each cause is closed: datazone-asset-filter-update-and-list#setup#2 and datazone-domain-tags-added-overwritten-and-removed#task#10.
