Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.price-sensitivity-intent-is-generated-from-profile-clickstream
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|PutProfileObject|BadRequestException
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 9769e7dc541502f973e8ebf07cfc5283b7fd807c

# customer-profiles PutProfileObject refuses every WebAnalytics-Clickstream event with BadRequestException "The UNIQUE key or PROFILE key does not exist in the profile object"

> _Note: this issue was identified against the code base at commit `9769e7dc541502f973e8ebf07cfc5283b7fd807c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutProfileObject

## Description
Cause 1 of 1: an object type created from the service-published template `WebAnalytics-Clickstream` cannot ingest a web-analytics clickstream event, because the emulator's body for that template keys on source field names no clickstream event carries. Failing check id: customer-profiles.price-sensitivity-intent-is-generated-from-profile-clickstream.

AWS: PutProfileObject "[a]dds additional objects to customer profiles of a given ObjectType" and returns `ProfileObjectUniqueKey` (Smithy: PutProfileObject input DomainName/ObjectTypeName/Object (stringifiedJson, len 1..256000), output ProfileObjectUniqueKey (string1To255); errors BadRequestException 400, ResourceNotFoundException 404). A profile object type created with `TemplateId` inherits the template's `Fields` and `Keys` from the service ("the service will use the default value from the object template when TemplateId is present ... Fields, and Keys"), and a template is "a predefined ProfileObjectType ... it uses the mappings from the template" (GetProfileObjectTypeTemplate). The WebAnalytics-Clickstream template is the one Predictive Intents is fed through (https://docs.aws.amazon.com/connect/latest/adminguide/predictive-intents-get-started.html): recorded behavior only for the template's exact body, but the recording shows AWS ACCEPTS a clickstream event whose members are `EventId`, `EventType`, `EventTimestamp`, `Session` ({Id, StartTimestamp}), `User` ({ProfileId}) and the per-event `Page`/`Search`/`Element` structures, returns a non-empty ProfileObjectUniqueKey (HTTP 200) for each, and afterwards lists all of them under ListProfileObjects(ObjectTypeName="WebAnalytics-Clickstream", ProfileId=<the profile in User.ProfileId>). So on AWS the template's UNIQUE key is satisfied by the event's own event identifier and its PROFILE key by the profile the event names in `User.ProfileId` — the objects attach to the profile that was passed in, with no email on the event and nothing else added to the request.

Emulator: the very first PutProfileObject of that event sequence is refused with HTTP 400 BadRequestException, message "The UNIQUE key or PROFILE key does not exist in the profile object" (fixed text for the class, interpolating nothing — the emulator's `KEY_DOES_NOT_EXIST` in services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/state.rs). The refusal follows from the template body the emulator publishes for WebAnalytics-Clickstream, whose keys are `_webAnalyticsEventId` (UNIQUE, WEB_ANALYTICS) read from source field `eventId` and `_email` (PROFILE) read from source field `email`, and whose fields are `eventId`/`eventType`/`pageUrl`/`email`. A real clickstream event carries none of those member names, and carries no email at all, so the ingest finds neither a UNIQUE nor a PROFILE value and rejects every object of the type. The emulator's own source comments admit the body is invented ("AWS's published template bodies are not in the model and are not recorded here"); the consequence is that the one template through which clickstream is ingested accepts nothing.

Why: a client following the Predictive Intents getting-started flow — create domain, PutProfileObjectType(TemplateId="WebAnalytics-Clickstream"), CreateProfile, PutProfileObject per browsing event — gets a 400 on every event and can never land clickstream data in the domain. Nothing downstream of ingestion is reachable: ListProfileObjects returns an empty page, and no intent (PRICE_SENSITIVITY, LAST_SEARCH_INTENT) can ever be generated because the profile has no objects. The error also misleads: it tells the caller its object is missing keys, when the keys the emulator demands are not the ones AWS's template declares.

Fix: the template body for `WebAnalytics-Clickstream` in services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/state/object_type_templates.rs — its `fields` and `keys` must name the members a clickstream event actually carries, with the UNIQUE key read from the event identifier member and a PROFILE key read from the profile the event names (`User.ProfileId`), so that an object of the shape AWS ingests resolves both key roles; the ingest key resolution in src/state.rs (`ingest_profile_object` / `StoredObjectType::mapping`) must resolve dotted source paths into nested members of the object for that PROFILE key. Related but distinct open issue: 20261215T201121Z-customer-profiles-listprofileobjecttypetemplates-serves-an-incomplete-built-in.md covers which templates the catalog LISTS, not the key/field body of this one, so it does not cover this.

Traces: customer-profiles.price-sensitivity-intent-is-generated-from-profile-clickstream (fails at the first of six PutProfileObject calls).

## Evidence
Expected (AWS): PutProfileObject(DomainName=<domain>, ObjectTypeName="WebAnalytics-Clickstream", Object=json of {EventId, EventType, EventTimestamp, Session:{Id,StartTimestamp}, User:{ProfileId}, Page:{Title,Location}}) -> HTTP 200 with a non-empty ProfileObjectUniqueKey; all six events subsequently listed by ListProfileObjects(ObjectTypeName="WebAnalytics-Clickstream", ProfileId=<profile>).

Actual (emulator): HTTP 400 botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the PutProfileObject operation: The UNIQUE key or PROFILE key does not exist in the profile object. Raised on the first event, so zero objects are stored. The whole message is fixed text for the class (no request values interpolated) — the defect is the refusal itself, not its wording.

Root cause visible in the checkout: src/state/object_type_templates.rs publishes WebAnalytics-Clickstream with fields eventId/eventType/pageUrl/email and keys `_webAnalyticsEventId` [UNIQUE, WEB_ANALYTICS] <- field "eventId" and `_email` [PROFILE] <- field "email"; a clickstream event carries neither `eventId` (it carries EventId) nor any email, so no UNIQUE and no PROFILE value resolves and src/state.rs returns IngestRefusal with KEY_DOES_NOT_EXIST.

## Steps to Reproduce
1. CreateDomain(DomainName=<name>, DefaultExpirationDays=7).
2. PutProfileObjectType(DomainName=<name>, ObjectTypeName="WebAnalytics-Clickstream", TemplateId="WebAnalytics-Clickstream") — succeeds.
3. CreateProfile(DomainName=<name>, FirstName="Jane", LastName="Doe") -> ProfileId.
4. PutProfileObject(DomainName=<name>, ObjectTypeName="WebAnalytics-Clickstream", Object=json.dumps({"EventId": uuid4().hex, "EventType": "page_view", "EventTimestamp": <epoch ms>, "Session": {"Id": uuid4().hex, "StartTimestamp": <epoch ms>}, "User": {"ProfileId": ProfileId}, "Page": {"Title": "Compare plans", "Location": "https://www.example.com/plans"}})).
   Expected: 200 with ProfileObjectUniqueKey. Observed: 400 BadRequestException "The UNIQUE key or PROFILE key does not exist in the profile object".
5. Re-replay check customer-profiles.price-sensitivity-intent-is-generated-from-profile-clickstream to confirm.
