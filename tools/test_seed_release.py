import os
import unittest
from pathlib import Path

from seed_release import smoke_environment


class SmokeEnvironmentTests(unittest.TestCase):
    def test_win32_loader_path_uses_case_insensitive_system_root(self):
        root = Path("C:/Windows")
        clean = smoke_environment(
            {"SYSTEMROOT": str(root), "Path": "build-tools", "TEMP": "temp"}, "win32"
        )
        self.assertEqual(clean["PATH"], os.pathsep.join(map(str, (root / "System32", root))))
        self.assertEqual(clean["TEMP"], "temp")
        self.assertNotIn("Path", clean)

    def test_linux_keeps_desktop_environment_but_not_injected_libraries(self):
        clean = smoke_environment(
            {
                "DISPLAY": ":42",
                "XAUTHORITY": "/tmp/session",
                "LD_PRELOAD": "override.so",
                "LD_LIBRARY_PATH": "/build",
            },
            "linux",
        )
        self.assertEqual(clean, {"DISPLAY": ":42", "XAUTHORITY": "/tmp/session"})
