"""The display number is not proof that a client can open the X socket."""

import subprocess
import unittest
from unittest.mock import Mock, patch

from gallery_x11_smoke import wait_display


class DisplayReadiness(unittest.TestCase):
    def test_retries_failed_and_stalled_probes_until_connection(self):
        server = Mock()
        server.poll.return_value = None
        env = {"DISPLAY": ":17"}
        argv = ["xdotool", "getdisplaygeometry"]
        with (
            patch("gallery_x11_smoke.time.sleep") as sleep,
            patch("gallery_x11_smoke.time.monotonic", side_effect=[0, 0, 0.1, 2.1]),
            patch(
                "gallery_x11_smoke.subprocess.run",
                side_effect=[
                    subprocess.CompletedProcess(argv, 1),
                    subprocess.TimeoutExpired(argv, 2),
                    subprocess.CompletedProcess(argv, 0),
                ],
            ) as connect,
        ):
            wait_display(server, env)
        self.assertEqual(connect.call_count, 3)
        self.assertEqual(sleep.call_count, 2)
        self.assertEqual(connect.call_args.kwargs["env"], env)

    def test_times_out_without_launching_a_gallery(self):
        server = Mock()
        server.poll.return_value = None
        with (
            patch("gallery_x11_smoke.time.monotonic", side_effect=[0, 5]),
            patch("gallery_x11_smoke.subprocess.run") as connect,
            self.assertRaisesRegex(
                RuntimeError, r"Xvfb :42 never accepted a connection"
            ),
        ):
            wait_display(server, {"DISPLAY": ":42"})
        connect.assert_not_called()

    def test_rejects_an_already_dead_xvfb(self):
        server = Mock()
        server.poll.return_value = 14
        with (
            patch("gallery_x11_smoke.subprocess.run") as connect,
            self.assertRaisesRegex(RuntimeError, "exit status: 14"),
        ):
            wait_display(server, {"DISPLAY": ":7"})
        connect.assert_not_called()


if __name__ == "__main__":
    unittest.main()
