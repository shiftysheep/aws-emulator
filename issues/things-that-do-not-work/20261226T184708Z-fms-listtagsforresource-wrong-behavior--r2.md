Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: e06076c72c698be295069be5f01b57ba5db592bc

# The ARN-keyed tag index `tags_by_arn` has no reader in the crate, although its own doc says the three tagging operations work from it

_Filed: 2026-12-26T18:47:08Z_
_Operation: ListTagsForResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e06076c72c698be295069be5f01b57ba5db592bc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsFmsAwsfms20180101State::tags_by_arn` is documented as "the ARN-keyed INDEX the tagging operations (`ListTagsForResource`, `TagResource`, `UntagResource`) work from". No handler in this crate ever reads it. All three tagging operations resolve the ARN against the four authoritative record collections instead (`tags_for_arn` -> `tagged_resource_for_arn`, which linearly scans `policies`, `resource_sets`, `apps_lists`, `protocols_lists`), and the SAME doc paragraph then says the opposite of its own opening sentence: "a tag read goes through [`tags_for_arn`], which reads the authoritative record rather than this index."

The consequence is a second, write-only copy of every taggable resource's tag set: `refresh_tag_index` is the only code that touches the map, and it is called from seven sites (the four `Put*` writers, `delete_policy`, `delete_customer_namespaced_list`, `DeleteResourceSet`, plus `set_tags`) purely to keep a copy in step that nothing consults. A reader following the field's documentation to find "where the tagging operations get their tags" is sent to a map that answers no request, and the stated invariant ("an index entry that disagrees with the record it mirrors is not expressible", state.rs:1483-1484) is in fact already false for any resource written other than through those seven sites — `tagging_administrator_gate.rs` seeds two lists directly and then asserts `store.tags_for_arn(arn)` is `Some([])` while `store.tags_by_arn.is_empty()`, i.e. the record and the index disagree.

The suite that pins the index repeats the same false claim and then contradicts it in the next clause.

## Evidence

The claim, services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:1204-1207:
```
    /// Tags of every Firewall Manager resource, keyed by its ARN: the ARN-keyed
    /// INDEX the tagging operations (`ListTagsForResource`, `TagResource`,
    /// `UntagResource`) work from, since they name a resource by ARN rather than
    /// by the id of its own kind.
```

The same paragraph, state.rs:1217-1221:
```
    /// authoritative record rather than this index.
    pub tags_by_arn: HashMap<String, Vec<Tag>>,
```
(full sentence, state.rs:1218-1219: "a tag read goes through [`ComAmazonawsFmsAwsfms20180101State::tags_for_arn`], which reads the authoritative record rather than this index.")

What the three operations actually read:
- services/service-com-amazonaws-fms-awsfms-20180101/src/ops/list_tags_for_resource.rs:197 — `let Some(tag_list) = store.tags_for_arn(&input.resource_arn) else {`
- services/service-com-amazonaws-fms-awsfms-20180101/src/ops/tag_resource.rs:211-212 — `let resolved = store` / `.tagged_resource_for_arn(&input.resource_arn)`
- services/service-com-amazonaws-fms-awsfms-20180101/src/ops/untag_resource.rs:187-188 — `let resolved = store` / `.tagged_resource_for_arn(&input.resource_arn)`

and `tags_for_arn` reads the record, state.rs:1468-1471:
```
    pub fn tags_for_arn(&self, arn: &str) -> Option<Vec<Tag>> {
        self.tagged_resource_for_arn(arn)
            .map(|(_, tags)| tags.to_vec())
    }
```

Proof that nothing in `src/` reads the index — `grep -n 'tags_by_arn' services/service-com-amazonaws-fms-awsfms-20180101/src` yields only the declaration and the two writes:
```
src/state.rs:1221:     pub tags_by_arn: HashMap<String, Vec<Tag>>,
src/state.rs:1489:                 self.tags_by_arn.insert(arn.to_string(), tags);
src/state.rs:1494:                 self.tags_by_arn.remove(arn);
```
(the remaining hits are doc links at 1126, 1478, 1502 and comments at tag_resource.rs:240, untag_resource.rs:211.)

The stated mirror invariant, state.rs:1481-1484:
```
    /// [`Self::tags_for_arn`] — off the record that owns them — an index entry
    /// that disagrees with the record it mirrors is not expressible, and a fifth
    /// taggable kind needs no new copy of the maintenance step.
```
against the test that asserts exactly such a disagreement, services/service-com-amazonaws-fms-awsfms-20180101/tests/all/tagging_administrator_gate.rs:388-398:
```
            let held = store.tags_for_arn(arn);
            assert!(
                held.as_ref().is_some_and(|tags| tags.is_empty()),
                "a refused tagging call must leave {arn:?} carrying no tags, got {held:?}"
            );
        }
        assert!(
            store.tags_by_arn.is_empty(),
```

The index suite repeating the claim and contradicting it in the same sentence, services/service-com-amazonaws-fms-awsfms-20180101/tests/all/tag_index_single_writer.rs:17-19:
```
//! index is read both off the wire (`ListTagsForResource`) and out of the store,
//! because an index that disagreed with the record would still answer the wire
//! correctly — the reader goes to the record — and only the store shows it.
```

Test coverage of the field: `tests/all/tag_index_single_writer.rs` (`held` at :207-214 reads `store.tags_by_arn` directly; `every_writer_and_deleter_keeps_the_index_equal_to_the_record` at :321) and `tests/all/tagging_administrator_gate.rs:394-398` — both reach into the store, neither exercises the index through any operation, because no operation reads it.

## Steps to Reproduce

1. Read services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:1204-1221 — the field doc says the index is what `ListTagsForResource`, `TagResource` and `UntagResource` "work from", then says a tag read goes through `tags_for_arn`, "which reads the authoritative record rather than this index".
2. grep -n 'tags_by_arn' services/service-com-amazonaws-fms-awsfms-20180101/src — the only non-doc hits are the declaration (state.rs:1221) and the insert/remove inside `refresh_tag_index` (state.rs:1489, state.rs:1494). There is no read.
3. Read the three tagging handlers: list_tags_for_resource.rs:197, tag_resource.rs:211-212, untag_resource.rs:187-188 — all go to `tags_for_arn` / `tagged_resource_for_arn`, which scan the four record collections (state.rs:1417-1471).
4. Note that `refresh_tag_index` is nonetheless called from seven sites (put_policy.rs:676, put_resource_set.rs:389, put_apps_list.rs:328, put_protocols_list.rs:332, delete_resource_set.rs:244, state.rs:2512, state/namespaced_lists.rs:166, plus state.rs:1529 inside `set_tags`) to maintain a copy nothing consults.
5. Read tests/all/tagging_administrator_gate.rs:386-399: two lists seeded straight into the store give `tags_for_arn(arn) == Some([])` while `tags_by_arn` is empty — the "not expressible" disagreement of state.rs:1483-1484, asserted by the crate's own test.
