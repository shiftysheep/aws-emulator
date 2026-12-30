Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-image-version-alias-listing
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-image-version-alias-listing sagemaker-image-version-create-list-delete sagemaker-image-version-listing-order-and-pages sagemaker-image-version-update-metadata-and-aliases sagemaker-compilation-job-lifecycle sagemaker-space-describe-list-delete sagemaker-space-settings-update
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.ContainerImage
Issue-Key: sagemaker|DescribeCompilationJob|2xx->2xx|$.InferenceImage
Issue-Key: sagemaker|DescribeSpace|2xx->2xx|$.Url
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# SageMaker describe payloads publish emulator-local hosts instead of AWS-form registry and Studio addresses

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImageVersion

## Description
THREE net-new causes of ONE shared fault, all on the sagemaker service: a describe response hands the caller an address built from the emulator's own listener (a `…localhost:<port>` authority) where AWS publishes a resolvable AWS-form address — an ECR registry host for a container image, and the domain's Studio zone for a space URL. None of the three clusters was marked stub-blocked or owned by an open issue. Each cause must be closed before this issue is submitted.

=== Cause 1 of 3: DescribeImageVersion.ContainerImage reports the emulator's listener as the ECR registry authority ===
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) models DescribeImageVersion.ContainerImage as ImageContainerImage, @length 1..255, with no pattern, and the only modelled error is ResourceNotFound (HTTP 400); the model does not constrain the authority, so the address form is recorded behavior only. The recording shows the registry authority AWS echoes for a version registered from an ECR image: `<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>@sha256:<digest>` — i.e. the AWS ECR service host for the account and region, which is what was supplied on CreateImageVersion. The account id, region, repository name and digest are taken from the request/state; the `dkr.ecr.<region>.amazonaws.com` suffix is the fixed part.
Emulator: the same field comes back with the service suffix replaced by the emulator's own data listener — `<account-id>.dkr.ecr.<region>.localhost:<port>/<repository>@sha256:<digest>` — a host the emulator does not own and that resolves nowhere. Replay verdict `host_not_own` on `$.ContainerImage`, HTTP 200 both sides. The digest and repository round-trip correctly; only the authority diverges.
Why: the whole point of ContainerImage is that a client can pull it. A caller that feeds the value to `docker pull`, to an ECR DescribeImages/BatchGetImage call, or to a registry allowlist gets a host that does not exist (and, if it is ever reachable, is not a registry), so an image-version round trip that AWS makes pullable is unusable, and anything parsing the registry authority to recover account/region reads the emulator's port as part of it.
Fix: the DescribeImageVersion handler/serializer and the state that records a version's container image — the registry authority must be preserved as the AWS-form ECR host the version was created with (or re-derived as `<account>.dkr.ecr.<region>.amazonaws.com`) rather than rewritten to the emulator's listener.
Traces: sagemaker-image-version-alias-listing#task#14 (representative; cluster also covers task#16, task#23), sagemaker-image-version-create-list-delete#task#16, sagemaker-image-version-listing-order-and-pages#task#14 and #16, sagemaker-image-version-update-metadata-and-aliases#task#14, #16 and #19 — 9 steps in one cluster.

=== Cause 2 of 3: DescribeCompilationJob.InferenceImage reports the emulator's listener as the ECR registry authority ===
AWS: Smithy models DescribeCompilationJob.InferenceImage as InferenceImage, @length 0..256, no pattern; errors = [ResourceNotFound (HTTP 400)]. The address form is recorded behavior only: the inference image a compilation job publishes is an ECR reference whose authority is `<account-id>.dkr.ecr.<region>.amazonaws.com`, with the repository/tag taken from the job's output configuration.
Emulator: `$.InferenceImage` comes back as `<account-id>.dkr.ecr.<region>.localhost:<port>/<repository>` — again the emulator's data listener spliced in where the ECR service host belongs. Replay verdict `host_not_own`, HTTP 200 both sides (the fixture does not assert the rest of the value, so the authority is the only divergence reported).
Why: identical client consequence to Cause 1 — the image a compiled model is meant to be deployed from cannot be pulled or resolved, and the published authority names a host the emulator does not own.
Fix: the DescribeCompilationJob handler/serializer and the compilation-job state that mints InferenceImage; compose the ECR authority from account and region, not from the emulator's bound address.
Traces: sagemaker-compilation-job-lifecycle#task#3.

=== Cause 3 of 3: DescribeSpace.Url publishes the bare endpoint host with the domain in the path instead of the domain's Studio zone ===
AWS: Smithy models DescribeSpace.Url as String1024, @length 0..1024, no pattern; errors = [ResourceNotFound (HTTP 400)] — so the address form is recorded behavior only. The recording shows the space URL published in the domain's own Studio zone: a host of three or more DNS labels under `studio.<region>.sagemaker.aws` whose leading label identifies the domain, with the space addressed inside it. The region and the domain/space identifiers come from state; the Studio zone suffix is the fixed part.
Emulator: `$.Url` is `https://localhost:<port>/_aws/sagemaker/domain/<domain-id>/studio?spaceName=<space-name>` — a single-label host that is the emulator's own data listener, with the domain id demoted into the path and the space name into a query parameter. HTTP 200 both sides; replay verdict `value_mismatch` on `$.Url`.
Why: a client that hands the space URL to a browser, or that keys a host allowlist / cookie or CSP origin / proxy rule on the Studio zone, cannot tell which domain it landed in, because every space of every domain is published on the one endpoint host. Anything that distinguishes "in the Studio zone" from "handed off elsewhere" loses that signal entirely.
Fix: the DescribeSpace handler and the state helper that mints the space URL (the same `presigned_session_url` / `studio_domain_url` family of helpers in src/state used by the presigned-URL path) — publish a host in the domain's Studio zone that the emulator also claims and serves, rather than the bare endpoint host with the domain id in the path. Related open issues describe the SAME published-address mechanism for different operations and should be closed together with this cause: 20261226T160419Z-sagemaker-a-freshly-minted-createpresigneddomainurl-authorizedurl-is-served.md (CreatePresignedDomainUrl) and 20261127T083948Z-sagemaker-2-net-new-causes-the-studio-domain.md (its Cause 2); neither owns this replay key, and 20261212T115324Z-sagemaker-describeendpoint-s-deployedimages-resolvedimage-reports-the-emulator--r2.md covers the registry-authority mechanism for DescribeEndpoint only.
Traces: sagemaker-space-describe-list-delete#task#9, sagemaker-space-settings-update#task#9, #task#12, #task#14 — 4 steps in one cluster.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 1990/2132 steps passed). Verbatim divergence records:

Cause 1 — service=sagemaker|DescribeImageVersion|status=200->200|keys=$.ContainerImage, fixture sagemaker-image-version-alias-listing step task#14, verdict mismatch, affected_count 9:
  $.ContainerImage: host_not_own (expected '000000000000.dkr.ecr.us-west-2.amazonaws.com/sim2real-probe-smimg-b0dd5425-repo@sha256:50ea380a721df9d74e26d4796477f31a4bd5af33c98af29f36df8727d68da713', got '000000000000.dkr.ecr.us-west-2.localhost:45137/sim2real-probe-smimg-b0dd5425-repo@sha256:50ea380a721df9d74e26d4796477f31a4bd5af33c98af29f36df8727d68da713')
  The account id 000000000000, region us-west-2, repository name, digest and the port 45137 are this run's values; the requirement is that the authority ends in `dkr.ecr.<region>.amazonaws.com` rather than in the emulator's `localhost:<port>` listener.

Cause 2 — service=sagemaker|DescribeCompilationJob|status=200->200|keys=$.InferenceImage, fixture sagemaker-compilation-job-lifecycle step task#3, verdict mismatch, affected_count 1:
  $.InferenceImage: host_not_own (expected '<shaped-not-asserted>', got '000000000000.dkr.ecr.us-west-2.localhost:42509/xgboost-inference')

Cause 3 — service=sagemaker|DescribeSpace|status=200->200|keys=$.Url, fixture sagemaker-space-describe-list-delete step task#9, verdict mismatch, affected_count 4:
  $.Url: value_mismatch (expected '<shaped-not-asserted>', got 'https://localhost:42971/_aws/sagemaker/domain/d-2a6dd9a09926/studio?spaceName=sim2real-probe-sagemaker-sp-fd8cef33')
  The port 42971, domain id d-2a6dd9a09926 and space name are this run's values; the requirement is the shape of the published host (the domain's `studio.<region>.sagemaker.aws` zone, three or more labels) and that the space is addressed within it rather than via `/_aws/...` on the bare endpoint host.

In every case the HTTP status matched (200) and all other members of the response compared equal — only the published address diverges.

## Steps to Reproduce
Against the booted emulator with an AWS SDK client pointed at it (same region/account the harness signs for):
1. Cause 1: CreateImage, then CreateImageVersion(ImageName=<name>, BaseImage='<account>.dkr.ecr.<region>.amazonaws.com/<repo>@sha256:<digest>'), then DescribeImageVersion(ImageName=<name>, Version=1).
   Expected: ContainerImage keeps an ECR authority of the form <account>.dkr.ecr.<region>.amazonaws.com.
   Observed: the authority is <account>.dkr.ecr.<region>.localhost:<emulator port>.
2. Cause 2: CreateCompilationJob for a model, poll DescribeCompilationJob until it is terminal, and read InferenceImage.
   Expected: an ECR reference under <account>.dkr.ecr.<region>.amazonaws.com.
   Observed: <account>.dkr.ecr.<region>.localhost:<emulator port>/<repo>.
3. Cause 3: CreateDomain, poll to InService, CreateSpace(DomainId=<id>, SpaceName=<space>), poll DescribeSpace until Status='InService' and read Url.
   Expected: an https URL on a host of three or more labels in the domain's Studio zone (…studio.<region>.sagemaker.aws).
   Observed: https://<emulator host>:<port>/_aws/sagemaker/domain/<DomainId>/studio?spaceName=<SpaceName>.
