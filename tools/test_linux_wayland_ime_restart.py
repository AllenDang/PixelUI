import unittest

from linux_native_wayland_ime_smoke import late_activation_delivery


class LateActivationDeliveryTest(unittest.TestCase):
    def test_distinguishes_retagged_from_old_client_serials(self):
        for style in ("@", "#"):
            with self.subTest(style=style):
                wire = f"zwp_text_input_v3{style}15"
                prefix = (
                    f"-> manager.get_text_input(new id {wire}, seat)\n"
                    f"-> {wire}.commit()\n"
                    f"-> {wire}.disable()\n-> {wire}.commit()\n"
                    f"-> {wire}.enable()\n-> {wire}.commit()\n"
                )
                late = f'{wire}.commit_string("pixelui-old-activation")\n'
                for tag, description in ((3, "current"), (1, "stale")):
                    self.assertEqual(
                        late_activation_delivery(
                            prefix + late + f"{wire}.done({tag})\n", len(prefix)
                        ),
                        f"Sway delivered late text with {description} v3 done({tag}) after 3 client commits",
                    )

    def test_partial_batch_is_not_confused_with_fresh_done(self):
        trace = (
            'zwp_text_input_v3#15.commit_string("pixelui-old-activation")\n'
            'zwp_text_input_v3#15.commit_string("新界")\n'
            "zwp_text_input_v3#15.done(1)\n"
        )
        self.assertEqual(
            late_activation_delivery(trace, 0),
            "Sway forwarded late text without completing its batch",
        )

    def test_reused_object_counts_only_its_current_generation(self):
        prefix = (
            "-> zwp_text_input_v3@15.commit()\n"
            "-> zwp_text_input_v3@15.destroy()\n"
            "-> manager.get_text_input(new id zwp_text_input_v3@15, seat)\n"
            "-> zwp_text_input_v3@15.commit()\n"
            "-> zwp_text_input_v3@18.commit()\n"
        )
        late = 'zwp_text_input_v3@15.commit_string("pixelui-old-activation")\n'
        self.assertEqual(
            late_activation_delivery(
                prefix + late + "zwp_text_input_v3@15.done(1)\n", len(prefix)
            ),
            "Sway delivered late text with current v3 done(1) after 1 client commits",
        )
        self.assertEqual(
            late_activation_delivery(prefix + late, len(prefix + late)),
            "Sway did not forward late text",
        )


if __name__ == "__main__":
    unittest.main()
