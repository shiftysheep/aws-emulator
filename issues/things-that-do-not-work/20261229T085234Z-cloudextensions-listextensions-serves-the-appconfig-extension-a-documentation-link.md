Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-update-and-pinned-extension-release
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-update-and-pinned-extension-release
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|ListExtensions|2xx->2xx|$.items[*].documentationLink
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: 85e22b826e1aa4623fcab20ee3bdde8408ec146f

# ListExtensions serves the AppConfig extension a documentation link its publisher does not serve

> _Note: this issue was identified against the code base at commit `85e22b826e1aa4623fcab20ee3bdde8408ec146f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListExtensions

## Description
The extension catalog this service publishes is read-only service DATA: the Extension resource binds only GetExtension, ListExtensions and ListExtensionVersions and no operation publishes a record, so every reader projects the same seeded entry. One of those entries' published addresses is still the emulator's own authoring: the aws:appconfig releases all carry a documentationLink built under the Systems Manager user guide, which is not the guide the AppConfig extension's publisher serves its document under. 1 cause.

Cause 1 of 1: a ListExtensions page reports a catalog item whose documentationLink is not the extension's published documentation page (fixture cloudextensions-profile-update-and-pinned-extension-release, step task#9, ListExtensions, 200 -> 200).

AWS: Smithy (com.amazonaws.cloudextensions#ControlPlane): ListExtensions is http GET /extensions, readonly, paginated(items=items), output items: ExtensionSummaries (required); ExtensionSummary.documentationLink targets Url (@length 12..256, @pattern ^https://([a-zA-Z0-9]([a-zA-Z0-9-]*[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}(/[a-zA-Z0-9._~-]+)*/?$), documented as 'A link to external documentation for this extension.' The model constrains the URL's PRODUCTION (https, a DNS host, no port, no address literal) but not which document it names, so for the CONTENT this is recorded behavior only. What the corpus attests: the published page of this catalog's aws:parameterstore releases is https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-parameter-store.html — the cloud-extensions page for that extension under the user guide of the service the extension reads from (Systems Manager owns Parameter Store). Hypothesis: every entry follows that same published naming, so the document of the aws:appconfig extension is its cloud-extensions page under the AppConfig user guide, not under the Systems Manager one; the shared-guide assumption is the emulator's, and the recording does not support it.

Emulator: the first item of the ListExtensions page reports documentationLink 'https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-appconfig.html'. Replay of step task#9 reports $.items[0].documentationLink host_not_own — the recording asserts this item's shape rather than a literal, so the own-host/attested-address check is what flags it: the emulator announces an address that is neither one it serves nor one the catalog's publisher is attested to serve. The value is not per-run and not request-derived: it is a constant compiled into the seeded catalog, identical on every boot and every listener, and it is attached to all three aws:appconfig releases, so the listing, the single-extension read and the version listing all repeat it.

Why: a client that renders the catalog, or a user who follows the link, is sent to a page under a different service's user guide than the extension the item describes — for the AppConfig extension, to a Systems Manager document. The catalog listing therefore does not match the one AWS serves, link checks and documentation navigation resolve to a page the publisher does not serve at that address, and because the same constant backs every reader the wrong address is served consistently enough to look authoritative.

Fix: the seeded catalog DATA for this service, not the ListExtensions handler — the handler correctly projects release.summary(extension) straight off the record. The per-extension documentation-address production currently fixes one user guide for the whole catalog; an extension's document address is per-extension catalog data and must name the guide its own publisher serves it under (see Traces for file and lines).

Related issues, which do NOT cover this cause: the open 20261224T041936Z-cloudextensions-listextensionversions-serves-emulator-authored-release-text-and.md owns only the ListExtensionVersions cluster (Issue-Step task#10), and the replay marks this ListExtensions cluster with owned_by empty. The earlier 20261225T161611Z-cloudextensions-extension-catalog-serves-emulator-authored-documentation-links.md is resolved, and a resolved issue covers nothing: its fix adopted the cloud-extensions page naming but kept every extension under the Systems Manager user guide, which is what still diverges here.

Traces: cloudextensions-profile-update-and-pinned-extension-release#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 against this checkout: emulator_up true (/__admin/health answered 200 and the :32979 data listener accepts), 112 steps, 100 passed, 12 mismatched, 0 errored, 0 blocked, score 89.3%, 7 divergence clusters, all service=cloudextensions. Exactly ONE cluster has stub_path empty AND owned_by empty — the one filed here; the other six are owned by 20261217T125705Z-cloudextensions-profile-entry-projection-serves-catalog-defaults-instead-of.md and 20261228T014137Z-cloudextensions-updateprofileentry-response-and-validation-errors-diverge-from-the.md.

Cause 1 — cloudextensions-profile-update-and-pinned-extension-release#task#9, ListExtensions, expected 200, actual 200, verdict mismatch, owned_by [], stub_path '':
  $.items[0].documentationLink: host_not_own — expected the extension's published documentation page (the recording asserts the item's shape, reported as '<shaped-not-asserted>', not a literal), got 'https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-appconfig.html'.

Fixed requirement: the member is the address the extension's own publisher serves its document at, produced as the Url shape models it (https scheme, DNS host, no port, no address literal) and read out of the catalog record rather than composed from the request. Attested example of the published naming: the aws:parameterstore releases' recorded link 'https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-parameter-store.html' — cloud-extensions-ext-<extension>.html under the user guide of the service that extension reads from. Variable parts, which are NOT the requirement: which extension an item describes and therefore which guide and page name its address carries. Not variable at all: the emulator's value is a compile-time constant, so it reproduces on every boot and every listener address.

Model evidence (smithy_query on services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json):
  ListExtensions: http GET /extensions, code 200, readonly, paginated(inputToken=nextToken, outputToken=nextToken, pageSize=maxResults, items=items); output items: ExtensionSummaries (required), nextToken: NextToken @length 1..1024 @pattern ^[A-Za-z0-9_-]+$; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500.
  ExtensionSummary.documentationLink -> Url @length 12..256, @pattern ^https://([a-zA-Z0-9]([a-zA-Z0-9-]*[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}(/[a-zA-Z0-9._~-]+)*/?$, doc 'A link to external documentation for this extension.'

Serving code (the defect is seeded DATA, not the handler):
  services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs lines 416-424 — macro cloud_extension_documentation! concatenates 'https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-' + <extension> + '.html', and its doc comment (lines 406-415) states the address is deliberately 'served under one user guide for every extension of the catalog rather than under the guide of whichever service an extension reads from'.
  src/state/catalog.rs line 428 — const APPCONFIG_DOCUMENTATION = cloud_extension_documentation!("appconfig"), attached to all three aws:appconfig releases at lines 475, 485 and 498.
  src/ops/list_extensions.rs — items.push(release.summary(extension)): the page item is projected straight from the record, so the handler needs no change.

## Steps to Reproduce
1. Boot the cloudextensions control-plane emulator from this checkout and confirm /__admin/health answers 200.
2. Replay fixture cloudextensions-profile-update-and-pinned-extension-release from trace set simparity-wire-aws-v1 and stop at step task#9: GET /extensions.
3. Inspect $.items[0].documentationLink on the 200 response: it is 'https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-appconfig.html' — the AppConfig extension's page addressed under the Systems Manager user guide, an address its publisher does not serve. The replay verdict for the member is host_not_own.
4. Compare it with the address the same corpus records for the aws:parameterstore releases, 'https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-parameter-store.html': that page sits under the user guide of the service that extension reads from, which is the published naming the AppConfig entry does not follow.
5. Read the same extension through GET /extensions/aws:appconfig and GET /extensions/aws:appconfig/versions: every release reports the identical address, confirming it is one seeded constant (src/state/catalog.rs lines 416-428) shared by all readers.
6. Re-boot on a different listener address and repeat step 3: the value is unchanged, confirming it is neither per-run nor composed from the request.
