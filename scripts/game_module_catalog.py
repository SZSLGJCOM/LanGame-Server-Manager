"""The supported game set pinned by the configuration and acceptance checks."""

import json
from pathlib import Path


CANONICAL_MODULE_IDS: tuple[str, ...] = tuple(
    json.loads(Path(__file__).with_name("game-module-ids.json").read_text(encoding="utf-8"))
)


def discover_module_ids(modules_dir: Path) -> set[str]:
    return {
        path.parent.name
        for path in modules_dir.glob("*/module.toml")
        if path.is_file() and path.with_name("schema.json").is_file()
    }
