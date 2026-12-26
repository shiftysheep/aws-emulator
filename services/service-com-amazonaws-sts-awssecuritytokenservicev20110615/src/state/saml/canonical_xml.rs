// SPDX-License-Identifier: CC0-1.0

//! The CANONICAL FORM of an XML element, which is what an XML signature's digest and its
//! `SignedInfo` are computed over.
//!
//! "Each `Reference` … the data object is digested" after its transforms, and a transform
//! chain ends in a canonicalization (W3C "XML Signature Syntax and Processing" §4.3.3.2 and
//! "Canonical XML Version 1.0" / "Exclusive XML Canonicalization Version 1.0"): a signer
//! serialises the element it covers in canonical form and digests THOSE bytes, so a verifier
//! that digests the document's own serialization instead agrees with it only where the two
//! happen to be equal. They differ exactly where a document is not already canonical — most
//! often at a NESTED signed element, whose canonical form carries the namespace declarations it
//! inherits from its ancestors, and wherever attributes are not in the order canonicalization
//! puts them.
//!
//! So this module produces the canonical form itself. The two canonicalizations an XML
//! signature may name differ in ONE thing — which namespace declarations a start tag renders:
//!
//! * the INCLUSIVE one renders every declaration in scope at the element, so a subtree carries
//!   its ancestors' declarations whether it uses them or not;
//! * the EXCLUSIVE one renders only those the element VISIBLY UTILISES — the prefixes of its own
//!   name and of its attributes — which is why a signed assertion stays verifiable after being
//!   moved into another envelope.
//!
//! Everything else is one rule: declarations before attributes, declarations ordered by prefix
//! and attributes by namespace and name, every element given a start and an end tag, text and
//! attribute values escaped as the specification lists, and comments dropped (the
//! `WithComments` forms keep them).
//!
//! The ENVELOPED-SIGNATURE transform is the `omitted` element: the signature a document carries
//! cannot cover itself, so the subtree it roots is left out of the serialization.

/// Whether a canonicalization renders the declarations an element inherits, or only those it
/// uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamespaceRendering {
    /// Canonical XML 1.0: every declaration in scope at the element.
    Inclusive,
    /// Exclusive XML Canonicalization 1.0: only the prefixes the element visibly utilises.
    Exclusive,
}

impl NamespaceRendering {
    /// Which rendering the canonicalization `algorithm` names, or `None` for an identifier that
    /// is not one of the two (the caller refuses those before asking).
    #[must_use]
    pub fn of(algorithm: &str) -> Option<Self> {
        match algorithm {
            "http://www.w3.org/2001/10/xml-exc-c14n#"
            | "http://www.w3.org/2001/10/xml-exc-c14n#WithComments" => Some(Self::Exclusive),
            "http://www.w3.org/TR/2001/REC-xml-c14n-20010315"
            | "http://www.w3.org/TR/2001/REC-xml-c14n-20010315#WithComments" => {
                Some(Self::Inclusive)
            }
            _ => None,
        }
    }

    /// Whether the algorithm `algorithm` keeps comments in its output.
    #[must_use]
    pub fn keeps_comments(algorithm: &str) -> bool {
        algorithm.ends_with("#WithComments")
    }
}

/// The deepest subtree a canonical form is produced for.
///
/// The serialization walks an element's descendants, so the DEPTH of the document a caller
/// presents is what bounds that walk — and a presented response is a value an untrusted caller
/// chose. A SAML 2.0 authentication response nests a handful of levels; anything past this is
/// not a document a provider issued, and no canonical form is produced for it at all, so the
/// signature over it does not check out and the response is refused (the fail-closed answer).
const MAX_DEPTH: usize = 64;

/// The canonical form of `element` under `rendering`, with the subtree rooted at `omitted` left
/// out (the enveloped signature) and comments kept only when `with_comments`.
///
/// `None` for a subtree deeper than [`MAX_DEPTH`], which is no canonical form at all rather
/// than a truncated one.
#[must_use]
pub fn canonical(
    element: &::roxmltree::Node<'_, '_>,
    rendering: NamespaceRendering,
    omitted: Option<&::roxmltree::Node<'_, '_>>,
    with_comments: bool,
) -> Option<String> {
    let mut out = String::new();
    write_element(
        element,
        &mut out,
        rendering,
        omitted,
        with_comments,
        &[],
        MAX_DEPTH,
    )
    .then_some(out)
}

/// One element and everything under it, given the declarations an output ANCESTOR already
/// rendered (`rendered`): a declaration already in force in the output is not written again,
/// which is what keeps the canonical form of a subtree equal to its own canonical form inside a
/// larger one.
///
/// `left` is how many levels may still be descended; `false` is a subtree too deep to serialise
/// ([`MAX_DEPTH`]), which stops the walk rather than recursing on a depth the caller chose.
fn write_element(
    element: &::roxmltree::Node<'_, '_>,
    out: &mut String,
    rendering: NamespaceRendering,
    omitted: Option<&::roxmltree::Node<'_, '_>>,
    with_comments: bool,
    rendered: &[(String, String)],
    left: usize,
) -> bool {
    let Some(left) = left.checked_sub(1) else {
        return false;
    };
    let qualified = qualified_name(element, element.tag_name().namespace(), element.tag_name().name());
    let declarations = rendered_declarations(element, rendering, rendered);
    out.push('<');
    out.push_str(&qualified);
    for (prefix, uri) in &declarations {
        if prefix.is_empty() {
            out.push_str(" xmlns=\"");
        } else {
            out.push_str(" xmlns:");
            out.push_str(prefix);
            out.push_str("=\"");
        }
        out.push_str(&escape_attribute_value(uri));
        out.push('"');
    }
    let mut attributes: Vec<(String, String, String)> = element
        .attributes()
        .map(|attribute| {
            (
                attribute.namespace().unwrap_or_default().to_string(),
                attribute.name().to_string(),
                attribute.value().to_string(),
            )
        })
        .collect();
    // "Attribute nodes … sorted lexicographically with namespace URI as the primary key and
    // local name as the secondary key" (Canonical XML 1.0 §2.2).
    attributes.sort_by(|left, right| (&left.0, &left.1).cmp(&(&right.0, &right.1)));
    for (namespace, name, value) in &attributes {
        let namespace = (!namespace.is_empty()).then_some(namespace.as_str());
        out.push(' ');
        out.push_str(&qualified_name(element, namespace, name));
        out.push_str("=\"");
        out.push_str(&escape_attribute_value(value));
        out.push('"');
    }
    out.push('>');

    let mut in_force = rendered.to_vec();
    for declaration in declarations {
        in_force.retain(|(prefix, _)| prefix != &declaration.0);
        in_force.push(declaration);
    }
    for child in element.children() {
        if omitted.is_some_and(|omitted| child == *omitted) {
            continue;
        }
        match child.node_type() {
            ::roxmltree::NodeType::Element => {
                if !write_element(
                    &child,
                    out,
                    rendering,
                    omitted,
                    with_comments,
                    &in_force,
                    left,
                ) {
                    return false;
                }
            }
            ::roxmltree::NodeType::Text => {
                out.push_str(&escape_text(child.text().unwrap_or_default()));
            }
            ::roxmltree::NodeType::Comment => {
                if with_comments {
                    out.push_str("<!--");
                    out.push_str(child.text().unwrap_or_default());
                    out.push_str("-->");
                }
            }
            ::roxmltree::NodeType::PI => {
                if let Some(instruction) = child.pi() {
                    out.push_str("<?");
                    out.push_str(instruction.target);
                    if let Some(value) = instruction.value {
                        out.push(' ');
                        out.push_str(value);
                    }
                    out.push_str("?>");
                }
            }
            ::roxmltree::NodeType::Root => {}
        }
    }
    out.push_str("</");
    out.push_str(&qualified);
    out.push('>');
    true
}

/// The namespace declarations this element's start tag renders, in canonical order: the default
/// declaration first and the prefixed ones by prefix ("Canonical XML" §2.2, which orders the
/// namespace axis by prefix).
fn rendered_declarations(
    element: &::roxmltree::Node<'_, '_>,
    rendering: NamespaceRendering,
    rendered: &[(String, String)],
) -> Vec<(String, String)> {
    let mut declarations: Vec<(String, String)> = Vec::new();
    let in_scope: Vec<(String, String)> = element
        .namespaces()
        .map(|namespace| {
            (
                namespace.name().unwrap_or_default().to_string(),
                namespace.uri().to_string(),
            )
        })
        .collect();
    for (prefix, uri) in in_scope {
        let utilised = rendering == NamespaceRendering::Inclusive
            || visibly_utilised(element, &prefix);
        let already = rendered
            .iter()
            .any(|(known, value)| known == &prefix && value == &uri);
        if utilised && !already && !declarations.iter().any(|(known, _)| known == &prefix) {
            declarations.push((prefix, uri));
        }
    }
    declarations.sort_by(|left, right| left.0.cmp(&right.0));
    declarations
}

/// Whether `prefix` is one this element VISIBLY UTILISES: the prefix of its own name, or of one
/// of its attributes ("Exclusive XML Canonicalization" §2, *visibly utilizes*).
fn visibly_utilised(element: &::roxmltree::Node<'_, '_>, prefix: &str) -> bool {
    let utilised = |namespace: Option<&str>| {
        let bound = element.lookup_namespace_uri((!prefix.is_empty()).then_some(prefix));
        match namespace {
            // A name in a namespace utilises the prefix that namespace is bound to here.
            Some(namespace) => bound == Some(namespace) && element_prefix(element, namespace) == prefix,
            // A name in NO namespace utilises the default declaration only in that it must not
            // be in force; the empty prefix is rendered for an element whose own name is in the
            // default namespace, which the arm above covers.
            None => false,
        }
    };
    utilised(element.tag_name().namespace())
        || element
            .attributes()
            .any(|attribute| utilised(attribute.namespace()))
}

/// The prefix `namespace` is bound to at this element, as the document declares it — the empty
/// string for the default declaration.
fn element_prefix(element: &::roxmltree::Node<'_, '_>, namespace: &str) -> String {
    element
        .lookup_prefix(namespace)
        .unwrap_or_default()
        .to_string()
}

/// `local` qualified by the prefix its namespace is bound to at `element`.
fn qualified_name(
    element: &::roxmltree::Node<'_, '_>,
    namespace: Option<&str>,
    local: &str,
) -> String {
    match namespace {
        Some(namespace) => {
            let prefix = element_prefix(element, namespace);
            if prefix.is_empty() {
                local.to_string()
            } else {
                format!("{prefix}:{local}")
            }
        }
        None => local.to_string(),
    }
}

/// A text node's canonical text: "ampersands, less-than and greater-than signs … and carriage
/// returns are replaced with character references" (Canonical XML 1.0 §2.3).
fn escape_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\r' => escaped.push_str("&#xD;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// An attribute value's canonical text: the same replacements plus the quotation mark and the
/// whitespace characters a parser would otherwise normalise away (same reference).
fn escape_attribute_value(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '"' => escaped.push_str("&quot;"),
            '\t' => escaped.push_str("&#x9;"),
            '\n' => escaped.push_str("&#xA;"),
            '\r' => escaped.push_str("&#xD;"),
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the canonical form of a NESTED element carries the namespace declarations it
    /// inherits — every one in scope under the inclusive canonicalization, and only those its
    /// own name and attributes use under the exclusive one — so a signer's digest over it is
    /// not the document's own bytes for that element.
    #[test]
    fn a_nested_element_renders_the_declarations_it_inherits() {
        let text = "<p:Response xmlns:p=\"urn:p\" xmlns:a=\"urn:a\" xmlns:x=\"urn:x\">\
                    <a:Assertion ID=\"_1\"><a:Issuer>idp</a:Issuer></a:Assertion></p:Response>";
        let document = ::roxmltree::Document::parse(text).expect("the fixture parses");
        let assertion = document
            .root_element()
            .children()
            .find(|node| node.has_tag_name((("urn:a"), "Assertion")))
            .expect("the fixture carries the assertion");
        for (case, rendering, expected) in [
            (
                "exclusive, which renders only the prefix the element uses",
                NamespaceRendering::Exclusive,
                "<a:Assertion xmlns:a=\"urn:a\" ID=\"_1\"><a:Issuer>idp</a:Issuer></a:Assertion>",
            ),
            (
                "inclusive, which renders every declaration in scope",
                NamespaceRendering::Inclusive,
                "<a:Assertion xmlns:a=\"urn:a\" xmlns:p=\"urn:p\" xmlns:x=\"urn:x\" ID=\"_1\">\
                 <a:Issuer>idp</a:Issuer></a:Assertion>",
            ),
        ] {
            let canonical = canonical(&assertion, rendering, None, false)
                .unwrap_or_else(|| panic!("case {case:?}: the fixture is inside the depth bound"));
            assert_eq!(
                canonical, expected,
                "case {case:?}: expected {expected:?}, got {canonical:?}"
            );
        }
    }

    /// RULE: attributes are serialised in canonical order — by namespace, then by name —
    /// whatever order the document carries them in, and the subtree the enveloped signature
    /// roots is left out.
    #[test]
    fn attributes_are_ordered_and_the_enveloped_signature_is_left_out() {
        let text = "<a:Assertion xmlns:a=\"urn:a\" xmlns:ds=\"urn:ds\" Version=\"2.0\" \
                    ID=\"_1\" IssueInstant=\"2026-01-01T00:00:00Z\">\
                    <ds:Signature>covered</ds:Signature><a:Issuer>idp</a:Issuer></a:Assertion>";
        let document = ::roxmltree::Document::parse(text).expect("the fixture parses");
        let assertion = document.root_element();
        let signature = assertion
            .children()
            .find(|node| node.has_tag_name((("urn:ds"), "Signature")))
            .expect("the fixture carries a signature");
        let canonical = canonical(
            &assertion,
            NamespaceRendering::Exclusive,
            Some(&signature),
            false,
        )
        .expect("the fixture is inside the depth bound");
        let expected = "<a:Assertion xmlns:a=\"urn:a\" ID=\"_1\" \
                        IssueInstant=\"2026-01-01T00:00:00Z\" Version=\"2.0\">\
                        <a:Issuer>idp</a:Issuer></a:Assertion>";
        assert_eq!(
            canonical, expected,
            "expected {expected:?}, got {canonical:?}"
        );
    }

    /// RULE: text and attribute values are escaped as the specification lists them, and an
    /// empty element is written with both tags.
    #[test]
    fn values_are_escaped_and_empty_elements_carry_both_tags() {
        let text = "<r xmlns=\"urn:r\" note=\"a &amp; b &lt; c\"><t>&lt;x&gt; &amp; y</t>\
                    <e/></r>";
        let document = ::roxmltree::Document::parse(text).expect("the fixture parses");
        let canonical = canonical(
            &document.root_element(),
            NamespaceRendering::Inclusive,
            None,
            false,
        )
        .expect("the fixture is inside the depth bound");
        let expected = "<r xmlns=\"urn:r\" note=\"a &amp; b &lt; c\">\
                        <t>&lt;x&gt; &amp; y</t><e></e></r>";
        assert_eq!(
            canonical, expected,
            "expected {expected:?}, got {canonical:?}"
        );
    }

    /// RULE: a subtree deeper than the bound has no canonical form at all, so a signature over
    /// it cannot check out — the walk is never made on a depth the caller chose.
    #[test]
    fn a_subtree_deeper_than_the_bound_has_no_canonical_form() {
        for (case, depth, produced) in [
            ("a subtree inside the bound", MAX_DEPTH - 1, true),
            ("a subtree past the bound", MAX_DEPTH + 1, false),
        ] {
            let text = format!(
                "{}{}",
                "<e>".repeat(depth),
                "</e>".repeat(depth)
            );
            let document = ::roxmltree::Document::parse(&text).expect("the fixture parses");
            let canonical = canonical(
                &document.root_element(),
                NamespaceRendering::Exclusive,
                None,
                false,
            );
            assert_eq!(
                canonical.is_some(),
                produced,
                "case {case:?}: expected a canonical form to be produced: {produced}"
            );
        }
    }
}
