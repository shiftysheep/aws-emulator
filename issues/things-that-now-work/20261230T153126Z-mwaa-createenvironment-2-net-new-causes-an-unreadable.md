Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mwaa.create-environment-airflow-version-outside-supported-set-rejected mwaa.create-environment-end-of-support-airflow-version-rejected mwaa.create-environment-micro-class-two-webservers-rejected mwaa.create-environment-min-webservers-above-max-webservers-rejected mwaa.create-environment-small-class-one-min-webserver-rejected mwaa.create-environment-team-folder-inside-global-folder-rejected mwaa.create-environment-teams-below-minimum-airflow-version-rejected mwaa.create-environment-teams-without-identity-center-rejected mwaa.create-environment-unlisted-environment-class-rejected mwaa.create-environment-unsupported-version-and-class-precedence mwaa.create-environment-max-workers-less-than-min-workers-rejected
Issue-Shape-Id: com.amazonaws.mwaa#AmazonMWAA
Issue-Key: mwaa.create-environment-airflow-version-outside-supported-set-rejected|run#11|AssertionError|assert seen == s3_refusal, (
Issue-Key: mwaa.create-environment-end-of-support-airflow-version-rejected|run#11|AssertionError|assert current == (
Issue-Key: mwaa.create-environment-micro-class-two-webservers-rejected|run#16|AssertionError|assert micro_single == access_refusal, (
Issue-Key: mwaa.create-environment-min-webservers-above-max-webservers-rejected|run#11|AssertionError|assert equal == (
Issue-Key: mwaa.create-environment-small-class-one-min-webserver-rejected|run#11|AssertionError|assert at_floor == (
Issue-Key: mwaa.create-environment-team-folder-inside-global-folder-rejected|run#14|AssertionError|assert near == ("ValidationException", s3_refusal), (
Issue-Key: mwaa.create-environment-teams-below-minimum-airflow-version-rejected|run#14|AssertionError|assert near == ("ValidationException", s3_refusal), (
Issue-Key: mwaa.create-environment-teams-without-identity-center-rejected|run#13|AssertionError|assert near == ("ValidationException", s3_refusal), (
Issue-Key: mwaa.create-environment-unlisted-environment-class-rejected|run#18|AssertionError|assert (near_code, near_message) == (
Issue-Key: mwaa.create-environment-unsupported-version-and-class-precedence|run#11|AssertionError|assert restored == (
Issue-Key: mwaa.create-environment-max-workers-less-than-min-workers-rejected|run#12|AssertionError|assert message == "MinWorkers must be less than or equal to MaxWorkers.", f"actual_message={message!r}"
Issue-Finder-Service: com.amazonaws.mwaa#AmazonMWAA
Issue-Trace-Services: com.amazonaws.mwaa#AmazonMWAA
Issue-Commit: ac234968d495f9397f32f288b75c72c5ea233c52

# mwaa CreateEnvironment: 2 net-new causes — an unreadable DAG source bucket is refused with an invented "does not name an Amazon S3 bucket" sentence instead of AWS's role-permission refusal, and the MinWorkers/MaxWorkers inversion message is worded as the web-server one

> _Note: this issue was identified against the code base at commit `ac234968d495f9397f32f288b75c72c5ea233c52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
Two net-new root causes in the MWAA CreateEnvironment refusal path. Both are message/precedence defects on `ValidationException` (HTTP 400); the status code and error code are right, the sentence is not. A fixer must close BOTH before submitting.

Cause 1 of 2: a DAG source bucket Amazon S3 does not hold is refused with a bucket-existence sentence AWS never emits, instead of the role-permission refusal AWS answers for an unreadable `SourceBucketArn`/`DagS3Path` location.
Failing check ids: mwaa.create-environment-airflow-version-outside-supported-set-rejected, mwaa.create-environment-end-of-support-airflow-version-rejected, mwaa.create-environment-micro-class-two-webservers-rejected, mwaa.create-environment-min-webservers-above-max-webservers-rejected, mwaa.create-environment-small-class-one-min-webserver-rejected, mwaa.create-environment-team-folder-inside-global-folder-rejected, mwaa.create-environment-teams-below-minimum-airflow-version-rejected, mwaa.create-environment-teams-without-identity-center-rejected, mwaa.create-environment-unlisted-environment-class-rejected, mwaa.create-environment-unsupported-version-and-class-precedence.
AWS: Smithy (services/service-com-amazonaws-mwaa-amazonmwaa/smithy-model/com-amazonaws-mwaa-amazonmwaa.json) — CreateEnvironment input `SourceBucketArn` (S3BucketArn, @required, @length 1..1224, @pattern ^arn:aws(-[a-z]+)?:s3:::[a-z0-9.\-]+$) and `DagS3Path` (RelativePath, @required); the only client error modeled is `ValidationException` (HTTP 400). The model says nothing about how an unresolvable bucket is worded, so this is recorded behavior only: every recording shows that when MWAA cannot READ the DAG location named by `SourceBucketArn` + `DagS3Path` with the supplied `ExecutionRoleArn` — the recordings exercise the case where the bucket was never created and the freshly-created execution role carries no S3 permission policy — AWS answers ValidationException with the message `Provided role does not have sufficient permissions for s3 location <bucket>/<DagS3Path>`. Fixed text: `Provided role does not have sufficient permissions for s3 location ` followed by `<bucket>/<DagS3Path>` with no trailing period. Variable parts: `<bucket>` is the bucket name taken from the request's `SourceBucketArn` resource field, `<DagS3Path>` is the request's own `DagS3Path` (in the recordings that path is the global DAGs folder). AWS does NOT distinguish an absent bucket from a bucket the role may not read, and emits no sentence about the bucket not existing. Hypothesis: AWS probes the location by assuming the execution role and reading it, so absence and denial collapse into the same permission refusal.
Emulator: answers ValidationException with `SourceBucketArn arn:aws:s3:::<bucket> does not name an Amazon S3 bucket.` — a sentence with no counterpart in AWS, built from the request's full ARN rather than from the s3 location, whenever the in-process S3 store answers `NoSuchBucket` for the bucket. Because this gate runs for every create, it also MASKS each check's intended legal-neighbour assertion: ten checks that first confirm the emulator refuses an illegal input correctly (airflow version, environment class, web-server counts, team folders, teams-without-Identity-Center, teams airflow-version floor) then re-send the legal neighbour and receive this bucket sentence where AWS returns the role-permission refusal. The emulator never evaluates the execution role's S3 permissions for the DAG location at all.
Why: a client that keys off the refusal message or code path for "my execution role cannot read the DAG bucket" — the single most common MWAA onboarding failure, and the one AWS's own console surfaces — never sees it, and instead sees a claim that its bucket does not exist. Worse, the emulator's extra gate fires BEFORE a client can observe any later validation, so a client tuning a request against the emulator cannot reach the refusal AWS would have given it and cannot tell a permission problem from a typo'd bucket name.
Fix: the source-bucket reference resolution for CreateEnvironment (the same resolution UpdateEnvironment shares), in this service's configuration-dependency state module: an S3 location the create cannot read must be refused with AWS's role-permission sentence built from the bucket name and `DagS3Path`, and the bucket-existence sentence must not be emitted. The execution role's S3 access for that location is what AWS reports on, so that is the condition this gate has to word.

Cause 2 of 2: an inverted MinWorkers/MaxWorkers pair is refused with the web-server fleet sentence rather than AWS's worker-specific one.
Failing check id: mwaa.create-environment-max-workers-less-than-min-workers-rejected.
AWS: Smithy — CreateEnvironment input `MinWorkers` (MinWorkers, @range min 1) and `MaxWorkers` (MaxWorkers, @range min 1); error `ValidationException` (HTTP 400). The ordering rule between them is not in the model, so recorded behavior only: a create with `MinWorkers` greater than `MaxWorkers` is refused with ValidationException and the message `MinWorkers must be less than or equal to MaxWorkers.` — entirely fixed text naming the two member names, with no value from the request interpolated and no comma. The web-server pair has a DIFFERENT, non-interchangeable sentence (`The minimum number of web servers you specify must be less than, or equal to, the maximum.`), which the emulator gets right and which must stay as it is.
Emulator: answers ValidationException with `The minimum number of workers you specify must be less than, or equal to, the maximum.` — the web-server sentence with the unit word substituted, produced by the shared fleet-floor-above-ceiling message builder parameterised on a unit noun (the worker unit is rendered as `workers`). The code and status are correct; only the message diverges.
Why: the two fleets are worded differently by AWS, and the worker sentence names the exact members (`MinWorkers`, `MaxWorkers`) a client has to correct. A client matching on AWS's wording, or surfacing it to an operator, gets a sentence AWS never sends and no member names to act on.
Fix: the worker-count validation for CreateEnvironment (shared with UpdateEnvironment) must not reuse the generic unit-parameterised fleet message for the worker pair; the worker pair needs its own member-naming sentence. File and line citations are under Traces.

Neither cause is covered by an open issue: 20261229T121359Z-mwaa-constraint-violation-messages-summarise-collections-as-n.md and 20261229T134454Z-mwaa-constraint-violation-messages-diverge-from-aws-wording.md concern boundary @length/@pattern constraint-violation rendering, not the create-time semantic refusals above.

## Evidence
Cause 1 — ten checks, one shape of divergence. Representative replay output:
  mwaa.create-environment-micro-class-two-webservers-rejected (check line 163):
    AssertionError: one web server on mw1.micro should pass the count rule; got ('ValidationException', 'SourceBucketArn arn:aws:s3:::sim2real-mwaa-websrv-src-044d84837982 does not name an Amazon S3 bucket.')
    expected: ('ValidationException', 'Provided role does not have sufficient permissions for s3 location <bucket>/dags')
  mwaa.create-environment-end-of-support-airflow-version-rejected (line 61):
    AssertionError: CreateEnvironment with AirflowVersion '2.11.0' answered ('ValidationException', 'SourceBucketArn arn:aws:s3:::sim2real-mwaa-eos-src-4ff9fbafbb22 does not name an Amazon S3 bucket.')
  mwaa.create-environment-airflow-version-outside-supported-set-rejected (line 68):
    AssertionError: CreateEnvironment with documented AirflowVersion '2.11.0' answered ('ValidationException', 'SourceBucketArn arn:aws:s3:::... does not name an Amazon S3 bucket.'), expected the later S3 permission refusal ('ValidationException', 'Provided role does not have sufficient permissions for s3 location .../dags')
  mwaa.create-environment-team-folder-inside-global-folder-rejected (line 198), mwaa.create-environment-teams-below-minimum-airflow-version-rejected (line 199), mwaa.create-environment-teams-without-identity-center-rejected (line 191), mwaa.create-environment-unlisted-environment-class-rejected (line 68), mwaa.create-environment-min-webservers-above-max-webservers-rejected (line 63), mwaa.create-environment-small-class-one-min-webserver-rejected (line 63) and mwaa.create-environment-unsupported-version-and-class-precedence (line 64) all fail with the identical 'SourceBucketArn arn:aws:s3:::<bucket> does not name an Amazon S3 bucket.' where the same role-permission sentence was expected. (The bucket names, ARNs and the <bucket> value differ per run and are not part of the requirement.)
  Source: services/service-com-amazonaws-mwaa-amazonmwaa/src/state/configuration_dependencies.rs line 274-276 builds `absent_source_bucket_message` as "SourceBucketArn {bucket_arn} does not name an Amazon S3 bucket."; lines 176-178 return it on the S3 `NoSuchBucket` answer; it is reached from services/service-com-amazonaws-mwaa-amazonmwaa/src/ops/create_environment.rs lines 451-463 (`configuration_dependencies::unmet_dependency` -> `validation(unmet)`). No code path anywhere in that module evaluates the execution role's S3 permissions for the DAG location.

Cause 2 — one check:
  mwaa.create-environment-max-workers-less-than-min-workers-rejected (check line 61), request MinWorkers=5, MaxWorkers=1:
    expected code 'ValidationException', message 'MinWorkers must be less than or equal to MaxWorkers.'
    actual   code 'ValidationException', message 'The minimum number of workers you specify must be less than, or equal to, the maximum.'
    AssertionError: actual_message='The minimum number of workers you specify must be less than, or equal to, the maximum.'
  Source: services/service-com-amazonaws-mwaa-amazonmwaa/src/state.rs lines 1246-1251 (`fleet_floor_above_ceiling_message(unit)` -> "The minimum number of {unit} you specify must be less than, or equal to, the maximum."), parameterised by WORKER_UNIT_PLURAL = "workers" (line 1218) and WEBSERVER_UNIT_PLURAL = "web servers" (line 1214). The web-server rendering matches AWS; the worker rendering does not.
  Side evidence that the worker sentence is distinct: the same suite's mwaa.create-environment-min-webservers-above-max-webservers-rejected asserts the web-server wording verbatim and that assertion PASSES, so only the worker pair is mis-worded.

## Steps to Reproduce
Cause 1:
1. Create an isolated VPC with two subnets in two AZs and a security group (EC2), and an IAM role whose trust policy admits airflow.amazonaws.com / airflow-env.amazonaws.com and which carries NO S3 permission policy.
2. Do NOT create the DAG source bucket.
3. Call mwaa CreateEnvironment with Name=<new name>, ExecutionRoleArn=<that role>, SourceBucketArn=arn:aws:s3:::<that absent bucket>, DagS3Path=dags, NetworkConfiguration=<the subnets + security group>, and any otherwise-legal EnvironmentClass / AirflowVersion / web-server counts.
4. Observe: ValidationException 'SourceBucketArn arn:aws:s3:::<bucket> does not name an Amazon S3 bucket.'
   Expect: ValidationException 'Provided role does not have sufficient permissions for s3 location <bucket>/dags'.
5. Confirm GetEnvironment(Name=<new name>) answers ResourceNotFoundException 'Environment <name> not found.' (the refused create correctly writes nothing — that part already matches).
6. Re-replay the ten check ids listed in trace_ids.

Cause 2:
1. With the same network and role, call mwaa CreateEnvironment with MinWorkers=5 and MaxWorkers=1.
2. Observe: ValidationException 'The minimum number of workers you specify must be less than, or equal to, the maximum.'
   Expect: ValidationException 'MinWorkers must be less than or equal to MaxWorkers.'
3. Check that the web-server pair is NOT changed: CreateEnvironment with MinWebservers above MaxWebservers must keep answering 'The minimum number of web servers you specify must be less than, or equal to, the maximum.'
4. Re-replay mwaa.create-environment-max-workers-less-than-min-workers-rejected.
