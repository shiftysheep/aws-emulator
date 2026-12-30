Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mwaa.create-environment-airflow-version-outside-supported-set-rejected mwaa.create-environment-unsupported-version-and-class-precedence mwaa.create-environment-end-of-support-airflow-version-rejected mwaa.create-environment-unlisted-environment-class-rejected mwaa.create-environment-micro-class-two-webservers-rejected mwaa.create-environment-small-class-one-min-webserver-rejected mwaa.create-environment-min-webservers-above-max-webservers-rejected mwaa.create-environment-team-folder-inside-global-folder-rejected mwaa.create-environment-teams-below-minimum-airflow-version-rejected mwaa.create-environment-teams-without-identity-center-rejected
Issue-Shape-Id: com.amazonaws.mwaa#AmazonMWAA
Issue-Key: mwaa.create-environment-airflow-version-outside-supported-set-rejected|run#10|AssertionError|assert got == (
Issue-Key: mwaa.create-environment-unsupported-version-and-class-precedence|run#9|AssertionError|assert both == (
Issue-Key: mwaa.create-environment-end-of-support-airflow-version-rejected|run#9|AssertionError|assert retired == (
Issue-Key: mwaa.create-environment-unlisted-environment-class-rejected|run#14|AssertionError|assert (code, message) == (
Issue-Key: mwaa.create-environment-micro-class-two-webservers-rejected|run#14|AssertionError|assert micro_pair == (
Issue-Key: mwaa.create-environment-small-class-one-min-webserver-rejected|run#9|AssertionError|assert below == (
Issue-Key: mwaa.create-environment-min-webservers-above-max-webservers-rejected|run#9|AssertionError|assert inverted == (
Issue-Key: mwaa.create-environment-team-folder-inside-global-folder-rejected|run#11|AssertionError|assert got == (
Issue-Key: mwaa.create-environment-teams-below-minimum-airflow-version-rejected|run#11|AssertionError|assert got == (
Issue-Key: mwaa.create-environment-teams-without-identity-center-rejected|run#10|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.mwaa#AmazonMWAA
Issue-Trace-Services: com.amazonaws.mwaa#AmazonMWAA
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# mwaa CreateEnvironment: nine request-validation refusals use non-AWS wording, and the Teams minimum-Airflow-version rule is not enforced at all

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
CreateEnvironment refuses malformed requests, but nine distinct refusals carry messages Amazon MWAA does not emit, and one documented rule is not applied at all. Every cause below is a separate root cause in the CreateEnvironment request-validation path and must be closed separately. All nine return the right error code (ValidationException, HTTP 400) and the right accept/reject verdict except Cause 8; what diverges is the message text (and, for Cause 8, which rule fires).

An open issue 20261112T024755Z-cloudformation-mwaa-a-template-property-that-violates-the.md covers CloudFormation's handling of an MWAA property violation; it does not cover any of the causes below, which are refusals of the MWAA API itself.

--- Cause 1 of 9: unsupported AirflowVersion ---
AWS: Smithy: CreateEnvironment.AirflowVersion -> AirflowVersion, @length 1..32, @pattern ^[0-9a-z.]+$; error ValidationException (client, httpError 400). The supported-set check is not in the model, so: recorded behavior only. AWS answers ValidationException / HTTP 400 with the message "The Airflow version is invalid: <AirflowVersion>. Please refer to AWS documentation for the supported versions." Fixed text: "The Airflow version is invalid: " and ". Please refer to AWS documentation for the supported versions."; the only variable part is the AirflowVersion value copied from the request.
Emulator: answers ValidationException with "<AirflowVersion> is not a supported AirflowVersion. Valid values: 2.7.2, 2.8.1, 2.9.2, 2.10.1, 2.10.3, 2.11.0, 3.0.6." — a different sentence that additionally enumerates the emulator's own supported set, which AWS never does here.
Why: a client that matches on AWS's documented sentence (or reads the error-message prefix to tell an invalid version from a deprecated one) never recognises the refusal. The appended "Valid values:" list also pins the emulator's build-time version set into the message contract.
Fix: the CreateEnvironment handler's AirflowVersion validation in the mwaa service crate — the message template for the unsupported-version refusal.
Traces: mwaa.create-environment-airflow-version-outside-supported-set-rejected, mwaa.create-environment-unsupported-version-and-class-precedence. (The precedence ordering itself — version refusal winning over environment-class refusal — is correct; only the message diverges.)

--- Cause 2 of 9: end-of-support (deprecated) AirflowVersion has its own message ---
AWS: recorded behavior only (the Smithy model carries no version lifecycle). An AirflowVersion that MWAA once supported but has retired is refused with ValidationException / HTTP 400 and a message distinct from Cause 1: "The Airflow version has been deprecated: <AirflowVersion>. Please refer to AWS documentation for the supported versions." Fixed text: "The Airflow version has been deprecated: " and ". Please refer to AWS documentation for the supported versions."; variable part is the requested version.
Emulator: collapses this case into Cause 1's message — "<AirflowVersion> is not a supported AirflowVersion. Valid values: ..." — so a retired version and a version that never existed are indistinguishable.
Why: a client cannot tell "this version was withdrawn, pick a newer one" from "this string is not a version at all", which is the whole point of the two distinct AWS sentences.
Fix: the CreateEnvironment handler's AirflowVersion validation — it needs a deprecated/retired set separate from the supported set, with its own message template.
Traces: mwaa.create-environment-end-of-support-airflow-version-rejected (sent AirflowVersion 2.6.3).

--- Cause 3 of 9: unlisted EnvironmentClass ---
AWS: Smithy: CreateEnvironment.EnvironmentClass -> EnvironmentClass, @length 1..1024 (a free string, not an enum), so the class allow-list is recorded behavior only. A class outside the published list is refused with ValidationException / HTTP 400 and the message "The environment class is invalid: <EnvironmentClass>.Please refer to AWS documentation for the supported classes." Fixed text: "The environment class is invalid: " and ".Please refer to AWS documentation for the supported classes." — note AWS emits no space between the period after the class value and "Please"; the variable part is the EnvironmentClass value from the request.
Emulator: answers "<EnvironmentClass> is not a supported EnvironmentClass. Valid values: mw1.micro, mw1.small, mw1.medium, mw1.large, mw1.xlarge, mw1.2xlarge."
Why: same as Cause 1 — the documented sentence is absent, and the emulator's class list becomes part of the message.
Fix: the CreateEnvironment handler's EnvironmentClass validation — the message template for the unlisted-class refusal.
Traces: mwaa.create-environment-unlisted-environment-class-rejected (sent EnvironmentClass mw1.nano).

--- Cause 4 of 9: mw1.micro admits exactly one web server ---
AWS: Smithy: CreateEnvironment.MinWebservers/MaxWebservers -> @range min 1 (no per-class bound in the model), so the class-specific rule is recorded behavior only. Asking for more than one web server on class mw1.micro is refused with ValidationException / HTTP 400 and the message "The web server count for environment class mw1.micro must be 1." Fixed text: "The web server count for environment class " ... " must be 1."; the variable part is the environment class from the request (mw1.micro is the only class with this rule).
Emulator: answers "<n> is not a valid MinWebservers for an environment of class mw1.micro. Valid values: 1."
Why: the message names a member (MinWebservers) and a value list AWS does not use, so a client keying off AWS's per-class sentence cannot match it.
Fix: the CreateEnvironment handler's web-server-count validation — the micro-class message template.
Traces: mwaa.create-environment-micro-class-two-webservers-rejected.

--- Cause 5 of 9: web-server floor on classes above mw1.micro ---
AWS: recorded behavior only (see Cause 4 for the model facts). A MinWebservers below the floor for a non-micro class is refused with ValidationException / HTTP 400 and the message "The web server count for environment class <EnvironmentClass> must be greater than <floor - 1>." Fixed text: "The web server count for environment class ", " must be greater than ", "."; the variable parts are the requested EnvironmentClass and the numeric bound implied by that class (for mw1.small the recording shows "must be greater than 1", i.e. a floor of 2).
Emulator: answers "<n> is not a valid MinWebservers for an environment of class <class>. Valid values: 2 to 5."
Why: as Cause 4 — a different sentence shape, naming a member and a range AWS does not put in this message.
Fix: the CreateEnvironment handler's web-server-count validation — the below-floor message template.
Traces: mwaa.create-environment-small-class-one-min-webserver-rejected (MinWebservers 1 on mw1.small).

--- Cause 6 of 9: MinWebservers above MaxWebservers ---
AWS: recorded behavior only (the model bounds each member independently with @range min 1 and states no cross-member rule). A MinWebservers greater than MaxWebservers is refused with ValidationException / HTTP 400 and the fixed message "The minimum number of web servers you specify must be less than, or equal to, the maximum." — the whole sentence is fixed text, with no value interpolated.
Emulator: answers "MinWebservers must be less than or equal to MaxWebservers."
Why: the emulator's sentence names the wire member names instead of AWS's prose, so message-matching clients and human-facing surfaces both diverge.
Fix: the CreateEnvironment handler's web-server-count validation — the min-over-max message template.
Traces: mwaa.create-environment-min-webservers-above-max-webservers-rejected (MinWebservers 3, MaxWebservers 2).

--- Cause 7 of 9: team DAG folder nested inside the environment's DAG folder ---
AWS: recorded behavior only (the model declares Teams -> TeamMap with @length 1..20 and no overlap rule). When a team's DagS3Path overlaps the environment's DagS3Path in the same SourceBucket, AWS refuses with ValidationException / HTTP 400 and the message "Each SourceBucket/DAGS3Path must be not a substring of any other SourceBucket/DAGS3Path (there must be no overlap between Dags in global and teams scope). Overlapping paths: s3://<bucket>/<team DagS3Path> (<team name>), s3://<bucket>/<environment DagS3Path> (global)". Fixed text: the first sentence verbatim (including its "must be not a substring" phrasing and "DAGS3Path" casing) plus the "Overlapping paths: " lead-in and the "(global)" marker; the variable parts are the bucket name, each overlapping path, and the team name, all taken from the request.
Emulator: answers a wholly different sentence — "DAG folders cannot overlap, and the environment's DagS3Path <path> in <bucket arn> overlaps team <team>'s DagS3Path <path> in <bucket arn>. A team's folder cannot be inside the environment's folder or inside another team's folder, and the environment's folder cannot be inside a team's folder."
Why: the refusal is correct but unrecognisable; a client parsing the "Overlapping paths:" list to report which prefixes collided gets nothing.
Fix: the CreateEnvironment handler's Teams/DagS3Path overlap validation — the overlap message template and the s3://<bucket>/<path> (<scope>) rendering of each offending path.
Traces: mwaa.create-environment-team-folder-inside-global-folder-rejected (environment DagS3Path "dags/", team DagS3Path "dags/analytics/").

--- Cause 8 of 9: the Teams minimum-Airflow-version rule is not enforced ---
AWS: recorded behavior only (the model couples Teams to no version). An environment that declares Teams must run an Airflow version at or above the teams minimum; a lower version is refused with ValidationException / HTTP 400 and the message "Airflow version must be at least <minimum> while teams are defined on the environment. Requested version: <AirflowVersion>." Fixed text: "Airflow version must be at least ", " while teams are defined on the environment. Requested version: ", "."; the variable parts are the service's teams-minimum version (the recording shows 3.3.1) and the AirflowVersion from the request. In the same recording a request at the minimum passes this rule and is refused only later, for the execution role's S3 access.
Emulator: never applies this rule. The request with Teams on a below-minimum AirflowVersion is instead refused by an unrelated source-bucket check, with "SourceBucketArn arn:aws:s3:::<bucket> does not name an Amazon S3 bucket." — a message AWS does not emit for this request at all (AWS refuses an absent bucket plus an unprivileged role with "Provided role does not have sufficient permissions for s3 location <bucket>/<DagS3Path>").
Why: a client gets told its bucket is wrong when the actual problem is the Airflow version, so it fixes the wrong input; and once the bucket does exist, a Teams environment on an unsupported version would be accepted where AWS refuses it.
Fix: the CreateEnvironment handler's Teams validation — add the minimum-Airflow-version rule with its own message, ordered ahead of the source-bucket checks.
Traces: mwaa.create-environment-teams-below-minimum-airflow-version-rejected (Teams declared with AirflowVersion 2.10.3).

--- Cause 9 of 9: Teams without an IdentityCenterConfiguration ---
AWS: recorded behavior only (the model declares both Teams and IdentityCenterConfiguration as independent optional members). A request that declares Teams but no IdentityCenterConfiguration is refused with ValidationException / HTTP 400 and the fixed message "Teams require IAM Identity Center integration to be configured on the environment" — the whole sentence is fixed text, with no interpolated value and no trailing period. The same request with an IdentityCenterConfiguration added passes this rule and is refused only later for the role's S3 access.
Emulator: answers "Teams cannot be configured for an environment that has no IdentityCenterConfiguration. Configure IAM Identity Center for the environment before you add teams." — two sentences, neither of which is AWS's.
Why: the verdict is right, the message is not; message-matching clients and surfaced error text both diverge.
Fix: the CreateEnvironment handler's Teams validation — the missing-Identity-Center message template.
Traces: mwaa.create-environment-teams-without-identity-center-rejected.

## Evidence
Replayed against the emulator (expected = what the recording shows AWS answers, actual = the emulator's reply). All are ValidationException / HTTP 400 in both cases unless noted.

Cause 1 — AirflowVersion 2.7.3:
  expected message: "The Airflow version is invalid: 2.7.3. Please refer to AWS documentation for the supported versions."
  actual message:   "2.7.3 is not a supported AirflowVersion. Valid values: 2.7.2, 2.8.1, 2.9.2, 2.10.1, 2.10.3, 2.11.0, 3.0.6."
  (identical divergence when AirflowVersion 2.7.3 and EnvironmentClass mw1.nano are sent together — the version refusal correctly wins, with the wrong text.)

Cause 2 — AirflowVersion 2.6.3 (retired):
  expected message: "The Airflow version has been deprecated: 2.6.3. Please refer to AWS documentation for the supported versions."
  actual message:   "2.6.3 is not a supported AirflowVersion. Valid values: 2.7.2, 2.8.1, 2.9.2, 2.10.1, 2.10.3, 2.11.0, 3.0.6."

Cause 3 — EnvironmentClass mw1.nano:
  expected message: "The environment class is invalid: mw1.nano.Please refer to AWS documentation for the supported classes."
  actual message:   "mw1.nano is not a supported EnvironmentClass. Valid values: mw1.micro, mw1.small, mw1.medium, mw1.large, mw1.xlarge, mw1.2xlarge."

Cause 4 — two web servers on mw1.micro:
  expected message: "The web server count for environment class mw1.micro must be 1."
  actual message:   "2 is not a valid MinWebservers for an environment of class mw1.micro. Valid values: 1."

Cause 5 — MinWebservers 1 on mw1.small:
  expected message: "The web server count for environment class mw1.small must be greater than 1."
  actual message:   "1 is not a valid MinWebservers for an environment of class mw1.small. Valid values: 2 to 5."

Cause 6 — MinWebservers 3 with MaxWebservers 2:
  expected message: "The minimum number of web servers you specify must be less than, or equal to, the maximum."
  actual message:   "MinWebservers must be less than or equal to MaxWebservers."

Cause 7 — environment DagS3Path "dags/", team "analytics-crew" DagS3Path "dags/analytics/" in the same bucket:
  expected message: "Each SourceBucket/DAGS3Path must be not a substring of any other SourceBucket/DAGS3Path (there must be no overlap between Dags in global and teams scope). Overlapping paths: s3://<bucket>/dags/analytics/ (analytics-crew), s3://<bucket>/dags/ (global)"
  actual message:   "DAG folders cannot overlap, and the environment's DagS3Path dags/ in arn:aws:s3:::<bucket> overlaps team analytics-crew's DagS3Path dags/analytics/ in arn:aws:s3:::<bucket>. A team's folder cannot be inside the environment's folder or inside another team's folder, and the environment's folder cannot be inside a team's folder."
  (<bucket> is the per-run bucket name; only the fixed text and the path/team placeholders are the requirement.)

Cause 8 — Teams declared with AirflowVersion 2.10.3 (below the teams minimum, recorded as 3.3.1):
  expected message: "Airflow version must be at least 3.3.1 while teams are defined on the environment. Requested version: 2.10.3."
  actual message:   "SourceBucketArn arn:aws:s3:::<bucket> does not name an Amazon S3 bucket."
  (the emulator refuses on an entirely different rule; the version rule never runs.)

Cause 9 — Teams declared with no IdentityCenterConfiguration:
  expected message: "Teams require IAM Identity Center integration to be configured on the environment"
  actual message:   "Teams cannot be configured for an environment that has no IdentityCenterConfiguration. Configure IAM Identity Center for the environment before you add teams."

## Steps to Reproduce
For every cause, build a CreateEnvironment request that is otherwise well formed (Name, ExecutionRoleArn for an assumable role with no S3 permission, SourceBucketArn, DagS3Path "dags", NetworkConfiguration with two subnets in distinct zones and one security group) and vary only the member under test, then read Error.Code and Error.Message from the ValidationException:
1. AirflowVersion="2.7.3" (a version outside the supported set).
2. AirflowVersion="2.6.3" (a retired version).
3. EnvironmentClass="mw1.nano".
4. EnvironmentClass="mw1.micro" with MinWebservers=2.
5. EnvironmentClass="mw1.small" with MinWebservers=1.
6. MinWebservers=3 with MaxWebservers=2.
7. DagS3Path="dags/" plus Teams={"analytics-crew": {SourceBucketArn: same bucket, DagS3Path: "dags/analytics/"}} and an IdentityCenterConfiguration. Check the legal neighbour too: DagS3Path "dags-analytics/" must NOT be reported as overlapping.
8. Teams={<one team>} with IdentityCenterConfiguration and AirflowVersion="2.10.3"; the refusal must name the teams minimum version, not the source bucket. Legal neighbour: the same request at the teams minimum version must pass this rule.
9. Teams={<one team>} with NO IdentityCenterConfiguration. Legal neighbour: adding IdentityCenterConfiguration must pass this rule.
After each refusal, GetEnvironment(Name=<name>) must still answer ResourceNotFoundException "Environment <name> not found."
Or simply re-replay the behavioral checks listed in trace_ids.
