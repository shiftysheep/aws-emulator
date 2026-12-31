// SPDX-License-Identifier: CC0-1.0

//! The FORM a suite definition's root group is stored and read back in.
//!
//! `SuiteDefinitionConfiguration$rootGroup` is modelled as an opaque string
//! (`smithy_query(query="shape",shape="SuiteDefinitionConfiguration")`: a `RootGroup`,
//! `len 0..2048`, "gets the test suite root group"), so the JSON DOCUMENT inside it — the
//! tree of groups whose leaves each name the catalog test they run, which
//! [`super::suite_execution`] reads the suite's test cases out of — is not modelled there and
//! is read and written here.
//!
//! The one change this reading makes to a caller's value is to COMPLETE the `test` blocks of
//! the document: every `test` block of a stored root group carries that block's whole member
//! set — the catalog test's `id`, the `testCase` it runs and the `version` of it
//! ([`TEST_BLOCK_MEMBERS`]) — and a member the caller did not name is answered as an explicit
//! `null` rather than being absent, so a client that reads the member (rather than looking
//! the key up first) finds it on every block of every suite it declared. That is recorded
//! behaviour: a round-trip recorded against the service answers a leaf block the caller wrote
//! as `{"id":…,"version":…}` with `{"id":…,"testCase":null,"version":…}`.
//!
//! COMPLETING THOSE MEMBERS IS THE ONLY CHANGE, deliberately: a document that already carries
//! every member of every block, one holding no `test` block, a document the completion would
//! push past what the member may answer, and a value that is no document at all (the member is
//! an opaque string, so a caller may store anything inside it) are kept exactly as the caller
//! wrote them — character for character, with their own member order and spacing.
//!
//! The document this reading DOES rewrite is answered in one canonical serialization, every
//! object's members in sorted order — the order a recorded block carries
//! (`{"id":…,"testCase":…,"version":…}`) — rather than in whatever order the map it was read
//! into happens to keep. That cannot be left to `serde_json::Value::to_string()`: a
//! `serde_json::Map` keeps its members sorted only while nothing in the build enables that
//! crate's additive `preserve_order` feature, which other crates of this workspace do, so a
//! document serialized through the map's own order comes back in the caller's member order in
//! the assembled emulator and in sorted order in this crate's own test build — one request,
//! two answers, decided by the build graph. The sort below is explicit for exactly that
//! reason.

use ::serde_json::{Map, Value};

/// The member one level of a root-group document carries its nested groups and cases under,
/// and the one a case carries the catalog test it runs under — the two keys the document's
/// own shape is written in (`{"tests":[{"name":…,"test":{"id":…}}]}`), which
/// [`super::suite_execution`] reads the suite's plan through.
const TESTS_MEMBER: &str = "tests";
const TEST_MEMBER: &str = "test";

/// The members one `test` block of a root-group document carries, which a stored document
/// carries whether or not the caller named them.
///
/// Source: the block Device Advisor's test suite definition document writes a test case's
/// catalog test as — the test's `id`, the `testCase` of it that is run, and its `version`
/// (`{"test":{"id":"MQTT_Connect","testCase":null,"version":"0.0.0"}}`). Sorted, as the
/// members of a stored block are.
pub const TEST_BLOCK_MEMBERS: &[&str] = &["id", "testCase", "version"];

/// The `rootGroup` a QUALIFICATION suite that named none is stored with.
///
/// The model's prose for `SuiteDefinitionConfiguration$rootGroup`: "If `rootGroup` is empty,
/// and `intendedForQualification` is set to true, all the qualification tests are included,
/// and the configuration is default." The empty string is therefore an INSTRUCTION to the
/// service and not the value it keeps: it stores the default qualification root group, so
/// every later read answers a non-empty one.
///
/// A Device Advisor root group is a document naming the test groups a run executes. This
/// emulator attaches no device test runner ([`super::NO_TEST_RUNNER_REASON`]) and so holds
/// no test-case catalog to enumerate; what it materialises is the single default
/// qualification group with the default configuration the prose names, in that document
/// shape — non-empty, and well inside `RootGroup`'s `len 0..2048`.
///
/// Its internal structure is EMULATOR-CHOSEN: what the service contract fixes is that a
/// qualification suite stores a non-empty root group and reads it back unchanged, not the
/// document's shape, so a later change that gains a real test-group catalog can replace this
/// value without breaking anything a caller may rely on. Its one `test` block is written in
/// the form every STORED block carries ([`TEST_BLOCK_MEMBERS`]), so this value is already
/// the one a read answers.
pub const DEFAULT_QUALIFICATION_ROOT_GROUP: &str = concat!(
    r#"{"configuration":{},"tests":[{"name":"Device Advisor qualification tests","#,
    r#""configuration":{},"test":{"id":"qualification","testCase":null,"version":null}}]}"#
);

/// The longest root group a read may answer: `RootGroup`'s own modelled bound
/// (`len 0..2048`).
///
/// Completing a block's absent members makes the document LONGER, and what a read answers
/// has to stay a value of the member it is answered in — so a document the completion would
/// push past the bound is answered as the caller wrote it instead.
const MAX_ROOT_GROUP_LENGTH: usize = 2048;

/// The root group `root_group` is STORED as: the default qualification root group for the
/// empty value the prose defines as asking for it, else the document as
/// [`normalized_root_group`] answers it.
///
/// The one reading of the member, so the create path and the update path cannot disagree
/// about what a definition holds.
pub fn stored_root_group(root_group: &str) -> String {
    if root_group.is_empty() {
        return DEFAULT_QUALIFICATION_ROOT_GROUP.to_string();
    }
    normalized_root_group(root_group)
}

/// `root_group` as this service stores it: the caller's own text where this service has
/// nothing to complete, else the same document with every `test` block filled out to its
/// whole member set ([`TEST_BLOCK_MEMBERS`]), serialized canonically — every object's
/// members in sorted order, so the answer is the same text whatever order the caller wrote
/// the document in and whatever order `serde_json`'s map keeps.
///
/// Idempotent, and it never changes a value the caller named: a member already there keeps
/// its value, and a root group that is no document, one holding no `test` block, one whose
/// blocks are already complete, and one the completion would push past
/// [`MAX_ROOT_GROUP_LENGTH`] are all answered exactly as the caller wrote them.
pub fn normalized_root_group(root_group: &str) -> String {
    let Ok(mut document) = ::serde_json::from_str::<Value>(root_group) else {
        return root_group.to_string();
    };
    if !fill_test_blocks(&mut document, super::suite_execution::MAX_GROUP_DEPTH) {
        return root_group.to_string();
    }
    sort_members(&mut document);
    let completed = document.to_string();
    if completed.chars().count() > MAX_ROOT_GROUP_LENGTH {
        return root_group.to_string();
    }
    completed
}

/// Fill out the `test` block of `node` and of every group nested under it, `depth` levels
/// deep; `true` when any member was filled in, which is what says the document changed at
/// all.
///
/// The walk mirrors the one that reads the suite's plan out of the same document
/// ([`super::suite_execution`]): one level holds either cases (an entry carrying a `test`) or
/// further groups (an entry carrying its own `tests`), a real document nests the two, and the
/// depth the caller's document nests to is BOUNDED rather than followed to wherever the value
/// happens to end.
fn fill_test_blocks(node: &mut Value, depth: usize) -> bool {
    let Some(object) = node.as_object_mut() else {
        return false;
    };
    let mut filled = false;
    if let Some(test) = object.get_mut(TEST_MEMBER).and_then(Value::as_object_mut) {
        for member in TEST_BLOCK_MEMBERS {
            if !test.contains_key(*member) {
                test.insert((*member).to_string(), Value::Null);
                filled = true;
            }
        }
    }
    if let Some(remaining) = depth.checked_sub(1) {
        for nested in object
            .get_mut(TESTS_MEMBER)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            filled |= fill_test_blocks(nested, remaining);
        }
    }
    filled
}

/// Put every object of `node`, at every depth, in sorted member order.
///
/// Rebuilt entry by entry rather than left to the map's own order, which is sorted only
/// while nothing in the build enables `serde_json`'s `preserve_order` feature (see the
/// module header): re-inserting in sorted order answers the same text under either
/// representation. The depth walked is the depth the PARSER accepted, which that crate
/// bounds itself, so a caller's document cannot drive this walk deeper than the value it
/// was read into.
fn sort_members(node: &mut Value) {
    match node {
        Value::Object(object) => {
            let mut entries: Vec<(String, Value)> = ::std::mem::take(object).into_iter().collect();
            entries.sort_by(|(left, _), (right, _)| left.cmp(right));
            let mut sorted = Map::with_capacity(entries.len());
            for (member, mut value) in entries {
                sort_members(&mut value);
                sorted.insert(member, value);
            }
            *object = sorted;
        }
        Value::Array(items) => {
            for item in items {
                sort_members(item);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;

    /// Every `test` block the document `root_group` spells, in document order, as parsed JSON.
    fn test_blocks(root_group: &str) -> Vec<Value> {
        fn collect(node: &Value, into: &mut Vec<Value>) {
            if let Some(test) = node.get(TEST_MEMBER) {
                into.push(test.clone());
            }
            for nested in node
                .get(TESTS_MEMBER)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                collect(nested, into);
            }
        }
        let document: Value =
            ::serde_json::from_str(root_group).expect("a stored root group is still a document");
        let mut blocks = Vec::new();
        collect(&document, &mut blocks);
        blocks
    }

    /// RULE: a stored root group's every `test` block carries the block's whole member set,
    /// a member the caller did not name being an explicit null — over documents differing in
    /// which members a block names, how many blocks there are and how deeply they nest.
    #[test]
    fn every_stored_test_block_carries_its_whole_member_set() {
        // (case, the document as submitted, the blocks it must read back as)
        let rows: Vec<(&str, String, Vec<Value>)> = vec![
            (
                "a block naming the test and its version",
                r#"{"configuration":{},"tests":[{"name":"group","configuration":{},
                   "tests":[{"name":"case","configuration":{},
                   "test":{"id":"MQTT_Connect","version":"0.0.0"}}]}]}"#
                    .to_string(),
                vec![json!({"id": "MQTT_Connect", "testCase": null, "version": "0.0.0"})],
            ),
            (
                "a block naming only the test",
                r#"{"tests":[{"name":"case","test":{"id":"MQTT_Publish"}}]}"#.to_string(),
                vec![json!({"id": "MQTT_Publish", "testCase": null, "version": null})],
            ),
            (
                "a block that already names every member",
                r#"{"tests":[{"name":"case","test":{"id":"MQTT_Subscribe","testCase":"tc-1",
                   "version":"1.2.3"}}]}"#
                    .to_string(),
                vec![json!({"id": "MQTT_Subscribe", "testCase": "tc-1", "version": "1.2.3"})],
            ),
            (
                "several blocks across two groups",
                r#"{"tests":[{"name":"first","tests":[
                   {"name":"a","test":{"id":"MQTT_Connect","version":"0.0.0"}},
                   {"name":"b","test":{"id":"MQTT_Publish","testCase":"tc-2"}}]},
                   {"name":"second","tests":[{"name":"c","test":{"id":"MQTT_Subscribe"}}]}]}"#
                    .to_string(),
                vec![
                    json!({"id": "MQTT_Connect", "testCase": null, "version": "0.0.0"}),
                    json!({"id": "MQTT_Publish", "testCase": "tc-2", "version": null}),
                    json!({"id": "MQTT_Subscribe", "testCase": null, "version": null}),
                ],
            ),
            (
                "a case written directly under the root",
                r#"{"name":"root","test":{"id":"MQTT_Connect"}}"#.to_string(),
                vec![json!({"id": "MQTT_Connect", "testCase": null, "version": null})],
            ),
            (
                "a block nested as deep as the walk follows",
                nested(super::super::suite_execution::MAX_GROUP_DEPTH - 1),
                vec![json!({"id": "MQTT_Connect", "testCase": null, "version": null})],
            ),
        ];

        for (case, submitted, expected) in rows {
            let stored = normalized_root_group(&submitted);
            let blocks = test_blocks(&stored);
            assert_eq!(
                blocks, expected,
                "case {case:?}: expected the filled-out blocks {expected:?}, got {blocks:?} in \
                 {stored:?}"
            );
            assert_eq!(
                normalized_root_group(&stored),
                stored,
                "case {case:?}: storing an already stored document changes nothing"
            );
        }
    }

    /// One `MQTT_Connect` case naming no test case, reached through `levels` nested groups.
    fn nested(levels: usize) -> String {
        let mut document = r#"{"name":"deep","test":{"id":"MQTT_Connect"}}"#.to_string();
        for _ in 0..levels {
            document = format!(r#"{{"name":"g","tests":[{document}]}}"#);
        }
        document
    }

    /// A document whose `test` block names no `testCase`, padded with a group name until it
    /// is exactly as long as the member admits — so completing the block would answer a
    /// value longer than `RootGroup`.
    fn at_the_modelled_maximum() -> String {
        let skeleton = r#"{"tests":[{"name":"","test":{"id":"MQTT_Connect","version":"0.0.0"}}]}"#;
        let padding = MAX_ROOT_GROUP_LENGTH - skeleton.chars().count();
        let document = skeleton.replace(
            r#""name":"""#,
            &format!(r#""name":"{}""#, "g".repeat(padding)),
        );
        assert_eq!(
            document.chars().count(),
            MAX_ROOT_GROUP_LENGTH,
            "the padded document is exactly as long as the member admits"
        );
        document
    }

    /// RULE: the document this reading DOES complete is answered in one canonical
    /// serialization — every object's members sorted, at every depth — whatever member order
    /// the caller wrote it in and whatever order `serde_json`'s own map keeps.
    #[test]
    fn a_completed_document_is_answered_in_sorted_member_order() {
        // The same document, written in several member orders: one canonical answer.
        let rows: [(&str, &str); 3] = [
            (
                "the caller's order",
                r#"{"configuration":{},"tests":[{"name":"g","configuration":{},"test":{"version":"0.0.0","id":"MQTT_Connect"}}]}"#,
            ),
            (
                "the reverse order",
                r#"{"tests":[{"test":{"version":"0.0.0","id":"MQTT_Connect"},"configuration":{},"name":"g"}],"configuration":{}}"#,
            ),
            (
                "sorted but for the block the service completes",
                r#"{"configuration":{},"tests":[{"configuration":{},"name":"g","test":{"id":"MQTT_Connect","version":"0.0.0"}}]}"#,
            ),
        ];
        let canonical = r#"{"configuration":{},"tests":[{"configuration":{},"name":"g","test":{"id":"MQTT_Connect","testCase":null,"version":"0.0.0"}}]}"#;

        for (case, submitted) in rows {
            let stored = normalized_root_group(submitted);
            assert_eq!(
                stored, canonical,
                "case {case:?}: expected the canonical serialization {canonical:?}, got \
                 {stored:?}"
            );
        }
    }

    /// RULE: a root group this reading has nothing to complete is stored as the caller wrote
    /// it, character for character — its own member order and spacing kept, and a value that
    /// is no document at all included.
    #[test]
    fn a_root_group_with_nothing_to_complete_is_stored_unchanged() {
        let rows: Vec<(&str, String)> = vec![
            ("no document at all", "g".to_string()),
            ("an empty string", String::new()),
            ("a root group of separators", "root/group/of/its/own".to_string()),
            ("a group name alone", "limit-group".to_string()),
            ("an empty document", "{}".to_string()),
            (
                "a document holding no test block",
                r#"{"configuration":{},"tests":[{"name":"g","configuration":{}}]}"#.to_string(),
            ),
            (
                "a complete block, written in the caller's own key order",
                r#"{"tests":[{"test":{"version":"0.0.0","testCase":null,"id":"MQTT_Connect"},"name":"c"}]}"#
                    .to_string(),
            ),
            (
                "a document written with the caller's own spacing",
                "{\n  \"tests\": [\n    { \"name\": \"c\" }\n  ]\n}".to_string(),
            ),
            (
                "a test block that is not an object",
                r#"{"tests":[{"name":"c","test":"MQTT_Connect"}]}"#.to_string(),
            ),
            (
                "a block nested past the depth the walk follows",
                nested(super::super::suite_execution::MAX_GROUP_DEPTH + 2),
            ),
            (
                "a document the completion would push past the modelled maximum",
                at_the_modelled_maximum(),
            ),
        ];

        for (case, submitted) in rows {
            let stored = normalized_root_group(&submitted);
            assert_eq!(
                stored, submitted,
                "case {case:?}: expected the caller's own text, got {stored:?}"
            );
        }
    }

    /// RULE: the EMPTY root group the prose defines as asking for the default qualification
    /// suite is stored as that default, which is itself stored unchanged on the way back in.
    #[test]
    fn an_empty_root_group_is_stored_as_the_default_qualification_suite() {
        let stored = stored_root_group("");
        assert_eq!(
            stored, DEFAULT_QUALIFICATION_ROOT_GROUP,
            "an empty root group asks for the default qualification suite, got {stored:?}"
        );
        assert!(
            stored.chars().count() <= 2048,
            "the default qualification root group must fit RootGroup's maximum, got {} \
             characters",
            stored.chars().count()
        );
        assert_eq!(
            normalized_root_group(&stored),
            stored,
            "the default qualification root group carries the stored block form already, so \
             storing it again changes nothing"
        );
    }
}
