// SPDX-License-Identifier: CC0-1.0

//! The request a refusal is about, where the refusal is WORDED — and where this service
//! applies a check the framework's walk cannot.
//!
//! A clause about a COLLECTION member quotes the collection: AWS answers a list past its
//! `@length` with the list's own entries rendered into the message
//! (`Value '[Photo(value=*** REDACTED ***, …), …]' at 'photos' …`), and a list whose
//! ELEMENTS failed their constraints with the whole list as the caller sent it, not the
//! entries that failed. The validating walk cannot supply either: it renders a collection
//! as its SIZE (`4 items`) and keeps only the offending elements, which is all a generic
//! walk can do without knowing how this service renders one.
//!
//! So the body of the request being served is parsed here, once, and carried alongside the
//! request for the two layers that need it: `Service::override_refusal`, which is handed a
//! refusal and nothing else ([`crate::service::validation`] renders the clause), and the
//! checks this service applies BEFORE the framework's walk
//! ([`crate::state::applied_constraints`]). It travels in a task-local rather than in the
//! refusal, because the refusal seam's signature is the framework's and the request is not
//! in it; the scope is exactly the one operation's run, so a concurrent request can never
//! read another's values.
//!
//! Nothing here DECIDES anything: it answers "what did the caller send in that member",
//! and renders it as a clause quotes it, bounded — the value of one member at
//! [`MAX_RENDERED_VALUE`], a collection at [`MAX_RENDERED_COLLECTION`] and its nesting at
//! [`MAX_RENDERED_DEPTH`], all three because a caller chooses how large and how deep what
//! it sends is. A member is rendered only when a clause turns out to be about it, so an
//! accepted request renders nothing.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::serde_json::{Map, Value};

use super::validation::COLLECTION_STEP;

/// How a member of an element structure is rendered into a clause.
#[derive(Debug, Clone, Copy)]
struct ElementMember {
    /// The member as the wire spells it (the Smithy member name), which is the key the
    /// request's JSON carries.
    wire: &'static str,
    /// The member as the rendering names it: lowerCamel, as every member path is.
    rendered: &'static str,
    /// Whether the model marks it `@sensitive`, in which case the rendering states that the
    /// value was withheld instead of the value.
    sensitive: bool,
    /// What the rendering states when the request carried no value for it: the value the
    /// member defaults to where the model declares a default, and `null` where it does not.
    absent: &'static str,
    /// Whether this service's model SNAPSHOT declares the member.
    ///
    /// `false` for a member the recorded service renders that the snapshot does not carry:
    /// the rendering is of the SERVICE's structure, so such a member is stated — as
    /// `<name>=null` for a request that carried none — while the audit that holds this
    /// table to the model ([`element_shapes`]) has no model member to compare it with.
    modeled: bool,
}

/// The value a withheld member renders as, which is how AWS states one inside a rendered
/// structure.
const REDACTED: &str = "*** REDACTED ***";

/// The rendering of a member the request left out and the model gives no default.
const ABSENT: &str = "null";

/// The rendering of an absent `Primary`, the one member of these shapes the model gives a
/// default: `false`
/// (`smithy_query(query="shape",shape="Photo,Email,Address,PhoneNumber,Role")`).
const ABSENT_PRIMARY: &str = "false";

/// One structure shape as a clause renders an element of it: the shape's name, then its
/// members in the order the model declares them.
#[derive(Debug, Clone, Copy)]
struct ElementShape {
    /// The shape's name, which opens the rendering.
    name: &'static str,
    /// Its members, in the order the model declares them.
    members: &'static [ElementMember],
}

/// A member that holds free text a user or a group is described by: `@sensitive`
/// throughout this model, so its value is never stated.
const fn text(wire: &'static str, rendered: &'static str) -> ElementMember {
    ElementMember {
        wire,
        rendered,
        sensitive: true,
        absent: ABSENT,
        modeled: true,
    }
}

/// The `Primary` member every multi-valued attribute of a user carries.
const PRIMARY: ElementMember = ElementMember {
    wire: "Primary",
    rendered: "primary",
    sensitive: false,
    absent: ABSENT_PRIMARY,
    modeled: true,
};

/// The verification state of an email address: a member the service's own `Email` carries
/// after `Primary` that this model's snapshot does not declare at all
/// (`smithy_query(query="shape",shape="Email")` lists `Value`, `Type` and `Primary`).
///
/// A rendered structure states EVERY member of the service's structure, an unset one as
/// `null`, so leaving this out would word every refusal that quotes an email differently
/// from the service. No modelled member of a request carries it, so whatever a request did
/// send under that name is stated as it arrived, as it is for every member the model
/// constrains nothing about.
const VERIFICATION_STATUS: ElementMember = ElementMember {
    wire: "VerificationStatus",
    rendered: "verificationStatus",
    sensitive: false,
    absent: ABSENT,
    modeled: false,
};

/// Every element structure a LIST member of this service's operation inputs holds, with
/// its members in the order the model declares them and whether each is `@sensitive`.
///
/// Restated from the model, because a member schema carries its own constraint traits and
/// not the members of the shape it targets, so the runtime has no description of an
/// element structure to render from. Source:
/// `smithy_query(query="shape",shape="Photo,Email,Address,PhoneNumber,Role,Filter,AttributeOperation")`,
/// whose member order is the model's. A hand-maintained restatement drifts, so it is not
/// left to review: `tests/all/error_message_rules.rs` derives the same member sets and the
/// same `@sensitive` answers from the model and fails when the two disagree, which is what
/// [`element_shapes`] hands it.
///
/// Keyed by the top-level member that holds the list, the way the element CONSTRAINT set
/// is resolved (`crate::service::validation`): a refusal carries a member path and no
/// operation, and in this model each of these names holds one element shape wherever it
/// appears.
const ELEMENT_SHAPES: &[(&str, ElementShape)] = &[
    (
        "photos",
        ElementShape {
            name: "Photo",
            members: &[
                text("Value", "value"),
                text("Type", "type"),
                text("Display", "display"),
                PRIMARY,
            ],
        },
    ),
    (
        "emails",
        ElementShape {
            name: "Email",
            members: &[
                text("Value", "value"),
                text("Type", "type"),
                PRIMARY,
                VERIFICATION_STATUS,
            ],
        },
    ),
    (
        "addresses",
        ElementShape {
            name: "Address",
            members: &[
                text("StreetAddress", "streetAddress"),
                text("Locality", "locality"),
                text("Region", "region"),
                text("PostalCode", "postalCode"),
                text("Country", "country"),
                text("Formatted", "formatted"),
                text("Type", "type"),
                PRIMARY,
            ],
        },
    ),
    (
        "phoneNumbers",
        ElementShape {
            name: "PhoneNumber",
            members: &[text("Value", "value"), text("Type", "type"), PRIMARY],
        },
    ),
    (
        "roles",
        ElementShape {
            name: "Role",
            members: &[text("Value", "value"), text("Type", "type"), PRIMARY],
        },
    ),
    (
        "filters",
        ElementShape {
            name: "Filter",
            members: &[
                ElementMember {
                    wire: "AttributePath",
                    rendered: "attributePath",
                    sensitive: false,
                    absent: ABSENT,
                    modeled: true,
                },
                text("AttributeValue", "attributeValue"),
            ],
        },
    ),
    (
        "operations",
        ElementShape {
            name: "AttributeOperation",
            members: &[
                ElementMember {
                    wire: "AttributePath",
                    rendered: "attributePath",
                    sensitive: false,
                    absent: ABSENT,
                    modeled: true,
                },
                // An `AttributeValue` is a `document`: the model constrains nothing about
                // it and marks it no more sensitive than the attribute it writes, so the
                // rendering states what arrived.
                ElementMember {
                    wire: "AttributeValue",
                    rendered: "attributeValue",
                    sensitive: false,
                    absent: ABSENT,
                    modeled: true,
                },
            ],
        },
    ),
];

/// One element structure as the test that audits this renderer against the model reads it:
/// the list member it belongs to, the shape's name, and its members as the wire spells
/// them with the model's own `@sensitive` answer for each, in the order the rendering
/// states them.
pub type AuditedElementShape = (
    &'static str,
    &'static str,
    Vec<(&'static str, bool)>,
);

/// The element structures this renderer restates, for the test that audits them against
/// the model.
///
/// The members the MODEL declares, which are the ones such an audit can compare: a member
/// the recorded service renders that the snapshot does not carry
/// ([`VERIFICATION_STATUS`]) has nothing in the model to be audited against, and is held
/// to the recorded wording by the message test instead.
pub fn element_shapes() -> Vec<AuditedElementShape> {
    ELEMENT_SHAPES
        .iter()
        .map(|(member, shape)| {
            (
                *member,
                shape.name,
                shape
                    .members
                    .iter()
                    .filter(|member| member.modeled)
                    .map(|member| (member.wire, member.sensitive))
                    .collect(),
            )
        })
        .collect()
}

::tokio::task_local! {
    /// The request being served, as [`RequestValues`] reads it.
    static SERVED_REQUEST: RequestValues;
}

/// The body of the request being served, parsed once.
///
/// One parse of a body the router already bounds — the same pass the protocol codec makes
/// to build the input — and no rendering: a value is rendered only for the member a clause
/// turns out to be about, so an accepted request renders nothing at all.
#[derive(Debug, Default)]
pub struct RequestValues {
    body: Option<Value>,
}

impl RequestValues {
    /// The values `req` carries. A body that is absent or is not a JSON object carries
    /// none: every clause then states what the violation itself carried.
    pub fn of(req: &RtRequest) -> Self {
        let body = req
            .body()
            .bytes()
            .and_then(|bytes| ::serde_json::from_slice::<Value>(bytes).ok())
            .filter(|body| body.is_object());
        Self { body }
    }

    /// The value at the dotted member `path`, which names members in lowerCamel however
    /// the wire spelled them.
    fn at(&self, path: &str) -> Option<&Value> {
        let mut value = self.body.as_ref()?;
        for segment in path.split('.') {
            let members = value.as_object()?;
            value = members
                .iter()
                .find(|(wire, _)| lower_camel(wire) == segment)
                .map(|(_, member)| member)?;
        }
        Some(value)
    }

    /// The TEXT the member at `path` carries, or `None` when the request carried no string
    /// there.
    pub fn text(&self, path: &str) -> Option<&str> {
        self.at(path)?.as_str()
    }

    /// The text every member NAMED in `members` carries, wherever in the request it sits,
    /// each with the member path the validating walk spells for it — so a check this service
    /// applies itself names a member exactly as the framework's own clause would
    /// (`name.formatted`, `emails.1.member.value`).
    ///
    /// By member NAME, because what a check of this kind is about is the SHAPE the member
    /// targets, and in this model a name targets one shape wherever it appears
    /// (`crate::service::validation::ATTRIBUTE_TEXT_MEMBERS`).
    ///
    /// Bounded like every other reading of a request body: a caller chooses how deep and how
    /// large what it sends is, so the walk stops at [`MAX_RENDERED_DEPTH`] levels and at
    /// `limit` members — the most clauses one refusal of this service states.
    pub fn member_texts(&self, members: &[&str], limit: usize) -> Vec<(String, &str)> {
        let mut found = Vec::new();
        if let Some(body) = self.body.as_ref() {
            collect_member_texts(body, String::new(), members, limit, 0, &mut found);
        }
        found
    }

    /// The value a clause about the COLLECTION member at `path` quotes, or `None` when the
    /// request carried no collection there — a member it did not carry, or one holding a
    /// scalar, whose value the violation itself states.
    pub fn quoted(&self, path: &str) -> Option<String> {
        match self.at(path)? {
            Value::Array(entries) => Some(rendered_entries(entries, element_shape(path))),
            Value::Object(entries) => Some(rendered_map(entries)),
            _ => None,
        }
    }
}

/// Serve `operation` with the values `request` carries reachable from the refusal
/// renderer.
pub async fn serving(
    request: RequestValues,
    operation: impl ::std::future::Future<Output = RtResponse>,
) -> RtResponse {
    SERVED_REQUEST.scope(request, operation).await
}

/// Ask the request being served for something, or `None` outside one.
pub fn served_request<R>(read: impl FnOnce(&RequestValues) -> R) -> Option<R> {
    SERVED_REQUEST.try_with(read).ok()
}

/// The value the clause about the collection member `path` quotes ([`RequestValues::quoted`]
/// of the request being served).
pub fn quoted_collection(path: &str) -> Option<String> {
    served_request(|request| request.quoted(path)).flatten()
}

/// Every member of `value` named in `members`, appended to `found` with the path the
/// validating walk spells for it: a member of a structure is its own lowerCamel name after
/// its parent's path, and an element of a list is `<list>.<1-based position>.member`.
///
/// Stops at `limit` members and at [`MAX_RENDERED_DEPTH`] levels of nesting, because both
/// the size and the shape of a request body are the caller's.
fn collect_member_texts<'v>(
    value: &'v Value,
    path: String,
    members: &[&str],
    limit: usize,
    depth: usize,
    found: &mut Vec<(String, &'v str)>,
) {
    if found.len() >= limit || depth >= MAX_RENDERED_DEPTH {
        return;
    }
    match value {
        Value::Object(fields) => {
            for (wire, field) in fields {
                let member = lower_camel(wire);
                let child = if path.is_empty() {
                    member.clone()
                } else {
                    format!("{path}.{member}")
                };
                match field.as_str() {
                    Some(text) if members.contains(&member.as_str()) => {
                        if found.len() < limit {
                            found.push((child, text));
                        }
                    }
                    _ => collect_member_texts(field, child, members, limit, depth + 1, found),
                }
            }
        }
        Value::Array(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                let child = format!("{path}.{}.{COLLECTION_STEP}", index + 1);
                collect_member_texts(entry, child, members, limit, depth + 1, found);
            }
        }
        _ => {}
    }
}

/// The element shape the list member at `path` holds, when this service's model gives it
/// one; a list of scalars has none and its entries render as themselves.
fn element_shape(path: &str) -> Option<&'static ElementShape> {
    let member = path.rsplit('.').next().unwrap_or(path);
    ELEMENT_SHAPES
        .iter()
        .find(|(name, _)| *name == member)
        .map(|(_, shape)| shape)
}

/// Ceiling on ONE collection rendered into a clause, in bytes.
///
/// The entries of a list are a caller's, and so is how many of them there are: a request
/// the walk refuses for being past a bound is exactly the request whose collection a clause
/// quotes, so the bound the model declares cannot be the one that limits this. Rendering
/// stops once this much has been rendered, which bounds both the work and the message —
/// generously enough that every collection whose entries stay inside the bounds the model
/// declares is quoted whole.
pub(crate) const MAX_RENDERED_COLLECTION: usize = 16 * 1024;

/// A list member, as a clause renders it: its entries, in the order the request sent them,
/// bracketed and comma-separated — elided once [`MAX_RENDERED_COLLECTION`] has been
/// rendered, in the form the framework elides an echoed value in.
fn rendered_entries(entries: &[Value], shape: Option<&ElementShape>) -> String {
    let mut rendered = String::from("[");
    for (index, entry) in entries.iter().enumerate() {
        if rendered.len() >= MAX_RENDERED_COLLECTION {
            return format!("{rendered}... [{} entries]", entries.len());
        }
        if index > 0 {
            rendered.push_str(", ");
        }
        rendered.push_str(&rendered_entry(entry, shape));
    }
    rendered.push(']');
    rendered
}

/// One entry of a list, as a clause renders it: a structure as its shape's name and its
/// members, a scalar as itself.
fn rendered_entry(entry: &Value, shape: Option<&ElementShape>) -> String {
    match (entry, shape) {
        (Value::Object(members), Some(shape)) => {
            let rendered: Vec<String> = shape
                .members
                .iter()
                .map(|member| {
                    let value = members.get(member.wire);
                    let rendered = match (value, member.sensitive) {
                        (None | Some(Value::Null), _) => member.absent.to_string(),
                        (Some(_), true) => REDACTED.to_string(),
                        (Some(value), false) => rendered_scalar(value, 0),
                    };
                    format!("{}={rendered}", member.rendered)
                })
                .collect();
            format!("{}({})", shape.name, rendered.join(", "))
        }
        (entry, _) => rendered_scalar(entry, 0),
    }
}

/// A map member, as a clause renders it: `{<key>=<value>, …}`, elided on the same ceiling
/// a list is.
fn rendered_map(entries: &Map<String, Value>) -> String {
    let mut rendered = String::from("{");
    for (index, (key, value)) in entries.iter().enumerate() {
        if rendered.len() >= MAX_RENDERED_COLLECTION {
            return format!("{rendered}... [{} entries]", entries.len());
        }
        if index > 0 {
            rendered.push_str(", ");
        }
        rendered.push_str(key);
        rendered.push('=');
        rendered.push_str(&rendered_scalar(value, 0));
    }
    rendered.push('}');
    rendered
}

/// Ceiling on one value rendered INTO a clause, in bytes: the framework's own ceiling for
/// a value it echoes (`aws_smithy_schema_server::constraints`), applied here for the same
/// reason. A caller chooses the length of what it sends, and a `document` member — an
/// `AttributeOperation`'s value — declares no bound at all, so a value rendered unelided
/// would let one request make an arbitrarily long message.
const MAX_RENDERED_VALUE: usize = 256;

/// How deep a value is rendered: past this, a nested structure renders as the elision
/// alone. A caller chooses the nesting of a `document` member, so the depth is bounded
/// here rather than left to the stack.
pub(crate) const MAX_RENDERED_DEPTH: usize = 16;

/// A value as a clause states it: its JSON contents without the quoting a JSON text puts
/// around a string or a member name, elided past [`MAX_RENDERED_VALUE`] in the form the
/// framework elides an echoed value in, and past [`MAX_RENDERED_DEPTH`] levels of nesting.
fn rendered_scalar(value: &Value, depth: usize) -> String {
    let rendered = match value {
        Value::String(text) => text.clone(),
        Value::Null => ABSENT.to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => number.to_string(),
        _ if depth >= MAX_RENDERED_DEPTH => ELIDED.to_string(),
        Value::Array(entries) => {
            let rendered: Vec<String> = entries
                .iter()
                .map(|entry| rendered_scalar(entry, depth + 1))
                .collect();
            format!("[{}]", rendered.join(", "))
        }
        Value::Object(members) => {
            let rendered: Vec<String> = members
                .iter()
                .map(|(key, value)| format!("{key}={}", rendered_scalar(value, depth + 1)))
                .collect();
            format!("{{{}}}", rendered.join(", "))
        }
    };
    elided_value(&rendered)
}

/// What a value too deep to render states instead of itself.
pub(crate) const ELIDED: &str = "...";

/// `rendered` itself when it is short enough to state, a character-boundary-safe prefix
/// with the framework's own elision when it is not.
pub(crate) fn elided_value(rendered: &str) -> String {
    if rendered.len() <= MAX_RENDERED_VALUE {
        return rendered.to_string();
    }
    let mut end = MAX_RENDERED_VALUE;
    while end > 0 && !rendered.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}... [{} bytes]", &rendered[..end], rendered.len())
}

/// A member name as a member path spells it: lowerCamel.
fn lower_camel(name: &str) -> String {
    let mut characters = name.chars();
    match characters.next() {
        Some(first) => first.to_lowercase().chain(characters).collect(),
        None => String::new(),
    }
}
