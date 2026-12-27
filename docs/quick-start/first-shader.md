# Your first shader

In this tutorial you make a post shader. A post shader changes the finished picture of the world, before
the game draws its menus on it. You start with one line of colour and end with a shader that has a slider
and knows how far away things are. You need a text editor and a Morrowind with Numidium.

## 1. Make the file

Go to `Data Files/shaders/XEshaders` and make a text file with the name `my_first.wgsl`. Put this in it:

```wgsl
//! interface: mge-xe-wgsl 1
//! passes: tint
//! category: final

@fragment fn tint(in: Quad) -> @location(0) vec4f {
    let picture = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    return vec4f(picture.rgb * vec3f(1.0, 0.8, 0.6), picture.a);
}
```

The lines that start with `//!` are the header. `passes` names the function that draws, and `category` says
where in the chain the shader runs. The rest is WGSL, the shader language of WebGPU.

The graphics card runs `tint` one time for each pixel. `in.tex` is the place of the pixel, from 0 to 1.
`lastshader` is the picture so far. The function gives back the new colour.

## 2. Turn it on

1. Close the game if it runs, and start `MGEXEgui.exe`.
2. Open the page "Shaders" and find `my_first` in the list "Available shaders".
3. Double-click it. It moves to the list "Active shaders".
4. Start the game and load a save.

The world is now warmer and darker. The menus keep their colours.

If nothing changed, open `mgeXE-shaders.txt` in the Morrowind folder. It has one entry for each shader, with
`ok` or `error`, and the text of the error.

## 3. Change it while the game runs

1. In the game, open the mod configuration menu and choose Numidium.
2. On the page "Effects", turn on "Reload a shader when its file changes".
3. Close the menu and leave the game running.
4. In your editor, change `vec3f(1.0, 0.8, 0.6)` to `vec3f(0.6, 0.8, 1.0)` and save the file.

The game says "shader reloaded." and the world turns blue. If you make a mistake, the game shows the error
with the line in your file. Your shader then does not run until you save a version that works.

## 4. Add a value that you can change

Add a line to the header, after `category`:

```wgsl
//! variables: strength f32 = 0.5
```

Then use it. The renderer makes a function for each variable, so you write `strength()`:

```wgsl
@fragment fn tint(in: Quad) -> @location(0) vec4f {
    let picture = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    let tinted = picture.rgb * vec3f(0.6, 0.8, 1.0);
    return vec4f(mix(picture.rgb, tinted, strength()), picture.a);
}
```

Save the file. On the page "Effects", click "Parameters" in the row of your shader. A window opens with
`strength` in it. Set it to 0 and the picture is normal again. Set it to 1 and the tint is full.

## 5. Use the distance

`depthframe` holds the distance of each pixel in game units. A person is about 130 units tall, and an
exterior cell is 8192 units wide. Tint only what is far away:

```wgsl
@fragment fn tint(in: Quad) -> @location(0) vec4f {
    let picture = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    let depth = textureSampleLevel(depthframe, point_clamp, in.tex, 0.0).r;
    let far = smoothstep(2000.0, 8192.0, depth);
    let tinted = picture.rgb * vec3f(0.6, 0.8, 1.0);
    return vec4f(mix(picture.rgb, tinted, far * strength()), picture.a);
}
```

Save it and walk towards a hill. The blue moves away from you as you come closer.

## What to read next

- The [examples](../examples/README.md) go on from here: fog, places in the world, normals, sun shadows and
  lamps.
- The [shader reference](../shader-mod-reference.md) lists everything that a shader can read.
- The [post shader guide](../../mgeHost64/POST_SHADERS.md) explains each line of the header.
