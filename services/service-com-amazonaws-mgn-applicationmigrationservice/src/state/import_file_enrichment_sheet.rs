// SPDX-License-Identifier: CC0-1.0

//! The NETWORK import file an enrichment job reads, and the ENRICHED file it writes.
//!
//! `StartImportFileEnrichment` "processes and enriches network migration import files with
//! additional metadata and IP assignment strategies"
//! (`smithy_query(query="doc",shape="StartImportFileEnrichment")`). The file it is pointed at
//! is a comma-separated network import file whose rows are the servers being migrated: one
//! column names the server the way the operator does (the import template's
//! `mgn:server:user-provided-id`) and another the private address its first launch network
//! interface is to carry (`mgn:launch:nic:0:private-ip`). What the job ADDS per row is the
//! placement of that address: the subnet the address falls inside, and — for an address no
//! subnet covers — the remark that says so.
//!
//! The enriched file therefore carries four columns ([`ENRICHED_COLUMNS`]): the two the row
//! was read from, beside the remarks and the subnet the enrichment resolved. The Smithy model
//! describes no artifact, so the headings and the remark text below are what the service
//! itself writes rather than something the model states.
//!
//! Headings are READ the way the import template's are ([`super::import_sheet`]): surrounding
//! whitespace is insignificant, the name is matched without regard to ASCII case, and the
//! leading namespace label is optional — so one reading of a heading serves both files. The
//! parse and the rendering are the `csv` crate's, so quoting, embedded separators and line
//! endings are read and written by a maintained reader rather than by a second hand-written
//! scanner.

use super::import_sheet::{without_namespace, SheetFault};

/// The headings the enriched file carries, in the order the columns are written: the server
/// the row is about, the private address its first launch network interface is to carry, what
/// the enrichment has to say about that address, and the subnet it resolved for it.
pub const ENRICHED_COLUMNS: [&str; 4] = [
    "mgn:server:user-provided-id",
    "mgn:launch:nic:0:private-ip",
    "launch:nic:0:remarks",
    "mgn:launch:nic:0:subnet-id",
];

/// The heading of the column a source row names its SERVER in, and the heading of the column
/// it names the PRIVATE ADDRESS in: the first two columns of [`ENRICHED_COLUMNS`], so the
/// file the job writes is a file it reads again.
const USER_PROVIDED_ID_HEADING: &str = ENRICHED_COLUMNS[0];
const PRIVATE_IP_HEADING: &str = ENRICHED_COLUMNS[1];

/// The first sentence of the remark a row whose address no subnet covers carries, up to the
/// address itself.
const UNMATCHED_SUBNET_SENTENCE: &str = "Unable to find a subnet that matches the private IP";

/// What the remark tells the operator to do about it, and where the sizing rules are
/// published. One line each, as the service writes them, and the remark ends in a line break
/// of its own.
const UNMATCHED_SUBNET_ADVICE: &str = "Check your subnet CIDR reservations.";
const UNMATCHED_SUBNET_REFERENCE: &str = "For more information, see \
     https://docs.aws.amazon.com/vpc/latest/userguide/subnet-sizing.html#subnet-sizing-ipv4.";

/// One row of the network import file an enrichment reads: the server it is about and the
/// private address it asks for.
///
/// Both are plain text as the file carries them — a row that names neither carries the empty
/// field for it, which is what makes it a row the enrichment places nothing for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceServerRow {
    /// The server the row is about, as the operator named it.
    pub user_provided_id: String,
    /// The private address the row's first launch network interface is to carry.
    pub private_ip: String,
}

impl SourceServerRow {
    /// Whether this row is about no server and no address at all: a blank line, or a line
    /// whose every read column is empty.
    pub fn is_blank(&self) -> bool {
        self.user_provided_id.is_empty() && self.private_ip.is_empty()
    }
}

/// One row of the ENRICHED file: the row the source carried, with the placement the
/// enrichment resolved for its address.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnrichedRow {
    pub user_provided_id: String,
    pub private_ip: String,
    /// What the enrichment has to say about the address: empty for an address it placed, and
    /// [`unmatched_subnet_remark`] for one no subnet covers.
    pub remarks: String,
    /// The subnet the address falls inside, and the empty field for an address no subnet
    /// covers — a subnet id is Amazon EC2's to report, so an unplaced address names none.
    pub subnet_id: String,
}

/// The remark a row whose `private_ip` no subnet of the account covers carries: the fixed
/// text, with the address taken from that row.
pub fn unmatched_subnet_remark(private_ip: &str) -> String {
    format!(
        "{UNMATCHED_SUBNET_SENTENCE} {private_ip}.\n{UNMATCHED_SUBNET_ADVICE}\n\
         {UNMATCHED_SUBNET_REFERENCE}\n"
    )
}

/// Read `bytes` as a network import file, answering its server rows in file order.
///
/// `max_rows` bounds how many rows one enrichment reads; a file past it is read as nothing, so
/// a caller cannot grow the emulator's heap through an enrichment. A file whose header names
/// neither of this template's columns is no network import file
/// ([`SheetFault::NoKnownColumn`]), exactly as an inventory sheet naming no column of the
/// import template is none.
pub fn read_sheet(bytes: &[u8], max_rows: usize) -> Result<Vec<SourceServerRow>, SheetFault> {
    let mut reader = ::csv::ReaderBuilder::new()
        .has_headers(true)
        // A row with fewer or more fields than the header named is read as far as it goes
        // instead of failing the whole file: one short row is a fault of that row.
        .flexible(true)
        .trim(::csv::Trim::All)
        .from_reader(bytes);

    let headers = reader
        .headers()
        .map_err(|error| sheet_fault(&error, SheetFault::NoHeaderRow))?
        .clone();
    if headers.is_empty() {
        return Err(SheetFault::NoHeaderRow);
    }
    let server_column = headers
        .iter()
        .position(|header| names(header, USER_PROVIDED_ID_HEADING));
    let address_column = headers
        .iter()
        .position(|header| names(header, PRIVATE_IP_HEADING));
    if server_column.is_none() && address_column.is_none() {
        return Err(SheetFault::NoKnownColumn);
    }

    let mut rows: Vec<SourceServerRow> = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|error| sheet_fault(&error, SheetFault::NotSeparatedValues))?;
        if rows.len() >= max_rows {
            return Err(SheetFault::TooManyRows(max_rows));
        }
        let field = |index: Option<usize>| {
            index
                .and_then(|index| record.get(index))
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        rows.push(SourceServerRow {
            user_provided_id: field(server_column),
            private_ip: field(address_column),
        });
    }
    Ok(rows)
}

/// Whether `header` is `heading`, read the way the import template's headings are: trimmed,
/// without regard to ASCII case, and with the namespace label optional.
fn names(header: &str, heading: &str) -> bool {
    without_namespace(header) == without_namespace(heading)
}

/// The fault a reader error establishes, logged rather than quoted into an answer: the
/// error's own text carries the caller's file.
fn sheet_fault(error: &::csv::Error, fault: SheetFault) -> SheetFault {
    ::tracing::debug!(error = %error, "a network import file could not be read as a sheet");
    fault
}

/// Render `rows` as the enriched file: the header row [`ENRICHED_COLUMNS`] names, then one
/// line per row.
///
/// Every field is quoted, which is how the service writes this file: the remarks column
/// carries line breaks, so the file is read by a reader that handles them whatever a row
/// carries.
///
/// `None` when the rows could not be rendered at all, which is the job reporting that it has
/// no enriched file to store rather than storing a partial one.
pub fn write_sheet(rows: &[EnrichedRow]) -> Option<String> {
    let mut writer = ::csv::WriterBuilder::new()
        .quote_style(::csv::QuoteStyle::Always)
        // One record per CRLF-terminated line, which is how the service writes this file —
        // and what RFC 4180 names as the separator between a comma-separated file's records.
        // The remarks column's own line breaks are data inside a quoted field, so a reader
        // keeps the two apart.
        .terminator(::csv::Terminator::CRLF)
        .from_writer(Vec::new());
    written(writer.write_record(ENRICHED_COLUMNS))?;
    for row in rows {
        written(writer.write_record([
            row.user_provided_id.as_str(),
            row.private_ip.as_str(),
            row.remarks.as_str(),
            row.subnet_id.as_str(),
        ]))?;
    }
    let rendered = match writer.into_inner() {
        Ok(rendered) => rendered,
        Err(error) => {
            ::tracing::debug!(error = %error, "an enriched file could not be rendered");
            return None;
        }
    };
    // Every field above is text this process already holds; the conversion is still checked
    // rather than assumed.
    match String::from_utf8(rendered) {
        Ok(sheet) => Some(sheet),
        Err(error) => {
            ::tracing::debug!(error = %error, "an enriched file rendered no text");
            None
        }
    }
}

/// Whether one record went into the file, logged rather than quoted into an answer.
fn written(result: Result<(), ::csv::Error>) -> Option<()> {
    match result {
        Ok(()) => Some(()),
        Err(error) => {
            ::tracing::debug!(error = %error, "an enriched file row could not be written");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a row is read from the column its heading named, whatever else the file carries
    /// and however the columns are ordered, with the namespace label optional and the name
    /// matched without regard to case.
    #[test]
    fn a_row_is_read_from_the_columns_the_header_named() {
        let cases: &[(&str, &str, Vec<SourceServerRow>)] = &[
            (
                "the template's own spelling",
                "mgn:server:user-provided-id,mgn:launch:nic:0:private-ip\nweb-1,10.0.1.23\n",
                vec![SourceServerRow {
                    user_provided_id: "web-1".to_string(),
                    private_ip: "10.0.1.23".to_string(),
                }],
            ),
            (
                "without the namespace label, upper case, and a column the template does not \
                 name",
                "NOTES,SERVER:USER-PROVIDED-ID,LAUNCH:NIC:0:PRIVATE-IP\n\
                 ignored,db-7,192.168.4.9\n",
                vec![SourceServerRow {
                    user_provided_id: "db-7".to_string(),
                    private_ip: "192.168.4.9".to_string(),
                }],
            ),
            (
                "a row naming a server and no address",
                "mgn:server:user-provided-id,mgn:launch:nic:0:private-ip\napp-2,\n",
                vec![SourceServerRow {
                    user_provided_id: "app-2".to_string(),
                    private_ip: String::new(),
                }],
            ),
            (
                "a file carrying only the server column",
                "mgn:server:user-provided-id\nweb-1\nweb-2\n",
                vec![
                    SourceServerRow {
                        user_provided_id: "web-1".to_string(),
                        private_ip: String::new(),
                    },
                    SourceServerRow {
                        user_provided_id: "web-2".to_string(),
                        private_ip: String::new(),
                    },
                ],
            ),
            (
                "a quoted value carrying the separator",
                "mgn:server:user-provided-id,mgn:launch:nic:0:private-ip\n\
                 \"web,1\",10.0.0.4\n",
                vec![SourceServerRow {
                    user_provided_id: "web,1".to_string(),
                    private_ip: "10.0.0.4".to_string(),
                }],
            ),
        ];
        for (case, file, expected) in cases {
            let actual = read_sheet(file.as_bytes(), 10);
            assert_eq!(
                actual.as_deref(),
                Ok(expected.as_slice()),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a file that is no network import file is read as the fault it is — no header
    /// row, no column of this template, or more rows than one enrichment reads.
    #[test]
    fn a_file_that_is_no_network_import_file_reads_as_its_fault() {
        let cases: &[(&str, &str, usize, SheetFault)] = &[
            ("empty file", "", 10, SheetFault::NoHeaderRow),
            (
                "a header naming no column of this template",
                "mgn:wave:name,mgn:app:name\nwave-one,billing\n",
                10,
                SheetFault::NoKnownColumn,
            ),
            (
                "more rows than one enrichment reads",
                "mgn:server:user-provided-id\na\nb\nc\n",
                2,
                SheetFault::TooManyRows(2),
            ),
        ];
        for (case, file, max_rows, expected) in cases {
            let actual = read_sheet(file.as_bytes(), *max_rows);
            assert_eq!(
                actual.as_ref().err(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the enriched file is the four columns' header row followed by one quoted line
    /// per enriched row, and the remark of an address no subnet covers names that address.
    #[test]
    fn the_enriched_file_carries_one_quoted_row_per_server() {
        let rows = [
            EnrichedRow {
                user_provided_id: "web-1".to_string(),
                private_ip: "10.0.1.23".to_string(),
                remarks: unmatched_subnet_remark("10.0.1.23"),
                subnet_id: String::new(),
            },
            EnrichedRow {
                user_provided_id: "db-7".to_string(),
                private_ip: "172.31.4.9".to_string(),
                remarks: String::new(),
                subnet_id: "subnet-0123456789abcdef0".to_string(),
            },
        ];
        let file = write_sheet(&rows).expect("the enriched file must render");
        let header = format!(
            "\"{}\",\"{}\",\"{}\",\"{}\"\r\n",
            ENRICHED_COLUMNS[0], ENRICHED_COLUMNS[1], ENRICHED_COLUMNS[2], ENRICHED_COLUMNS[3]
        );
        assert!(
            file.starts_with(&header),
            "case \"header row\": expected {header:?}, got {file:?}"
        );
        assert!(
            file.contains("\"web-1\",\"10.0.1.23\",\"Unable to find a subnet that matches the \
                 private IP 10.0.1.23.\nCheck your subnet CIDR reservations.\n"),
            "case \"an address no subnet covers\": expected the remark to name it, got {file:?}"
        );
        assert!(
            file.ends_with("\"db-7\",\"172.31.4.9\",\"\",\"subnet-0123456789abcdef0\"\r\n"),
            "case \"a placed address\": expected the subnet beside it and no remark, got \
             {file:?}"
        );
    }

    /// RULE: a file with no server row is still the header row, so a reader reads it as a
    /// network import file carrying no server rather than as a file that is none.
    #[test]
    fn a_file_with_no_row_is_still_the_header() {
        let file = write_sheet(&[]).expect("an empty enriched file must render");
        let read = read_sheet(file.as_bytes(), 10).expect("an empty enriched file must read");
        assert!(
            read.is_empty(),
            "an empty file carries no row, got {read:?} from {file:?}"
        );
        for heading in ENRICHED_COLUMNS {
            assert!(
                file.contains(heading),
                "the header row names {heading:?}, got {file:?}"
            );
        }
    }
}
