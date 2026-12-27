# Batched static visibility LOD

MGE XE preserves per-object visibility tiers inside generator-merged distant
static batches. The implementation removes triangles that would not have
survived into a farther static band without splitting one batch into several
draw calls.

This is visibility-tier LOD. It removes complete source components according to
MGE XE's Near/Far/VeryFar classification. It does not geometrically simplify
the triangles that remain; any mesh reduction is a separate generation step.

## Why provenance is required

The generator merges many exterior references into one synthetic static to
reduce draw calls. Classifying only that merged static by its large combined
radius makes every member survive too far, especially small alpha-tested
objects such as vegetation.

`XESTAT07` v7 therefore stores component provenance for each merged subset.
Every 16-byte `ComponentRecord` identifies one contiguous source triangle range
and carries the classification inputs that existed before merging:

```text
u32 first_triangle
u32 triangle_count
f32 radius
u8  classification
u8  reserved[3]
```

`radius` is the source model radius multiplied by placement scale. The generator
intentionally does not bake the building multiplier into the file. Components tile their
owning subset's serialized triangle range exactly, without gaps or overlaps.
[distantland-data.md](distantland-data.md) documents the complete container layout.

## Classification and index layout

The helper classifies a component when it reads the shards (`tier_of` in
`mgeHost64/src/renderer/statics.rs`), with the settings `far_static_min_size` and
`very_far_static_min_size`:

- the types near, far and very far of the generator give their named tier;
- a building compares two times its stored radius;
- the other types compare their stored radius;
- a radius at or below the far threshold is Near, at or below the very-far threshold is Far, and
  anything larger is VeryFar.

A change of the thresholds acts at the next load of the distant land, without a new generation.

For a subset with components, the reader copies the triangle ranges into one index list, the very
far tier first:

```text
[very far] [far] [near]
```

It keeps three face counts, one for each level: all, very far + far, and very far only. All
levels share the vertices, and each triangle is there one time. A subset without components keeps
its index order, and its three counts are the full count.

## Selection

For each place in view, the level comes from the distance and the ends of the bands:

```text
range <= near end + radius -> all faces
range <= far end  + radius -> very far + far
otherwise                  -> very far only
```

A level with no faces draws nothing. A place is also left out past the end of its own band or of
the fog.

## Correctness boundaries

- Near rendering is unchanged and uses the complete subset.
- Farther tiers are cumulative, so a VeryFar component is also present in Far
  and Near, and a Far component is also present in Near.
- Bounds describe the complete batch. They
  remain conservative for reduced tiers.
- The helper chooses one face count for an entire merged subset. A spatially large batch
  can therefore retain components longer than independently rendered source
  objects would. It never removes them earlier.
- The generator excludes dynamic-visibility references from merging, and grass uses
  its separate instancing path.

## Format maintenance

- The layout and its checks: `distantland/crates/formats/src/distant_statics.rs`.
- The writer: `distantland/crates/formats/src/static_mesh_writer.rs`.
- The reader and the choice of the level: `mgeHost64/src/renderer/statics.rs` and
  `mgeHost64/src/renderer/statics/cull.rs`.

A change of the component records changes all of them, and needs a new `MGE_DL_VERSION` and a new
generation.
