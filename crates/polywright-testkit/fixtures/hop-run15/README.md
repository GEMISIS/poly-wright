# Hop

Hop is a small 2D pixel-art platformer in Godot 4 for desktop. A frog hero
hops across three short levels built from a 16x16 tile set, dodging beetle
enemies and collecting flies.

## Workflow

Work on Hop runs in this order:

1. **Design characters/tiles** — hero sprite (idle + hop animation),
   enemy sprites, and tile art.
2. **Lay out levels** — a tile map layout for each of the three levels.
3. **Add music/SFX** — a looping chiptune background track per level, plus
   short sound effects for hop, collect, and hit.
4. **Build scenes/scripts** — Godot scenes and GDScript for the player and
   enemies live under `scenes/` and `scripts/`. Art, audio, and level
   content arrive via the project's specialist agents; player/enemy scenes
   and scripts are added by the Godot developer agent into the placeholder
   folders.
5. **Playtest in Godot** — run the game in the editor and iterate.

## Playtesting (how to run)

There are no automated tests and no test/build command — playtesting is
in-editor:

1. Open `project.godot` in Godot 4 (installed at
   `/Applications/Godot.app/Contents/MacOS/Godot`).
2. Press Play (F5). The main scene loads level 1.

## Project structure

- `project.godot` — Godot 4 project config (2D, desktop).
- `scenes/main.tscn` — main scene; loads level 1.
- `scenes/levels/` — level scenes (`level_1.tscn` placeholder for now).
- `scenes/player/` — placeholder for the player (frog hero) scene.
- `scenes/enemies/` — placeholder for enemy (beetle) scenes.
- `scripts/main.gd` — loads level 1 into the main scene.
- `scripts/player/` — placeholder for player GDScript.
- `scripts/enemies/` — placeholder for enemy GDScript.

## Current state

This is a runnable skeleton only. Level 1 is an empty placeholder; levels
2–3, player/enemy scenes and scripts, sprites, tiles, music, and SFX are
not included yet.
