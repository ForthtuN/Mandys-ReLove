# Mandy's ReLove

A story-friendly GTA VI mod: Mandy takes Lucia's place, dressed for each scene.

- Mandy's own face, body and facial animation.
- She talks to people, fights and dodges as Lucia does. The voice is still Lucia's: the mod does not change any audio.
- Hairstyles, hair colours and make-up from the salon, the mirror and the story show on Mandy.
- Mandy and Lucia change places: in the story, in their names, in the phone and on the map.
- The outfit each moment of the story calls for: work, formal, sleep, disguises and everyday clothes.
- Scene outfits change without showing the one before, in most cases.

It is based on [Mandy Love](https://github.com/Cosatal/Mandy-love) by Cosatal.

## DISCLAIMER

- This is a free, unofficial fan project. It is not affiliated with, endorsed by or sponsored by Rockstar Games or Take-Two Interactive. Grand Theft Auto and its characters belong to their owners.
- It contains no models or audio of the game. One small picture comes from it, the mannequin shown for "Mandy Default" in the hairstyle lists (`mandys-relove/hair-default.png`); without it the mod works the same. It has its own code, the numbers that identify pieces and places the game already has, and a few bytes used only to recognise the supported game version.
- It does not include, link to or help to obtain the game. You need your own copy.
- It is for the story mode only. It does not touch online play and gives no advantage over other players.
- The PowerShell scripts in `tools` are optional helpers from the original authors that generated parts of the source. They are not part of the compiled mod, and you do not need to run them.
- It is provided as it is, without warranty. Back up your saves and use it at your own risk.

If you own any of the material and have a concern, please open an issue.

## New in 1.3.3

- Added: Reset Hair and Reset Outfit, on the page Mandy's RL of VISE's menu. They give Mandy her own look back. Needs `mandys-relove-reset.luau` and the folder `mandys-relove` in VISE's `scripts` folder.
- Added: Mandy's own hairstyle, "Mandy Default", first in the lists of the salon and the mirror.
- Fixed: make-up picked at the salon or the mirror could stay hidden until another option was chosen.
- Fixed: after looking at about 48 outfits in a shop or the wardrobe, new clothes and make-up stopped working and Mandy went back to her first outfit until the next load. Thanks to tmntanno and Guanzhw for the fixes.

## New in 1.3.0

- Added: Mandy's M on the map. Lucia's markers now show the M instead of the L.
- Fixed: Lucia's portrait showing up instead of Mandy's when you hold right on the D-pad.

## New in 1.2.0

- Added: Mandy and Lucia change names in the game's texts, such as messages and objectives, in the language you play in.
- Added: Mandy and Lucia change contacts in the phone, with their names and pictures.
- Fixed: there are no longer two Mandys in the story. Where Mandy appears as herself, she is now shown as Lucia.
- Fixed: dodging when playing as Mandy.

## New in 1.1.0

- Added: support for hairstyles. The ones from the salon, the mirror and the story now show on Mandy, with their hair colours and make-up.
- Fixed: interactions when playing as Mandy. She can talk to people and fight again.

## What changed from Mandy Love

- Lucia is built from Mandy's model (`lucia_body = theirs`, on by default). `own` goes back to Lucia's model in Mandy's look. It applies at the next load.
- Outfits put on by cutscenes are looked up under Lucia's model. With Mandy's model the game did not find them and dropped the change.
- An outfit the game has already prepared correctly is left as it is. Where one has to be changed, it is made ahead of the scene when possible, so the one before does not show.
- Copies made for scenes wear what Lucia wears at that moment.
- Lucia's skin and hair are never left on Mandy. Mandy's own clothes are not mixed into Lucia's outfits.
- Builds with MinGW as well as MSVC.
- Mandy and Lucia change places (`swap_places = on`, on by default). `off` leaves the story, the names and the phone as the game has them.
- A change of `lucia` in the settings applies at the next load.
- Removed: the key that took her clothes off, and code for other characters and for patching outfit data in memory, which this build did not use. The mod no longer reads the keyboard.

## Tested with

Only one computer: the Xbox version 1.0.2.1, vodka 0.7.3 and VISE 0.4.0, with an NVIDIA card. On any other game version the mod finds that the code differs and stays off.

## Known limits

- Spoken lines and their subtitles still say Lucia. Photos the game already has, such as those sent in messages, still show her.
- The small face on the mission card still shows Lucia. The game has no picture of Mandy in that style.
- If something goes wrong with Mandy's model, `lucia_body = own` goes back to Lucia's model in Mandy's look, from the next load.

## Install

Back up your saves first. Then copy into the folder of VODKA:

- `mod/mandy-love.asi` into `plugins`.
- `menu/mandys-relove-reset.luau` and the folder `menu/mandys-relove` into `scripts`. They are for the page Mandy's RL and the picture of "Mandy Default"; the rest of the mod works without them.

In the zip of the release they are already in `plugins` and `scripts`. The settings are in `protagonist-swap.ini`, written beside it on the first run.

Before removing the mod, set `mod = off`, save and load once.

## Build

`cargo build --release --locked` (Rust; with the GNU toolchain, MinGW-w64 in the PATH). Rename `target/release/protagonist_swap.dll` to `mandy-love.asi`.

## Licence and credits

GPL-3.0-or-later, see `LICENSE`. You may use, change and share it, with the source and these credits kept.

- [Protagonist Swap Mod](https://github.com/Sweet-Victory/protagonist-swap-mod) by Sweet-Victory: the mod this is based on.
- [Mandy Love](https://github.com/Cosatal/Mandy-love) by Cosatal: the Mandy-only version.
- **KLVS and Z-ROX**: the item tables in `src/zrox.rs`, see `NOTICE-Z-ROX.md`.
- [Modmee Character Editor](https://github.com/Modmee/modmee-character-editor): the way clothes are put on another character.
- Darner (TrustNo1 and contributors): the hooks in `src/hook.rs`.
- Menyoo DX12 (joeplenty): the character keys.

Thanks for the reports and feedback: Ashcrow0, StechnerX, LouislordtoA9, sandersonie-bit, SireRoxas and llamamanguysays.
