"""Check that staged Cargo consumers only use package pins from the project."""

import tomllib


def check_pins(before: str, after: str, consumer: str) -> None:
    def pins(lock):
        return {
            (entry["name"], entry["version"], entry.get("source"), entry.get("checksum"))
            for entry in tomllib.loads(lock)["package"]
        }

    original = pins(before)
    resolved = pins(after)
    consumer_pin = (consumer, "0.0.0", None, None)
    if consumer_pin not in resolved:
        raise SystemExit(f"missing local consumer package: {consumer}")
    for name, version, _, _ in sorted(resolved - original - {consumer_pin}, key=repr):
        raise SystemExit(f"fixture changed a locked dependency: {name} {version}")
