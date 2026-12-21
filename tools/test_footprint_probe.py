import unittest

from footprint_probe import DURATION, GEOMETRY, STEADY, parse_footprint, qualify, trace_event


def startup():
    return [(0.1, "geometry", GEOMETRY), (0.2, "focus", True), (0.3, "present", True)]


class FootprintProbeTests(unittest.TestCase):
    def test_uses_physical_footprint_not_the_headline(self):
        self.assertEqual(parse_footprint("""
Footprint: 1 B
    phys_footprint: 1245472 B
    phys_footprint_peak: 1300000 B
"""), (1245472, 1300000))
        with self.assertRaises(ValueError):
            parse_footprint("Footprint: 1 B\nphys_footprint: 12 B")

    def test_matches_successful_presents_and_visibility_from_both_apps(self):
        self.assertEqual(trace_event("probe geometry 1600 1200 2"), ("geometry", GEOMETRY))
        self.assertEqual(trace_event("probe present"), ("present", True))
        self.assertEqual(trace_event("cpui: frame drawn=true damaged=12 repaint=true"), ("present", True))
        self.assertIsNone(trace_event("cpui: frame drawn=false damaged=0 repaint=false"))
        self.assertEqual(trace_event("cpui: event Occluded true"), ("occluded", True))
        self.assertEqual(trace_event("probe focus false"), ("focus", False))
        self.assertEqual(trace_event("cpui: event MouseInput"), ("input", True))
        self.assertEqual(trace_event("probe presenter iosurface"), ("presenter", "iosurface"))

    def test_requires_requested_presenter_in_ab(self):
        events = [(0.01, "presenter", "softbuffer")] + startup()
        self.assertEqual(qualify("blank", events, "softbuffer"), ([0] * DURATION, True))
        with self.assertRaisesRegex(ValueError, "expected presenter iosurface"):
            qualify("blank", events, "iosurface")
        with self.assertRaisesRegex(ValueError, r"trace reported \[\]"):
            qualify("blank", startup(), "iosurface")

    def test_idle_and_redraw_are_qualified_separately(self):
        self.assertEqual(qualify("blank", startup()), ([0] * DURATION, True))
        frames = [(STEADY + (n + 0.5) / 60, "present", True) for n in range(60 * DURATION)]
        self.assertEqual(qualify("redraw", startup() + frames), ([60] * DURATION, True))
        with self.assertRaisesRegex(ValueError, "unexpected idle presents"):
            qualify("text", startup() + frames)
        with self.assertRaisesRegex(ValueError, "did not sustain"):
            qualify("redraw", startup() + frames[:-20])

    def test_requires_visible_target_geometry_and_no_input(self):
        for events in (
            startup() + [(3, "occluded", True), (4, "occluded", False)],
            startup() + [(4, "geometry", (800, 600, 1.0)), (5, "geometry", GEOMETRY)],
            [(0.1, "geometry", GEOMETRY), (0.2, "present", True), (2.1, "focus", True)],
            startup() + [(5, "focus", False)],
            startup() + [(1, "input", True)],
        ):
            with self.subTest(events=events), self.assertRaises(ValueError):
                qualify("text", events)

    def test_marks_mixed_scale_startup_without_discarding_qualified_idle(self):
        events = [(0.02, "geometry", (800, 600, 1.0)), (0.03, "present", True)] + startup()
        self.assertEqual(qualify("blank", events), ([0] * DURATION, False))


if __name__ == "__main__":
    unittest.main()
