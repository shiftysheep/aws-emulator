Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.ecracc-describe-unknown-repository-rejected
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.ecracc-describe-unknown-repository-rejected|run#9|AssertionError|assert host.startswith(f"{found[0]['registryId']}.dkr.ecr.{ctx.region}."), (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: de4e306bb8a187874b08586b9270a7a182c49f5f

# ecr: DescribeRepositories serves Repository.repositoryUri as the emulator's bare host:port, so the authority carries no <registryId>.dkr.ecr.<region> registry labels

> _Note: this issue was identified against the code base at commit `de4e306bb8a187874b08586b9270a7a182c49f5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRepositories

## Description
Cause 1 of 1: the `repositoryUri` member of the ECR `Repository` shape is serialized as the emulator's own listening socket address followed by the repository name, instead of an ECR registry DNS authority. Failing check: ecr.ecracc-describe-unknown-repository-rejected.

AWS: Smithy (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921) `Repository$repositoryUri` — "The URI for the repository. You can use this URI for container image `push` and `pull` operations." AWS composes the value as `<registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>`. The FIXED part of that template is the label ordering and the literal labels `dkr` and `ecr` in the positions `<registryId>.dkr.ecr.<region>.`, with no port component, and a path component equal exactly to `Repository$repositoryName`. The VARIABLE parts come from the request and from state: `registryId` is `Repository$registryId` (the 12-digit account id owning the registry, equal to the calling account), `region` is the region of the call, `repositoryName` is the name in the request. The structural rule — not any one run's account id, region, repository name, port or DNS suffix — is the requirement; the check accepts any served DNS suffix, so `amazonaws.com` specifically is not required.

Emulator: CreateRepository and DescribeRepositories both answer HTTP 200 (no status and no error-code divergence) with `$.repositories[0].repositoryUri` equal to the emulator's bare socket plus the repository name — recorded run `127.0.0.1:43767/sim2real-ecracc-repo-a25bd788b35f`. There is no registry-id label, no `dkr` label, no `ecr` label and no region label, and an explicit port is present, so the first label of the authority is `127` rather than the registryId/account. Everything else this check asserts passed up to that point: the by-name lookup returned exactly the requested repository and the URI path component equals the repository name — only the authority diverges. Because the check aborts on the URI assertion, the rest of its subject (a name listed twice must not be deduplicated, and one absent name beside an existing one must fail the whole call with `RepositoryNotFoundException` and the message `The repository with name '<name>' does not exist in the registry with id '<registryId>'`, whose fixed text is that sentence and whose variable parts are the requested name and the registry/account id) was never graded and may hide further divergence once the URI is fixed.

Why: a client that uses the field as documented cannot. `docker login`/`push`/`pull` against the value addresses the emulator's control-plane socket, not a registry; and any consumer that derives an ECS task-definition `image`, a Lambda `ImageUri`, a buildspec push target, an EKS pod image or an Omics `ImageMapping$destinationImage` from it, or that parses the authority to recover the registry id and region (cross-account/cross-region checks, resource-policy conditions, IaC assertions that an image belongs to this account), gets a value from which none of that is recoverable. Because the authority is the per-run socket, artifacts built from the API's own answer are also not reproducible across runs.

Fix: the ECR `Repository` serializer / the component that computes `repositoryUri` from state (registry id, region, repository name) must emit a registry DNS authority of the documented shape, and the authority it announces must be one the emulator actually answers on — both halves together (publish the registry-DNS form AND serve that host, e.g. via a host alias), not one traded for the other.

Related open issues, neither of which carries this check's replay key: 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md records the same field for check ecr.ecsdeploy-repository-config-round-trips, and 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md records the reachability half. A resolved issue (20261123T002251Z-ecr-describerepositories-reports-repositoryuri-as-the-emulator-s.md) names this same check but is closed, so it does not cover this failure; the symptom has returned on a 200 body, not as a refusal. Fixing the shared serializer should close all of them together.

Traces: ecr.ecracc-describe-unknown-repository-rejected (assertion at check_ecr_ecracc_describe_unknown_repository_rejected.py line 28).

## Evidence
Suite: service `ecr` scored 265/291 (91%), 26 failed; 25 of those are owned by open issues, this one is not.

[mismatch] ecr.ecracc-describe-unknown-repository-rejected
  check_ecr_ecracc_describe_unknown_repository_rejected.py line 28:
    assert host.startswith(f"{found[0]['registryId']}.dkr.ecr.{ctx.region}.")
  AssertionError: the URI host must start with registry id and region; '127.0.0.1:43767/sim2real-ecracc-repo-a25bd788b35f'

Expected (AWS): HTTP 200 and `$.repositories[0].repositoryUri` == `<registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>` — the authority's first label is the 12-digit registry id (equal to `registryId` in the same body and to the calling account), followed by `dkr`, `ecr`, the request region and at least one suffix label; no port; path component == repositoryName.
Actual (emulator): HTTP 200 and `$.repositories[0].repositoryUri` == `<emulator-host>:<emulator-port>/<repositoryName>` — a bare socket address with none of the required labels and with a port.

No status, error code or error message divergence is involved in the failure itself: the 200 body is wrong. The host, port, account id, region and repository name of the recorded run are per-run values filling the template and are not themselves requirements.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Point an AWS client at the emulator's ECR endpoint and call CreateRepository with a valid repositoryName and a tag.
3. Call DescribeRepositories with repositoryNames=[that name] and split `$.repositories[0].repositoryUri` on the first '/'.
   -> AWS: the authority is `<registryId>.dkr.ecr.<region>.<dns-suffix>` with no port, and its first label equals both `registryId` in the body and the calling account; the path is the repository name.
   -> Emulator: the authority is the emulator's bare `127.0.0.1:<port>`, so the first label is `127`.
4. Also re-check the parts this check never reached once the URI is fixed: DescribeRepositories with repositoryNames=[name, name] must return the repository twice (no deduplication), and repositoryNames=[name, name + '-missing'] must fail the whole call with RepositoryNotFoundException and message "The repository with name '<missing>' does not exist in the registry with id '<registryId>'".
5. Re-replay check ecr.ecracc-describe-unknown-repository-rejected to confirm the fix.
