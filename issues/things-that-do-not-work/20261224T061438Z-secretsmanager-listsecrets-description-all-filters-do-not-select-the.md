Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: secretsmanager.list-secrets-description-and-all-filters-match-words-case-insensitively
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager.list-secrets-description-and-all-filters-match-words-case-insensitively|_poll#14|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 3f2898e69a1ba806a0f4c4a22a91cb84da233adb

# ListSecrets description/all filters do not select the documented matches, so a filtered list never converges

> _Note: this issue was identified against the code base at commit `3f2898e69a1ba806a0f4c4a22a91cb84da233adb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSecrets

## Description
Cause 1 of 1: ListSecrets does not select the set of secrets that the `description` and/or `all` filter keys are documented to select, so a client polling a filtered listing for its own secrets never sees the expected set. Failing check id: secretsmanager.list-secrets-description-and-all-filters-match-words-case-insensitively.

AWS: Smithy (com.amazonaws.secretsmanager#Filter$Key) documents the filter keys as: `description` - "Prefix match, not case-sensitive"; `name`, `tag-key`, `tag-value`, `primary-region`, `owning-service` - "Prefix match, case-sensitive"; `all` - "Breaks the filter value string into words and then searches all attributes for matches. Not case-sensitive." `Filter$Values` additionally documents that a value may be negated with a leading `!`. Concretely, on three secrets `<base>-app-1` (Description "Payment gateway credentials", tag `<base>-tier`=`web`), `<base>-app-2` (Description "reporting Database login") and `<base>-db-1` (no description, tag `<base>-tier`=`data`), all scoped by a `name` filter on `<base>`, AWS selects:
  * `description`=`Payment` / `payment` / `gateway` / `DATABASE` / `cred` -> the one secret whose description has a word that value is a case-insensitive prefix of (app-1, app-1, app-1, app-2, app-1);
  * `all`=`gateway` / `GATEWAY` -> app-1 (description word, case-insensitive);
  * `all`=`web` -> app-1 (tag VALUE);
  * `all`=`<base>-tier` -> app-1 and db-1 (tag KEY; the words of the value are ANDed, and app-2 carries no word `tier`);
  * `all`=`data` -> app-2 and db-1 (prefix of a description word and of a tag value);
  * `all`=`db` -> db-1 (name word);
  * `all`=`payment login` -> nothing, because `all` ANDs the words of one value and no secret carries both;
  * `description`=`Payment` together with `name`=`<BASE-UPPER-CASED>` -> nothing, because `name` stays case-sensitive.
Every filter in a request has to hold (the filters are ANDed), and a secret that has no value for the attribute a key names matches no value of that key.

Emulator: the filtered listings are served without any error - no ClientError propagated out of the check, so request validation and the response shape are fine - but at least one of the queries above persistently returns a SecretList that is not the documented set. The check re-issues each filtered ListSecrets on a 3 s interval inside a 150 s convergence poll, which is longer than the check's own 60 s budget, so the first query whose answer never becomes the documented set consumes the rest of the run and the check ends with "Check timed out after 60.0s" instead of an assertion. The failure is therefore in WHICH secrets a `description`/`all` filter selects (a steady-state wrong set), not in validation, paging or serialization: a converging query answers on the first probe, and the filters the check uses before and after the text filters (`name`, which is case-sensitive, and the multi-filter AND) are the only other things in play.

Why: a client that lists its secrets by `description` or by `all` - the search the console and most inventory/tagging tools use - is served a set that omits secrets it asked for, or includes secrets it excluded. Because a filtered ListSecrets is also the standard way to discover a secret by tag before reading it, such a client either loops forever waiting for a secret that will never be listed, or acts on the wrong secret.

Fix: the filter matcher this service's reads share - `matches_filter` / `matches_filter_value` and the text helpers `matches_text`, `words`, `searchable_attributes`, `contains_ignoring_case`, `starts_with_ignoring_case` in the secretsmanager state module, as called from the ListSecrets handler's filter pass. Each key's rule needs to agree with `Filter$Key`: `description` a case-insensitive prefix match against the description and against each of its words; `all` a case-insensitive search of every searchable attribute (name words, description, tag keys, tag values, owning service) with the words of ONE value ANDed; the remaining keys case-sensitive prefix matches; attributes a secret does not carry matching nothing; and separate filters ANDed.

Traces: secretsmanager.list-secrets-description-and-all-filters-match-words-case-insensitively. Implementation under review: services/service-com-amazonaws-secretsmanager-secretsmanager/src/ops/list_secrets.rs lines 203-215 (the filter pass) and services/service-com-amazonaws-secretsmanager-secretsmanager/src/state.rs lines 1636-1796 (`matches_filter`, `matches_filter_value`, `matches_text`, `words`, `searchable_attributes`). No existing open issue names ListSecrets filtering.

## Evidence
Expected (AWS, per Filter$Key): with the three secrets described above and a `name` filter scoping to `<base>`, each listed query returns exactly its documented set, and `all`='payment login' plus (`description`='Payment' AND `name`='<BASE UPPERCASED>') return an empty SecretList. Every one of these is a 200 response.

Actual (emulator): the queries return 200 with a SecretList, but at least one of the `description`/`all` queries never equals its documented set; the check's bounded convergence poll (3 s interval, 150 s cap) keeps re-reading it until the check's 60 s budget runs out, and the suite reports:
  [mismatch] secretsmanager.list-secrets-description-and-all-filters-match-words-case-insensitively
  Error: Check timed out after 60.0s
No error code or error message is involved - the divergence is in the membership of SecretList, not in a refusal.

## Steps to Reproduce
1. In one region, CreateSecret three times with a shared unique name prefix <base>:
   - <base>-app-1, SecretString set, Description='Payment gateway credentials', Tags=[{Key:'<base>-tier',Value:'web'}]
   - <base>-app-2, SecretString set, Description='reporting Database login'
   - <base>-db-1, SecretString set, Tags=[{Key:'<base>-tier',Value:'data'}]
2. Confirm ListSecrets with Filters=[{Key:'name',Values:['<base>']}] returns all three.
3. Call ListSecrets with Filters=[{Key:'name',Values:['<base>']}, {Key:<key>,Values:[<value>]}] for each pair and compare the returned names:
   description/'Payment' -> app-1; description/'payment' -> app-1; description/'gateway' -> app-1; description/'DATABASE' -> app-2; description/'cred' -> app-1;
   all/'gateway' -> app-1; all/'GATEWAY' -> app-1; all/'web' -> app-1; all/'<base>-tier' -> app-1 and db-1; all/'data' -> app-2 and db-1; all/'db' -> db-1.
4. Call ListSecrets with Filters=[{Key:'name',Values:['<base>']}, {Key:'all',Values:['payment login']}] - expect an empty SecretList.
5. Call ListSecrets with Filters=[{Key:'description',Values:['Payment']}, {Key:'name',Values:['<BASE UPPERCASED>']}] - expect an empty SecretList (name is case-sensitive).
6. Each step is a single 200 response; any pair in step 3-5 whose returned names differ from the stated set is the divergence.
