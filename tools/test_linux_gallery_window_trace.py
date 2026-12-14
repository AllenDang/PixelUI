import unittest

from check_linux_gallery_window_trace import check

START = """
[1.0] -> xdg_wm_base@1.get_xdg_surface(new id xdg_surface@2, wl_surface@3)
[2.0] -> xdg_surface@2.get_toplevel(new id xdg_toplevel@4)
[3.0] -> xdg_toplevel@4.set_title("Test, panel")
[4.0] -> xdg_toplevel@4.set_app_id("org.pixelui.gallery")
[5.0] -> wl_surface@3.commit()
[6.0] {Default Queue} xdg_wm_base@1.ping(17)
[7.0] -> xdg_wm_base@1.pong(17)
[8.0] {Default Queue} xdg_surface@2.configure(42)
[9.0] -> xdg_surface@2.ack_configure(42)
[10.0] -> wl_shm_pool@5.create_buffer(new id wl_buffer@6, 0, 400, 200, 1600, 1)
"""
FRAME = """
[11.0] -> wl_surface@3.set_buffer_scale(1)
[12.0] -> wl_surface@3.attach(wl_buffer@6, 0, 0)
[13.0] -> wl_surface@3.damage_buffer(8, 20, 390, 180)
[14.0] -> wl_surface@3.commit()
"""
CLOSE = """
[15.0] {Default Queue} wl_buffer@6.release()
[16.0] -> xdg_toplevel@4.destroy()
[17.0] -> xdg_surface@2.destroy()
[18.0] -> wl_buffer@6.destroy()
[19.0] -> wl_surface@3.destroy()
[20.0] -> xdg_wm_base@1.destroy()
"""


class WindowTraceTests(unittest.TestCase):
    def test_roundtrips_preserve_frame_and_role_order(self):
        self.assertEqual(
            check(START + FRAME + CLOSE),
            dict(acks=1, closes=1, pongs=1, releases=1, submits=1, windows=1),
        )

    def test_configure_needs_matching_ack_even_if_buffer_is_valid(self):
        with self.assertRaisesRegex(ValueError, "outstanding configure"):
            check(START.replace("ack_configure(42)", "ack_configure(43)") + FRAME)
        with self.assertRaisesRegex(ValueError, "before configure ack"):
            check(
                START.replace("-> xdg_surface@2.ack_configure(42)", "ignored") + FRAME
            )

    def test_a_second_commit_cannot_reuse_the_busy_buffer(self):
        with self.assertRaisesRegex(ValueError, "busy SHM buffer"):
            check(START + FRAME + FRAME)

    def test_damage_coordinates_are_buffer_relative(self):
        with self.assertRaisesRegex(ValueError, "outside SHM buffer"):
            check(START + FRAME.replace("390, 180", "393, 180"))

    def test_acknowledgements_and_destructors_belong_to_the_exact_objects(self):
        with self.assertRaisesRegex(ValueError, "server ping"):
            check(START.replace("pong(17)", "pong(19)") + FRAME)
        with self.assertRaisesRegex(ValueError, "before its toplevel"):
            check(
                START + FRAME + CLOSE.replace("-> xdg_toplevel@4.destroy()", "ignored")
            )
