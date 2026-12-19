//! Doc-sync test ensuring every DiagnosticCode is documented (TDD RED step for task 3.4).

use std::path::Path;

use des_validator::DiagnosticCode;

#[test]
fn diagnostics_reference_documents_every_code_and_severity() {
    let doc_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/reference/diagnostics.md");
    assert!(
        doc_path.exists(),
        "expected docs/reference/diagnostics.md at {}",
        doc_path.display()
    );
    let content = std::fs::read_to_string(&doc_path).expect("read diagnostics.md");

    for code in DiagnosticCode::all() {
        let code_str = code.code_str();
        let severity = format!("{:?}", code.default_severity());
        assert!(
            content.contains(code_str),
            "docs/reference/diagnostics.md is missing code {code_str}"
        );
        let line = content
            .lines()
            .find(|l| l.contains(code_str))
            .expect("line containing code");
        assert!(
            line.contains(&severity),
            "line for {code_str} must document severity {severity}: {line}"
        );
    }
}
