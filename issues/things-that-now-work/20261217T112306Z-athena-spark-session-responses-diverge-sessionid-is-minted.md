Issue-Source: trace-sweep-divergence
Issue-Trace: athena-list-sessions-state-filter-enum
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-list-sessions-state-filter-enum athena-spark-session-start-inspect-terminate athena-notebook-session-listing-and-presigned-url athena-spark-session-executor-listing
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|StartSession|2xx->2xx|$.SessionARN
Issue-Key: athena|StartSession|2xx->2xx|$.SessionId
Issue-Key: athena|GetSessionStatus|2xx->2xx|$.Status.EndDateTime
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 5081aedb0a10e7165c4a52835bea87087a59c084

# athena: Spark session responses diverge — SessionId is minted in the wrong format and GetSessionStatus omits Status.EndDateTime

> _Note: this issue was identified against the code base at commit `5081aedb0a10e7165c4a52835bea87087a59c084`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSession

## Description
Two net-new causes in the Athena Spark-session read/write surface: both calls answer 200, but the serialized session identity and the session status body differ from what AWS returns. Neither cluster is owned by an open wire issue (the replay reports owned_by empty for both).

Cause 1 of 2: StartSession mints a SessionId that is not an Athena session identifier, and the SessionARN built from it inherits the wrong id.
AWS: StartSession returns a SessionId of the form 's-' followed by 16 lowercase alphanumeric characters, and the session ARN that identifies it ends in '/session/<that id>' (recorded behavior only — Smithy: StartSession.SessionId targets SessionId, a string with @length min 1 max 256 and NO @pattern, and SessionARN is not modeled on StartSessionResponse at all, so the recordings are the only statement of the shape). The identifier SHAPE is the requirement; the particular id in any one recording is a per-run value and is not.
Emulator: StartSession returns 's-' followed by 32 hexadecimal characters (this run: 's-2ff32f1c43fb4e209f3ee212a9323c0c'), so the shape assertion on $.SessionId fails, and $.SessionARN ends '/session/s-2ff32f1c43fb4e209f3ee212a9323c0c' where the recording's ARN ends '/session/s-00gavkjm0gfeds01' — the ARN diverges only because it embeds the wrongly shaped id; the account, region and workgroup parts of the ARN agree.
Why: clients and tooling pattern-match the session id — Spark driver log groups and S3 log/result prefixes are named after it, and SDK/notebook integrations validate it — so an id of the wrong length and alphabet is rejected or routed to the wrong prefix, and every downstream call in a Spark-session flow is keyed off an identifier AWS would never have issued.
Fix: the SessionId generator in the StartSession handler (one generator: 's-' + 16 lowercase alphanumeric characters), with the session ARN composed from that id. NOTE: open behavioral issue 20261216T203440Z-athena-kms-logs-startsession-mints-a-sessionid-in.md reports the same root cause from the behavioral corpus, but it carries no wire replay key, so this wire cluster is filed here to bind the fixture step; fixing one should close both.
Traces: athena-list-sessions-state-filter-enum#task#4, athena-spark-session-start-inspect-terminate#task#4

Cause 2 of 2: GetSessionStatus omits Status.EndDateTime from the session status structure.
AWS: the SessionStatus structure returned by GetSessionStatus always carries EndDateTime (Smithy: SessionStatus.EndDateTime targets Date, a timestamp, documented as 'The date and time that the session ended'); for a session that has not ended the recordings still serialize the member (recorded behavior only for the value: the recorded body carries the epoch-0 instant, i.e. 0, rather than dropping the key). The requirement is that the member is present in the serialized status; the instant itself is a per-run value.
Emulator: $.Status.EndDateTime is absent from the GetSessionStatus body entirely (null) while StartDateTime/LastModifiedDateTime/State are served.
Why: a client that reads Status.EndDateTime to decide whether a session has finished (or to compute its lifetime) gets a missing key where AWS guarantees the member, so strongly typed SDKs surface an unset optional and polling logic that distinguishes 'not ended' from 'no such field' takes the wrong branch.
Fix: the SessionStatus serializer used by GetSessionStatus (and the session state it projects) — always serialize EndDateTime rather than skipping it. This is the same empty-vs-absent serialization family as open issue 20261217T011843Z-athena-read-responses-omit-empty-maps-and-structures.md, which does NOT cover this member or these fixture steps.
Traces: athena-notebook-session-listing-and-presigned-url#task#7, athena-spark-session-executor-listing#task#6

## Evidence
Cause 1 — StartSession, fixture athena-list-sessions-state-filter-enum#task#4 (also athena-spark-session-start-inspect-terminate#task#4), expected status 200, actual 200:
  $.SessionId: expected '<shaped-not-asserted>' (shape s-[0-9a-z]{16}), got 's-2ff32f1c43fb4e209f3ee212a9323c0c' — 's-' + 32 hex characters.
  $.SessionARN: expected 'arn:aws:athena:us-west-2:000000000000:workgroup/<workgroup>/session/s-00gavkjm0gfeds01', got 'arn:aws:athena:us-west-2:000000000000:workgroup/<workgroup>/session/s-2ff32f1c43fb4e209f3ee212a9323c0c'. Fixed text of the ARN ('arn:aws:athena:<region>:<account>:workgroup/<workgroup>/session/') agrees; only the id segment, which is the generated value, has the wrong shape. The literal ids are this run's values — the divergence is the format.

Cause 2 — GetSessionStatus, fixture athena-notebook-session-listing-and-presigned-url#task#7 (also athena-spark-session-executor-listing#task#6), expected status 200, actual 200:
  $.Status.EndDateTime: expected present (recorded value 0.0), got None — member missing from the serialized SessionStatus.

Both clusters are mismatches with matching HTTP status; only the response bodies diverge.

## Steps to Reproduce
Cause 1:
1. CreateWorkGroup(<name>) with a Spark engine version and an execution role.
2. StartSession(WorkGroup=<name>, EngineConfiguration={...}).
3. Inspect SessionId: it is 's-' + 32 hex characters instead of 's-' + 16 lowercase alphanumerics, and SessionARN embeds that same wrongly shaped id.
   (Replay fixture athena-list-sessions-state-filter-enum, step task#4.)

Cause 2:
1. StartSession in a Spark workgroup as above and wait for the session to reach CREATED/IDLE.
2. GetSessionStatus(SessionId=<that session>).
3. Inspect Status: StartDateTime/LastModifiedDateTime/State are serialized but EndDateTime is absent, where AWS serializes the member.
   (Replay fixture athena-notebook-session-listing-and-presigned-url, step task#7.)
