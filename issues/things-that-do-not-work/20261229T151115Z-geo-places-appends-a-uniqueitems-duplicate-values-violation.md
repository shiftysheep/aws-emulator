Issue-Source: trace-sweep-divergence
Issue-Trace: autocomplete-query-and-filter-bounds-refused
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autocomplete-query-and-filter-bounds-refused reverse-geocode-additional-features-count-bounds reverse-geocode-include-place-types-count-bounds suggest-additional-features-count-bounds
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|Autocomplete|4xx->4xx|$.fieldList[*]
Issue-Key: geo-places|ReverseGeocode|4xx->4xx|$.fieldList[*]
Issue-Key: geo-places|Suggest|4xx->4xx|$.fieldList[*]
Issue-Related: 20261229T151115Z-geo-places-validationexception-length-constraint-messages-reworded-must.md
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 43999cde755369b017dd94f6ad4a5e65e6d92fc3

# geo-places appends a uniqueItems duplicate-values violation AWS does not report

> _Note: this issue was identified against the code base at commit `43999cde755369b017dd94f6ad4a5e65e6d92fc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Autocomplete

## Description
Three causes, one fault: when an AdditionalFeatures list exceeds its modeled @length max by repeating a value, AWS refuses the request on the LENGTH bound alone — one ValidationExceptionField and a Message holding exactly that one sentence. The emulator additionally evaluates the list's @uniqueItems trait, appends "'AdditionalFeatures' must not contain duplicate values" to the top-level Message (semicolon-joined) and adds a SECOND fieldList entry for the same member. Status (400), reason and the first field entry's name all match; the response carries a violation AWS never reports. In AWS's message the fixed text is "'<member>' must have length at most <N>"; only the member path and the bound vary, and no duplicate-values sentence belongs in it. All three causes must be closed.

=== Cause 1 of 3: Autocomplete.AdditionalFeatures ===
AWS: Smithy — AutocompleteRequest$AdditionalFeatures targets AutocompleteAdditionalFeatureList, @length(min:1,max:1) with @uniqueItems; a two-entry list of the same value is refused 400 ValidationException with Message "'AdditionalFeatures' must have length at most 1" and a single fieldList entry {name:'AdditionalFeatures', message: that same text}.
Emulator: Message "'AdditionalFeatures' must have a length of at most 1; 'AdditionalFeatures' must not contain duplicate values" and fieldList = [{name:'AdditionalFeatures', message:"'AdditionalFeatures' must have a length of at most 1"}, {name:'AdditionalFeatures', message:"'AdditionalFeatures' must not contain duplicate values"}].
Why: a client that reads FieldList to show per-field errors renders two errors for one member and a second rule the service never enforced; code keyed on the number or text of the entries diverges from production.
Fix: the service's input validation layer — the @uniqueItems check that runs beside the @length check and the Message composer that semicolon-joins every violation found (state.rs's check_* helpers that build ValidationException/ValidationExceptionField), which must report the violation AWS refuses on rather than all of them.
Traces: autocomplete-query-and-filter-bounds-refused#task#7.

=== Cause 2 of 3: ReverseGeocode.AdditionalFeatures ===
AWS: Smithy — ReverseGeocodeRequest$AdditionalFeatures (ReverseGeocodeAdditionalFeatureList, @length(min:1,max:3), @uniqueItems); an over-length list with repeats is refused with Message "'AdditionalFeatures' must have length at most 3" and one fieldList entry.
Emulator: Message "'AdditionalFeatures' must have a length of at most 3; 'AdditionalFeatures' must not contain duplicate values" plus the extra fieldList[1] duplicate-values entry.
Why: as Cause 1.
Fix: same validation layer.
Traces: reverse-geocode-additional-features-count-bounds#task#3 (cluster also covers reverse-geocode-include-place-types-count-bounds#task#3).

=== Cause 3 of 3: Suggest.AdditionalFeatures ===
AWS: Smithy — SuggestRequest$AdditionalFeatures (SuggestAdditionalFeatureList, @length(min:1,max:5), @uniqueItems); refusal Message "'AdditionalFeatures' must have length at most 5" with one fieldList entry.
Emulator: Message "'AdditionalFeatures' must have a length of at most 5; 'AdditionalFeatures' must not contain duplicate values" plus the extra fieldList[1] entry.
Why: as Cause 1.
Fix: same validation layer.
Traces: suggest-additional-features-count-bounds#task#3.

The reworded length half of each message is the subject of the companion issue on length-constraint wording; this issue is about the EXTRA violation and the extra fieldList entry. No open geo-places issue covers either.

## Evidence
Cause 1 — expected $.message "'AdditionalFeatures' must have length at most 1" and no $.fieldList[1]; actual $.message "'AdditionalFeatures' must have a length of at most 1; 'AdditionalFeatures' must not contain duplicate values", $.fieldList[1] = {'name': 'AdditionalFeatures', 'message': "'AdditionalFeatures' must not contain duplicate values"} (extra).
Cause 2 — expected "'AdditionalFeatures' must have length at most 3" and no second field entry; actual the semicolon-joined message plus the same extra $.fieldList[1] entry.
Cause 3 — expected "'AdditionalFeatures' must have length at most 5" and no second field entry; actual the semicolon-joined message plus the same extra $.fieldList[1] entry.
In all three the HTTP status (400) and $.fieldList[0].name match; only the message composition and the entry count diverge.

## Steps to Reproduce
1. Boot the emulator and point a geo-places client at it.
2. Cause 1: client.autocomplete(QueryText="Spok", AdditionalFeatures=["Core","Core"]) -> inspect Message and FieldList; expect one length violation, observe two entries and a semicolon-joined Message.
3. Cause 2: client.reverse_geocode(QueryPosition=[-104.99,39.74], AdditionalFeatures=[<4 entries with a repeat>]).
4. Cause 3: client.suggest(QueryText="Amtrak", AdditionalFeatures=[<6 entries with a repeat>]).
5. Or replay the fixture steps in Issue-Trace/Issue-Step and trace_ids.
