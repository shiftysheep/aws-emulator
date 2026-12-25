Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__omics.create-workflow-map-destination-outside-ecr-rejected ecr__omics.create-workflow-version-with-only-a-container-registry-map-rejected ecr__omics.update-workflow-and-version-keep-container-registry-map
Issue-Key: ecr__omics|CreateWorkflow|ValidationException
Issue-Key: ecr__omics.create-workflow-version-with-only-a-container-registry-map-rejected|run#15|AssertionError|assert refused == expected, (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.omics#Omics
Issue-Commit: de4e306bb8a187874b08586b9270a7a182c49f5f

# ecr__omics: Omics refuses every containerRegistryMap built from a real ECR repositoryUri, because ECR publishes repositoryUri as the emulator's bare host:port

> _Note: this issue was identified against the code base at commit `de4e306bb8a187874b08586b9270a7a182c49f5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkflow

## Description
Cause 1 of 1: ECR serves `Repository$repositoryUri` as the emulator's bare `<host>:<port>/<repositoryName>`, and HealthOmics' destination-image validator then refuses that very value as not being a private-ECR URI — so no client can build an accepted `ContainerRegistryMap` from the repository URI ECR itself just handed it. Every Omics container-registry-map check in this group dies on the same refusal of the control/setup CreateWorkflow (or CreateWorkflowVersion) call. Failing checks: ecr__omics.create-workflow-map-destination-outside-ecr-rejected, ecr__omics.create-workflow-version-with-only-a-container-registry-map-rejected, ecr__omics.update-workflow-and-version-keep-container-registry-map.

AWS: Smithy (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921) `Repository$repositoryUri` — "The URI for the repository. You can use this URI for container image `push` and `pull` operations" — is composed as `<registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>`: the fixed part is the label ordering with the literal labels `dkr` and `ecr`, no port, and a path equal to the repository name; the variable parts are the registry id (12-digit account), the region of the call and the repository name. Smithy (services/service-com-amazonaws-omics-omics) `ImageMapping$destinationImage` — "Specifies the URI of the corresponding image in the private ECR registry" (Uri, @length 1-750) — and `ContainerRegistryMap` documents exactly that pairing (docs.aws.amazon.com/omics/latest/dev/workflows-ecr.html). So on AWS a destinationImage formed as `<that repositoryUri>:<tag>` is ACCEPTED: CreateWorkflow returns a workflow that reaches ACTIVE and GetWorkflow reads the map back verbatim. The refusal message the emulator emits is itself the correct one for the class AWS refuses (recorded behavior only for its exact text): `ValidationException` with fixed text `Invalid ECR URI format for destination image in <sourceImage> mapping: '<destinationImage>'. Destination image must be in the format: '<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>][@<digest-algorithm>:<digest>]'`, whose variable parts are the request's sourceImage and destinationImage — AWS raises it only for a destination that is NOT a private ECR URI (e.g. a `public.ecr.aws/...` image), never for the caller's own repository URI.

Emulator: the setup step `create_repository(...)['repository']['repositoryUri']` returns `127.0.0.1:<port>/<name>`; the checks append a tag and pass it as `destinationImage`; the emulator's Omics CreateWorkflow then answers HTTP 400 `ValidationException: Invalid ECR URI format for destination image in public.ecr.aws/amazonlinux/amazonlinux:2023-minimal mapping: '127.0.0.1:44201/sim2real-1d0da0f1f38f:task'. Destination image must be in the format: '<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>][@<digest-algorithm>:<digest>]'`. The two halves of the emulator disagree with each other: what ECR publishes, Omics rejects. Consequences observed per check — (a) create-workflow-map-destination-outside-ecr-rejected: the CONTROL workflow (valid destination) is refused, so the negative case is never reached; (b) create-workflow-version-with-only-a-container-registry-map-rejected: CreateWorkflowVersion answers this URI-format ValidationException where AWS answers `ValidationException: A definition source is required. Provide either a definition URI, definition ZIP, or definition repository, and try again.` (fixed text, no variable parts) — once URIs are valid the fixer must confirm that definition-source refusal actually fires, since the URI error masked it here (Hypothesis: it may not be implemented at all); (c) update-workflow-and-version-keep-container-registry-map: the setup CreateWorkflow is refused, so the whole update/round-trip subject is ungraded.

Why: a client doing the documented thing — create an ECR repository, read its `repositoryUri`, map a public upstream image onto `<repositoryUri>:<tag>` for an Omics WDL/Nextflow workflow — is refused on every attempt, and the refusal blames its own input. The entire Omics container-registry-map surface (create, version, update, read-back) is unreachable against this emulator, and the one true negative (a public-registry destination, which AWS does refuse) cannot be distinguished from the false one because both return the identical message.

Fix: the ECR `Repository` serializer / the component computing `repositoryUri` from state must publish a registry DNS authority of the documented shape (and serve it), so that Omics' destination-image validator — which should keep refusing genuinely non-private destinations — accepts URIs minted by this emulator's own ECR. Then re-order/verify Omics CreateWorkflowVersion so that the missing-definition-source refusal is reached for a version carrying only a containerRegistryMap.

Related open issues, none of which carries these checks' replay keys: 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md and 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md record the ECR half of the same serializer.

Traces: ecr__omics.create-workflow-map-destination-outside-ecr-rejected, ecr__omics.create-workflow-version-with-only-a-container-registry-map-rejected (assertion at check_ecr__omics_create_workflow_version_with_only_a_container_registry_map_rejected.py line 148), ecr__omics.update-workflow-and-version-keep-container-registry-map.

## Evidence
Suite: service `ecr__omics` scored 0/3 (0%), 3 failed, none owned by an open issue.

[error] ecr__omics.create-workflow-map-destination-outside-ecr-rejected
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateWorkflow operation: Invalid ECR URI format for destination image in public.ecr.aws/amazonlinux/amazonlinux:2023-minimal mapping: '127.0.0.1:44201/sim2real-1d0da0f1f38f:task'. Destination image must be in the format: '<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>][@<digest-algorithm>:<digest>]'
  (the refused call is the check's CONTROL — destination = the check's own ECR repositoryUri + ':task')

[error] ecr__omics.update-workflow-and-version-keep-container-registry-map
  botocore.errorfactory.ValidationException: ... CreateWorkflow ... Invalid ECR URI format for destination image in public.ecr.aws/amazonlinux/amazonlinux:2023-minimal mapping: '127.0.0.1:44065/sim2real-9607639003e7:workflow'. ...

[mismatch] ecr__omics.create-workflow-version-with-only-a-container-registry-map-rejected
  AssertionError: a version with only a container registry map answered ('ValidationException', "Invalid ECR URI format for destination image in public.ecr.aws/amazonlinux/amazonlinux:2023 mapping: '127.0.0.1:34291/sim2real-xsvc-omicsmap-5c614633d67a:marker'. Destination image must be in the format: '<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>][@<digest-algorithm>:<digest>]'"), expected ('ValidationException', 'A definition source is required. Provide either a definition URI, definition ZIP, or definition repository, and try again.')

Expected (AWS):
  - CreateRepository/DescribeRepositories: HTTP 200, repositoryUri == `<registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>` (no port).
  - CreateWorkflow with imageMappings[0].destinationImage == `<that repositoryUri>:<tag>`: HTTP 200, workflow reaches ACTIVE, GetWorkflow.containerRegistryMap reads back verbatim.
  - CreateWorkflowVersion with ONLY containerRegistryMap and no definition: HTTP 400 ValidationException, message exactly "A definition source is required. Provide either a definition URI, definition ZIP, or definition repository, and try again." and no version created or listed.
  - CreateWorkflow with destinationImage == a public registry image (e.g. public.ecr.aws/...): HTTP 400 ValidationException with the "Invalid ECR URI format for destination image in <sourceImage> mapping: '<destinationImage>'. Destination image must be in the format: '<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>][@<digest-algorithm>:<digest>]'" message, and nothing created.
Actual (emulator): the private-ECR destination minted by the emulator's own ECR is refused with the message reserved for the public-registry case, so the valid and the invalid destination are indistinguishable and all three checks stop at their first CreateWorkflow/CreateWorkflowVersion.

The hosts, ports, generated repository/workflow names and the specific upstream image tag in the recorded runs are per-run values filling the templates and are not themselves requirements.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call ECR CreateRepository with a lowercase generated name; read `$.repository.repositoryUri`.
   -> Emulator: `127.0.0.1:<port>/<name>`; AWS: `<registryId>.dkr.ecr.<region>.<dns-suffix>/<name>`.
3. Call Omics CreateWorkflow with engine=WDL, a zipped one-task WDL whose runtime docker is `public.ecr.aws/amazonlinux/amazonlinux:2023-minimal`, and containerRegistryMap={imageMappings:[{sourceImage: that public image, destinationImage: `<repositoryUri from step 2>:task`}]}.
   -> AWS: HTTP 200; the workflow reaches ACTIVE and GetWorkflow returns the same containerRegistryMap.
   -> Emulator: HTTP 400 ValidationException "Invalid ECR URI format for destination image in <sourceImage> mapping: '<destinationImage>'. Destination image must be in the format: '<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>][@<digest-algorithm>:<digest>]'".
4. Call Omics CreateWorkflowVersion on an existing ACTIVE workflow passing ONLY versionName + that containerRegistryMap (no definitionZip/URI/repository).
   -> AWS: HTTP 400 ValidationException "A definition source is required. Provide either a definition URI, definition ZIP, or definition repository, and try again." and the version is not listed.
   -> Emulator: the URI-format ValidationException from step 3 instead.
5. Re-replay ecr__omics.create-workflow-map-destination-outside-ecr-rejected, ecr__omics.create-workflow-version-with-only-a-container-registry-map-rejected and ecr__omics.update-workflow-and-version-keep-container-registry-map to confirm the fix.
