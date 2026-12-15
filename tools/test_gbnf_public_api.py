"""Negative controls for the generated signature and feature coverage gate."""

import contextlib
import io
import unittest

from gbnf_public_api import check_reference, format_reference, requirements


class PublicApiCoverage(unittest.TestCase):
    def setUp(self):
        self.records = [
            ["pixelui::widgets", False, "struct TableView{private fields}", "widgets"],
            ["pixelui::widgets::TableView", False,
             "fn new(model:TableModel,row_height:u16)->Result<Self,WidgetError>", "widgets"],
        ]
        self.macos_record = ["pixelui::desktop", True, "struct TestSeam", "macos-native-shell-experiment"]
        self.snapshots = [
            {"platform": "macos", "records": self.records + [self.macos_record]},
            {"platform": "linux", "records": self.records},
            {"platform": "windows", "records": self.records},
        ]
        self.reference = format_reference(self.snapshots)

    def test_target_specific_entries_do_not_leak(self):
        with contextlib.redirect_stdout(io.StringIO()):
            for snapshot in self.snapshots:
                check_reference(snapshot, self.reference)
            linux = self.snapshots[1]
            with self.assertRaisesRegex(SystemExit, "0 missing, 1 stale"):
                check_reference(linux, self.reference.replace("| macos |", "| all |"))

    def test_removing_a_method_fails_even_when_the_component_is_listed(self):
        with contextlib.redirect_stdout(io.StringIO()):
            with self.assertRaisesRegex(SystemExit, "1 missing, 0 stale"):
                check_reference(self.snapshots[1], self.reference.replace("#   " + self.records[1][2] + "\n", ""))

    def test_wrong_feature_floor_is_missing_and_stale(self):
        with contextlib.redirect_stdout(io.StringIO()):
            with self.assertRaisesRegex(SystemExit, "2 missing, 2 stale"):
                check_reference(self.snapshots[1], self.reference.replace("| widgets", "| -"))

    def test_only_minimal_sampled_feature_sets_are_printed(self):
        self.assertEqual(requirements(((), ("widgets",), ("all-features",))), "")
        self.assertEqual(requirements((("widgets",), ("text-widgets",), ("accessibility",))), "widgets")
        self.assertEqual(requirements((("text-widgets",), ("appkit-client",))), "appkit-client or text-widgets")


if __name__ == "__main__":
    unittest.main()
