//! Text output of the command line mode, rendered from the JSON results shared with the MCP
//! tools (every mail-derived string in them is already sanitised: no control character except
//! `\n` and `\t` in a body, none at all in a single-line field). Tables have one record per
//! line, a header line, columns separated by two spaces, a stable column order and no colours.

use serde_json::Value;

use crate::mcp::params::COLOR_NAMES;

/// Text for stdout and lines for stderr (search warnings, unreadable annotations).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub stdout: String,
    pub stderr: Vec<String>,
}

impl Rendered {
    fn out(stdout: String) -> Self {
        Rendered { stdout, stderr: Vec::new() }
    }
}

/// Widest cell of the bounded columns (names, senders): longer values end with `…`.
const MAX_CELL_CHARS: usize = 40;

fn str_of<'v>(value: &'v Value, key: &str) -> &'v str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn u64_of(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn items<'v>(value: &'v Value, key: &str) -> &'v [Value] {
    value.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn strings(value: &Value, key: &str) -> Vec<String> {
    items(value, key)
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// `a, b and 3 more` for a list with its `*_more` count.
fn joined(value: &Value, key: &str, more_key: &str) -> String {
    let mut text = strings(value, key).join(", ");
    let more = u64_of(value, more_key);
    if more > 0 {
        text.push_str(&format!(" and {more} more"));
    }
    text
}

/// `2024-01-08T10:15:00+01:00` → `2024-01-08 10:15` (local time of the RFC 3339 date).
fn short_date(date: &str) -> String {
    match (date.get(0..10), date.get(11..16)) {
        (Some(day), Some(time)) => format!("{day} {time}"),
        _ => date.to_string(),
    }
}

fn day(date: &str) -> String {
    date.get(0..10).unwrap_or(date).to_string()
}

fn fit(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{:.1} MB", b / (KB * KB))
    }
}

/// Aligned table: header line then one line per row; `right[i]` right-aligns column `i`. The
/// last column is not padded (no trailing spaces).
fn table(headers: &[&str], rows: &[Vec<String>], right: &[bool]) -> String {
    let columns = headers.len();
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate().take(columns) {
            if let Some(width) = widths.get_mut(i) {
                *width = (*width).max(cell.chars().count());
            }
        }
    }
    let mut out = String::new();
    let header: Vec<String> = headers.iter().map(|h| h.to_string()).collect();
    for row in std::iter::once(&header).chain(rows) {
        let mut line = String::new();
        for (i, cell) in row.iter().enumerate().take(columns) {
            let width = widths.get(i).copied().unwrap_or(0);
            let pad = width.saturating_sub(cell.chars().count());
            let last = i + 1 == columns;
            if i > 0 {
                line.push_str("  ");
            }
            if right.get(i).copied().unwrap_or(false) {
                line.push_str(&" ".repeat(pad));
                line.push_str(cell);
            } else {
                line.push_str(cell);
                if !last {
                    line.push_str(&" ".repeat(pad));
                }
            }
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// `--list-mailboxes`.
pub fn mailboxes(value: &Value) -> Rendered {
    let list = items(value, "mailboxes");
    if list.is_empty() {
        return Rendered::out(
            "No mailbox is registered yet. Open a mailbox in Mbox Viewer first.\n".to_string(),
        );
    }
    let rows: Vec<Vec<String>> = list
        .iter()
        .map(|m| {
            vec![
                str_of(m, "id").to_string(),
                fit(str_of(m, "name"), MAX_CELL_CHARS),
                str_of(m, "kind").to_string(),
                str_of(m, "status").to_string(),
                u64_of(m, "message_count").to_string(),
                day(str_of(m, "date_min")),
                day(str_of(m, "date_max")),
                str_of(m, "path").to_string(),
            ]
        })
        .collect();
    Rendered::out(table(
        &["ID", "NAME", "KIND", "STATUS", "MESSAGES", "FIRST", "LAST", "PATH"],
        &rows,
        &[false, false, false, false, true, false, false, false],
    ))
}

/// `--search`: the table, then a line with the range shown and the total.
pub fn search(value: &Value) -> Rendered {
    let list = items(value, "items");
    let total = u64_of(value, "total");
    let offset = u64_of(value, "offset");
    let mut stdout = String::new();
    if list.is_empty() {
        if total == 0 {
            stdout.push_str("No message matches the query.\n");
        } else {
            stdout.push_str(&format!(
                "No message at offset {offset}: the query matches {total} messages.\n"
            ));
        }
    } else {
        let rows: Vec<Vec<String>> = list
            .iter()
            .map(|item| {
                let mut from = strings(item, "from").first().cloned().unwrap_or_default();
                let others = strings(item, "from").len().saturating_sub(1) as u64 + u64_of(item, "from_more");
                if others > 0 {
                    from.push_str(&format!(" +{others}"));
                }
                vec![
                    u64_of(item, "id").to_string(),
                    short_date(str_of(item, "date")),
                    fit(&from, MAX_CELL_CHARS),
                    str_of(item, "subject").to_string(),
                ]
            })
            .collect();
        stdout.push_str(&table(&["ID", "DATE", "FROM", "SUBJECT"], &rows, &[true, false, false, false]));
        let last = offset.saturating_add(list.len() as u64);
        stdout.push_str(&format!("Messages {} to {last} of {total}.", offset.saturating_add(1)));
        if let Some(next) = value.get("next_offset").and_then(Value::as_u64) {
            stdout.push_str(&format!(" Use --offset {next} for the next page."));
        }
        stdout.push('\n');
    }
    Rendered { stdout, stderr: warnings(value) }
}

/// Lines for stderr from the `warnings` list of a result (search), in text and JSON mode.
pub fn warnings(value: &Value) -> Vec<String> {
    items(value, "warnings")
        .iter()
        .map(|w| format!("warning: {}: {}", str_of(w, "code"), str_of(w, "message")))
        .collect()
}

fn header(out: &mut String, name: &str, text: &str) {
    if !text.is_empty() {
        out.push_str(&format!("{name}: {text}\n"));
    }
}

/// Header lines shared by a message and a thread member.
fn summary_headers(out: &mut String, value: &Value) {
    header(out, "Labels", &joined(value, "labels", "labels_more"));
    header(out, "Tags", &strings(value, "tags").join(", "));
    header(out, "Folders", &strings(value, "folders").join(", "));
    header(out, "Flags", &strings(value, "flags").join(", "));
}

/// `--message`: header lines, attachments, a blank line and the text.
pub fn message(value: &Value) -> Rendered {
    let mut out = String::new();
    header(&mut out, "Id", &u64_of(value, "id").to_string());
    header(&mut out, "Date", str_of(value, "date"));
    header(&mut out, "From", &joined(value, "from", "from_more"));
    header(&mut out, "To", &joined(value, "to", "to_more"));
    header(&mut out, "Cc", &joined(value, "cc", "cc_more"));
    header(&mut out, "Subject", str_of(value, "subject"));
    header(&mut out, "Message-ID", str_of(value, "message_id"));
    summary_headers(&mut out, value);
    let attachments = items(value, "attachments");
    if !attachments.is_empty() {
        out.push_str("Attachments:\n");
        for a in attachments {
            let name = match str_of(a, "filename") {
                "" => "(no name)",
                name => name,
            };
            out.push_str(&format!(
                "  {}. {name} ({}, {})\n",
                u64_of(a, "index"),
                str_of(a, "mime"),
                human_size(u64_of(a, "size"))
            ));
        }
        let more = u64_of(value, "attachments_more");
        if more > 0 {
            out.push_str(&format!("  {more} more attachments are not listed.\n"));
        }
    }
    out.push('\n');
    match str_of(value, "text") {
        "" => out.push_str("(This message has no text.)\n"),
        text => {
            out.push_str(text);
            out.push('\n');
        }
    }
    if value.get("truncated").and_then(Value::as_bool) == Some(true) {
        out.push_str(&format!(
            "\n[The text is truncated at {} characters.]\n",
            u64_of(value, "max_chars")
        ));
    }
    Rendered::out(out)
}

/// `--thread`: one block per message, in date order.
pub fn thread(value: &Value) -> Rendered {
    let messages = items(value, "messages");
    let total = u64_of(value, "total");
    let omitted = u64_of(value, "omitted");
    let mut out = format!("Thread {} has {total} messages.", str_of(value, "thread_id"));
    if omitted > 0 {
        out.push_str(&format!(
            " This view shows {} of them. Run --thread with the first or last id shown to see \
             the earlier or later messages.",
            messages.len()
        ));
    }
    out.push('\n');
    for m in messages {
        out.push('\n');
        let from = joined(m, "from", "from_more");
        out.push_str(&format!(
            "--- {}  {}  {from}\n",
            u64_of(m, "id"),
            short_date(str_of(m, "date"))
        ));
        header(&mut out, "To", &joined(m, "to", "to_more"));
        header(&mut out, "Subject", str_of(m, "subject"));
        summary_headers(&mut out, m);
        if m.get("has_attachment").and_then(Value::as_bool) == Some(true) {
            out.push_str("Attachments: yes\n");
        }
        out.push('\n');
        match str_of(m, "text") {
            "" => out.push_str("(This message has no text.)\n"),
            text => {
                out.push_str(text);
                out.push('\n');
            }
        }
        if m.get("truncated").and_then(Value::as_bool) == Some(true) {
            out.push_str("[The text is truncated. Read the whole message with --message.]\n");
        }
    }
    Rendered::out(out)
}

/// `--labels`.
pub fn labels(value: &Value) -> Rendered {
    let list = items(value, "labels");
    if list.is_empty() {
        return Rendered::out("This mailbox has no label.\n".to_string());
    }
    let rows: Vec<Vec<String>> = list
        .iter()
        .map(|l| vec![str_of(l, "name").to_string(), u64_of(l, "count").to_string()])
        .collect();
    let mut out = table(&["LABEL", "COUNT"], &rows, &[false, true]);
    let more = u64_of(value, "labels_more");
    if more > 0 {
        out.push_str(&format!("{more} more labels are not shown.\n"));
    }
    Rendered::out(out)
}

/// `--tags-and-folders`: one table, tags first, then folders (an unreadable annotations file
/// is an error of [`super::execute`], never rendered).
pub fn tags_and_folders(value: &Value) -> Rendered {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for t in items(value, "tags") {
        let color = usize::try_from(u64_of(t, "color"))
            .ok()
            .and_then(|i| COLOR_NAMES.get(i))
            .copied()
            .unwrap_or_default();
        rows.push(vec![
            "tag".to_string(),
            fit(str_of(t, "name"), MAX_CELL_CHARS),
            u64_of(t, "count").to_string(),
            format!("color {color}"),
        ]);
    }
    for f in items(value, "folders") {
        let query = str_of(f, "query");
        rows.push(vec![
            "folder".to_string(),
            fit(str_of(f, "name"), MAX_CELL_CHARS),
            u64_of(f, "count").to_string(),
            if query.is_empty() { String::new() } else { format!("query {query}") },
        ]);
    }
    if rows.is_empty() {
        return Rendered::out("This mailbox has no tag and no folder.\n".to_string());
    }
    Rendered::out(table(&["KIND", "NAME", "COUNT", "DETAIL"], &rows, &[false, false, true, false]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tables_align_columns_without_trailing_spaces() {
        let out = table(
            &["ID", "NAME", "N"],
            &[
                vec!["1".into(), "é long name".into(), "3".into()],
                vec!["22".into(), "b".into(), "1000".into()],
            ],
            &[true, false, true],
        );
        assert_eq!(
            out,
            "ID  NAME            N\n 1  é long name     3\n22  b            1000\n"
        );
        assert!(out.lines().all(|l| !l.ends_with(' ')));
    }

    #[test]
    fn mailboxes_table_and_empty_registry() {
        let value = json!({ "mailboxes": [{
            "id": "0123456789abcdef", "name": "archive", "path": "/tmp/archive.mbox", "kind": "mbox",
            "status": "ready", "message_count": 30,
            "date_min": "2024-01-08T10:15:00+01:00", "date_max": "2024-09-15T08:00:00+02:00"
        }]});
        let out = mailboxes(&value).stdout;
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("ID"));
        assert!(lines[0].ends_with("PATH"));
        assert!(lines[1].contains("0123456789abcdef  archive"));
        assert!(lines[1].contains("2024-01-08  2024-09-15  /tmp/archive.mbox"));
        assert!(mailboxes(&json!({ "mailboxes": [] })).stdout.starts_with("No mailbox"));
    }

    #[test]
    fn search_table_footer_and_warnings() {
        let value = json!({
            "total": 31, "offset": 0, "limit": 2, "next_offset": 2,
            "items": [
                { "id": 4, "date": "2024-03-01T09:30:00+01:00", "from": ["Alice <alice@example.com>"], "subject": "Plan" },
                { "id": 12, "from": ["A <a@x>", "B <b@x>"], "from_more": 1, "subject": "" }
            ],
            "warnings": [{ "code": "unknown_tag", "message": "Unknown tag: \"x\"" }]
        });
        let rendered = search(&value);
        let lines: Vec<&str> = rendered.stdout.lines().collect();
        assert_eq!(lines[0], "ID  DATE              FROM                       SUBJECT");
        assert_eq!(lines[1], " 4  2024-03-01 09:30  Alice <alice@example.com>  Plan");
        assert_eq!(lines[2], "12                    A <a@x> +2");
        assert_eq!(lines[3], "Messages 1 to 2 of 31. Use --offset 2 for the next page.");
        assert_eq!(rendered.stderr, ["warning: unknown_tag: Unknown tag: \"x\""]);
        let empty = search(&json!({ "total": 0, "offset": 0, "items": [] }));
        assert_eq!(empty.stdout, "No message matches the query.\n");
        let beyond = search(&json!({ "total": 3, "offset": 10, "items": [] }));
        assert!(beyond.stdout.contains("matches 3 messages"));
    }

    #[test]
    fn long_cells_are_cut_with_an_ellipsis() {
        assert_eq!(fit("abcdef", 4), "abc…");
        assert_eq!(fit("abc", 4), "abc");
    }

    #[test]
    fn message_headers_attachments_and_text() {
        let value = json!({
            "id": 3, "date": "2024-03-01T09:30:00+01:00", "from": ["Alice <alice@example.com>"],
            "to": ["Bob <bob@example.com>"], "to_more": 2, "subject": "Plan",
            "labels": ["Inbox"], "attachments": [{ "index": 1, "filename": "plan.pdf", "mime": "application/pdf", "size": 2048 }],
            "text": "Hello\nWorld", "text_source": "plain", "truncated": true, "max_chars": 1000
        });
        let out = message(&value).stdout;
        assert!(out.starts_with("Id: 3\nDate: 2024-03-01T09:30:00+01:00\nFrom: Alice <alice@example.com>\n"));
        assert!(out.contains("To: Bob <bob@example.com> and 2 more\n"));
        assert!(out.contains("Labels: Inbox\n"));
        assert!(!out.contains("Cc:"));
        assert!(out.contains("Attachments:\n  1. plan.pdf (application/pdf, 2.0 KB)\n\nHello\nWorld\n"));
        assert!(out.ends_with("[The text is truncated at 1000 characters.]\n"));
        assert!(message(&json!({ "id": 1 })).stdout.contains("(This message has no text.)"));
    }

    #[test]
    fn thread_blocks() {
        let value = json!({
            "thread_id": "t1", "total": 3, "omitted": 1,
            "messages": [
                { "id": 1, "date": "2024-03-01T09:30:00+01:00", "from": ["A <a@x>"], "subject": "Hi", "text": "One" },
                { "id": 2, "from": ["B <b@x>"], "subject": "Re: Hi", "text": "Two", "truncated": true }
            ]
        });
        let out = thread(&value).stdout;
        assert!(out.starts_with("Thread t1 has 3 messages. This view shows 2 of them. Run --thread with the first or last id shown to see the earlier or later messages.\n\n--- 1  2024-03-01 09:30  A <a@x>\nSubject: Hi\n\nOne\n"));
        assert!(out.contains("--- 2    B <b@x>\nSubject: Re: Hi\n\nTwo\n[The text is truncated."));
    }

    #[test]
    fn labels_tags_and_folders() {
        let out = labels(&json!({ "labels": [{ "name": "Inbox", "count": 12 }, { "name": "Work", "count": 3 }] })).stdout;
        assert_eq!(out, "LABEL  COUNT\nInbox     12\nWork       3\n");
        assert_eq!(labels(&json!({ "labels": [] })).stdout, "This mailbox has no label.\n");
        let out = tags_and_folders(&json!({
            "tags": [{ "id": "t1", "name": "urgent", "color": 0, "count": 2 }],
            "folders": [{ "id": "f1", "name": "Taxes", "count": 5, "query": "subject:tax" }, { "id": "f2", "name": "Kept", "count": 1 }]
        }))
        .stdout;
        assert_eq!(
            out,
            "KIND    NAME    COUNT  DETAIL\ntag     urgent      2  color red\nfolder  Taxes       5  query subject:tax\nfolder  Kept        1\n"
        );
        assert!(tags_and_folders(&json!({ "tags": [], "folders": [] })).stdout.contains("no tag"));
    }
}
