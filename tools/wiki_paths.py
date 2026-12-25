from __future__ import annotations

import os

try:
    from . import wiki_data
except ImportError:
    import wiki_data


def game_layout(locale_path: str) -> tuple[str, str] | None:
    for candidate in (os.path.realpath(locale_path), os.path.abspath(locale_path)):
        streaming_dir, locale_name = os.path.split(os.path.dirname(candidate))
        if (locale_name.lower() == "locale"
                and os.path.basename(streaming_dir).lower() == "streamingassets"):
            return os.path.dirname(streaming_dir), streaming_dir
    return None


def game_data_dir(locale_path: str) -> str | None:
    layout = game_layout(locale_path)
    return layout[0] if layout else None


def default_paths(data_dir: str | None) -> dict:
    if data_dir is None:
        from ba_save import find_game_locale

        default_locale = find_game_locale()
        if not default_locale:
            raise wiki_data.SourceError(
                "no game text found; set BA_LOCALE to your game's en.json, at "
                "<game>/.../StreamingAssets/locale/en.json, or pass --data-dir"
            )
        layout = game_layout(default_locale)
        if layout is None:
            raise wiki_data.SourceError(
                f"{default_locale} is not inside a game install: the wiki reads "
                "helpstructure.json beside the locale folder, so the path has to be "
                "<game>/.../StreamingAssets/locale/en.json. Point BA_LOCALE at the "
                "game's own en.json, or pass --data-dir"
            )
        data_dir, streaming_dir = layout
    else:
        data_dir = os.path.abspath(data_dir)
        if os.path.basename(data_dir).lower() == "streamingassets":
            streaming_dir = data_dir
            data_dir = os.path.dirname(data_dir)
        else:
            streaming_dir = os.path.join(data_dir, "StreamingAssets")
        default_locale = os.path.join(streaming_dir, "locale", "en.json")
    return {
        "data_dir": data_dir,
        "streaming_dir": streaming_dir,
        "locale": default_locale,
        "help_structure": os.path.join(streaming_dir, "helpstructure.json"),
    }


def find_steam_manifest(data_dir: str | None) -> str | None:
    if not data_dir:
        return None
    here, below = os.path.abspath(data_dir), ""
    while True:
        if below.lower() == "common":
            candidate = os.path.join(here, "appmanifest_1331550.acf")
            if os.path.isfile(candidate):
                return candidate
        parent = os.path.dirname(here)
        if parent == here:
            return None
        here, below = parent, os.path.basename(here)


