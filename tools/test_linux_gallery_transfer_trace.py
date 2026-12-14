import unittest

from check_linux_gallery_transfer_trace import check_trace

CLIPBOARD = """
[1] -> wl_data_source@23.offer("application/x-pixelui-selection-42")
[2] -> wl_data_device@8.set_selection(wl_data_source@23, 46)
[3] wl_data_device@8.data_offer(new id wl_data_offer@24)
[4] wl_data_offer@24.offer("application/x-pixelui-selection-42")
[5] wl_data_offer@24.offer("text/plain;charset=utf-8")
[6] wl_data_device@8.selection(wl_data_offer@24)
[7] wl_data_source@23.send("text/plain;charset=utf-8", fd 20)
[8] wl_data_device@8.data_offer(new id wl_data_offer@25)
[9] wl_data_offer@25.offer("text/plain;charset=utf-8")
[10] wl_data_device@8.selection(wl_data_offer@25)
[11] -> wl_data_offer@24.destroy()
[12] -> wl_data_offer@25.receive("text/plain;charset=utf-8", fd 22)
"""
DROP = """
[1] wl_data_device@8.data_offer(new id wl_data_offer@24)
[2] wl_data_offer@24.offer("text/uri-list")
[3] wl_data_device@8.enter(52, wl_surface@9, 10.0, 6.0, wl_data_offer@24)
[4] -> wl_data_offer@24.accept(52, "text/uri-list")
[5] -> wl_data_offer@24.set_actions(1, 1)
[6] wl_data_offer@24.action(1)
[7] wl_data_device@8.drop()
[8] wl_data_device@8.leave()
[9] -> wl_data_offer@24.receive("text/uri-list", fd 21)
[10] -> wl_data_offer@24.finish()
[11] -> wl_data_offer@24.destroy()
"""


class TransferTraceTests(unittest.TestCase):
    def test_own_selection_shortcuts_but_external_selection_reads_the_fd(self):
        self.assertIn(
            "external UTF-8 receive 1", check_trace(CLIPBOARD, clipboard=True)
        )
        bad = CLIPBOARD.replace(
            "[7] wl_data_source",
            '[6.5] -> wl_data_offer@24.receive("text/plain;charset=utf-8", fd 20)\n[7] wl_data_source',
        )
        with self.assertRaisesRegex(
            ValueError, "own clipboard requested through a pipe"
        ):
            check_trace(bad, clipboard=True)

    def test_wrong_serial_or_move_action_cannot_authorize_a_file_copy(self):
        self.assertIn("one URI copy", check_trace(DROP, clipboard=False))
        with self.assertRaisesRegex(ValueError, "wrong enter serial"):
            check_trace(DROP.replace("accept(52", "accept(53"), clipboard=False)
        with self.assertRaisesRegex(ValueError, "not a negotiated copy drop"):
            check_trace(DROP.replace("action(1)", "action(2)"), clipboard=False)

    def test_modern_drop_must_finish_before_destroy(self):
        with self.assertRaisesRegex(ValueError, "destroy before finishing"):
            check_trace(
                DROP.replace("-> wl_data_offer@24.finish()", "ignored"), clipboard=False
            )

    def test_rejected_uri_is_received_and_destroyed_without_finishing(self):
        rejected = DROP.replace("[10] -> wl_data_offer@24.finish()\n", "")
        self.assertIn("without finish", check_trace(rejected, clipboard=False, reject_drop=True))
        with self.assertRaisesRegex(ValueError, "rejected drop reported a successful copy"):
            check_trace(DROP, clipboard=False, reject_drop=True)
        with self.assertRaisesRegex(ValueError, "saw 0"):
            check_trace(rejected.replace(".destroy()", ".ignored()"), clipboard=False, reject_drop=True)
