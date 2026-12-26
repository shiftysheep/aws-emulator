Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-update-and-pinned-extension-release
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-update-and-pinned-extension-release
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|ListExtensions|2xx->2xx|$.items[*].documentationLink
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.description
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.documentationLink
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: 64a3ff4fd6f675d7b140bc9ea25eb656d2c7a48d

# cloudextensions extension catalog serves emulator-authored documentation links and description

> _Note: this issue was identified against the code base at commit `64a3ff4fd6f675d7b140bc9ea25eb656d2c7a48d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListExtensions

## Description
The extension catalog this service publishes is read-only service DATA (the Extension resource binds only GetExtension, ListExtensions and ListExtensionVersions, and no operation publishes one), so every reader projects the same seeded records. Two of those records' human-facing, published fields are the emulator's own authoring rather than the published catalog content: the per-release documentationLink points at the Lambda-extensions documentation page of the owning service instead of the cloud-extensions documentation page the catalog publishes, and the aws:parameterstore long description is a re-written paraphrase. Because both readers project the same record, the same wrong values are served by the listing and by the single-extension read. 2 causes.

Cause 1 of 2: ListExtensions reports a catalog item whose documentationLink is not the extension's published cloud-extensions documentation page (fixture cloudextensions-profile-update-and-pinned-extension-release, step task#9, ListExtensions, 200 -> 200).
AWS: Smithy (com.amazonaws.cloudextensions#ControlPlane): ListExtensions GET /extensions -> ListExtensionsOutput.items: ExtensionSummaries (required), paginated(items=items); ExtensionSummary.documentationLink targets Url (@length 12..256, @pattern ^https://([a-zA-Z0-9]([a-zA-Z0-9-]*[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}(/[a-zA-Z0-9._~-]+)*/?$), doc 'A link to external documentation for this extension.' The model constrains the URL's production but not which document it names, so for the CONTENT this is recorded behavior only: the recording of this corpus pins the published page for the same catalog's aws:parameterstore release as https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-parameter-store.html — i.e. the cloud-extensions document under the owning service's userguide, not that service's Lambda-extension page. Hypothesis: every entry in this catalog follows that same published naming, so the AppConfig extension's link is its cloud-extensions page under the appconfig userguide rather than appconfig-integration-lambda-extensions.html.
Emulator: the first item of the ListExtensions page reports documentationLink 'https://docs.aws.amazon.com/appconfig/latest/userguide/appconfig-integration-lambda-extensions.html' — the AWS AppConfig Lambda-extension page. Replay verdict for $.items[0].documentationLink is host_not_own (the recording did not assert a literal value for this item, so the shape check is what flags it). The value is not composed per request: it is the constant APPCONFIG_DOCUMENTATION in the seeded catalog.
Why: a client that renders the catalog, or a user who follows the link, is sent to the documentation of a different feature (the Lambda extension integration) than the extension the item describes, so the catalog listing does not match the one AWS serves and the link does not document the resource it is attached to.
Fix: the seeded catalog data for this service — the per-extension documentation-link constants that every summary projection reads (see Traces for the file and lines). Not the ListExtensions handler itself: it correctly projects release.summary(extension) out of the record.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#9.

Cause 2 of 2: GetExtension reports an emulator-authored long description and the same non-published documentationLink for aws:parameterstore (fixture cloudextensions-profile-update-and-pinned-extension-release, step task#11, GetExtension, 200 -> 200).
AWS: Smithy (com.amazonaws.cloudextensions#ControlPlane): GetExtension GET /extensions/{identifier} (query 'version') -> GetExtensionOutput with description: Description_2048 (@length 1..2048, @pattern ^[^\s\p{Cc}]([^\p{Cc}]|[\t\n\r])*$), doc "A full description of the extension's purpose and functionality", and documentationLink: Url (same @length 12..256 and @pattern as above). The TEXT itself is recorded behavior only: the recording shows the published description of the Parameter Store extension is 'The Parameter Store extension caches parameters from AWS Systems Manager Parameter Store in memory. The extension returns cached values while they are fresh, and calls the Parameter Store GetParameter or GetParameters operation only when the TTL is expired.' and the published documentationLink is 'https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-parameter-store.html'. Both are fixed published strings of the catalog record, not values derived from the request; the only request-derived part of this response is which extension and release is addressed.
Emulator: the same read answers 200 with description 'Parameter Store, a capability of AWS Systems Manager, provides secure, hierarchical storage for configuration data management and secrets management. This extension retrieves parameters stored in Parameter Store and serves them to your application from a cache it keeps, so one parameter read repeatedly costs one call to Parameter Store until its cached value expires.' ($.description value_mismatch) and documentationLink 'https://docs.aws.amazon.com/systems-manager/latest/userguide/ps-integration-lambda-extensions.html' ($.documentationLink host_not_own).
Why: a client reading one extension out of the catalog is shown a description no AWS catalog publishes — so a console or catalog UI rendering it differs from AWS, text comparisons and search over the description fail — and is linked to the Parameter Store Lambda-extension page instead of the cloud-extensions page for that extension. Because the same record backs ListExtensionVersions, the wrong link is served consistently everywhere, which makes it look authoritative.
Fix: the seeded catalog data — the Extension record's description string and the per-extension documentation-link constants (see Traces). The GetExtension handler already reads both straight off the record and needs no change.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#11.

Related open issue, which does NOT cover either cause: 20261224T041936Z-cloudextensions-listextensionversions-serves-emulator-authored-release-text-and.md owns only the ListExtensionVersions cluster (its Issue-Key list names ListExtensionVersions and its Issue-Step is task#10); the replay marks these two clusters with owned_by empty. The earlier 20261220T144314Z-cloudextensions-extension-catalog-... issue that issue's prose names is no longer open, and a resolved issue covers nothing.

## Evidence
Replay of trace set simparity-wire-aws-v1 against this checkout: emulator_up true (/__admin/health answered 200 and the :43077 data listener accepts), 112 steps, 90 passed, 22 mismatched, score 80.4%, 12 divergence clusters, all service=cloudextensions. Exactly two clusters have stub_path empty AND owned_by empty — the two bundled here.

Cause 1 — cloudextensions-profile-update-and-pinned-extension-release#task#9, ListExtensions, expected 200, actual 200, verdict mismatch:
  $.items[0].documentationLink: host_not_own — expected the extension's published cloud-extensions documentation page (the recording asserts the item's shape, not a literal), got 'https://docs.aws.amazon.com/appconfig/latest/userguide/appconfig-integration-lambda-extensions.html'.

Cause 2 — cloudextensions-profile-update-and-pinned-extension-release#task#11, GetExtension, expected 200, actual 200, verdict mismatch:
  $.description: value_mismatch — expected 'The Parameter Store extension caches parameters from AWS Systems Manager Parameter Store in memory. The extension returns cached values while they are fresh, and calls the Parameter Store GetParameter or GetParameters operation only when the TTL is expired.', got 'Parameter Store, a capability of AWS Systems Manager, provides secure, hierarchical storage for configuration data management and secrets management. This extension retrieves parameters stored in Parameter Store and serves them to your application from a cache it keeps, so one parameter read repeatedly costs one call to Parameter Store until its cached value expires.'
  $.documentationLink: host_not_own — expected 'https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-parameter-store.html', got 'https://docs.aws.amazon.com/systems-manager/latest/userguide/ps-integration-lambda-extensions.html'.
Neither field is per-run: both are constants compiled into the seeded catalog, so they reproduce on every boot and on every listener.

Model evidence (smithy_query on services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json):
  ListExtensions: http GET /extensions, output items: ExtensionSummaries (required), paginated(items=items); errors ValidationException 400, AccessDeniedException 403, InternalServerException 500, ThrottlingException 429.
  GetExtension: http GET /extensions/{identifier}, input identifier: ExtensionId (httpLabel, required, @length 6..49, @pattern ^[a-z0-9]{3,16}:[a-z][a-z0-9]+([_-][a-z0-9]+)*$), extensionVersion: SemanticVersion (httpQuery 'version'); output description: Description_2048 @length 1..2048, documentationLink: Url @length 12..256 @pattern ^https://([a-zA-Z0-9]([a-zA-Z0-9-]*[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}(/[a-zA-Z0-9._~-]+)*/?$.

Serving code (the defect is seeded DATA, not the handlers):
  services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs line 412 — const APPCONFIG_DOCUMENTATION = 'https://docs.aws.amazon.com/appconfig/latest/userguide/appconfig-integration-lambda-extensions.html', attached to all three aws:appconfig releases at lines 462, 472, 485.
  src/state/catalog.rs line 420 — const PARAMETERSTORE_DOCUMENTATION = 'https://docs.aws.amazon.com/systems-manager/latest/userguide/ps-integration-lambda-extensions.html', attached to both aws:parameterstore releases at lines 561 and 569.
  src/state/catalog.rs lines 548-556 — the aws:parameterstore Extension.description literal that GetExtension reports.
  src/ops/list_extensions.rs line 207 — items.push(release.summary(extension)), projected straight from the record.
  src/ops/get_extension.rs lines 228 and 231 — documentation_link: release.documentation_link.clone(), description: extension.description.clone().

## Steps to Reproduce
1. Boot the cloudextensions control-plane emulator from this checkout and confirm /__admin/health answers 200.
2. Replay fixture cloudextensions-profile-update-and-pinned-extension-release.
3. At step task#9 (GET /extensions) inspect $.items[0].documentationLink: it is 'https://docs.aws.amazon.com/appconfig/latest/userguide/appconfig-integration-lambda-extensions.html', the AWS AppConfig Lambda-extension page, not the extension's published cloud-extensions documentation page.
4. At step task#11 (GET /extensions/aws:parameterstore) compare $.description with the recorded response: the emulator serves the 'Parameter Store, a capability of AWS Systems Manager, provides secure, hierarchical storage...' paraphrase instead of the published 'The Parameter Store extension caches parameters from AWS Systems Manager Parameter Store in memory...' text.
5. In the same response inspect $.documentationLink: it is '.../systems-manager/latest/userguide/ps-integration-lambda-extensions.html' instead of the published '.../systems-manager/latest/userguide/cloud-extensions-ext-parameter-store.html'.
6. Re-boot on a different listener and repeat: both values are unchanged, confirming they are seeded catalog constants (src/state/catalog.rs lines 412, 420, 548-556) rather than per-run or request-derived values.
