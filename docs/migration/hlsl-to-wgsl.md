# Move a post shader from HLSL to WGSL

MGE XE ran post shaders from `.fx` files in HLSL. Numidium does not read them. It reads a file with the same
name and the ending `.wgsl`. Follow these steps to move one.

## 1. Move the technique into the header

An `.fx` file ends with a technique. Its annotations become lines at the start of the new file.

```hlsl
technique T0 < string MGEinterface = "MGE XE 0"; string category = "final"; int mgeflags = 9; >
{
    pass p0 { PixelShader = compile ps_3_0 blur(); }
    pass p1 { PixelShader = compile ps_3_0 combine(); }
}
```

```wgsl
//! interface: mge-xe-wgsl 1
//! passes: blur, combine
//! category: final
//! mgeflags: 9
```

A pass that needs fewer pixels can draw into a smaller target, which Direct3D 9 did not allow.
`passes: blur /2, combine` draws `blur` at half size.

## 2. Remove what the renderer already declares

Delete the samplers, the matrices and the variables of MGE XE, such as `eyepos` and `sunvec`. A shader reads them
from `u`, and the textures and samplers have fixed names. The
[table in the post shader guide](../../mgeHost64/POST_SHADERS.md#what-a-shader-has) has the new name of each one.

A texture file becomes the header key `texture`, and the shader reads it as `tex1`.

## 3. Move the variables that a mod sets

```hlsl
float strength = 0.5;
float3 colour = float3(1, 0.8, 0.6);
```

```wgsl
//! variables: strength f32 = 0.5, colour vec3 = 1 0.8 0.6
```

Read them with a function: `strength()` and `colour()`. The Lua of the mod stays as it is, if the names stay.

## 4. Translate the functions

| HLSL | WGSL |
| --- | --- |
| `float4 main(float2 tex : TEXCOORD) : COLOR0` | `@fragment fn main_pass(in: Quad) -> @location(0) vec4f` |
| `float`, `float3`, `float4x4` | `f32`, `vec3f`, `mat4x4f` |
| `float x = 1;` | `let x = 1.0;`, or `var x = 1.0;` if it changes |
| `tex2D(s, uv)`, `tex2Dlod(s, float4(uv, 0, 0))` | `textureSampleLevel(lastshader, linear_clamp, uv, 0.0)` |
| `lerp(a, b, t)`, `frac(x)` | `mix(a, b, t)`, `fract(x)` |
| `c ? a : b` | `select(b, a, c)` |
| `clip(v)` | `if v < 0.0 { discard; }` |
| `mview[row][col]` | `mview(row, col)` |

## 5. Look for these differences

- WGSL does not change types by itself. Write `1.0` for a float and `vec3f(0.5)` for a vector.
- A name can be a word of WGSL. `distance`, `length` and `step` are functions, so the variable `distance` is
  read as `distance_()`.
- `pow` with a negative base has no defined result. Multiply instead.
- `textureSample`, `dpdx` and `fwidth` must not be inside a branch that depends on the pixel. Use
  `textureSampleLevel` there.
- `select` works out both sides. It is no way to save time.
- The picture has the lights above 1 only in `hdrframe`. `lastshader` is always from 0 to 1.

## 6. Check it

Start the game and open `mgeXE-shaders.txt` in the Morrowind folder. It has the result of each shader, with the
line numbers of your file. [Errors](../errors.md) explains the messages.

You can keep the `.fx` file beside the new one for players of an older MGE XE.
