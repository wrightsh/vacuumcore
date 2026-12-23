//! The few pieces of Markdown a document is made of.

/// `text` as code.
pub(crate) fn code(text: &str) -> String {
    format!("`{text}`")
}

/// Names as code, with commas: `` `a`, `b` ``.
pub(crate) fn codes<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let names: Vec<String> = names.into_iter().map(code).collect();
    names.join(", ")
}

/// An authored text on one line, however the file breaks it.
pub(crate) fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The shortest text that reads back to the same number.
pub(crate) fn number(value: f32) -> String {
    format!("{value}")
}

/// A table, each cell on one line.
pub(crate) fn table(head: &[&str], rows: &[Vec<String>]) -> String {
    let line = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
    let mut out = line(head.iter().map(|h| (*h).to_owned()).collect());
    out.push_str(&line(head.iter().map(|_| "---".to_owned()).collect()));
    for row in rows {
        out.push_str(&line(row.iter().map(|c| c.replace('|', "\\|")).collect()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_reads_back() {
        for (value, text) in [(0.0, "0"), (50.0, "50"), (1e-4, "0.0001"), (0.1, "0.1")] {
            assert_eq!(number(value), text);
            assert_eq!(number(value).parse::<f32>(), Ok(value));
        }
    }

    #[test]
    fn a_cell_cannot_end_its_column() {
        let t = table(&["a", "b"], &[vec!["x|y".into(), String::new()]]);
        assert_eq!(t, "| a | b |\n| --- | --- |\n| x\\|y |  |\n");
    }
}
