# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import unittest

from check_log_privacy import problems, without_tests


def check(source):
    return list(problems("x.rs", source))


class CheckLogPrivacyTest(unittest.TestCase):
    def test_fixed_messages_and_short_ids_pass(self):
        self.assertEqual(check('tracing::warn!(peer = %peer.short(), error = %e, "can\'t send");'), [])
        self.assertEqual(check('warn!(fps = format!("{:.1}", x), "stats");'), [])
        self.assertEqual(check('info!("literal {{braces}} are fine");'), [])

    def test_a_value_in_the_message_fails(self):
        (p,) = check('tracing::warn!("can\'t open {path}");')
        self.assertIn("x.rs:1", p)
        self.assertEqual(len(check('warn!(error = %e, "for {}", name);')), 1)

    def test_a_message_over_two_lines_is_read_whole(self):
        (p,) = check('warn!("can\'t open the file \\\n    {path}");')
        self.assertIn("x.rs:1", p)
        self.assertEqual(check('warn!(error = %e, "can\'t open \\\n    the file");'), [])

    def test_whole_device_ids_fail(self):
        self.assertEqual(len(check('debug!(%peer, "hi");')), 1)
        self.assertEqual(len(check('debug!(device = %d.id, "hi");')), 1)
        self.assertEqual(check('debug!(device = %d.id.short(), "hi");'), [])
        self.assertEqual(check('debug!(peer = %diag::peer(&id), "hi");'), [])

    def test_a_reason_lets_a_line_through(self):
        self.assertEqual(check('// log-ok: fixed lines\ninfo!("{message}");'), [])

    def test_multi_line_macros_report_their_first_line(self):
        (p,) = check('\n\nwarn!(\n    %peer,\n    "x"\n);')
        self.assertIn("x.rs:3", p)

    def test_unit_tests_arent_checked(self):
        source = 'fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() { warn!("{x}"); }\n}\n'
        self.assertNotIn("warn!", without_tests(source))

    def test_a_test_module_declaration_cuts_nothing(self):
        # `mod tests;` near the top, the tests in their own file: the code
        # after it is still checked.
        source = '#[cfg(test)]\nmod tests;\n\nfn a() { warn!("{x}"); }\n'
        self.assertEqual(without_tests(source), source)
        (p,) = check(without_tests(source))
        self.assertIn("x.rs:4", p)

    def test_inline_tests_after_a_declaration_still_cut(self):
        source = (
            '#[cfg(test)]\nmod tests;\nfn a() { warn!("{x}"); }\n'
            '#[cfg(test)]\nmod more_tests;\n'
            '#[cfg(test)] mod tests {\n    fn b() { info!("{y}"); }\n}\n'
        )
        kept = without_tests(source)
        self.assertIn('warn!("{x}")', kept)
        self.assertNotIn("info!", kept)

    def test_code_after_a_nested_test_module_is_checked(self):
        # The tests sit inside a platform's module; the next backend's code
        # after it still has to be checked, on its own line.
        source = (
            '#[cfg(windows)]\nmod imp {\n    fn a() {}\n'
            '    #[cfg(test)]\n    mod tests {\n        fn b() { info!("{y}"); }\n    }\n}\n'
            '#[cfg(target_os = "linux")]\nmod imp {\n    fn c() { warn!("{x}"); }\n}\n'
        )
        kept = without_tests(source)
        self.assertNotIn("info!", kept)
        self.assertIn("fn c()", kept)
        self.assertEqual(kept.count("\n"), source.count("\n"))
        (p,) = check(kept)
        self.assertIn("x.rs:11", p)

    def test_braces_in_strings_chars_and_comments_dont_end_the_tests(self):
        source = (
            "#[cfg(test)]\nmod tests {\n"
            '    fn a() { assert_eq!(close(), "}"); let o = \'{\'; let q = \'\\\'\'; }\n'
            '    fn b<\'a>(s: &\'a str) { let r = r#"}"}"#; let c = "\\\n  }"; }\n'
            "    // a stray }\n    /* and { another } } */\n"
            '    fn c() { info!("{y}"); }\n'
            "}\n"
            'fn d() { warn!("{x}"); }\n'
        )
        kept = without_tests(source)
        self.assertNotIn("info!", kept)
        self.assertNotIn("fn a()", kept)
        (p,) = check(kept)
        self.assertIn("x.rs:10", p)

    def test_raw_byte_and_c_strings_dont_end_the_tests(self):
        source = (
            "#[cfg(test)]\nmod tests {\n"
            '    fn a() { let c = cr#"a"}"#; let b = br#"}"#; let d = cr"\\"; }\n'
            '    fn c() { info!("{y}"); }\n'
            "}\n"
            'fn d() { warn!("{x}"); }\n'
        )
        kept = without_tests(source)
        self.assertNotIn("info!", kept)
        (p,) = check(kept)
        self.assertIn("x.rs:6", p)

    def test_a_test_module_header_in_a_string_or_comment_is_not_a_test_module(self):
        for decoy in (
            'fn a() { let s = "#[cfg(test)] mod tests {"; }\n',
            "// #[cfg(test)] mod tests { is how the tests start\n",
            'const S: &str = r#"#[cfg(test)]\nmod tests {\n"#;\n',
        ):
            source = '#[cfg(test)]\nmod tests {\n    fn t() { info!("{y}"); }\n}\n' + decoy + 'fn d() { warn!("{x}"); }\n'
            kept = without_tests(source)
            self.assertNotIn("info!", kept)
            (p,) = check(kept)
            self.assertIn("warn", source.splitlines()[int(p.split(":")[1]) - 1])

    def test_unicode_escapes_with_underscores_dont_end_the_tests(self):
        source = (
            "#[cfg(test)]\nmod tests {\n"
            "    fn f() { let _ = ['\\u{0_0}','}']; let _ = ['\\u{00_7d}','\"']; }\n"
            '    fn g() { info!("{y}"); }\n'
            "}\n"
            'fn d() { warn!("{x}"); }\n'
        )
        kept = without_tests(source)
        self.assertNotIn("info!", kept)
        (p,) = check(kept)
        self.assertIn("x.rs:6", p)

    def test_two_inline_test_modules_are_both_skipped(self):
        source = (
            '#[cfg(test)]\nmod tests {\n    fn a() { info!("{y}"); }\n}\n'
            'fn b() { warn!("{x}"); }\n'
            '#[cfg(test)]\nmod tests {\n    fn c() { info!("{z}"); }\n}\n'
        )
        kept = without_tests(source)
        self.assertNotIn("info!", kept)
        (p,) = check(kept)
        self.assertIn("x.rs:5", p)

    def test_a_test_module_that_never_closes_cuts_the_rest(self):
        source = 'fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() { warn!("{x}"); }\n'
        self.assertEqual(without_tests(source), "fn a() {}\n")


if __name__ == "__main__":
    unittest.main()
