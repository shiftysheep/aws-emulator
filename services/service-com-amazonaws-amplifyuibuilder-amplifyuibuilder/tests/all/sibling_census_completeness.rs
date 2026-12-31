// SPDX-License-Identifier: CC0-1.0

//! The sibling censuses of `src/state.rs`, against the families that file actually defines.
//!
//! The RULE under test: where a doc comment over one member of a per-kind family states
//! that member's COUNTERPARTS — or states that the convention a field follows is the one
//! the sibling kinds follow — it names EVERY other member of the family the file defines,
//! derived from the code rather than written out in prose. A census that is definite and
//! short by a member is what lets a later edit change some copies of one rule and leave
//! the rest behind, because the doc says the rest do not exist.
//!
//! The rows span what the rule generalises over: EVERY per-kind family of this store is
//! derived from the file — its public methods are grouped by the shape their names share
//! around one of the store's record kinds, so the removes are read alongside the miss
//! classifiers, the name lookups and the mutable lookups without any of them being written
//! out here — and every record field that documents the tag-set convention is found by the
//! member the doc cites. So a kind added to the store later is covered without a new row,
//! and so is a family that gains or loses a member, or a family the store gains outright.
//! The one thing prose alone can say is stated here: WHICH families carry the census at all,
//! and whether on every member or on one, so dropping a census is caught as well as
//! shortening one.
//!
//! The reading itself is checked against a source that does state a short census, so a pass
//! means the censuses are complete rather than that nothing was read.
//!
//! The last case closes the loop on the wire: the kinds the census names are driven end to
//! end over HTTP, and every one of them answers the same two refusal classes for an
//! unresolvable id and the same empty tag map for a create that supplied none. So the
//! census cannot name a family the emulator does not serve alike, nor omit one it does.
//!
//! The request harness is [`super::codegen_job_scope`]'s, which owns the refusal-class
//! rules themselves; `tag_member_shape.rs` owns the tag-set shape across every reader.

use serde_json::{json, Value};

use crate::codegen_job_scope::{
    create, emulator, read, Kind, APP_ID, ENVIRONMENT, READ_NOT_FOUND_MESSAGE,
    WRONG_SCOPE_PHRASE,
};

/// The store under test, pinned at COMPILE time rather than read from disk when the test
/// runs, so the suite checks the source it was built from and touches no filesystem.
const STATE_SOURCE: &str = include_str!("../../src/state.rs");

/// The path the assertions name, so a failure says which file to edit.
const STATE_PATH: &str = "src/state.rs";

/// The word that marks a doc sentence as a CENSUS of a method's siblings: the one this
/// store's prose states them with.
const COUNTERPART_MARKER: &str = "counterpart";

/// The phrase that marks a field doc as stating the convention holds for the sibling kinds
/// too — the census half of the tag-set doc.
const CONVENTION_MARKER: &str = "exactly as";

/// The field every tagged record of this store carries, and the doc marker that says the
/// doc above it is about the modelled `…$tags` member.
const TAGS_FIELD: &str = "pub tags: HashMap<String, String>,";
const TAGS_DOC_MARKER: &str = "$tags` is reported";

/// One per-kind family of the store: the shape its method names share — what precedes the
/// kind in them and what follows it — and the members the file defines under that shape, one
/// per record kind.
#[derive(Debug)]
struct Family {
    prefix: String,
    suffix: String,
    members: Vec<Member>,
}

impl Family {
    /// How a failure names the family: the shape its members' names share.
    fn about(&self) -> String {
        format!("`{}<kind>{}`", self.prefix, self.suffix)
    }

    /// Whether this is the family whose names have `shape`.
    fn has_shape(&self, shape: Shape) -> bool {
        self.prefix == shape.0 && self.suffix == shape.1
    }
}

/// The shape a family's method names share, as a row below spells it: what precedes the kind
/// and what follows it.
type Shape = (&'static str, &'static str);

/// The shape of the miss classifiers' names. [`record_kinds`] reads the store's record kinds
/// out of this family, because every record kind addressed by the identifier triple has one,
/// and the wire case below drives exactly those kinds.
const CLASSIFIERS: Shape = ("classify_", "_miss");

/// How many members of a family carry the statement of the family's shared rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatedBy {
    /// Every member states its counterparts, so a reader of any one member is led to the
    /// rest; a member that dropped the statement would leave its reader no way to them.
    EveryMember,
    /// One member states the rule and stands for the family.
    SomeMember,
}

/// The families whose shared rule this store's prose states, by the shape of their method
/// names. Every family the file defines has its censuses held to naming the whole family —
/// the families and their members are derived from the file, not listed here — and these
/// rows add the half prose alone can state: that the census is there at all.
const STATED_FAMILIES: [(Shape, StatedBy); 4] = [
    (CLASSIFIERS, StatedBy::EveryMember),
    (("", "_named"), StatedBy::EveryMember),
    (("remove_", ""), StatedBy::EveryMember),
    (("", "_mut"), StatedBy::SomeMember),
];

/// One documented item of a source file: the doc lines above it joined into one sentence
/// stream, and the line that opens the item itself.
///
/// This is the file's one doc-block scanner: the sibling `stored_record_bookkeeping` suite
/// reads the records' struct docs through it rather than scanning the file a second time,
/// so the two readings cannot drift apart.
#[derive(Debug)]
pub(crate) struct Documented {
    pub(crate) signature: String,
    pub(crate) doc: String,
}

/// Every item of `source` that carries a `///` doc, in file order.
///
/// A doc block ends at the first line that is neither another doc line nor an attribute
/// nor blank; that line is the item the block documents. Module docs (`//!`) and ordinary
/// comments carry no item, so they are skipped.
pub(crate) fn documented_items(source: &str) -> Vec<Documented> {
    let mut doc: Vec<&str> = Vec::new();
    let mut items: Vec<Documented> = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(text) = trimmed.strip_prefix("///") {
            doc.push(text.trim());
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("#[") {
            continue;
        }
        if !doc.is_empty() {
            items.push(Documented {
                signature: trimmed.to_string(),
                doc: doc.join(" "),
            });
            doc.clear();
        }
    }
    items
}

/// The name of the public method a signature line opens, or `None` when the line opens
/// something else. A private helper is not a member of a per-kind family: it is the one
/// place the family's rule lives.
fn public_method_name(signature: &str) -> Option<&str> {
    let rest = signature.strip_prefix("pub fn ")?;
    let end = rest.find(['(', '<']).unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Whether `doc` names `phrase` as a word, so `form` is not found inside `information`.
fn names_phrase(doc: &str, phrase: &str) -> bool {
    let bytes = doc.as_bytes();
    doc.match_indices(phrase).any(|(start, found)| {
        let end = start + found.len();
        let before = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let after = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        before && after
    })
}

/// One member of a family: the kind it serves, the method's name and its doc.
#[derive(Debug)]
struct Member {
    kind: String,
    method: String,
    doc: String,
}

/// The record kinds this store holds per (appId, environmentName): the kinds the miss
/// classifiers are written for, which is every resource of this service addressed by the
/// identifier triple. A method whose name happens to fit a family's shape but names no such
/// kind is no member of the family, so the families below are read against this set.
fn record_kinds(items: &[Documented]) -> Vec<String> {
    let mut kinds: Vec<String> = Vec::new();
    for item in items {
        if let Some(kind) = kind_in(CLASSIFIERS, &item.signature) {
            kinds.push(kind.to_string());
        }
    }
    assert!(
        kinds.len() >= 2,
        "{STATE_PATH}: expected the per-kind miss classifiers to name the store's record \
         kinds, got {kinds:?}"
    );
    kinds
}

/// The kind a signature line's public method serves within the family whose names have
/// `shape`, or `None` when the line opens no method of that family.
fn kind_in(shape: Shape, signature: &str) -> Option<&str> {
    let method = public_method_name(signature)?;
    if !method.starts_with(shape.0) || !method.ends_with(shape.1) {
        return None;
    }
    let kind = &method[shape.0.len()..method.len() - shape.1.len()];
    if kind.is_empty() || kind.starts_with('_') || kind.ends_with('_') {
        return None;
    }
    Some(kind)
}

/// The shape a method's name has around `kind`: what precedes the kind and what follows it,
/// or `None` when the name does not name that kind. The kind opens the name or follows an
/// underscore, so a kind is not found inside a longer word.
fn shape_around<'a>(method: &'a str, kind: &str) -> Option<(&'a str, &'a str)> {
    method.match_indices(kind).find_map(|(start, found)| {
        let before = &method[..start];
        (before.is_empty() || before.ends_with('_'))
            .then(|| (before, &method[start + found.len()..]))
    })
}

/// Every per-kind family the file defines: its public methods grouped by the shape their
/// names share around one of the store's record kinds, keeping the shapes at least two kinds
/// answer. Derived from the file, so a family the store gains — and a family that gains or
/// loses a member — is read without a row being written for it.
fn families(items: &[Documented], kinds: &[String]) -> Vec<Family> {
    let mut families: Vec<Family> = Vec::new();
    for item in items {
        let Some(method) = public_method_name(&item.signature) else {
            continue;
        };
        for kind in kinds {
            let Some((prefix, suffix)) = shape_around(method, kind) else {
                continue;
            };
            let member = Member {
                kind: kind.clone(),
                method: method.to_string(),
                doc: item.doc.clone(),
            };
            match families
                .iter_mut()
                .find(|family| family.prefix == prefix && family.suffix == suffix)
            {
                Some(family) => family.members.push(member),
                None => families.push(Family {
                    prefix: prefix.to_string(),
                    suffix: suffix.to_string(),
                    members: vec![member],
                }),
            }
        }
    }
    families.retain(|family| family.members.len() >= 2);
    families
}

/// The members of the family whose names have `shape`, derived from the file's public
/// methods: one per record kind the family is written for.
fn members_of(shape: Shape, items: &[Documented], kinds: &[String]) -> Vec<Member> {
    let mut members: Vec<Member> = Vec::new();
    for item in items {
        let Some(kind) = kind_in(shape, &item.signature) else {
            continue;
        };
        if !kinds.iter().any(|record| record == kind) {
            continue;
        }
        let method = public_method_name(&item.signature).expect("the method matched above");
        members.push(Member {
            kind: kind.to_string(),
            method: method.to_string(),
            doc: item.doc.clone(),
        });
    }
    members
}

/// One census of a source that is short of a member: the family it stands in, the member
/// whose doc states the census, and the member of that family the statement does not name.
#[derive(Debug, PartialEq, Eq)]
struct ShortCensus {
    family: String,
    member: String,
    unnamed: String,
}

/// Every census of `source` that is short of a member: for each per-kind family the source
/// defines, each member whose doc states its counterparts without naming one of its
/// siblings. The cases below read their findings from here, so the reading that holds this
/// store's docs up is the same one held to finding a census that IS short.
fn short_censuses(source: &str) -> Vec<ShortCensus> {
    let items = documented_items(source);
    let kinds = record_kinds(&items);
    let mut short: Vec<ShortCensus> = Vec::new();
    for family in families(&items, &kinds) {
        for member in &family.members {
            // Either spelling of the word states a census: one counterpart or several.
            if !member.doc.contains(COUNTERPART_MARKER) {
                continue;
            }
            for other in &family.members {
                if other.kind == member.kind {
                    continue;
                }
                if !member.doc.contains(&format!("[`Self::{}`]", other.method)) {
                    short.push(ShortCensus {
                        family: family.about(),
                        member: member.method.clone(),
                        unnamed: other.method.clone(),
                    });
                }
            }
        }
    }
    short
}

/// Every doc that states a member's counterparts names every other member of its family, and
/// every family whose shared rule this store states carries that statement — on every member
/// or on one, as its row says. The families and their members are derived from the file, so
/// a family whose censuses are short is caught whether or not anyone wrote a row for it.
#[test]
fn every_stated_counterpart_census_names_the_whole_family() {
    let items = documented_items(STATE_SOURCE);
    assert!(
        !items.is_empty(),
        "{STATE_PATH}: expected documented items to check the censuses of, found none in \
         {} bytes",
        STATE_SOURCE.len()
    );

    let kinds = record_kinds(&items);
    let derived = families(&items, &kinds);
    assert!(
        derived.len() >= STATED_FAMILIES.len(),
        "{STATE_PATH}: expected at least the {} documented families to be derived from the \
         file, got {:?}",
        STATED_FAMILIES.len(),
        derived
            .iter()
            .map(Family::about)
            .collect::<Vec<String>>()
    );

    let short = short_censuses(STATE_SOURCE);
    assert!(
        short.is_empty(),
        "{STATE_PATH}: a doc that states its counterparts names every other member of its \
         family, so a later edit cannot change some copies of one rule and leave the rest \
         behind; these censuses are short: {short:?}"
    );

    for (shape, stated_by) in STATED_FAMILIES {
        let family = derived
            .iter()
            .find(|family| family.has_shape(shape))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the file must define this family for the row to check \
                     anything, got {:?}",
                    format!("`{}<kind>{}`", shape.0, shape.1),
                    derived
                        .iter()
                        .map(Family::about)
                        .collect::<Vec<String>>()
                )
            });
        let case = family.about();
        let stating = family
            .members
            .iter()
            .filter(|member| member.doc.contains(COUNTERPART_MARKER))
            .count();
        match stated_by {
            StatedBy::EveryMember => assert_eq!(
                stating,
                family.members.len(),
                "case {case:?}: every member of this family states its counterparts, so a \
                 reader of one is led to the rest; got {stating} of {} in {:?}",
                family.members.len(),
                family.members
            ),
            StatedBy::SomeMember => assert!(
                stating >= 1,
                "case {case:?}: the family's shared rule must be stated on at least one \
                 member, got none of {:?}",
                family.members
            ),
        }
    }
}

/// A store source in the shape the reading above looks at: one miss classifier per kind,
/// naming every other kind's classifier, and one remove per kind, whose census names the
/// removes `census` gives for that kind — so a row can state a census that is complete, one
/// short of a sibling, or one that predates a kind the store gained.
fn synthetic_store(kinds: &[&str], census: impl Fn(&str) -> Vec<String>) -> String {
    let mut source = String::from("impl Store {\n");
    for kind in kinds {
        let others: Vec<String> = kinds
            .iter()
            .filter(|other| *other != kind)
            .map(|other| format!("[`Self::classify_{other}_miss`]"))
            .collect();
        source.push_str(&format!(
            "    /// The counterparts are {}.\n    pub fn classify_{kind}_miss(&self) {{}}\n\n",
            others.join(" and ")
        ));
    }
    for kind in kinds {
        let named: Vec<String> = census(kind)
            .iter()
            .map(|other| format!("[`Self::remove_{other}`]"))
            .collect();
        source.push_str(&format!(
            "    /// Remove it, as its counterparts {} do.\n    pub fn remove_{kind}(&mut self) \
             {{}}\n\n",
            named.join(" and ")
        ));
    }
    source.push_str("}\n");
    source
}

/// One row of the reading's own case: the case, the census each kind's remove states in that
/// row, and the short censuses — member and the sibling it leaves unnamed — the reading must
/// report for it.
type CensusRow<'a> = (
    &'a str,
    &'a dyn Fn(&str) -> Vec<String>,
    &'a [(&'a str, &'a str)],
);

/// The reading the case above passes is one that FINDS a short census: a family whose
/// members name every sibling is reported clean, and one whose census is short — by a
/// sibling, or by the member a store that gained a kind added — is reported, by member and
/// by the sibling the doc leaves out. Without this row the case above would pass over a
/// store whose docs state nothing at all.
#[test]
fn a_census_short_of_a_member_is_found_by_the_same_reading() {
    let kinds = ["apple", "pear", "plum"];
    let others = |kind: &str| -> Vec<String> {
        kinds
            .iter()
            .filter(|other| **other != kind)
            .map(|other| (*other).to_string())
            .collect()
    };

    let rows: [CensusRow; 4] = [
        (
            "every remove names both of its siblings",
            &|kind: &str| others(kind),
            &[],
        ),
        (
            "one remove names only one of its two siblings",
            &|kind: &str| match kind {
                "apple" => vec!["pear".to_string()],
                other => others(other),
            },
            &[("remove_apple", "remove_plum")],
        ),
        (
            "the store gained a kind the older censuses do not name",
            &|kind: &str| {
                others(kind)
                    .into_iter()
                    .filter(|other| other != "plum")
                    .collect()
            },
            &[
                ("remove_apple", "remove_plum"),
                ("remove_pear", "remove_plum"),
            ],
        ),
        (
            "a census that names no sibling at all",
            &|_: &str| Vec::new(),
            &[
                ("remove_apple", "remove_pear"),
                ("remove_apple", "remove_plum"),
                ("remove_pear", "remove_apple"),
                ("remove_pear", "remove_plum"),
                ("remove_plum", "remove_apple"),
                ("remove_plum", "remove_pear"),
            ],
        ),
    ];

    for (case, census, expected) in rows {
        let source = synthetic_store(&kinds, census);
        let found: Vec<(String, String)> = short_censuses(&source)
            .into_iter()
            .map(|short| (short.member, short.unnamed))
            .collect();
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(member, unnamed)| ((*member).to_string(), (*unnamed).to_string()))
            .collect();
        assert_eq!(
            found, expected,
            "case {case:?}: expected the reading to report {expected:?}, got {found:?} for \
             the source {source:?}"
        );
    }
}

/// The modelled shape a tag-set doc is about, read out of the `` `<Shape>$tags` `` member
/// the doc cites.
fn tagged_shape(doc: &str) -> Option<&str> {
    let marker = doc.find(TAGS_DOC_MARKER)?;
    let opening = doc[..marker].rfind('`')?;
    Some(&doc[opening + 1..marker])
}

/// The kind phrase a doc names one record by: the modelled shape's name in the words this
/// store's prose uses (`CodegenJob` is "codegen job").
fn kind_phrase(shape: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for character in shape.chars() {
        if character.is_ascii_uppercase() || words.is_empty() {
            words.push(String::new());
        }
        words
            .last_mut()
            .expect("a word was pushed above")
            .push(character.to_ascii_lowercase());
    }
    words.join(" ")
}

/// Every doc of the tag-set convention names every other record that follows it.
#[test]
fn every_tags_convention_census_names_the_whole_family() {
    let items = documented_items(STATE_SOURCE);
    let tagged: Vec<(String, String)> = items
        .iter()
        .filter(|item| item.signature == TAGS_FIELD)
        .filter_map(|item| {
            tagged_shape(&item.doc).map(|shape| (shape.to_string(), item.doc.clone()))
        })
        .collect();
    assert!(
        tagged.len() >= 2,
        "{STATE_PATH}: expected at least two records documenting the tag-set convention on \
         `{TAGS_FIELD}`, got {tagged:?}"
    );

    for (shape, doc) in &tagged {
        let case = format!("the tag-set convention on {shape}");
        assert!(
            doc.contains(CONVENTION_MARKER),
            "case {case:?}: the doc states the convention this record shares with its \
             siblings, so it must carry {CONVENTION_MARKER:?}; got {doc:?}"
        );
        for (other, _) in &tagged {
            if other == shape {
                continue;
            }
            let phrase = kind_phrase(other);
            assert!(
                names_phrase(doc, &phrase),
                "case {case:?}: a census of the records that follow the convention names \
                 every other one of them, so {phrase:?} must appear; got {doc:?}"
            );
        }
    }
}

/// An app environment no case creates anything in, for the wrong-scope row.
const OTHER_APP_ID: &str = "d5555wwww";
const OTHER_ENVIRONMENT: &str = "qa";

/// An id nothing ever created, in the `Uuid` form the model names for the `{id}` label.
const UNKNOWN_ID: &str = "22222222-2222-4222-8222-222222222222";

/// The collection element one kind of the census is addressed under: the kind's snake-cased
/// name as the store spells it, pluralised the way this service's REST URIs spell it
/// (`codegen_job` is `codegen-jobs`; see this crate's `OPERATIONS.md`).
fn collection_of(kind: &str) -> String {
    format!("{}s", kind.replace('_', "-"))
}

/// The kinds the miss-classifier census names, as the request harness addresses them.
fn censused_kinds() -> Vec<(String, Kind)> {
    let items = documented_items(STATE_SOURCE);
    let members = members_of(CLASSIFIERS, &items, &record_kinds(&items));
    let kinds: Vec<(String, Kind)> = members
        .iter()
        .map(|member| {
            let collection = collection_of(&member.kind);
            let kind = Kind::ALL
                .into_iter()
                .find(|kind| kind.collection() == collection)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the census names a kind addressed under {collection:?}, \
                         which the harness must be able to drive; got {:?}",
                        member.method, Kind::ALL
                    )
                });
            (member.kind.clone(), kind)
        })
        .collect();
    assert_eq!(
        kinds.len(),
        Kind::ALL.len(),
        "the census must name exactly the kinds the harness drives ({:?}), got {:?}",
        Kind::ALL,
        kinds.iter().map(|(name, _)| name.as_str()).collect::<Vec<&str>>()
    );
    kinds
}

/// Every kind the census names is served alike on the wire: an id another app environment
/// owns is refused as wrong-scope, an id that resolves nowhere is reported absent, and a
/// create that supplied no tags reports the empty map. That is the behaviour the two
/// censuses above describe, so neither can state a family of a different size.
#[tokio::test]
async fn every_censused_kind_answers_the_same_classes_and_the_same_empty_tag_map() {
    for (name, kind) in censused_kinds() {
        let router = emulator();
        let id = create(&router, kind, APP_ID, ENVIRONMENT, "Censused").await;

        let own = read(&router, kind, APP_ID, ENVIRONMENT, &id).await;
        let case = format!("a {name} read in its own scope");
        assert_eq!(
            own.status, 200,
            "case {case:?}: the record must read back, got {} with {:?}",
            own.status, own.body
        );
        let tags = own.body.get("tags").cloned().unwrap_or(Value::Null);
        assert_eq!(
            tags,
            json!({}),
            "case {case:?}: a record created with no tags reports the empty map, got {tags:?}"
        );

        let elsewhere = read(&router, kind, OTHER_APP_ID, OTHER_ENVIRONMENT, &id).await;
        let case = format!("a {name} owned by another app environment");
        assert_eq!(
            elsewhere.status, 400,
            "case {case:?}: a wrong-scope id must answer HTTP 400, got {} with {:?}",
            elsewhere.status, elsewhere.body
        );
        assert!(
            elsewhere.message().contains(WRONG_SCOPE_PHRASE),
            "case {case:?}: the message must contain {WRONG_SCOPE_PHRASE:?}, got {:?}",
            elsewhere.message()
        );

        let absent = read(&router, kind, APP_ID, ENVIRONMENT, UNKNOWN_ID).await;
        let case = format!("a {name} id nothing owns");
        assert_eq!(
            absent.status, 404,
            "case {case:?}: an id resolving nowhere must answer HTTP 404, got {} with {:?}",
            absent.status, absent.body
        );
        assert_eq!(
            absent.message(),
            READ_NOT_FOUND_MESSAGE,
            "case {case:?}: expected the message {READ_NOT_FOUND_MESSAGE:?}, got {:?}",
            absent.message()
        );
    }
}
