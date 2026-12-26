Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models.bot-export-describe-serves-create-specification-and-archive
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models.bot-export-describe-serves-create-specification-and-archive|run#35|AssertionError|assert len(manifests) == 1, f"the archive root holds {len(manifests)} manifest file(s)"
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 511de966da6bdeb954aa50fc6e837a26c577ac49

# lexv2-models: the LexJson bot-export archive served by DescribeExport.downloadUrl contains no manifest.json at its root

> _Note: this issue was identified against the code base at commit `511de966da6bdeb954aa50fc6e837a26c577ac49`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeExport

## Description
Cause 1 of 1: the ZIP archive an lexv2-models whole-bot LexJson export serves has no root-level `manifest.json` entry, so the archive is not a Lex V2 export archive at all.

Failing check: lexv2-models.bot-export-describe-serves-create-specification-and-archive

AWS: recorded behavior only — the Smithy model describes the control-plane surface but not the archive payload. Smithy: CreateExport(resourceSpecification: ExportResourceSpecification required, fileFormat: ImportExportFileFormat required) -> PUT /exports, 202; DescribeExport(exportId) -> GET /exports/{exportId}, 200, serving `downloadUrl` (PresignedS3Url, @length 1..1024) once `exportStatus` is `Completed`. AWS documents the artefact that URL serves for a `botExportSpecification` export in `LexJson` format as a ZIP whose ROOT entry is `manifest.json`, carrying a `metaData` object that states the export's `fileFormat` (here `LexJson`) and `resourceType` (here `BOT`), alongside the per-resource documents `<botName>/Bot.json`, `<botName>/BotLocales/<localeId>/BotLocale.json` and `<botName>/BotLocales/<localeId>/Intents/<intentName>/Intent.json`. The manifest is the archive's self-description and is what Lex V2's own StartImport reads first to decide how to interpret the rest; every name in those paths is taken from the request and from the bot's state (the bot's name, the locale id created by CreateBotLocale, the intent name passed to CreateIntent), while `manifest.json`, `Bot.json`, `BotLocales`, `BotLocale.json`, `Intents` and `Intent.json` are the fixed text of the layout.

Emulator: the control plane is correct up to the artefact — CreateExport returns a 10-character exportId and echoes the resourceSpecification/fileFormat, DescribeExport settles to `exportStatus: Completed` and serves a downloadUrl, ListExports summarises the export, and GET of the downloadUrl answers HTTP 200 with a well-formed ZIP that `zipfile.ZipFile` opens. But the archive's namelist contains zero entries whose name (case-insensitively) is `manifest.json`: the replay fails on `assert len(manifests) == 1` with `AssertionError: the archive root holds 0 manifest file(s)`. The emulator therefore produces an export archive without its self-describing manifest. (Because the check stops at the manifest assertion, the presence and contents of `<botName>/Bot.json`, `BotLocale.json` and `Intent.json` in the same archive are not graded by this run and may be missing too — a fix should emit the whole documented layout, not only the manifest.)

Why: a client that exports a bot and then feeds the archive back through StartImport, or any tool that reads `manifest.json` to learn the archive's fileFormat and resourceType before unpacking it, fails outright against the emulator — there is nothing to read. Round-tripping a bot (the primary reason to call CreateExport) is impossible, and code that keys off `metaData.fileFormat`/`metaData.resourceType` cannot tell a bot export from a bot-locale or custom-vocabulary export.

Fix: the export artefact assembly in the lexmodelsv2 crate — the code that materialises the ZIP behind DescribeExport's downloadUrl for a `botExportSpecification` + `LexJson` CreateExport. It must write a root `manifest.json` whose `metaData` states the export's own fileFormat and a resourceType of `BOT` for a whole-bot export, and lay the bot, locale and intent documents out under the bot-name/BotLocales/<localeId>/Intents/<intentName> paths above, drawing every variable path segment from the exported bot's stored state rather than from fixed strings.

Traces: lexv2-models.bot-export-describe-serves-create-specification-and-archive (assertion at check line 160: `assert len(manifests) == 1`).

## Evidence
Expected (AWS): GET of DescribeExport's downloadUrl for a Completed whole-bot LexJson export returns a ZIP whose namelist includes exactly one root entry `manifest.json`, readable as JSON with `metaData.fileFormat == "LexJson"` and `metaData.resourceType == "BOT"`, plus `<botName>/Bot.json`, `<botName>/BotLocales/en_US/BotLocale.json` and `<botName>/BotLocales/en_US/Intents/ReturnItem/Intent.json`.

Actual (emulator): the download answers HTTP 200 with a valid ZIP, but its namelist contains no entry named `manifest.json` (case-insensitive) — the replay reports `AssertionError: the archive root holds 0 manifest file(s)` from `assert len(manifests) == 1` at check line 160. Everything up to that point matched: CreateExport echoed the resourceSpecification and `LexJson`, DescribeExport reached `exportStatus: Completed` with the same specification, and ListExports summarised the export as Completed/LexJson.

## Steps to Reproduce
1. iam.create_role with a trust policy for the lexv2.amazonaws.com service principal; note its ARN.
2. lexv2-models.create_bot(botName=<name>, roleArn=<that ARN>, dataPrivacy={childDirected: false}, idleSessionTTLInSeconds=420); poll describe_bot until botStatus == "Available".
3. create_bot_locale(botId, botVersion="DRAFT", localeId="en_US", nluIntentConfidenceThreshold=0.55); poll describe_bot_locale until it leaves "Creating".
4. create_intent(botId, botVersion="DRAFT", localeId="en_US", intentName="ReturnItem", sampleUtterances=[{utterance: "I want to return an item"}]).
5. create_export(resourceSpecification={botExportSpecification: {botId, botVersion: "DRAFT"}}, fileFormat="LexJson"); poll describe_export(exportId) until exportStatus != "InProgress" (it reaches "Completed").
6. HTTP GET the returned downloadUrl and open the body as a ZIP.
7. Observe the namelist has no root `manifest.json`; against AWS it has exactly one, with metaData.fileFormat == "LexJson" and metaData.resourceType == "BOT".
