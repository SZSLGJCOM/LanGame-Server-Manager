"""The supported game set pinned by the configuration and acceptance checks."""

from pathlib import Path


CANONICAL_MODULE_IDS = (
    "abioticfactor", "arksurvivalascended", "arksurvivalevolved", "armareforger",
    "astroneer", "barotrauma", "bellwright", "conanexiles", "corekeeper",
    "dontstarve", "enshrouded", "garrysmod", "humanitz", "icarus", "left4dead2",
    "minecraft", "minecraftbedrock", "necesse", "nightingale", "palworld",
    "projectzomboid", "returntomoria", "rimworld", "romestead",
    "runescapedragonwilds", "rust", "satisfactory", "scum", "sevendaystodie",
    "sonsoftheforest", "soulmask", "spaceengineers", "squad", "starrupture",
    "tabletopsimulator", "terraria", "theforest", "theisle", "unturned", "valheim", "vrising", "windrose",
)


def discover_module_ids(modules_dir: Path) -> set[str]:
    return {
        path.parent.name
        for path in modules_dir.glob("*/module.toml")
        if path.is_file() and path.with_name("schema.json").is_file()
    }
