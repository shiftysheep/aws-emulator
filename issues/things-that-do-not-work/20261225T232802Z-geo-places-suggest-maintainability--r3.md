Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 1b07469c9fa2e9abc312a536b63d1d55b88924aa

# Collapse the two copies of the word-segmentation rule (QueryTokens::new and words_of)

_Filed: 2026-12-25T23:28:02Z_
_Operation: Suggest | Class: maintainability_

> _Note: this issue was identified against the code base at commit `1b07469c9fa2e9abc312a536b63d1d55b88924aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "a word is a maximal run of alphanumeric characters, and its place is tracked as both a char index and a byte offset" is implemented TWICE in this crate's own state module, as two structurally identical loops over `text.char_indices().enumerate()`:

* `QueryTokens::new` (segments the caller's QUERY so a `ParsedQueryComponent`/`QueryRefinement` span can point back into it), and
* `words_of` (segments a RESULT's own text so `highlight_matches` can mark the sections a query accounted for).

The Suggest handler drives BOTH on one request: `vocabulary.refinements(query_text, ...)` reaches `QueryTokens::new(query).spans()`, while `highlights(&title, &label, &query_tokens)` reaches `words_of` through `modeled_highlights` -> `highlight_matches`. The two copies differ only in which fields each keeps (the query copy keeps `end`/`byte_end` and a per-char lowercased `text`; the result copy keeps the raw slice and a `str::to_lowercase`d `normalized`), not in the segmentation rule itself, so a change to what counts as a word — or to where a word starts and ends — has to be made in two places or the query spans and the highlight spans stop describing the same words.

The copies have ALREADY drifted in one detail: the query side lowercases character by character (`current.extend(character.to_lowercase())`, state.rs:1014, the same rule `normalize_tokens` uses at state.rs:826) while the result side lowercases the whole slice (`normalized: slice.to_lowercase()`, state.rs:1188), and those two lowercasings are then compared to each other through `affinity`. `highlight_matches` already carries a comment acknowledging that a word's lowercase form can differ in length from the word itself (state.rs:1236-1239), which is exactly the kind of divergence two separate implementations invite.

The fix is to segment once — one helper yielding each word's `(char start, char end, byte start, byte end)` — and let each caller build the text/normalization it needs from the spans, leaving every reported span, every highlighted value and every existing test byte-identical.

## Evidence

Copy 1 — the query segmenter, `services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:1003-1035`:

```rust
    pub fn new(text: &'a str) -> Self {
        let mut tokens: Vec<QueryToken> = Vec::new();
        let mut current = String::new();
        let mut start = 0;
        let mut byte_start = 0;
        for (char_index, (byte_index, character)) in text.char_indices().enumerate() {
            if character.is_alphanumeric() {
                if current.is_empty() {
                    start = char_index;
                    byte_start = byte_index;
                }
                current.extend(character.to_lowercase());
            } else if !current.is_empty() {
                tokens.push(QueryToken { text: std::mem::take(&mut current), start, end: char_index, byte_start, byte_end: byte_index });
            }
        }
        if !current.is_empty() {
            tokens.push(QueryToken { text: current, start, end: text.chars().count(), byte_start, byte_end: text.len() });
        }
```

Copy 2 — the result-text segmenter, `services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:1181-1207`:

```rust
fn words_of(text: &str) -> Vec<TextWord<'_>> {
    ...
            normalized: slice.to_lowercase(),
    ...
    let mut open: Option<(usize, usize)> = None;
    for (char_index, (byte_index, character)) in text.char_indices().enumerate() {
        if character.is_alphanumeric() {
            if open.is_none() {
                open = Some((char_index, byte_index));
            }
        } else if let Some((start, byte_start)) = open.take() {
            words.push(word(text, start, byte_start, byte_index));
        }
    }
    if let Some((start, byte_start)) = open {
        words.push(word(text, start, byte_start, text.len()));
    }
```

Both are reached from ONE Suggest request: `services/service-com-amazonaws-geoplaces-placesservice/src/ops/suggest.rs:452` `let refinements = vocabulary.refinements(query_text, ...)` -> `src/state/page.rs:149` `for (typed, normalized, start_index, end_index) in QueryTokens::new(query).spans()`; and `src/ops/suggest.rs:482` `title: crate::state::modeled_highlights(title, query_tokens)` -> `src/state.rs:1275` `let found = highlight_matches(text, query_tokens);` -> `src/state.rs:1225` `for word in words_of(text)`.

The already-present drift between the two lowercasings, beside the comment that shows the author knew lowercase length can change: `src/state.rs:1236-1239` — "Counting the characters taken rather than assuming `matched` of them is what keeps the span right for a word whose lowercase form is longer than itself."

Test coverage that must stay unchanged by the consolidation: `tests/all/suggest_suggestions.rs` (asserts `QueryRefinements` spans and per-item `Highlights`, lines 117 and 723), `tests/all/limit_member_rule.rs:37-39` (the `QueryRefinements` list), `tests/all/autocomplete_completions.rs:389-531` (`Highlights.Title` and `Highlights.Address` sections with their `(StartIndex, EndIndex, Value)` triples), `tests/all/completion_display_line.rs:49,154` (`Highlights.Title` order and spans) and `tests/all/response_composed_off_the_catalog_lock.rs:105` (every highlighted span re-sliced out of the reported `Title`).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-geoplaces-placesservice/src/state.rs` and read `QueryTokens::new` (lines 1003-1035) and `words_of` (lines 1181-1207): the same `for (char_index, (byte_index, character)) in text.char_indices().enumerate()` loop, the same `character.is_alphanumeric()` word rule, the same open/close bookkeeping and the same end-of-text flush, written twice.
2. Follow the Suggest handler to both: `src/ops/suggest.rs:452` -> `src/state/page.rs:149` (`QueryTokens::new(query).spans()`), and `src/ops/suggest.rs:482` -> `src/state.rs:1275` -> `src/state.rs:1225` (`words_of(text)`).
3. Note the drift already between the copies: the query side lowercases per character (`src/state.rs:1014`), the result side lowercases the whole slice (`src/state.rs:1188`), and the two results are compared against each other through `affinity` (`src/state.rs:1228`).
4. Change the word rule in one copy only (e.g. treat `'` as part of a word) and observe that query spans and highlight spans would then describe different words, with no test or type forcing the other copy to follow.
