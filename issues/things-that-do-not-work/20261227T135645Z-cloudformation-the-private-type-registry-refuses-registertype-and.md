Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-module-type-version-default-selection
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-module-type-version-default-selection
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|RegisterType|2xx->4xx|$.RegisterTypeResponse
Issue-Key: cloudformation|RegisterType|2xx->4xx|status
Issue-Key: cloudformation|ListTypeVersions|2xx->4xx|$.ListTypeVersionsResponse
Issue-Key: cloudformation|ListTypeVersions|2xx->4xx|status
Issue-Key: cloudformation|DeregisterType|2xx->4xx|$.DeregisterTypeResponse
Issue-Key: cloudformation|DeregisterType|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# cloudformation: the private type registry refuses RegisterType and loses registered module versions

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterType

## Description
3 causes. The private type registry cannot register a MODULE type, so nothing can be listed or deregistered afterwards. Open issue 20261227T121157Z-cloudformation-registertype-refuses-every-schemahandlerpackage-every-stack-holding.md describes the RegisterType refusal but does not carry these replay keys, and the ListTypeVersions / DeregisterType causes below are not covered by it.

Cause 1 of 3: RegisterType answers 400 instead of accepting the registration.
AWS: Smithy: RegisterType.TypeName is @required (@length 10..204, pattern ^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}(::MODULE){0,1}$) and SchemaHandlerPackage is @required (target S3Url, @length 1..4096); the only modeled error is CFNRegistryException (400). For a well-formed MODULE TypeName and a package object that exists, AWS answers 200 with RegisterTypeResult.RegistrationToken (@length 1..128, pattern ^[a-zA-Z0-9][-a-zA-Z0-9]*$).
Emulator: status 400, RegisterTypeResponse absent — the SchemaHandlerPackage S3 object is never successfully read (the same internal-S3 signing gate that breaks TemplateURL reads).
Why: no private resource type or module can be registered, so the entire extension-registry surface is unreachable.
Fix: the RegisterType handler's SchemaHandlerPackage fetch, which must sign its internal S3 GET for the object's own Region; a genuine package problem must surface as CFNRegistryException with AWS's wording.
Traces: cloudformation-module-type-version-default-selection#task#4; also the same fixture's task#6 (the second revision).

Cause 2 of 3: ListTypeVersions answers 400 instead of listing the registered versions.
AWS: AWS answers 200 with ListTypeVersionsResult.TypeVersionSummaries, one member per registered version carrying VersionId, Arn, TypeName, Type 'MODULE', Description, TimeCreated and IsDefaultVersion — with IsDefaultVersion 'true' on exactly one version (the default) and 'false' on the others.
Emulator: status 400, ListTypeVersionsResponse absent.
Why: a client cannot discover which registered version of a module is the default, which is the whole point of version pinning.
Fix: the ListTypeVersions handler plus the type-registry state it reads.
Traces: cloudformation-module-type-version-default-selection#task#12; also the same fixture's task#15.

Cause 3 of 3: DeregisterType answers 404 TypeNotFoundException instead of deregistering.
AWS: Smithy: DeregisterType is @idempotent, takes Arn / Type / TypeName / VersionId and returns an empty DeregisterTypeResult with only ResponseMetadata.RequestId on success; its modeled errors are CFNRegistryException (400) and TypeNotFoundException (404). TypeNotFoundException is AWS's answer only when the named type or version genuinely is not registered.
Emulator: status 404 and DeregisterTypeResponse absent for a type the scenario registered — a consequence of Cause 1 leaving the registry empty, but the deregister path must answer 200 once a registration exists.
Why: registered types can never be cleaned up, and the 404 is indistinguishable from a wrong type name.
Fix: the DeregisterType handler plus the type-registry state store.
Traces: cloudformation-module-type-version-default-selection#task#16.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator.

Cause 1 — RegisterType (2 steps in cluster): status expected 200, got 400; $.RegisterTypeResponse missing (expected RegisterTypeResult.RegistrationToken).

Cause 2 — ListTypeVersions (2 steps in cluster): status expected 200, got 400; $.ListTypeVersionsResponse missing (expected TypeVersionSummaries.member = two entries for TypeName 'Sim2Real4c9e1b7a::Registry::Topic::MODULE', Type 'MODULE', the first IsDefaultVersion 'true' and the second 'false', each with VersionId, Arn, Description and TimeCreated).

Cause 3 — DeregisterType: status expected 200, got 404; $.DeregisterTypeResponse missing (expected an empty DeregisterTypeResult with ResponseMetadata.RequestId).

## Steps to Reproduce
1. Upload a module schema handler package to S3.
2. Call RegisterType with Type MODULE, a TypeName matching ^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::MODULE$ and SchemaHandlerPackage set to that object — observe 400 instead of 200 with a RegistrationToken.
3. Register a second revision, then call ListTypeVersions for that TypeName — observe 400 instead of two TypeVersionSummaries with exactly one IsDefaultVersion 'true'.
4. Call DeregisterType for the type — observe 404 TypeNotFoundException instead of an empty 200.
5. Replay fixture cloudformation-module-type-version-default-selection step task#4 plus the fixture#step bindings in trace_ids.
