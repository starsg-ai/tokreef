pub mod handler;
pub mod model;
pub mod repository;
pub mod service;

#[allow(unused_imports)]
pub use model::*;

/// Neutralize spreadsheet expressions in untrusted text. Numeric columns stay numeric.
pub fn csv_text(raw: &str) -> String {
    if raw.starts_with(['\t', '\r', '\n'])
        || raw
            .trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
            .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
    {
        format!("'{raw}")
    } else {
        raw.to_string()
    }
}
#[test]
fn csv_preserves_non_formula_text() {
    assert_eq!(csv_text(" 中文,测试"), " 中文,测试");
    for value in ["=1", " +1", "\t1", "-2", "＠name"] {
        assert!(csv_text(value).starts_with("'"))
    }
}
