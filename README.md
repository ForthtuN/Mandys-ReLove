# Mandy's ReLove

A story-friendly GTA VI mod: Mandy takes Lucia's place, dressed for each scene.

- Mandy's own face, body and facial animation, and her own way to stand, walk and run.
- The game's exercise shows on her body.
- She talks to people, fights and dodges as Lucia does. The voice is still Lucia's: the mod does not change any audio.
- Hairstyles, hair colours and make-up from the salon, the mirror and the story show on Mandy.
- Mandy and Lucia change places: in the story, in their names, in the phone and on the map.
- The outfit each moment of the story calls for: work, formal, sleep, disguises and everyday clothes.
- Scene outfits change without showing the one before, in most cases.

It is based on [Mandy Love](https://github.com/Cosatal/Mandy-love) by Cosatal.

## DISCLAIMER

- This is a free, unofficial fan project. It is not affiliated with, endorsed by or sponsored by Rockstar Games or Take-Two Interactive. Grand Theft Auto and its characters belong to their owners.
- It contains no models, pictures or audio of the game. It has its own code, the numbers that identify pieces and places the game already has, and a few bytes used only to recognise the supported game version.
- It does not include, link to or help to obtain the game. You need your own copy.
- It is for the story mode only. It does not touch online play and gives no advantage over other players.
- The PowerShell scripts in `tools` are optional helpers from the original authors that generated parts of the source. They are not part of the compiled mod, and you do not need to run them.
- It is provided as it is, without warranty. Back up your saves and use it at your own risk.

If you own any of the material and have a concern, please open an issue.

## New in 1.4.1

- Fixed: a compatibility problem with other mods while Lucia is Mandy. Thanks to frankjsl1998 for the report.
- Fixed: dirt from a story scene could stay on Mandy after a shower or a change of clothes, even with the 1.4.0 repair. The save was cleaned, but not what she was wearing. Load your save once, then take a shower. Thanks to iRiddler for the report.

## New in 1.4.0

- Added: Mandy's own animations: standing, walking, running, stairs, heels, moods, wading and sneaking. The switch is Mandy's Animations, on the page Mandy's RL of VISE's menu. Each part, and one of 14 walks, can be set in `protagonist-swap.ini`. Her gestures are still Lucia's.
- Added: the game's exercise shows on Mandy's body as Lucia trains: abs, muscle and a firmer shape. Without training her body does not change. The switch is Training Shows, or `fitness = off` in the settings.
- Added: four more of Mandy's hairstyles in the salon and the mirror, with the game's names: "Curly Bun & Framing", "Straight Side Ponytail", "Wavy High Ponytail" and "Messy Ponytail & Bangs". They are free while Lucia is Mandy, count as long hair and can be chosen whatever hairstyle she wears.
- Added: Mandy's own make-up, "Mandy Default", in the salon and the mirror. The game's "No Makeup" has the same name while Lucia is Mandy.
- Fixed: Mandy's lipstick was missing with Lucia's clothes on. It gives way to make-up that has its own.
- Fixed: in some saves, a hairstyle could not be bought if the menu already marked it as applied. Thanks to nickolasdeluca for the fix.
- Fixed: clothes chosen at the wardrobe could go back to the ones before.
- Fixed: Mandy's skin could show through the waistband of trousers and shorts when she crouched or knelt.
- Fixed: dirt could stay on Mandy after a shower. Saves that already had the problem are repaired when they are loaded.
- Fixed: races and golf showed Lucia's picture. They use Mandy's photo from the phone.

## New in 1.3.5

- Added: two switches on the page Mandy's RL of VISE's menu, Swap Names and Mandy's M on the Map, to keep the game's own names and Lucia's L. They work without restarting the game. The pictures in the phone stay changed, as part of the looks. If you change the file by hand while the game is open, the switches show it after the next start.
- Added: three settings in `protagonist-swap.ini`, the same two and one more. `map_letter = off` keeps Lucia's L on the map. `names = off` keeps the game's own names. `ankle_monitor = off` hides the ankle monitor for the whole game.
- Fixed: Lucia's ankle monitor stayed on after the story had taken it off. It now follows the story, also in saves that already had the problem. Reset Outfit keeps it in the first chapter.
- Fixed: "Mandy Default" could show the picture of another hairstyle in the salon and the mirror. It now uses a picture the game already has, so it no longer needs VISE or the folder `mandys-relove`, which can be deleted.
- Fixed: in the salon, passing over "Mandy Default" could take away a hairstyle you had already chosen.
- Fixed: after removing the mod, Lucia could be invisible except for her eyes, teeth and clothes. See "Removing the mod".

## New in 1.3.3

- Added: Reset Hair and Reset Outfit, on the page Mandy's RL of VISE's menu. They give Mandy her own look back. Needs `mandys-relove-reset.luau` in VISE's `scripts` folder.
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

Only one computer: the Xbox version 1.0.2.1, vodka 0.9.0 and VISE 0.4.0, with an NVIDIA card. On any other game version the mod finds that the code differs and stays off.

## Known limits

- A few small icons of the map can still show Lucia's L, such as the one on her car. The game has no small M for them.
- Spoken lines and their subtitles still say Lucia. Photos the game already has, such as those sent in messages, still show her.
- The small face on the mission card still shows Lucia. The game has no picture of Mandy in that style.
- In races and golf Mandy's picture is round, unlike the others.
- Her skin can still show at some point with a few very tight, low shorts.
- Weight gained in the game has not been tested on her.
- If something goes wrong with Mandy's model, `lucia_body = own` goes back to Lucia's model in Mandy's look, from the next load.

## Install

Back up your saves first. Then copy into the folder of VODKA:

- `mod/mandy-love.asi` into `plugins`.
- `menu/mandys-relove-reset.luau` into `scripts`. It is for the page Mandy's RL; the rest of the mod works without it.

In the zip of the release they are already in `plugins` and `scripts`. The settings are in `protagonist-swap.ini`, written beside it on the first run.

## Removing the mod

Do not just delete the file: your save has Mandy's body in it, and without the mod Lucia would be invisible. If that already happened, put the mod back and follow these steps.

1. Back up your saves.
2. Set `mod = off` in `protagonist-swap.ini`, with the game closed. If the file is not there, start the game once with the mod, close it, and look again.
3. Load your save and play as Lucia. Wait about a minute, then change her clothes at the wardrobe.
4. Open `protagonist-swap.log`, beside the mod, and find the last line with `removal:`. It must say the body is `Lucia's own`. If it does not, change her clothes again and look once more.
5. Save in a new slot, close the game and remove the mod.

Do not go by how she looks: with the mod there she looks right also when a save made then would not be clean. Her hairstyle and make-up go back to Lucia's own.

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

Thanks for the reports, help and suggestions: Ashcrow0, StechnerX, LouislordtoA9, sandersonie-bit, SireRoxas, llamamanguysays, NavishCL, StaticalstarYT, hammadhtareen-arch, EndoStaticYT, minus10intelligence, tmntanno, Guanzhw, nickolasdeluca, mcmax92, manderson1356, Wesker, meisterinno, ghoeress, momen, gqsak, DrDrinks, Zansteria, frankjsl1998 and iRiddler.
