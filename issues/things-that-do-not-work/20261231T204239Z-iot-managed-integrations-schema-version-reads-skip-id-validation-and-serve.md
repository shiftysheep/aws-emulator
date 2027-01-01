Issue-Source: trace-sweep-divergence
Issue-Trace: iot-managed-integrations-schema-version-format-and-filter-validation
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-managed-integrations-schema-version-format-and-filter-validation
Issue-Shape-Id: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Key: iot-managed-integrations|GetSchemaVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iot-managed-integrations|GetSchemaVersion|4xx->4xx|status
Issue-Key: iot-managed-integrations|ListSchemaVersions|4xx->2xx|$.Message
Issue-Key: iot-managed-integrations|ListSchemaVersions|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iot-managed-integrations|ListSchemaVersions|4xx->2xx|status
Issue-Key: iot-managed-integrations|ListSchemaVersions|2xx->2xx|$.Items[*]
Issue-Related: 20261229T142052Z-iot-managed-integrations-validationexception-message-orders-constraints-and-enum-value-sets.md
Issue-Finder-Service: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Trace-Services: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Commit: ee1cb044e9ef99277e3ea5ed655d961bf37244fc

# Schema-version reads skip id validation and serve empty catalog

> _Note: this issue was identified against the code base at commit `ee1cb044e9ef99277e3ea5ed655d961bf37244fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSchemaVersion

## Description
Three net-new causes in the iot-managed-integrations schema-version read path (GetSchemaVersion / ListSchemaVersions). They share one fault: the emulator does not implement the schema-registry identifier validation and catalog that these read operations are built on, so it answers a not-found or a success where AWS answers a ValidationException, and returns an empty page where AWS returns the public schema catalog. All three causes must be closed before this issue is submitted.

Cause 1 of 3: GetSchemaVersion returns 404 ResourceNotFoundException for a malformed SchemaVersionedId instead of 400 ValidationException.
AWS: Smithy (com-amazonaws-iotmanagedintegrations): GetSchemaVersion GET /schema-versions/{Type}/{SchemaVersionedId}; SchemaVersionedId is @required, @length min 7 max 128, @pattern ^[a-zA-Z0-9.]+@(\d+\.\d+(\.\d+)?|\$latest)$; modeled errors include ValidationException (400) and ResourceNotFoundException (404). AWS screens the identifier's shape BEFORE it looks the schema up and answers HTTP 400 with the ValidationException body {"Message": "An invalid SchemaVersionedId is provided."} — that whole sentence is fixed text, it carries no values from the request or from state. Only an identifier that is well formed but names nothing reaches the lookup and gets 404 ResourceNotFoundException.
Emulator: answers HTTP 404 with x-amzn-errortype: ResourceNotFoundException and $.Message 'Request schema not available.' — a not-found verdict (and a message AWS does not use at all) for an identifier AWS never admits to the lookup.
Why: a client cannot tell a client-side identifier bug from a schema that is genuinely absent. SDK retry/handling branches on the error shape, so callers treat a permanent 400 input defect as a missing resource, and callers that legitimately create-then-read see the two cases collapse into one.
Fix: GetSchemaVersion's input validation — reject a SchemaVersionedId failing the modeled length/pattern with ValidationException (400) before the handler consults schema state, and emit AWS's fixed message. This is the same ordering fault already filed for a different operation in 20261230T083416Z-iot-managed-integrations-startdevicediscovery-validates-controller-existence-before-input-constraints-returning.md (StartDeviceDiscovery); that issue does not cover GetSchemaVersion.
Traces: iot-managed-integrations-schema-version-format-and-filter-validation#task#3 (expected 400 / got 404).

Cause 2 of 3: ListSchemaVersions accepts a SchemaIdFilter with no namespace and returns 200 instead of 400 ValidationException.
AWS: Smithy: ListSchemaVersions GET /schema-versions/{Type}, SchemaId bound to httpQuery SchemaIdFilter, @length min 3 max 128, @pattern ^[a-zA-Z0-9.]+$; ValidationException (400) is modeled. The @pattern alone does not require the dot, so beyond the model AWS additionally requires the filter to be a qualified '<namespace>.<schemaName>' and answers HTTP 400 ValidationException with {"Message": "The schemaId must have a namespace and schema name. Example: 'aws.Recording'."} — recorded behavior for the semantic rule, with that sentence (including the quoted 'aws.Recording' example) as fixed text and no request-derived parts.
Emulator: answers HTTP 200 with no error body at all — $.Message absent, no x-amzn-errortype header — silently treating the unqualified filter as a valid one.
Why: a caller that mistypes or omits the namespace gets a successful but silently filtered (empty or wrong) page instead of being told its filter is invalid, so the bug surfaces as 'my schema disappeared' rather than as a 400.
Fix: ListSchemaVersions' input validation — enforce the qualified-schemaId rule on the SchemaIdFilter query parameter and raise ValidationException (400) with AWS's message before the listing is served.
Traces: iot-managed-integrations-schema-version-format-and-filter-validation#task#7 (expected 400 / got 200).

Cause 3 of 3: ListSchemaVersions returns an empty Items list where AWS returns the public schema catalog.
AWS: Smithy: ListSchemaVersions output Items -> SchemaVersionList, paginated (items: Items), and the operation is @readonly over the service's built-in schema registry. AWS serves the service-managed PUBLIC schema versions for a queried Type/SchemaId: for the recorded query each entry carries Namespace, SchemaId, SemanticVersion, Type and Visibility PUBLIC, and one SchemaId yields one entry per semantic version it publishes (the recording shows two versions of a single public definition schema). Recorded behavior only — the model does not enumerate the catalog's contents.
Emulator: returns HTTP 200 but with no Items members ($.Items[0] and $.Items[1] both missing) — the emulator holds no public schema registry, so every unfiltered/namespace-filtered list over the service-managed schemas comes back empty.
Why: the public schema catalog is read-only seed data a client cannot create itself, so every discovery flow (list the public definition/capability schemas, then GetSchemaVersion one of them) finds nothing and cannot proceed; pagination over the catalog is likewise untestable.
Fix: the service's state/seed data for the schema registry plus the ListSchemaVersions handler's filter+pagination over it — seed the service-managed PUBLIC schema versions and have ListSchemaVersions project them into Items with Namespace/SchemaId/SemanticVersion/Type/Visibility, honouring the SchemaIdFilter/NamespaceFilter/VisibilityFilter/SemanticVersionFilter query filters.
Traces: iot-managed-integrations-schema-version-format-and-filter-validation#task#9 (200/200, Items empty).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health 200).

Cause 1 — fixture iot-managed-integrations-schema-version-format-and-filter-validation, step task#3, GetSchemaVersion:
  expected: status 400, $.Message = "An invalid SchemaVersionedId is provided.", x-amzn-errortype = ValidationException-shaped
  actual:   status 404, $.Message = 'Request schema not available.', x-amzn-errortype = 'ResourceNotFoundException'

Cause 2 — same fixture, step task#7, ListSchemaVersions:
  expected: status 400, $.Message = "The schemaId must have a namespace and schema name. Example: 'aws.Recording'.", an error type header
  actual:   status 200, $.Message missing (None), x-amzn-errortype missing (None)

Cause 3 — same fixture, step task#9, ListSchemaVersions:
  expected: status 200 with $.Items[0] = {Namespace, SchemaId, SemanticVersion '1.0', Type 'definition', Visibility 'PUBLIC'} and $.Items[1] the same SchemaId at the next semantic version ('1.1')
  actual:   status 200 with $.Items[0] and $.Items[1] missing — no catalog entries served

Model evidence (smithy_query, services/service-com-amazonaws-iotmanagedintegrations-iotmanagedintegrations/smithy-model/com-amazonaws-iotmanagedintegrations-iotmanagedintegrations.json): GetSchemaVersion.SchemaVersionedId @required @length(7,128) @pattern ^[a-zA-Z0-9.]+@(\d+\.\d+(\.\d+)?|\$latest)$, errors {ValidationException 400, ResourceNotFoundException 404}; ListSchemaVersions.SchemaId httpQuery SchemaIdFilter @length(3,128) @pattern ^[a-zA-Z0-9.]+$, errors {ValidationException 400, ...} (no ResourceNotFoundException), output Items -> SchemaVersionList, paginated.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture iot-managed-integrations-schema-version-format-and-filter-validation from trace set simparity-wire-aws-v1.
3. Step task#3: GET /schema-versions/{Type}/{SchemaVersionedId} with a SchemaVersionedId that violates the modeled pattern/length. Observe 404 ResourceNotFoundException 'Request schema not available.' where AWS returns 400 ValidationException 'An invalid SchemaVersionedId is provided.'.
4. Step task#7: GET /schema-versions/{Type}?SchemaIdFilter=<unqualified id with no '<namespace>.' prefix>. Observe 200 with no error body where AWS returns 400 ValidationException "The schemaId must have a namespace and schema name. Example: 'aws.Recording'.".
5. Step task#9: GET /schema-versions/{Type} filtered to the service-managed public schemas. Observe a 200 whose Items list is empty where AWS returns one PUBLIC entry per published semantic version of the matching schema id.
