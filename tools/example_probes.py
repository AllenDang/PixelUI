"""Paths shared by the unpublished example regression consumers."""

from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PROBE_DIR = ROOT / "tools/example-probes"
PROBE_MANIFEST = PROBE_DIR / "Cargo.toml"
PROBE_APPS = PROBE_DIR / "apps"
