// SPDX-License-Identifier: CC0-1.0

//! What a suite of this crate needs to write an ec2Query request's text and to read an XML
//! answer's: the percent-encoder that builds a form body ([`form_encode`]) and the readers
//! that pull one element's text — or every occurrence of a repeated one, or one `<item>`
//! block of a list — out of the answer.
//!
//! They live here, ONCE, for the suites of this crate that drive the account's Amazon EC2
//! store over the wire a client speaks, because this service's own resources (an
//! environment's VLAN subnets, the instance each host runs on) are records of that store: a
//! suite that writes its own reader drifts from the others, and a reader that stops at a
//! different tag changes what the suite is actually asserting.
//!
//! A reader, not an XML parser, and only for documents this emulator itself produced:
//! machine-generated element trees with no comments, no CDATA and no same-name nesting.

/// Percent-encode one `application/x-www-form-urlencoded` component, leaving only RFC
/// 3986's unreserved characters (`ALPHA / DIGIT / "-" / "." / "_" / "~"`) literal.
///
/// Byte-wise, so a multi-byte character is escaped byte by byte, which is what the UTF-8
/// form encoding an AWS SDK sends does.
pub(crate) fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(char::from(byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// The text of the first `<name>…</name>` element of an XML answer, or `None` when the
/// answer carries no such element.
pub(crate) fn opt_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// [`opt_element`] where the element must be there; panics quoting the whole answer.
pub(crate) fn element(body: &str, name: &str) -> String {
    opt_element(body, name).unwrap_or_else(|| panic!("no <{name}> element in {body}"))
}

/// The text of EVERY `<name>…</name>` element of an XML answer, in document order.
///
/// The repeated-element counterpart of [`opt_element`], for a suite reading a LIST of a tag
/// (every `<instanceId>`, every `<subnetId>`).
pub(crate) fn elements(body: &str, name: &str) -> Vec<String> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else { break };
        found.push(after[..end].to_string());
        rest = &after[end + close.len()..];
    }
    found
}

/// The inner text of the first `<name …>…</name>` element, whose own tag MAY carry
/// attributes.
///
/// [`opt_element`] matches the closing bracket as part of the tag, so it finds NOTHING for
/// an element the serializer wrote with an attribute. This reads from the tag's OWN closing
/// bracket instead, so a suite reading such an element scopes the read to it rather than
/// falling back on "the first element of that name in the whole document". The tag matches
/// only where the NAME ends, so `<subnetIdSet>` is not `<subnetId>`.
pub(crate) fn block_of<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut rest = body;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        match after.chars().next() {
            Some(next) if next == '>' || next == '/' || next.is_whitespace() => {
                let (_, inner) = after.split_once('>')?;
                return inner.split_once(close.as_str()).map(|(block, _)| block);
            }
            _ => rest = after,
        }
    }
    None
}

/// Each `<item>` block of an ec2Query answer's LIST, in document order.
///
/// An ec2Query list wraps each entry in `<item>`, so a suite reading one entry's member
/// scopes the read to that entry rather than to the first element of that name anywhere in
/// the answer.
pub(crate) fn items_of(xml: &str) -> Vec<&str> {
    xml.split("<item")
        .skip(1)
        .filter_map(|block| block.split_once('>'))
        .filter_map(|(_, body)| body.split("</item>").next())
        .collect()
}
