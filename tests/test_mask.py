"""Kiểm tra che username khi xuất log, không cần Qt."""

import unittest

from textutil import mask_usernames


class MaskTests(unittest.TestCase):
    def test_all_occurrences_case_insensitive(self):
        self.assertEqual(mask_usernames('Alice ALICE alice Bob BOB', ['alice', 'Bob']), '*** *** *** *** ***')

    def test_regex_metacharacters_are_literal(self):
        self.assertEqual(mask_usernames('a.b aXb [user]+ c\\d', ['a.b', '[user]+', 'c\\d']), '*** aXb *** ***')

    def test_empty_and_whitespace_names_ignored(self):
        self.assertEqual(mask_usernames('keep this\nunchanged', ['', ' ', '\t\n', None]), 'keep this\nunchanged')
        self.assertEqual(mask_usernames('Alice', [' alice ']), 'Alice')
        self.assertEqual(mask_usernames(' ALICE ', [' alice ']), '***')

    def test_longest_name_first_for_overlaps(self):
        self.assertEqual(mask_usernames('alice.admin alice', ['alice', 'alice.admin']), '*** ***')

    def test_substrings_are_masked_without_word_boundary(self):
        self.assertEqual(mask_usernames('user@example.org', ['USER']), '***@example.org')

    def test_empty_input_and_no_usernames(self):
        self.assertEqual(mask_usernames('', ['user']), '')
        self.assertEqual(mask_usernames('raw openvpn3 log', []), 'raw openvpn3 log')

    def test_unicode_duplicates_and_input_is_unchanged(self):
        source = 'Tên TÊN, alice'
        self.assertEqual(mask_usernames(source, ['Tên', 'Tên', 'Alice']), '*** ***, ***')
        self.assertEqual(source, 'Tên TÊN, alice')


if __name__ == '__main__':
    unittest.main()
