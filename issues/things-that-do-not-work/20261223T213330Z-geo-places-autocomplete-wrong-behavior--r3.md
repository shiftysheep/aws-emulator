Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 05fb52cd334802784f42eeed8060c09a221179f9

# AutocompleteResultItem$Language reports the address record's language, not the language the completion was rendered in

_Filed: 2026-12-23T21:33:30Z_
_Operation: Autocomplete | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `05fb52cd334802784f42eeed8060c09a221179f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Autocomplete fills the result item's `Language` from the ADDRESS record's language (`rendered.language`), which `AddressRecord::rendered_in` leaves at the entry's own tag whenever the address holds no variant in the requested language. But the same item's `Title` is the assembled label LED BY the place's own name, and that name is rendered through `name_in`/`name_language`, which looks the requested language up in `PlaceRecord::titles_by_language` — a table the address knows nothing about. For a record that holds a localized TITLE but no localized address text, a completion therefore comes back with its `Title` (and the `Highlights` marking that title) rendered in the requested language while `Language` reports a different one, contradicting the rule the handler writes directly above the member.

## Evidence

The handler's own statement of the rule and the code under it — `services/.../src/ops/autocomplete.rs:374-378`:
```
                    // `AutocompleteResultItem$Language` is the language the result
                    // was rendered in: the one asked for where the entry holds text
                    // in it, and "the default language for the entry" otherwise.
                    language: Some(rendered.language.clone())
                        .filter(|language| !language.is_empty()),
```
where `rendered` is the ADDRESS rendering only — `autocomplete.rs:348`: `let rendered = place.address_rendered_in(view, language);` → `state.rs:2235-2241` `self.address_in(political_view).rendered_in(language.requested())` → `state.rs:1564-1567`:
```
    pub fn rendered_in(&self, language: Option<&str>) -> Self {
        let Some((tag, names)) = lookup_language(&self.names_by_language, language) else {
            return self.clone();
        };
```
so with no address variant the `language` field stays the record's own tag.

The Title of the SAME item is rendered from the place's localized titles — `autocomplete.rs:351-364` builds `address = place.address_modeled_in(view, language, Normalized)` and takes `title = address.label`, and `state.rs:2295-2303`/`2251-2261` assemble that label with `self.name_in(language)`, which resolves through `state.rs:2139-2144` `lookup_language(&self.titles_by_language, self.name_language(language))`.

A seeded record where the two diverge: `src/state/seed.rs:380-398` seeds "Tour Eiffel" with `.with_localized_titles(&[("en", "Eiffel Tower"), ("de", "Eiffelturm"), ("es", "Torre Eiffel")])` on the `paris` address (`seed.rs:77-89`), which derives from `washington.clone()` and so carries `names_by_language: BTreeMap::new()` (`state.rs:4129`) and `language: "fr"`.

Test coverage: `tests/all/autocomplete_completions.rs:565-619` pins this member only for "Simferopol", a LOCALITY whose ADDRESS holds the `en` variant (`seed.rs:159-171`), so no test exercises a record whose localized text is a title; `tests/all/result_name_language.rs:209-268` asserts the English-rendered `Title`/`Label` for exactly these POI records but never reads `Language`.

## Steps to Reproduce

1. POST /v2/autocomplete with {"QueryText": "Eiffel", "Language": "en"}.
2. Observe the item for the seeded Tour Eiffel record: `Title` is led by "Eiffel Tower" (the English name) and `Highlights.Title` marks a section of that English text.
3. Read `Language` on the same item: it is "fr", the entry's address language, not the "en" the result's own name was rendered in — contradicting `autocomplete.rs:374-376` ("the language the result was rendered in: the one asked for where the entry holds text in it").
4. Repeat with no `Language` and {"QueryText": "Eiffel Tower"}: the name is again rendered in English (resolved by `name_language_named_by`), while `Language` still reports "fr".
