Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-update-and-pinned-extension-release
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-update-and-pinned-extension-release
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|ListExtensionVersions|2xx->2xx|$.items[*].documentationLink
Issue-Key: cloudextensions|ListExtensionVersions|2xx->2xx|$.items[*].overview
Issue-Key: cloudextensions|ListExtensionVersions|2xx->2xx|$.items[*].releaseNotes
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: 75f428ee636989b8cb5bc651b5b3feea14371a48

# cloudextensions ListExtensionVersions serves emulator-authored release text and documentation link

> _Note: this issue was identified against the code base at commit `75f428ee636989b8cb5bc651b5b3feea14371a48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListExtensionVersions

## Description
ListExtensionVersions reports each release of a catalog extension out of the seeded catalog record, and for the published aws:parameterstore releases the per-release human-facing text it serves is the emulator's own wording rather than the published release content, while the per-item documentationLink is composed from the listener the request arrived on instead of being read out of the release record. 1 cause.

Cause 1 of 1: a ListExtensionVersions page reports a release whose overview, releaseNotes and documentationLink are emulator-authored rather than the published ones (fixture cloudextensions-profile-update-and-pinned-extension-release, step task#10, ListExtensionVersions, 200 -> 200).

AWS: recorded behavior only for the catalog CONTENT — the Smithy model constrains the envelope, not the published text. Smithy (com.amazonaws.cloudextensions#ControlPlane): ListExtensionVersions GET /extensions/{identifier}/versions -> ListExtensionVersionsOutput.items: ExtensionSummaries (required); ExtensionSummary.overview targets Description_256 (@length 1..256, @pattern ^[^ \p{Cc}][^\p{Cc}]*$), ExtensionSummary.releaseNotes targets String_12_512 (@length 12..512), ExtensionSummary.documentationLink targets Url (@length 12..256, @pattern ^https://([a-zA-Z0-9]([a-zA-Z0-9-]*[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}(/[a-zA-Z0-9._~-]+)*/?$). So documentationLink is REQUIRED by the model to be a DNS-hosted https URL with no port and no address literal; the recording shows it is the published documentation page for the extension, identical to the one GetExtension reports for the same release, and that overview/releaseNotes are the release author's published strings (the recorded 1.0.0 release of aws:parameterstore carries the catalog overview 'Retrieve parameters stored in Parameter Store and use them in your application for environment variables and other use-cases.' and the release notes 'Initial version of extension').

Emulator: the same page reports a different, shorter overview and different release notes for that release, and a documentationLink rooted at the endpoint the request reached. Replay of step task#10 reports $.items[0].overview expected 'Retrieve parameters stored in Parameter Store and use them in your application for environment variables and other use-cases.', got 'Reads parameters from Parameter Store.'; $.items[0].releaseNotes expected 'Initial version of extension', got 'First released version of the extension.'; $.items[0].documentationLink resource_not_identified — expected the published documentation page, got '<scheme>://<listener-host:port>/cloudextensions/parameterstore' (one run's value was 'https://127.0.0.1:44565/cloudextensions/parameterstore'; the host, port and scheme are per-run and are NOT the requirement — the requirement is that the value is the release's published, DNS-hosted, portless https documentation URL). The handler reads the base off the request before composing an item: services/service-com-amazonaws-cloudextensions-controlplane/src/ops/list_extension_versions.rs line 192 takes crate::state::announced_documentation_base(ctx) and line 250 hands it to release.summary(extension, &announced_base), and that module's own header (lines 15-18) states the documentationLink is deliberately rooted at the reached endpoint rather than a host the emulator does not serve.

Why: a client paging an extension's release history is shown release notes and an overview that are not the ones the extension author published, so it cannot tell releases apart by their notes or render a catalog listing that matches AWS. Worse, a client that validates the response against the model rejects it outright: an address literal with a port matches neither half of the Url @pattern, so a strict SDK deserialization fails on every item of every page, and a client that follows the link is sent back into the control-plane endpoint, which serves no document.

Fix: the ListExtensionVersions item projection and the seeded catalog data behind it — the per-release overview/releaseNotes strings in services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs must carry the published text, and the summary projection (Release::summary in src/state.rs, called from src/ops/list_extension_versions.rs line 250) must read documentationLink out of the release record instead of composing it from crate::state::announced_documentation_base(ctx). The published documentation URL is catalog data, not an address derived from the request's endpoint.

Related open issue, which does NOT cover this: 20261220T144314Z-cloudextensions-extension-catalog-serves-an-emulator-authored-aws.md owns the GetExtension and ListExtensions clusters (its Issue-Key list names GetExtension and ListExtensions only); the replay marks this ListExtensionVersions cluster as owned by nothing, so it is filed here.

Traces: cloudextensions-profile-update-and-pinned-extension-release#task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health 200 and the :40333 data listener accepts; 112 steps, 86 passed, score 76.8%). 1 net-new divergence cluster, service=cloudextensions, stub_path empty and owned_by empty:

cloudextensions-profile-update-and-pinned-extension-release#task#10 — ListExtensionVersions, expected 200, actual 200, verdict mismatch:
  $.items[0].overview: value_mismatch — expected 'Retrieve parameters stored in Parameter Store and use them in your application for environment variables and other use-cases.', got 'Reads parameters from Parameter Store.'
  $.items[0].releaseNotes: value_mismatch — expected 'Initial version of extension', got 'First released version of the extension.'
  $.items[0].documentationLink: resource_not_identified — expected the published Parameter Store extension documentation page, got 'https://127.0.0.1:44565/cloudextensions/parameterstore' in that run. Fixed requirement: a DNS-hosted https URL with no port, matching Url's modeled @pattern and identical to the link the same release reports elsewhere in the catalog. Variable/per-run and NOT part of the requirement: the host, port and scheme of the emulator's listener.

Model evidence (smithy_query on services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json):
  ListExtensionVersions: http GET /extensions/{identifier}/versions, output items: ExtensionSummaries (required), paginated(items=items).
  ExtensionSummary.overview -> Description_256 @length 1..256, @pattern ^[^ \p{Cc}][^\p{Cc}]*$, doc 'A short summary of what the extension does, suitable for a catalog listing.'
  ExtensionSummary.releaseNotes -> String_12_512 @length 12..512, doc 'Author-provided notes describing what changed in this release.'
  ExtensionSummary.documentationLink -> Url @length 12..256, @pattern ^https://([a-zA-Z0-9]([a-zA-Z0-9-]*[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}(/[a-zA-Z0-9._~-]+)*/?$, doc 'A link to external documentation for this extension.'

Serving code: services/service-com-amazonaws-cloudextensions-controlplane/src/ops/list_extension_versions.rs line 192 (announced_documentation_base(ctx)) and line 250 (release.summary(extension, &announced_base)); module header lines 15-18 document the endpoint-rooted link as intentional. Release text comes from the seeded records in src/state/catalog.rs.

## Steps to Reproduce
1. Boot the cloudextensions control-plane emulator from this checkout (/__admin/health answers 200).
2. Replay fixture cloudextensions-profile-update-and-pinned-extension-release and stop at step task#10: GET /extensions/aws:parameterstore/versions.
3. Compare $.items[0].overview and $.items[0].releaseNotes with the recorded response: the emulator returns 'Reads parameters from Parameter Store.' and 'First released version of the extension.' instead of the published overview and 'Initial version of extension'.
4. Inspect $.items[0].documentationLink: it is '<scheme>://<the host:port this request reached>/cloudextensions/parameterstore' rather than the release's published documentation URL, and it cannot match the Url @pattern the model declares for that member (no port or address literal is admitted).
5. Re-request the same path through a different listener address and observe documentationLink changes with the endpoint, confirming it is composed from the request rather than read from the release record.
