"""Pins the on-wire proof used by the nested Wayland Gallery smoke."""

from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from gallery_wayland_smoke import read_wayland_log
from linux_native_wayland_ime_smoke import viewport_commit

SETUP = """\
wp_fractional_scale_manager_v1@6.get_fractional_scale(new id wp_fractional_scale_v1@31, wl_surface@12)
wp_viewporter@7.get_viewport(new id wp_viewport@32, wl_surface@12)
"""
COMMIT = """\
wp_fractional_scale_v1@31.preferred_scale(150)
wp_viewport@32.set_destination(319, 226)
wl_shm_pool@15.create_buffer(new id wl_buffer@21, 0, 399, 283, 1596, 1)
wl_surface@12.set_buffer_scale(1)
wl_surface@12.attach(wl_buffer@21, 0, 0)
wl_surface@12.commit()
"""


class FractionalProof(unittest.TestCase):
    def test_matching_dimensions_and_recent_commit(self):
        self.assertEqual(
            viewport_commit(SETUP + COMMIT, len(SETUP), "wl_surface@12"),
            ((319, 226), (399, 283)),
        )

    def test_new_logger_keeps_the_offsets(self):
        raw = (SETUP + COMMIT).replace("@", "#")
        with TemporaryDirectory() as directory:
            path = Path(directory) / "wayland.log"
            path.write_text(raw, encoding="utf-8")
            self.assertEqual(read_wayland_log(path), SETUP + COMMIT)

    def test_missing_or_unrelated_proof_does_not_pass(self):
        for wrong_commit in (
            COMMIT.replace("@31.preferred_scale", "@30.preferred_scale"),
            COMMIT.replace("283, 1596", "282, 1596"),
            COMMIT.replace(".commit()", ".damage_buffer(0, 0, 399, 283)"),
            COMMIT.replace("wl_surface@12.commit()", "wl_surface@120.commit()"),
            COMMIT.replace(
                "wl_surface@12.set_buffer_scale(1)",
                "wl_surface@12.set_buffer_scale(1)\nwl_surface@12.set_buffer_scale(2)",
            ),
        ):
            with self.subTest(wrong_commit=wrong_commit):
                self.assertIsNone(
                    viewport_commit(SETUP + wrong_commit, len(SETUP), "wl_surface@12")
                )
        self.assertIsNone(
            viewport_commit(SETUP + COMMIT, len(SETUP) + 1, "wl_surface@12")
        )


if __name__ == "__main__":
    unittest.main()
