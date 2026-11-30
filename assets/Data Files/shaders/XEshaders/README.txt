This directory contains post-processing shader mods.


Creating new shaders
--------------------

A shader is a WGSL file in this folder. Its file name is the name of the shader, for example "My Shader.wgsl". MGE XE does not run .fx files.

The file must start with lines such as these. "passes" names the fragment functions of the shader in their order, one for each pass:

//! interface: mge-xe-wgsl 1
//! passes: tint

@fragment fn tint(in: Quad) -> @location(0) vec4f {
    let c = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    return vec4f(c.b, c.g, c.r, 1.0);
}

The first line that does not start with "//!" ends this part. If one of these lines is wrong, the game skips the shader, and the "Set active shaders" window of MGEXEgui shows a warning beside its name. MGEXEgui does not compile the shaders, so a shader without a warning can still fail. While the game runs, the file mgeXE-shaders.txt in the game folder has the result of each shader. MGEXEgui lists only the .wgsl files that are directly in this folder, and not those in a subfolder.

mgeHost64/POST_SHADERS.md in the source code of MGE XE describes all the lines and everything that a shader can read. docs/shader-mod-reference.md there lists in short form what a shader can read.


Shader ordering
---------------

Shaders (since v0.14) are auto-sorted by category when added to the active shader list. This allows adding shaders without having to follow an ordering guide, and also adding shaders at runtime without manual intervention. Existing shaders without a category stay in their assigned place.

The category is specified by name in a "//!" line at the start of the file.

Category example from a bloom shader:
//! category: sensor


The category sort ordering is:
         scene - Additional objects rendered into the scene.
	atmosphere - Atmosphere effects that render over all objects, such as mist.
	      lens - Lens effects such as depth of field.
	    sensor - Sensor effects such as bloom.
	      tone - Tone mapping and color grading.
	     final - Any effects that need to run last.


Tuning relative ordering within a category is also possible with priority_adjust.

An example from a SSAO shader, to avoid applying darkening on top of any other shader:
//! category: scene
//! priority_adjust: -10000

Using these in your shaders is recommended to improve ease of use.


Shader scripting
----------------

Shaders can be loaded at runtime and have their variables modified using MWSE.

See MWSE docs:
https://mwse.github.io/MWSE/apis/mge.shaders/
https://mwse.github.io/MWSE/types/mgeShaderHandle/
