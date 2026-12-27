# Facts about Morrowind's engine

What the engine does that a change to the renderer must respect. These facts come from the
pages about the old Direct3D 9 path, which are deleted; the facts are about the game, so they
stay true. The struct layouts and the patches are in [mwbridge.md](mwbridge.md), and the
renderer of today is in [wgpu-renderer.md](wgpu-renderer.md).

Every address is for `Morrowind.exe` FileVersion 1.6.1820 at imagebase `0x400000`.

**[code]**: the present code of this repository or of `nirender-plugin` says or does the same.
**[old page]**: only the old page said it. It was not checked again. Check it in the IDA
database before you build on it.

## 1. The scenes of a frame

The game draws one frame as several BeginScene/EndScene pairs into the back buffer [old page]:

```
scene 0   the sky, then the opaque world (and the alpha meshes with "No Sorter")
[scene k] 2 stencil shadow scenes, when an actor casts a stencil shadow
[scene k] the shadow casters again
[scene k] the sorted alpha meshes
[scene k] depth clear, then the first person weapon / the sun glare
scene N   the interface (more scenes can follow, for example in the race menu)
```

- The game never sets an orthographic projection for the interface [old page].
- The place where the engine flushes its sorted alpha queue is not fixed. With the water shown,
  or with the shadow manager on, the queue stays open after the world scene [code: `Plan` in
  nirender's `host/src/engine/plan.rs`].

## 2. The stencil buffer

| Bits | Who sets them | How it is known |
| --- | --- | --- |
| `0x01`, `0x04`, `0x08`, `0x40` (together `0x4d`) | The game, on the pixels of the player's body outdoors | Test in the game, 2026-10-07: with each of these bits as the count bit, the water was drawn over the body; with each of the other four it was not. The values were not read back |
| a count, 0 to 255 | The game's shadow scenes | The game's code, see below |
| `0xf4` (low byte of the reference 500) | Meshes of mods that draw through a mask: one shape writes 500, other shapes test for it with all bits. The wells of "Water In Wells", the shield of "Darksun's Eclipse" | The meshes |
| `0x02` | The count of the dry spaces of the renderer (`DRY_BIT` in `mgeHost64/src/renderer/water/dry.rs`) | Not a bit of 500, so the count does not change what those meshes test [code] |

What the game does [old page; `draw_bits.rs` of nirender's host names the same overlay as the
only draw of the game with a stencil test that can fail]:

- Only the shadow manager writes the stencil buffer (`init` 0x434260, `render` 0x4352A0). The main
  scene render calls it at 0x41C400, after the world and before the water.
- For each light that casts shadows, it clears the stencil buffer. It draws the shadow volumes
  two times: the faces of one winding add one where the depth test fails, and the faces of the
  other winding take one away. Then it draws a dark quad over the screen where the value is not
  zero. The reference is 0 and the mask has all bits.
- The renderer maps the two actions to the saturating ones (the table at +0x178 of the render
  state: keep, zero, replace, add, take away, invert). So the value is the number of shadow
  volumes that the visible point is in, from 0 to 255.
- Then the game draws the shadow casters again, without a stencil test. This hides the dark quad
  on them, so the body of an actor keeps the count of its own shadow volumes in the buffer.
- Nothing reads the value after the dark quad. The buffer is cleared with the frame, before each
  light, and before the first person scene.
- The other stencil properties that the game makes (the water node, mirrored body parts, the
  view of the collision bounds) are not enabled. They only set which side of a face is drawn.

What follows from this:

- No bit is free by rule: a count of 2 or 3 sets bit `0x02`. So a pass that uses a bit sets it to
  zero first. It does not clear the whole buffer: that takes away the mask of a mod's mesh that
  is tested later in the frame.
- A mesh that writes a reference with bit `0x02` and tests for it after the water loses that bit
  where a dry space is in the scene.

## 3. Lights

### The upload of a light

The engine builds the device's copy of a light only when the revision of the light changes
(`NiDX8LightManager::LightEntry::Update`, 0x6BAB00) [code: `ports/light_manager.rs` of nirender].
Otherwise it only turns the light on and off for each object. So a value that depends on the
camera gets old in that copy: a position relative to the camera, written one time, is wrong after
the camera moves. This is true for each cache of the engine over a value that a change makes
depend on the camera.

### The radius of a light

The game gives each point light an attenuation and, in effect, no range. The renderer gets the
radius back from the attenuation: `MWBridge::pointLightRadius` [code]. The engine has two ways to
make the attenuation:

- `EntityLight::createLightOnReference`, for the light records of the plugins. It uses the
  `[LightAttenuation]` values of `Morrowind.ini`.
- `MobileObject::setLightEffectFalloff`, always `10 / r^2`. It is for the lights of spells and
  projectiles and, through `EntityLight::setupInternalLight`, for each light that an actor carries.

With no constant in the INI file and with a quadratic term, the two have the same shape. Both
start from an integer radius, so the function takes the reading that gives an integer. When both
do (always for a `quadraticValue` of 10), it takes the reading of a light record: a radius that is
too long costs light slots but changes no pixel, and one that is too short makes a lamp smaller.
A radius that cannot be found is 0, and that light does not fade.

### Which objects get a light

- `game_dynamicLightTest` (0x4D2F40) attaches a light to an object only when a bound of its
  geometry is inside the radius that the caller gives. It stores that radius in the specular
  colour of the light, and `DataHandler::updateDynamicLightingForReference` reads it back for a
  later test.
- `MobileObject::updateDynamicLightSource` (0x5616A0) tests the lights of an actor, and a light
  that it carries, again only after the actor moved 64 units. A static never moves, so it keeps
  what it has until its cell loads again.
- The renderer fades a light out between 0.75 R and R, where R is the radius times
  `distant_land.per_pixel_light_fade_radius` (radius at least 16; R at most 8192). An object that
  is attached only at the record radius would get or lose a light that still shows. So
  `MWPatches::patchLightAttachRadius` gives the six calls the radius R + 160
  (`FixedFunctionShader::lightAttachRadius`): two steps of 64 units, for an actor and a light that
  both move, and one frame of fast movement [code]. MWSE does the change when it has the request.
- The wider radius acts only on attachments that are made after it is on.

### How many lights a node takes

`NiNode::PushLocalEffects` gives a node at most 7 local lights (the limit at 0x6C8FF2) [code].
The engine sorts them by the distance less the radius. A light that faded to zero still takes a
slot, so a wider attach radius needs a higher limit. With `distant_land.expanded_light_limit`,
`Deviceless::present` asks MWSE for 48. If MWSE refuses, the limit stays 7.

## 4. The cameras and the field of view

`CameraFov` (`d3d8/cpp/mge/camerafov.{h,cpp}`) gives each camera a rule [code]. A camera that
follows gets the horizontal field of view of MGE XE (`Configuration.ScreenFOV`) and the aspect of
the world camera. Every other camera keeps what the game or a mod gave it. The world, arm and
shadow cameras follow.

- **The shadow camera must follow.** The game draws the actors that it shadows through the shadow
  camera, so its projection must be equal to that of the world camera.
- **Where.** At each Click, where the camera goes to the renderer
  (`NiDX8Renderer::SetCameraData`, 0x6AC620). The plugin calls `Deviceless::sceneBegin` from its
  hook of that function, before the renderer reads the frustum. `MWBridge::SetFOV`, at each
  `Deviceless::present`, writes the same frustum outside a Click, for code that reads it there.
- **The culling planes.** The engine makes them at the last Update of the camera, before the
  Click. When the write changes the frustum, `CameraFov` calls `NiCamera::UpdateWorldData`
  (0x6CC940) to make them again. That function also makes the world transform from the parent
  again, so `CameraFov` writes a line in the log when the camera moved. In the usual case,
  `SetFOV` wrote the frustum before the Update, and nothing is made again.
- **The main view.** `mainView` is true for a view of a camera that follows. Only those views get
  the camera effects and the zoom.
- The game makes its cameras again at a load, so nothing may keep a pointer to one.

## 5. Precision far from the origin

Precision that is lost before a value is in the scene graph cannot be found again. A mod that
writes the position of the camera or of the first person model from Lua (head bobbing, camera
noise, body inertia) stores a float of the size of the world position. At 135 cells from the
origin, its offset falls on a grid of 0.125 units, and the eye or the arms move in those steps.
Camera-relative rendering does not help there. Such a mod needs a limit by distance, or a way to
give MWSE the exact offset apart from the position.

## 6. Skinned meshes

### Four bones for each partition

The engine reads `D3DCAPS8.MaxVertexBlendMatrices`, which is 4, and gives it to
`NiSkinPartition::MakePartitions` (0x6C78F0) two times: as the most bones of a vertex, and as the
most different bones of a whole partition [code: `ensure_skin_partitions` in `ports/draw.rs` of
nirender]. The second use makes the many partitions. Each one has its own buffers, matrices and
draw: hands can have dozens, and the model of a whole body can have more than 200.

In a test of 2,400 frames, 383,543 skinned geometries had 731,025 partitions, 1.9 for each. 99.92%
of the geometries had their partitions already, from the NIF file. So a change of the builder
alone reaches almost no mesh.

### The fault of the partition builder

`NiSkinPartition::MergeBoneSets` (0x6C7590) can lose a bone set that triangles still need
[old page]:

1. It keeps the index of the set that stays after a merge in a stack slot. Then it looks for
   sets that are not needed any more, and removes one by moving the last set into its place
   (0x6C7790). It does not change the kept index.
2. When the set that stays was the last one, the index now points past the end. The test at
   0x6C771A does not know the set any more, compares it with itself, and frees it (0x6C7788).
3. The triangles that need it match no set. The search in `MakeBoneSets` (0x6C77C0) has no
   limit, so it reads past the array.

There are two results, and what is in the memory after the array decides between them:

- An index outside the range is stored. `MakePartitions` leaves those triangles out and still
  returns true. With a limit of 18 bones, `sky\r\xsky_wormmouth_01.nif` `Tri Body 0` had 1,248 of
  its 1,707 triangles.
- The read faults at 0x6C610B. So the crash comes only sometimes; the holes come always.

The limit of the bones has no part in the fault, so the game without mods has it too. With 4
bones the merges are rare, and only a few triangles are lost.

For a change that calls the builder:

- **Count the triangles.** A triangle is in exactly one partition, so the sum of `numTriangles`
  must be equal to the `triangleCount` of the geometry. Do not count vertices: a correct result
  has some of them more than one time.
- **Free the old partitions first.** `MakePartitions` writes `this->partitions` and does not free
  what was there. The builder also sets the count (0x6C77FF) before the array (0x6C7ACA).
- **Do not draw after a failure.** The engine's `DrawSkinnedPrimitive` (0x6ADE70) reads the array
  (0x6ADF1C) also when `MakePartitions` returned false. The port of nirender draws nothing then
  [code]. It does not count the triangles, so the holes of the first result stay.
