// SPDX-License-Identifier: CC0-1.0

//! Whether a request DOCUMENT validates against the schema the API publishes for it.
//!
//! One reading for every XML document this service is handed, because the rule is one rule:
//! the schema declares, for each container, the elements that may appear INSIDE it, how many
//! times each may appear, and the ones it must carry, so an element is judged against the
//! container it arrived in and a container against the children it owes. A document that
//! misspells, misnests or invents an element, that repeats one the schema declares once, or
//! that leaves out a child the schema requires, does not validate — and a codec
//! reads an element it does not know by IGNORING it, so what reaches a handler no longer says
//! whether the caller spelled one. That is why this reads the BYTES the request carried.
//!
//! Each document's own schema is a table beside the record it describes
//! ([`super::WEBSITE_DOCUMENT_SCHEMA`], [`super::ANALYTICS_DOCUMENT_SCHEMA`]), derived from
//! the payload shape's closure in the model; this module is the walk over one of them, so two
//! documents cannot drift apart on what "validates" means. The LEXICAL SPACE a document states
//! a boolean in ([`document_boolean`]) is here for the same reason: it is one question about
//! every document of this service, not about one of them.

/// The schema one request document is judged against: the elements each container declares,
/// and the children each container requires.
#[derive(Debug, Clone, Copy)]
pub struct DocumentSchema {
    /// Every element the published schema declares, with the elements each one may contain —
    /// the ROOT element FIRST. A container whose row lists no child, and an element with no
    /// row at all, is a LEAF: it carries text, not elements.
    pub elements: &'static [(&'static str, &'static [&'static str])],
    /// The children each container REQUIRES, one row per child, so a container owing several
    /// names several rows.
    pub required: &'static [(&'static str, &'static str)],
    /// The children a container may name MORE THAN ONCE, one row per child: the children that
    /// are a LIST member of that container.
    ///
    /// Every other declared child is a single member of the structure it arrives in, which a
    /// document may state once — restXml writes a single member one element, and a second
    /// element of that name is a child the published schema does not declare there a second
    /// time, so such a document does not validate ([`DocumentFault::RepeatedChild`]).
    pub repeatable: &'static [(&'static str, &'static str)],
    /// The LEAF elements the published schema types as a NUMBER, so that text stating
    /// something which is no number does not validate ([`DocumentFault::NonNumericText`]).
    ///
    /// EMPTY for a document whose numeric elements the MODEL types as numbers too: the codec
    /// reading such a document binds the member from the text itself, so text outside the
    /// lexical space never reaches a schema walk. A row is needed where the model types the
    /// element a plain string and the published schema types it a number — the text then binds
    /// happily and this walk is the only place the number is owed.
    pub numeric: &'static [&'static str],
}

impl DocumentSchema {
    /// The element this schema declares under `parent` — or as the ROOT, for a `parent` of
    /// `None` — whose name is `element`, or `None` for a name the schema does not declare
    /// there.
    fn declared(
        &self,
        parent: Option<&str>,
        element: &[u8],
        root_name: RootName,
    ) -> Option<&'static str> {
        let declared: &[&'static str] = match parent {
            // The root element of the document: the container the payload IS, which is this
            // schema's first row.
            None => match (self.root(), root_name) {
                (Some(root), RootName::Published) => {
                    return (root.as_bytes() == element).then_some(root)
                }
                // The container the payload IS, under whatever name the document spelled it:
                // what it DECLARES is this schema's first row either way.
                (Some(root), RootName::AsSpelled) => return Some(root),
                (None, _) => &[],
            },
            Some(parent) => self
                .elements
                .iter()
                .find(|(name, _)| *name == parent)
                // A LEAF carries text, not elements, so nothing is declared inside it.
                .map_or(&[], |(_, children)| *children),
        };
        declared
            .iter()
            .copied()
            .find(|name| name.as_bytes() == element)
    }

    /// The ROOT element this schema declares: its first row, which is the container the
    /// payload IS.
    #[must_use]
    pub fn root(&self) -> Option<&'static str> {
        self.elements.first().map(|(element, _)| *element)
    }

    /// The children the schema requires inside `element`, in the order the table names them.
    fn required_children(&self, element: &str) -> Vec<&'static str> {
        self.required
            .iter()
            .filter(|(container, _)| *container == element)
            .map(|(_, required)| *required)
            .collect()
    }

    /// Whether `child` is a child `container` may name more than once — one of its LIST
    /// members. See [`DocumentSchema::repeatable`].
    fn repeats(&self, container: &str, child: &str) -> bool {
        self.repeatable
            .iter()
            .any(|(parent, repeatable)| *parent == container && *repeatable == child)
    }

    /// Whether `element` is one the published schema types as a NUMBER. See
    /// [`DocumentSchema::numeric`].
    fn is_numeric(&self, element: &str) -> bool {
        self.numeric.contains(&element)
    }
}

/// Why a document does not validate against the schema published for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentFault {
    /// The document is not a well-formed XML document at all, or it names an element the
    /// schema does not declare in the position it arrived in.
    Undeclared,
    /// A container named a child the schema declares once inside it SEVERAL times.
    RepeatedChild {
        /// The container that named it twice.
        container: &'static str,
        /// The child element it repeated.
        child: &'static str,
    },
    /// A container named none of a child the schema requires inside it.
    MissingRequiredChild {
        /// The container that owes the child.
        container: &'static str,
        /// The child element it named none of.
        child: &'static str,
    },
    /// An element the schema types as a NUMBER carried text stating something that is no
    /// number. See [`DocumentSchema::numeric`].
    NonNumericText {
        /// The element that carried it, as the schema declares it.
        element: &'static str,
    },
}

/// Whether the NAME a document spelled its root element with is part of what the schema
/// publishes for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RootName {
    /// It is: the payload IS the container this schema's first row declares, so a body whose
    /// root names another container of this API does not validate.
    Published,
    /// It is not: the body is read as the container this schema declares whatever the document
    /// called it, and what is judged is the CONTENTS. Recorded behaviour for a payload a client
    /// spells its container's name freely.
    AsSpelled,
}

/// Why `document` — the XML a request carried as its payload — does not validate against
/// `schema`, or `None` when it does.
///
/// A document that is not well-formed XML at all — bytes no XML reader can walk, an element
/// left unclosed, an end tag naming another element, or no element whatever — is
/// [`DocumentFault::Undeclared`] too: S3 answers both with the one code, whose own sentence
/// states them together ("not well-formed or did not validate against our published schema").
///
/// A child the schema declares once inside its container and the document names twice is
/// [`DocumentFault::RepeatedChild`]: the second element is a child the published schema does
/// not declare there, so the document does not validate for the same reason an undeclared name
/// does not. Only a LIST member of that container may be named again
/// ([`DocumentSchema::repeatable`]).
///
/// An element the schema types as a NUMBER ([`DocumentSchema::numeric`]) whose text states
/// something that is no number is [`DocumentFault::NonNumericText`]: the published schema
/// declares a value space for that element, and text outside the lexical space of a number is
/// not a value of it, so such a document does not validate however well spelled its elements
/// are. An element stating NO text states no value at all rather than a value outside the
/// space, which is the member's own absence and judged where the member is read.
///
/// The FIRST fault in document order is what answers, the way every other refusal of this
/// service names one; a container's missing child is noticed where that container closes.
#[must_use]
pub fn document_fault(schema: &DocumentSchema, document: &[u8]) -> Option<DocumentFault> {
    document_fault_of(schema, document, RootName::Published)
}

/// [`document_fault`] for a payload whose container's own NAME the published schema does not
/// state: the CONTENTS are judged exactly as that walk judges them, and the root element is read
/// as the container the schema declares whatever the document spelled it.
///
/// Recorded behaviour decides which walk a document gets: a body whose root names another
/// container is a document that does not validate for most payloads of this service, and for a
/// payload S3 reads under any container name it is this one.
#[must_use]
pub fn document_contents_fault(
    schema: &DocumentSchema,
    document: &[u8],
) -> Option<DocumentFault> {
    document_fault_of(schema, document, RootName::AsSpelled)
}

/// The ONE walk behind [`document_fault`] and [`document_contents_fault`], which differ only in
/// whether the root element's NAME is judged ([`RootName`]).
fn document_fault_of(
    schema: &DocumentSchema,
    document: &[u8],
    root_name: RootName,
) -> Option<DocumentFault> {
    let mut reader = ::quick_xml::Reader::from_reader(document);
    // The trail of element names from the root down to the element being read, each with the
    // children the schema still owes inside it and the ones it has already named.
    let mut open: Vec<Open> = Vec::new();
    // Whether the document has a root element at all, which an XML document has by
    // definition and bytes that are not markup do not.
    let mut rooted = false;
    loop {
        let event = match reader.read_event() {
            Ok(event) => event,
            // Not well formed.
            Err(_) => return Some(DocumentFault::Undeclared),
        };
        let parent = open.last().map(|open| open.element);
        match event {
            ::quick_xml::events::Event::Start(start) => {
                let Some(element) = schema.declared(parent, start.name().as_ref(), root_name)
                else {
                    return Some(DocumentFault::Undeclared);
                };
                rooted = true;
                if let Some(fault) = note(schema, &mut open, element) {
                    return Some(fault);
                }
                let owed = schema.required_children(element);
                open.push(Open {
                    element,
                    owed,
                    seen: Vec::new(),
                });
            }
            // A self-closing element (`<Condition/>`) is an element with no children at all:
            // the name is judged the same way, and the children it owes are owed still.
            ::quick_xml::events::Event::Empty(start) => {
                let Some(element) = schema.declared(parent, start.name().as_ref(), root_name)
                else {
                    return Some(DocumentFault::Undeclared);
                };
                if let Some(child) = schema.required_children(element).first() {
                    return Some(DocumentFault::MissingRequiredChild {
                        container: element,
                        child,
                    });
                }
                rooted = true;
                if let Some(fault) = note(schema, &mut open, element) {
                    return Some(fault);
                }
            }
            ::quick_xml::events::Event::End(_) => match open.pop() {
                // A container that never named a child the schema requires inside it.
                Some(container) => {
                    if let Some(child) = container.owed.first() {
                        return Some(DocumentFault::MissingRequiredChild {
                            container: container.element,
                            child,
                        });
                    }
                }
                None => return Some(DocumentFault::Undeclared),
            },
            // Text inside an element the schema types as a NUMBER: the one judgement this walk
            // makes about an element's CONTENT rather than about its name.
            ::quick_xml::events::Event::Text(text) => {
                let Some(element) = parent.filter(|element| schema.is_numeric(element)) else {
                    continue;
                };
                let spelled = text.xml10_content().unwrap_or_default();
                if numeric_element_states_no_number(&spelled) {
                    return Some(DocumentFault::NonNumericText { element });
                }
            }
            ::quick_xml::events::Event::Eof => {
                return match rooted && open.is_empty() {
                    true => None,
                    false => Some(DocumentFault::Undeclared),
                }
            }
            _ => {}
        }
    }
}

/// Whether `text` — the text an element the schema types as a NUMBER carried — states
/// something that is NO number.
///
/// Text stating nothing at all is excepted: an element that carries no text, or only the
/// whitespace that surrounds markup, states no value rather than a value outside the space, and
/// what the member's own absence makes of the request is judged where that member is read.
fn numeric_element_states_no_number(text: &str) -> bool {
    let spelled = text.trim();
    !spelled.is_empty() && !document_states_an_integer(spelled)
}

/// Whether `text` is written in the lexical space of an INTEGER: an optional sign followed by
/// one or more decimal digits, with the whitespace around it collapsed away.
///
/// Source: W3C XML Schema Part 2, §3.3.13 — `xsd:integer`, whose lexical representation is "a
/// finite-length sequence of decimal digits with an optional leading sign". The space is
/// UNBOUNDED, so a figure too large for any Rust type is still written in it: whether the
/// number it states is one the member may carry is a question about the VALUE, which the member's
/// own rule answers, and not about whether the document validates.
///
/// `pub`: the suites that drive a numeric element of a request document span the space by
/// generating text in it and text outside it, so what a test calls a number and what the walk
/// does cannot drift apart.
#[must_use]
pub fn document_states_an_integer(text: &str) -> bool {
    let spelled = text.trim();
    let digits = spelled.strip_prefix(['+', '-']).unwrap_or(spelled);
    !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit())
}

/// One element the walk is INSIDE: its name, the children the schema still owes inside it,
/// and the ones it has already named.
struct Open {
    /// The element's name, as the schema declares it.
    element: &'static str,
    /// The children the schema requires inside it that it has not named yet.
    owed: Vec<&'static str>,
    /// The DISTINCT children it has named, which is what a REPEAT is judged against.
    ///
    /// Each name is recorded once, so this holds at most one entry per child the schema
    /// declares inside the container (nine, for the largest container of this service's
    /// schemas) however many elements the document writes: a second occurrence of a name is
    /// what the repeat test reads, and a third says nothing more. That is what keeps the walk
    /// linear in the size of the document rather than growing with the elements a caller
    /// chose to repeat.
    seen: Vec<&'static str>,
}

/// Note `element` as named inside the container it arrived in — which is what satisfies that
/// container's requirement for it — reporting the fault when that container has named it
/// before and the schema declares it there only once.
fn note(
    schema: &DocumentSchema,
    open: &mut [Open],
    element: &'static str,
) -> Option<DocumentFault> {
    let container = open.last_mut()?;
    let named_before = container.seen.contains(&element);
    if named_before && !schema.repeats(container.element, element) {
        return Some(DocumentFault::RepeatedChild {
            container: container.element,
            child: element,
        });
    }
    container.owed.retain(|child| *child != element);
    if !named_before {
        container.seen.push(element);
    }
    None
}

/// The ROOT element `document` names, by the LOCAL name it spelled it with, or `None` for
/// bytes that are no XML document at all.
///
/// A restXml payload IS one container — the shape the `@httpPayload` member targets — so the
/// root element the document names is the statement of WHICH container the body is. A codec
/// binds the payload by the schema it is reading rather than by that name, so a body whose root
/// names another container of this API reads as a container of the expected one with none of
/// its members set: the name is only visible in the BYTES, which is why this reads them.
///
/// One reading for every operation that asks, so two of them cannot disagree about which
/// container a body claims to be.
#[must_use]
pub fn document_root_element(document: &[u8]) -> Option<String> {
    document_element_at(document, 0)
}

/// The member a UNION payload's container states, by the local name the document spelled it
/// with, or `None` for a container that states none.
///
/// A union carries EXACTLY ONE member, so the member a document states is the one child element
/// of its container: a container naming two child elements states no union at all — the
/// published schema reads nothing out of it — and neither does one naming none. The names are
/// read off the BYTES, as [`document_root_element`] reads the container's own: a codec binds a
/// payload by the schema it is reading, so an element that schema does not declare is gone by
/// the time the input is built.
///
/// `None` as well for bytes no XML reader can walk. The walk is BOUNDED at
/// [`MAX_DOCUMENT_ELEMENTS_TO_THE_NAMED_ELEMENT`] elements: a caller chooses how many elements
/// its body holds, and a document that buries its container's children behind more than that
/// many others states nothing this reading can report, which is the same answer as stating no
/// member at all.
#[must_use]
pub fn document_union_member_element(document: &[u8]) -> Option<String> {
    let mut reader = ::quick_xml::Reader::from_reader(document);
    let mut open = 0usize;
    let mut read = 0usize;
    let mut member: Option<String> = None;
    loop {
        let (name, descends) = match reader.read_event() {
            Ok(::quick_xml::events::Event::Eof) => return member,
            Err(_) => return None,
            Ok(::quick_xml::events::Event::End(_)) => {
                open = open.saturating_sub(1);
                continue;
            }
            Ok(::quick_xml::events::Event::Start(start)) => (
                String::from_utf8_lossy(start.local_name().as_ref()).into_owned(),
                true,
            ),
            Ok(::quick_xml::events::Event::Empty(empty)) => (
                String::from_utf8_lossy(empty.local_name().as_ref()).into_owned(),
                false,
            ),
            Ok(_) => continue,
        };
        if open == CONTAINER_CHILD_DEPTH {
            if member.is_some() {
                return None;
            }
            member = Some(name);
        }
        read += 1;
        if read > MAX_DOCUMENT_ELEMENTS_TO_THE_NAMED_ELEMENT {
            return None;
        }
        if descends {
            open += 1;
        }
    }
}

/// How many containers are open at a child of the payload's own container: one, the container
/// itself.
const CONTAINER_CHILD_DEPTH: usize = 1;

/// The element `document` names at `depth`, counting the root as depth zero: the first element
/// the walk reaches with that many containers open.
///
/// `None` for bytes no XML reader can walk, a body carrying no element at all, and a document
/// whose elements never reach that depth — in each case the document names nothing there, and
/// what the body does not say is judged against the published schema by the boundary that
/// parses it.
///
/// The walk is BOUNDED at [`MAX_DOCUMENT_ELEMENTS_TO_THE_NAMED_ELEMENT`] elements: a caller
/// chooses how many elements its body holds, and a document that buries the element at `depth`
/// behind more than that many others names nothing this reading can report — which is the same
/// answer as naming nothing there at all.
fn document_element_at(document: &[u8], depth: usize) -> Option<String> {
    let mut reader = ::quick_xml::Reader::from_reader(document);
    let mut open = 0usize;
    let mut read = 0usize;
    loop {
        let (name, descends) = match reader.read_event() {
            Ok(::quick_xml::events::Event::Eof) | Err(_) => return None,
            Ok(::quick_xml::events::Event::Start(start)) => (
                String::from_utf8_lossy(start.local_name().as_ref()).into_owned(),
                true,
            ),
            Ok(::quick_xml::events::Event::Empty(empty)) => (
                String::from_utf8_lossy(empty.local_name().as_ref()).into_owned(),
                false,
            ),
            Ok(_) => continue,
        };
        if open == depth {
            return Some(name);
        }
        read += 1;
        if read > MAX_DOCUMENT_ELEMENTS_TO_THE_NAMED_ELEMENT {
            return None;
        }
        if descends {
            open += 1;
        }
    }
}

/// How many elements [`document_element_at`] reads before the element it is looking for.
///
/// This emulator's own ceiling on the work ONE call may do, not an AWS quota — the counterpart
/// of the ceilings the replication document's walk keeps
/// (`crate::state::MAX_REPLICATION_DOCUMENT_ELEMENTS`), and set well above what the readings
/// that ask need: the root is the first element of any document and a union's set member the
/// second, so a document naming either inside this many elements is every document the published
/// schema admits.
const MAX_DOCUMENT_ELEMENTS_TO_THE_NAMED_ELEMENT: usize = 64;

/// The two words the lexical space of a boolean is written with, which is also what the codec
/// reading a request document binds a boolean member from: the numeric spelling of each is
/// folded onto these before that codec reads it (`crate::service::wire`).
pub const DOCUMENT_BOOLEAN_TRUE: &str = "true";
/// See [`DOCUMENT_BOOLEAN_TRUE`].
pub const DOCUMENT_BOOLEAN_FALSE: &str = "false";

/// Every spelling a request document of this service states a boolean with, and the value each
/// one states — the TRUE spellings first.
///
/// Source: the schema an S3 request document is validated against declares such an element an
/// `xsd:boolean`, whose lexical space is `true`, `false`, `1` and `0` (W3C XML Schema Part 2,
/// §3.2.2), the last two being the numeric spellings of the first two.
///
/// `pub`: `tests/all/zzz_batch_probe.rs` drives every row of it through the operations whose
/// documents carry such an element, so a spelling named here is one a request really states.
pub const DOCUMENT_BOOLEAN_SPELLINGS: &[(&str, bool)] = &[
    (DOCUMENT_BOOLEAN_TRUE, true),
    ("1", true),
    (DOCUMENT_BOOLEAN_FALSE, false),
    ("0", false),
];

/// The boolean the TEXT of a request document's boolean element states, or `None` for text that
/// states none at all.
///
/// The text is read TRIMMED, because an element's surrounding whitespace is markup rather than
/// value, and against [`DOCUMENT_BOOLEAN_SPELLINGS`] and nothing else: text in no spelling of
/// the published space — an element carrying no text included — states no boolean. What such
/// text makes of the request is the business of the member it was written for: a member stating
/// a VALUE the service keeps is one the published schema cannot read, while one whose rule is
/// that stating `true` turns a switch on states no `true`, so the switch stays off
/// (`crate::service::wire::XML_MODE_SWITCH_DOCUMENT_ELEMENTS`).
#[must_use]
pub fn document_boolean(text: &str) -> Option<bool> {
    let spelled = text.trim();
    DOCUMENT_BOOLEAN_SPELLINGS
        .iter()
        .find(|(spelling, _)| *spelling == spelled)
        .map(|(_, stated)| *stated)
}

/// The same reading with the CASE of a spelling folded: the boolean `text` states however it
/// cased it, or `None` for text that states none at all.
///
/// The case is not part of what a spelling states — the published documentation of such members
/// spells the value `TRUE` where the lexical space spells it lower case, and S3 applies the
/// setting a document spells that way (recorded behaviour) — so a document is read against this
/// reading and refused against none: what the codec behind it binds is the word
/// ([`DOCUMENT_BOOLEAN_TRUE`]), so a cased spelling is folded onto it
/// (`crate::service::wire::XML_BOOLEAN_DOCUMENT_ELEMENTS`) rather than reported as text that
/// states nothing.
#[must_use]
pub fn document_boolean_in_any_case(text: &str) -> Option<bool> {
    let spelled = text.trim();
    DOCUMENT_BOOLEAN_SPELLINGS
        .iter()
        .find(|(spelling, _)| spelling.eq_ignore_ascii_case(spelled))
        .map(|(_, stated)| *stated)
}

/// Whether `text` states the boolean TRUE: the reading the text of a SWITCH is given — an
/// element whose published rule is that stating `true` turns it on
/// (`crate::service::wire::XML_MODE_SWITCH_DOCUMENT_ELEMENTS`).
///
/// The CASE is not part of what such text states: the published documentation of these members
/// spells the value `TRUE` ("Setting this element to TRUE causes the following behavior",
/// `smithy_query(query="shape",shape="PublicAccessBlockConfiguration")`) where the lexical space
/// spells it lower case, so the word is read in any case. Text stating anything else — the
/// boolean false, a word that is no boolean at all, a number outside the space, no text whatever
/// — states no true, so the switch it was written for stays OFF: the reading its own absence
/// has, which is why such text does not make the document one that fails to validate.
#[must_use]
pub fn document_switch_is_on(text: &str) -> bool {
    let spelled = text.trim();
    spelled.eq_ignore_ascii_case(DOCUMENT_BOOLEAN_TRUE) || document_boolean(spelled) == Some(true)
}
