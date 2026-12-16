"""Check that the optional cold-start task schema still maps to the compact GBNF."""

import json
import unittest
from collections import deque

from check_api_grammar import features_for_source
from cold_start_pixelui import plan_for
from emit_pixelui_app import expand
from example_probes import ROOT
from pixelui_grammar import PATH, VERSION


class ScriptedChoices:
    """A test oracle for the planner, not a model or an intent score."""

    def __init__(self, *choices):
        self.choices = deque(choices)

    def pick(self, rule, _request):
        expected_rule, choice = self.choices.popleft()
        if expected_rule != rule:
            raise AssertionError(f"expected a choice for {expected_rule}, got {rule}")
        return choice


class TaskFixtureTests(unittest.TestCase):
    def test_published_version_matches_manifest(self):
        grammar = PATH.read_text(encoding="utf-8")
        self.assertTrue(grammar.startswith(f"# PixelUI {VERSION}. "))
        self.assertIn(f'version = "={VERSION}" instead of path.', grammar)

    def test_task_plans_emit_the_expected_public_calls(self):
        grammar = PATH.read_text(encoding="utf-8")
        cases = {
            "seed": (
                [("root", "seed-window")], (),
                ["pixelui::run_blank_window", '"Pixel notebook — 空白"'],
            ),
            "notebook": (
                [("root", "guided-app"), ("guided-layout", "flow-layout"),
                 ("guided-part", "part-search"), ("guided-part", "part-editor"),
                 ("guided-part", "part-toggle"), ("text-mode", "multi-line")],
                ("text-widgets",),
                ["LayoutNode::Flow", 'TextField::search(512, "東京".into())',
                 "TextMode::MultiLine", "label_field", "Toggle { checked: false }"],
            ),
            "notes": (
                [("root", "notes-app")], ("text-widgets",),
                ["bind_text_submit", "editor.is_composing()", "widgets.replace_list_rows",
                 'Edit::ReplaceAll("")', '"加入列表"'],
            ),
            "chooser": (
                [("root", "chooser-app"), ("chooser-kind", "save-path")], ("desktop-services",),
                ["run_desktop_windows", "FileDialog::Save", '"前橋-1.txt"', "FileChoice::NoSelection"],
            ),
        }
        directory = ROOT / "tools/fixtures/gbnf"
        self.assertEqual({p.name for p in directory.glob("*-task.json")}, {f"{name}-task.json" for name in cases})
        for name, (choices, features, calls) in cases.items():
            with self.subTest(task=name):
                task = json.loads((directory / f"{name}-task.json").read_text(encoding="utf-8"))
                model = ScriptedChoices(*choices)
                source = expand(grammar, **plan_for(model, task))
                self.assertFalse(model.choices)
                self.assertEqual(features_for_source(source), features)
                for call in calls:
                    self.assertIn(call, source)
                self.assertNotIn("std::fs::", source)