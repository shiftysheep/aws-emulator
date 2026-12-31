Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-filter-update-and-list
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-filter-update-and-list datazone-custom-asset-type-revisions-read-back datazone-domain-tags-added-overwritten-and-removed datazone-form-type-create-read-delete datazone-glossary-term-create-and-glossary-delete datazone-iam-role-user-profile-register-and-get datazone-lineage-event-read-and-delete datazone-search-types-managed-catalog-in-new-domain datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateDomain|2xx->2xx|$.portalUrl
Issue-Key: datazone|GetDomain|2xx->2xx|$.portalUrl
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 33738e0e6aeb698700383e1bf4499f9055f249ae

# datazone domain portalUrl reports the emulator's own loopback listener instead of a DataZone data-portal URL

> _Note: this issue was identified against the code base at commit `33738e0e6aeb698700383e1bf4499f9055f249ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
2 net-new datazone wire causes that share ONE fault: the domain record's portalUrl is minted from the emulator's own data listener and an emulator-internal path, so it does not have the form of a DataZone data-portal URL, on both the create that mints the domain and every later read of it. 2 causes.

Cause 1 of 2: CreateDomain's $.portalUrl is not a data-portal URL.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models CreateDomain as POST /v2/domains, success 201, with output member portalUrl (String) — "the URL of the data portal for this domain". The model puts no pattern on it, so the FORM is recorded behavior only: the recording's portalUrl is a DataZone data-portal URL for the domain — a URL whose host is derived from the minted dzd_ domain id in the DataZone service domain for the region (of the general form https://<domainId>.datazone.<region>.on.aws), not a path on the API endpoint the request was sent to. The concrete host, region and domain id of any one recording are per-run values; what is required is that portalUrl names a data portal for THAT domain rather than an API-listener path.
  Emulator: the 201 body carries portalUrl 'https://<emulator-host>:<emulator-port>/_aws/datazone-portal/<domainId>' — the emulator's own data-listener address plus an emulator-internal '/_aws/datazone-portal/' path. The status is right (201 -> 201); the portalUrl member's form is what diverges, and it diverges the same way in every run (only the port differs between runs, which is not the finding).
  Why: a client that hands portalUrl to a user, stores it as the domain's portal, or asserts it refers to the domain (the usual console/handoff flow) gets an API-endpoint path under a reserved '/_aws/' prefix that is not a data portal at all and that carries the emulator's internal routing convention into client state. Anything that parses the portal host to recover the domain id or region sees neither.
  Fix: the portalUrl the CreateDomain handler mints onto the stored domain record — derive it from the domain's own id and the service's region in data-portal form, instead of composing the request listener's host/port with an emulator-internal path.
  Traces: datazone-asset-filter-update-and-list#setup#2 (representative, cluster of 9: the same create diverges in datazone-custom-asset-type-revisions-read-back#setup#2, datazone-domain-tags-added-overwritten-and-removed#setup#2, datazone-form-type-create-read-delete#setup#2, datazone-glossary-term-create-and-glossary-delete#setup#2, datazone-iam-role-user-profile-register-and-get#setup#3, datazone-lineage-event-read-and-delete#setup#2, datazone-search-types-managed-catalog-in-new-domain#setup#2, datazone-subscription-approved-then-revoked#setup#2).

Cause 2 of 2: GetDomain reads back the same non-portal URL.
  AWS: Smithy models GetDomain as GET /v2/domains/{identifier}, success 200, with output member portalUrl (String) — the read reports the domain's data-portal URL as stored.
  Emulator: the 200 body reports the same 'https://<emulator-host>:<emulator-port>/_aws/datazone-portal/<domainId>' value, i.e. the read faithfully echoes the wrongly minted value.
  Why: a client that did not keep the create's answer and re-reads the domain to find its portal gets the same non-portal URL, so the defect is not confined to the create's response and cannot be worked around by re-reading.
  Fix: nothing extra in the GetDomain handler beyond the stored value being right — but if portalUrl is computed at read time rather than stored, the same data-portal derivation must be applied in the GetDomain projection as well.
  Traces: datazone-domain-tags-added-overwritten-and-removed#task#10 (cluster of 1).

Both clusters report an EMPTY owned_by, so no open issue carries their replay keys.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, 50 fixtures replayed, 818 steps, 708 passed, 89 mismatched, 1 errored, 20 blocked, score 86.6%, 10 divergence clusters.

Cause 1 — CreateDomain, fixture datazone-asset-filter-update-and-list, step setup#2 (verdict mismatch, affected_count 9):
  expected_status 201, actual_status 201
  $.portalUrl: value_mismatch (expected a data-portal URL for the minted domain — shape-asserted in the recording, got 'https://127.0.0.1:38105/_aws/datazone-portal/dzd_0my6bv6cw00001'; the 127.0.0.1:38105 host:port and the dzd_ id are this run's values — the divergence is the FORM: an API-listener host with an '/_aws/datazone-portal/' path)
  divergence_key: service=datazone|CreateDomain|status=201->201|keys=$.portalUrl
  affected (9): datazone-asset-filter-update-and-list#setup#2, datazone-custom-asset-type-revisions-read-back#setup#2, datazone-domain-tags-added-overwritten-and-removed#setup#2, datazone-form-type-create-read-delete#setup#2, datazone-glossary-term-create-and-glossary-delete#setup#2, datazone-iam-role-user-profile-register-and-get#setup#3, datazone-lineage-event-read-and-delete#setup#2, datazone-search-types-managed-catalog-in-new-domain#setup#2, datazone-subscription-approved-then-revoked#setup#2

Cause 2 — GetDomain, fixture datazone-domain-tags-added-overwritten-and-removed, step task#10 (verdict mismatch, affected_count 1):
  expected_status 200, actual_status 200
  $.portalUrl: value_mismatch (expected a data-portal URL for the domain, got 'https://127.0.0.1:45307/_aws/datazone-portal/dzd_0my6caa5a00001' — a different port in this fixture, same wrong form)
  divergence_key: service=datazone|GetDomain|status=200->200|keys=$.portalUrl

That the two recordings show different ports confirms the port is per-run noise; what is asserted and fails in both is the URL's shape. Model evidence: smithy_query(operation="CreateDomain,GetDomain") — both outputs carry portalUrl as an unconstrained String; no pattern is modeled, so the data-portal form is taken from the recordings. No other member of either response diverges.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Manually: POST /v2/domains with a name and a domainExecutionRole that resolves in the emulator's IAM. Inspect $.portalUrl in the 201 body. Observed: 'https://<emulator-host>:<port>/_aws/datazone-portal/<domainId>'. Expected: a DataZone data-portal URL for the minted domain (host derived from the domain id and the service region, e.g. https://<domainId>.datazone.<region>.on.aws), not a path on the API listener.
4. GET /v2/domains/{domainId} and inspect $.portalUrl — the same value is read back.
5. Re-replay both bundled bindings to confirm each cause is closed: datazone-asset-filter-update-and-list#setup#2 and datazone-domain-tags-added-overwritten-and-removed#task#10.

## Resolution

Causes 1 and 2 are FIXED as to the FORM both report: a domain's `portalUrl` is no longer a path
on the API listener under the reserved `/_aws/` prefix. It is now a data-portal HOST naming the
domain — `<domainId>.datazone.<region>.<zone>[:port]` — the layout a DataZone data portal is
addressed under, with the zone and port being the ones THIS emulator answers on rather than the
zone Amazon Web Services serves its own portals in, and with no path at all. The emulator claims
and serves that host from the stored domain, so the published address is one the caller that read
it can open; the plane path stays served for a client configured with nothing but this emulator's
endpoint URL.

The remaining replay divergence on both keys is the recording's own PER-RUN portal host: with the
host spelled exactly as the recording's zone (`<domainId>.datazone.<region>.on.aws`) the same two
keys still diverge, because the recorded value carries that run's own `dzd_…` domain id, which no
later run mints. Reproducing it would mean writing one recording's id into the response, and
announcing a host in a zone AWS serves would hand a caller an address this emulator does not answer
on — the defect filed and fixed as
`20261109T180500Z-datazone-domain-responses-return-a-portalurl-on-the.md`. That residue is
therefore declined as a per-run value.
