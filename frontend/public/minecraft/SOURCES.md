# Minecraft display assets

- `steve.png`, `alex.png`: unchanged Java **26.2** client resources, respectively `assets/minecraft/textures/entity/player/wide/steve.png` and `.../slim/alex.png`.
- `26.2/ascii.png`: unchanged `assets/minecraft/textures/font/ascii.png` from that same client. `26.2/ascii-provider.json` contains its bitmap provider from `assets/minecraft/font/include/default.json`.
- The other 16 default player textures in `26.2/{wide,slim}` come from the same client. `DefaultPlayerSkin` selects the model and skin with Java UUID.hashCode and floorMod over the ordered 18 entries.
- Official manifest: <https://piston-meta.mojang.com/mc/game/version_manifest_v2.json>. Client SHA-1: `2dc72797acbc1b63fc16a11c4ac393605f453754`, checked before extraction. Rendering references and constants: `26.2/evidence.json`.
- Reproduction: `python scripts/extract-vanilla26.py path/to/client.jar --check` from `frontend/`. This checks the hash and all preview assets using the Python standard library; the 39 MB client is not shipped with the launcher.
- Minecraft assets belong to Mojang/Microsoft. Used for Minecraft launcher player/skin previews.
- No network request is made for these assets at application runtime.
