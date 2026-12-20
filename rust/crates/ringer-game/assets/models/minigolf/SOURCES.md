# Mini-golf scenery models

From Kenney's **Minigolf Kit 3.1** (https://kenney.nl/assets/minigolf-kit), CC0 1.0
(`License.txt`). Copied by `scripts/kenney/bake.py`: the OBJ geometry of the models listed
there, and the kit's palette (`Textures/colormap.png`) as `colormap.rgb`, 64x64 raw RGB.

In the game (`src/kit_model.rs`) each vertex takes its colour from the palette, the kit's mint
turf is recoloured to the mini-golf field's greens, and the pixel-art detail texture is laid
over every face.
