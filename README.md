# Big Copilot

A dashboard for your Big Ambitions save: profits, stock, supply chains, staffing and market
demand. It reads `.hsg` files without modifying them.

Checked against game build **3682**. Saves older than **3540** are unsupported: load and save
them in a current game build first. Game updates can change the format.

## Use it in your browser

1. Open [bigcopilot.com](https://bigcopilot.com).
2. Drop a `.hsg` save onto the page, or choose your save folder.
3. Use the save menu to switch characters or pick a particular save.

No installation or game-text file is needed. Saves are processed on your computer and are not
uploaded; the browser downloads a Python runtime on first use. Chrome and Edge can remember and
watch a folder for new saves; Firefox and Safari read a snapshot of the files you picked, and
**Update** picks them again. On a Mac, Chrome and Edge cannot open the game's save folder; choose
one `.hsg` file, drop it on the page, or link to the game. A folder-access prompt may say "upload"; the files are still read
locally.

**Live from the game.** Install the [Big Copilot Link](https://steamcommunity.com/sharedfiles/filedetails/?id=3806322395)
mod from the Steam Workshop, start a game, and choose **Link running game** on the page. The mod
serves the running game's save to your own computer only (`http://127.0.0.1:8322`), and asks in
the game before the board may change anything. While linked, **Download snapshot** saves a
`.bcsave` holding the save and the game's building values, which the file picker and the CLI
open later; it is for Big Copilot, not for loading in the game.

## Find your saves

The file screen shows a copyable path for your system. Choose the `Big Ambitions` folder inside
`SaveGames`; each character has a subfolder, and the board finds the newest save across them.

**Windows**, in the folder picker's **File name** box:

```text
%USERPROFILE%\AppData\LocalLow\Hovgaard Games\Big Ambitions\SaveGames\Big Ambitions
```

**macOS (Steam native)**, in Finder or the picker press **Cmd+Shift+G** and paste:

```text
~/Library/Application Support/com.Hovgaard-Games.Big-Ambitions/SaveGames/Big Ambitions/
```

The game autosaves every five minutes by default.

## Run locally with Python

Python 3.10 or later, no third-party packages. From a clone of this repository:

```sh
python ba_dashboard.py
python3 ba_dashboard.py "$HOME/Library/Application Support/com.Hovgaard-Games.Big-Ambitions/SaveGames/Big Ambitions"
```

The first line uses the default Windows save folder, the only one detected automatically; on
macOS or Linux pass the folder or a `.hsg` file (a quoted `~` is not expanded, so use `$HOME`).
It writes `dashboard.html` to the current folder.

| Option | Purpose |
| --- | --- |
| `--watch` | Serve the board on `127.0.0.1` and rebuild when a new save appears. Stop with Ctrl+C. |
| `--game` | Read the running game through Big Copilot Link (default `http://127.0.0.1:8322`); the bytes are kept as `game-link.hsg` beside the output. |
| `--list` | List saves by character. |
| `-o board.html` | Choose the output file. |
| `--backfill` | Seed trend history from the character's other saves. |
| `--lang de` | Show the game's names in one of its languages; Big Copilot's own words follow where translated, after `python3 build_web.py --assemble`. |
| `--port`, `--interval`, `--no-open` | Server port, seconds between checks, and no browser with `--watch`. |

With the default Windows folder you can name a save or character: `python ba_dashboard.py "Example Co" --watch`.

The script finds the game's `en.json` in the default Steam installations; elsewhere set
`BA_LOCALE` to the `en.json` inside the install
(`<game>/.../StreamingAssets/locale/en.json`). Without the game it uses the English bundled in
`web/py/gametext.json`; the run's `game text:` line says which it used.

Trend history is kept per character in browser storage, or in `market_history.json` beside the
local output; back that file up to keep accumulated trends.

## Host the site yourself

`web/` is static once assembled. From a clone, with no game needed:

```sh
python3 build_web.py --assemble
cd web && python3 -m http.server 8010 --bind 0.0.0.0
```

Folder watching works only on `https://`, `http://localhost` or `http://127.0.0.1`. Your own
server has no community API, so the online count and feature vote stay unavailable. To update,
`git pull`, assemble again and hard-refresh. Self-hosting is not a supported setup.

## Privacy and problems

The hosted site counts dashboard tabs seen in the last ten minutes and lets you vote on
features; no save or company data leaves your computer for either
([Community features](docs/community-features.md)). If a save will not load, use **Report a bug**
on bigcopilot.com: it can attach your save privately, to storage that deletes it after 30 days.
A public [GitHub issue](https://github.com/PeterHartwieg/big-copilot/issues) should carry only the
error text, game build, operating system and browser or Python, never a save file.

## Contributing

Translations need no account: [bigcopilot.com/translate](https://bigcopilot.com/translate/)
([how it works](docs/community-translations.md)). Code changes follow the
[contribution guide](docs/contributing.md) and [AGENTS.md](AGENTS.md); open one focused pull
request per change, with the tests you ran. What the numbers mean, and their limits, is in the
[dashboard reference](docs/dashboard-reference.md).

## Licence

[MIT](LICENSE). Not affiliated with Hovgaard Games.
