import unittest

from check_code_health import scan_functions


class ScanFunctionsTest(unittest.TestCase):
    def test_braces_in_literals_and_comments_do_not_extend_functions(self) -> None:
        source = """\
fn first<'a>(s: &'a str) -> bool {
    let opening = ['{', '\\'', '\\u{7b}'];
    s.contains("{ \\" {") || s == r#"{ " {"# // {
    /* {
     { */
}

fn second() {
    format!("{}", 1);
}
"""
        self.assertEqual(scan_functions(source), [(6, "first", 1), (3, "second", 8)])


if __name__ == "__main__":
    unittest.main()
