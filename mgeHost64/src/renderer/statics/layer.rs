//! The layer of the loaded save on the statics and the grass ([`super::super::layer`]).
//!
//! The base of the catalog never goes: an object that is hidden gets the group [`HIDDEN_GROUP`] in
//! place of its own, a tuft of grass near an added object gets a size, and an added object is a place after the places of the files. The long work is on
//! a thread: the GPU buffers with other added places, and the search for the grass on cleared ground. A
//! frame takes its result with the whole layer, and the old layer draws until then. An object in a
//! merged mesh has no place of its own. Its triangles are left out when the mesh is read
//! ([`Ask::without`]), and a mesh that is on the GPU is read again.
//!
//! An object with a switch has places for each of its states: another mesh, or what is below a switch
//! node of its mesh. Those of the other states have the hidden group too. Without a mod, all states are 0.

use super::*;
use distantland::mge_xe::usage_data::WHOLE_PLACE;

use super::grass::GrassPlace;
use super::ground::Clearing;
use crate::renderer::layer::{AddedObject, Layer};

/// The group of a place that the layer hides. `usage.data` has far fewer groups.
pub(super) const HIDDEN_GROUP: u16 = u16::MAX;

/// What a frame had to do for a new layer.
pub(super) const LAYER: &str = "a layer of the save on the distant statics";

/// The members of a merged subset that are left out of its triangles, in ascending order.
pub(super) type Members = Arc<[u32]>;

/// What the layer changed in the catalog, to take it back.
#[derive(Default)]
pub(super) struct Applied {
    /// The hidden places with their own group.
    places: HashMap<u32, u16>,
    /// The sizes of the tufts that are not whole, as in [`GrassPlace::size`].
    grass: HashMap<u32, u8>,
    /// The hidden members of the merged subsets that have some.
    members: HashMap<u32, Members>,
    /// The added objects: their places are in `Catalog::instances` past those of the files.
    add: Vec<AddedObject>,
    /// The ground without the grass of `grass`.
    ground: Vec<Clearing>,
}

/// The places of the added objects, and the meshes that the files do not have.
#[derive(Default)]
pub(super) struct Added {
    places: Vec<Instance>,
    unknown: Vec<String>,
}

/// A thread that does the long work for `layer`.
pub(super) struct Work {
    layer: Layer,
    thread: thread::JoinHandle<Made>,
}

/// What the thread of a [`Work`] makes: each part only when the layer has others than before.
#[derive(Default)]
struct Made {
    places: Option<MadePlaces>,
    cleared: Option<ClearedPlaces>,
}

/// Cleared ground with the tufts that are not whole there.
struct ClearedPlaces {
    ground: Vec<Clearing>,
    sizes: HashMap<u32, u8>,
}

/// The places of the added objects, and the buffers with those of the files before them.
struct MadePlaces {
    added: Added,
    instances: wgpu::Buffer,
    culling: Option<(wgpu::Buffer, cull::PlaceList)>,
}

/// The places with a change that are at most this far apart go to the GPU in one write.
const LARGEST_GAP: u32 = 16;

/// What the new layer changed, for the GPU.
#[derive(Default, Debug, PartialEq)]
pub(super) struct Changes {
    /// The places whose group is another, in ascending order.
    places: Vec<u32>,
    /// The cells with grass that came or went.
    grass_cells: Vec<(i32, i32)>,
}

impl Applied {
    pub(super) fn members_of(&self, subset: u32) -> Members {
        self.members.get(&subset).cloned().unwrap_or_default()
    }
}

/// Gives the places in `hidden` the hidden group and the ones in `before` that are not among them
/// their own group again. Answers the changed ones; `before` is then the new state. `replace` puts a
/// group into a place and answers the one that it had.
fn change_groups(
    hidden: HashSet<u32>,
    before: &mut HashMap<u32, u16>,
    mut replace: impl FnMut(u32, u16) -> u16,
) -> Vec<u32> {
    let mut changed = Vec::new();
    before.retain(|&place, own| {
        let stays = hidden.contains(&place);
        if !stays {
            replace(place, *own);
            changed.push(place);
        }
        stays
    });
    for place in hidden {
        before.entry(place).or_insert_with(|| {
            changed.push(place);
            replace(place, HIDDEN_GROUP)
        });
    }
    changed.sort_unstable();
    changed
}

impl Catalog {
    /// Puts `layer` in the place of the one that `applied` names, with the states of the switches, a byte for each.
    /// `added` has the places of its added objects, and `cleared` the grass that it clears, when they
    /// are others than before.
    fn change_layer(
        &mut self,
        layer: &Layer,
        states: &[u8],
        added: Option<Vec<Instance>>,
        cleared: Option<ClearedPlaces>,
        applied: &mut Applied,
    ) -> Changes {
        let mut changes = Changes::default();

        let (mut places, mut members) = (HashSet::new(), HashMap::<u32, Vec<u32>>::new());
        let objects = &self.objects;
        let hidden_objects = layer.hide.iter().flat_map(|plugin| {
            let indexes = plugin.indexes.iter();
            indexes.flat_map(|&index| objects.parts_of(plugin.source.as_bytes(), index))
        });
        let hidden_looks = self.switches.iter().enumerate().flat_map(|(number, switch)| {
            let state = states.get(number).map_or(0, |digit| usize::from(digit.wrapping_sub(b'0')));
            let states = switch.states.iter().enumerate();
            states.filter(move |&(other, _)| other != state).flat_map(|(_, parts)| parts)
        });
        for part in hidden_objects.chain(hidden_looks) {
            let Some(own) = self.place_instances.get(&part.place).cloned() else {
                continue;
            };
            if part.member == WHOLE_PLACE {
                places.extend(own);
                continue;
            }
            for instance in own {
                let subset = self.instances[instance as usize].subset;
                let components = &self.subsets[subset as usize].components;
                if components.iter().any(|component| component.member == part.member) {
                    members.entry(subset).or_default().push(part.member);
                }
            }
        }
        applied.members = members
            .into_iter()
            .map(|(subset, mut list)| {
                list.sort_unstable();
                list.dedup();
                (subset, list.into())
            })
            .collect();
        let instances = &mut self.instances;
        changes.places = change_groups(places, &mut applied.places, |place, group| {
            core::mem::replace(&mut instances[place as usize].group, group)
        });

        if let Some(cleared) = cleared {
            changes.grass_cells = self.size_grass(cleared.sizes, &mut applied.grass);
            applied.ground = cleared.ground;
        }
        if let Some(added) = added {
            self.put_added(added);
            applied.add = layer.add.clone();
        }
        changes
    }

    /// The tufts of the exterior that are smaller on this ground, or gone.
    fn grass_on(&self, ground: Vec<Clearing>) -> ClearedPlaces {
        let mut sizes = HashMap::new();
        // The cells with grass are few, and a clearing of a mod can have any size.
        let cells = self.worlds.get(&[][..]).into_iter().flat_map(|world| &world.grass_cells);
        for (&cell, grass) in cells {
            let widest = grass.tiles.iter().map(|tile| tile.radius).fold(0.0, f32::max);
            let near: Vec<_> = ground.iter().filter(|clearing| clearing.reaches(cell, widest)).collect();
            if near.is_empty() {
                continue;
            }
            sizes.extend(grass.places.iter().filter_map(|&index| {
                let place = &self.grass[index as usize];
                let sizes = near.iter().map(|clearing| clearing.size(place.position, place.radius));
                // Rounded down, so that the tuft stays out of the object.
                let size = (sizes.fold(1.0, f32::min) * GrassPlace::WHOLE as f32) as u8;
                (size < GrassPlace::WHOLE).then_some((index, size))
            }));
        }
        ClearedPlaces { ground, sizes }
    }

    /// Gives the tufts these sizes in place of the ones in `before`; all others are whole. Answers the
    /// changed cells.
    fn size_grass(&mut self, sizes: HashMap<u32, u8>, before: &mut HashMap<u32, u8>) -> Vec<(i32, i32)> {
        let old = core::mem::replace(before, sizes);
        let whole = old.keys().filter(|place| !before.contains_key(place));
        let whole = whole.map(|&place| (place, GrassPlace::WHOLE));
        let other = before.iter().filter(|(place, size)| old.get(place) != Some(size));
        let mut cells = Vec::new();
        for (place, size) in other.map(|(&place, &size)| (place, size)).chain(whole) {
            let place = &mut self.grass[place as usize];
            place.size = size;
            cells.push(cell_of(&place.position));
        }
        cells.sort_unstable();
        cells.dedup();
        cells
    }

    /// Puts `added` in the place of the added places, which are after those of the files.
    fn put_added(&mut self, added: Vec<Instance>) {
        let first = self.file_instances;
        let cells = &mut self.worlds.entry(Vec::new()).or_default().cells;
        for old in self.instances.drain(first..) {
            let cell = cell_of(&old.center);
            if let Some(places) = cells.get_mut(&cell) {
                places.retain(|&place| (place as usize) < first);
                if places.is_empty() {
                    cells.remove(&cell);
                }
            }
        }
        for (place, new) in (first as u32..).zip(&added) {
            cells.entry(cell_of(&new.center)).or_default().push(place);
        }
        self.instances.extend(added);
    }

    /// The places of the objects of a layer.
    fn added_places(&self, objects: &[AddedObject]) -> Added {
        let mut added = Added::default();
        for object in objects {
            if !self.add_object(object, &mut added.places) {
                added.unknown.push(object.mesh.clone());
            }
        }
        added.unknown.sort_unstable();
        added.unknown.dedup();
        added
    }

    /// Adds the places of an object; false for a mesh that the files do not have.
    fn add_object(&self, object: &AddedObject, places: &mut Vec<Instance>) -> bool {
        let name = distantland::vfs::normalize::normalize_mesh_override_key(&object.mesh);
        // A mesh with a switch node has two entries.
        let mut found = false;
        for mesh in self.objects.meshes.iter().filter(|mesh| *mesh.name == *name.as_bytes()) {
            found |= self.add_static(mesh.id, object, places);
        }
        found
    }

    /// Adds the places of the static `id` at an object; false when it is not among the files or too small.
    fn add_static(&self, id: u32, object: &AddedObject, places: &mut Vec<Instance>) -> bool {
        let Some(&model) = self.statics.get(id as usize) else {
            return false;
        };
        let settings = self.settings;
        if !settings.statics {
            return true;
        }
        let Some(tier) = tier_of(model.kind, model.radius * object.scale, &settings) else {
            return false;
        };
        let world = world_matrix(object.at, object.turn, object.scale);
        for subset in model.first_subset..model.first_subset + model.subset_count {
            let Some(place) = place_of(&model, &self.subsets, subset, &world, object.scale, tier, 0) else {
                continue;
            };
            // The water of a mesh is drawn from a list of its own; a mesh that a mod adds has none.
            if self.subsets[subset as usize].water != 0 {
                continue;
            }
            places.push(place);
        }
        true
    }

    /// The places for `objects` and the GPU buffers with them.
    fn make_places(&self, device: &wgpu::Device, objects: &[AddedObject], culled: bool) -> MadePlaces {
        let added = self.added_places(objects);
        let all = || self.instances[..self.file_instances].iter().chain(&added.places);
        let culling = culled.then(|| {
            let of_files = self.worlds.get(&[][..]).into_iter().flat_map(|world| world.cells.values());
            let of_files = of_files
                .flatten()
                .filter(|&&place| (place as usize) < self.file_instances)
                .map(|&place| (place, self.instances[place as usize].subset));
            let new = (self.file_instances as u32..).zip(added.places.iter().map(|place| place.subset));
            let sorted = by_texture(&self.subsets, of_files.chain(new));
            (
                cull::places_buffer(device, &cull_places(all())),
                cull::PlaceList::new(device, self.pool_textures.len(), &sorted),
            )
        });
        let instances = instance_buffer(device, &self.subsets, all());
        MadePlaces {
            added,
            instances,
            culling,
        }
    }
}

impl Statics {
    /// The layer of the loaded save. It counts from the next frame on, or from the frame with the
    /// catalog.
    pub fn set_layer(&mut self, layer: &Layer) {
        self.layer = layer.clone();
        self.layer_waits = true;
    }

    /// `distant_land.grass.clearance`, in game units, and its `clearance_variation`.
    pub fn set_grass_clearance(&mut self, clearance: (f32, f32)) {
        if self.grass_clearance != clearance {
            self.grass_clearance = clearance;
            self.layer_waits = true;
        }
    }

    /// The states of the switches, a byte for each from `0` on. They count from the next frame on.
    pub fn set_switches(&mut self, states: &[u8]) {
        self.switch_states = states.to_vec();
        self.layer_waits = true;
    }

    /// Puts a new layer into the catalog and on the GPU, or starts the thread for its long work and
    /// takes what the thread made. Once a frame, before the frame draws.
    pub(super) fn apply_layer(&mut self) {
        if let Some(work) = self.layer_work.take() {
            if !self.synchronous && !work.thread.is_finished() {
                self.layer_work = Some(work);
                return;
            }
            match work.thread.join() {
                Ok(made) => self.take_layer(work.layer, made),
                Err(_) => println!("distant statics: the thread for a layer ended without it; the layer before it stays"),
            }
        }
        if !self.layer_waits {
            return;
        }
        // The thread that made the GPU objects can have the catalog for a moment more.
        let Some(catalog) = self.catalog.as_mut().filter(|catalog| Arc::strong_count(catalog) == 1) else {
            return;
        };
        self.layer_waits = false;
        let layer = self.layer.clone();
        let other_places = layer.add != self.layer_applied.add;
        let ground: Vec<_> = layer
            .grass
            .iter()
            .map(|ground| Clearing::new(ground, self.grass_clearance))
            .collect();
        let other_ground = ground != self.layer_applied.ground;
        if !other_places && !other_ground {
            self.take_layer(layer, Made::default());
            return;
        }
        let (Some(gpu), Some(device)) = (self.gpu.as_ref(), self.device.clone()) else {
            return;
        };
        let (catalog, new, culled) = (catalog.clone(), layer.clone(), gpu.culling.is_some());
        let make = move || Made {
            places: other_places.then(|| catalog.make_places(&device, &new.add, culled)),
            cleared: other_ground.then(|| catalog.grass_on(ground)),
        };
        self.layer_work = Some(Work {
            layer,
            thread: thread::spawn(make),
        });
        if self.synchronous {
            self.apply_layer();
        }
    }

    /// Puts `layer` into the catalog and on the GPU, with what the thread made for it.
    fn take_layer(&mut self, layer: Layer, made: Made) {
        let parts = (self.gpu.as_mut(), self.device.as_ref(), self.queue.as_ref());
        let (Some(catalog), (Some(gpu), Some(device), Some(queue))) = (self.catalog.as_mut().and_then(Arc::get_mut), parts)
        else {
            self.layer_waits = true;
            return;
        };
        self.change.get_or_insert(LAYER);
        let mut added = None;
        if let Some(made) = made.places {
            if !made.added.unknown.is_empty() {
                println!(
                    "distant statics: the layer has meshes that the distant land does not have; they are left out: {}",
                    made.added.unknown.join(", ")
                );
            }
            gpu.instances = made.instances;
            if let (Some(culling), Some((places, exterior))) = (gpu.culling.as_mut(), made.culling) {
                culling.set_places(device, places, exterior);
            }
            added = Some(made.added.places);
        }
        let changes = catalog.change_layer(&layer, &self.switch_states, added, made.cleared, &mut self.layer_applied);
        if let Some(culling) = gpu.culling.as_mut() {
            // One write for the places that are close together: all switches can change in one frame.
            for run in changes.places.chunk_by(|place, next| next - place <= LARGEST_GAP) {
                let (first, last) = (run[0], run[run.len() - 1]);
                let places = cull_places(catalog.instances[first as usize..=last as usize].iter());
                culling.write_places(queue, first, &places);
            }
        }
        if let Some(grass) = gpu.grass_gpu.as_mut() {
            grass.cells_changed(&changes.grass_cells);
        }
        // In an interior, the change of the world space asks for them.
        if self.world_set && self.world.is_empty() {
            let added = &catalog.instances[catalog.file_instances..];
            let mut subsets: Vec<u32> = added.iter().map(|place| place.subset).collect();
            subsets.sort_unstable();
            subsets.dedup();
            for subset in subsets {
                if self.may_ask(subset) {
                    self.ask(subset);
                }
            }
        }
        self.ask_changed();
    }

    /// Asks again for the merged subsets on the GPU that were read for another layer. The old one
    /// draws until the new one is there.
    pub(super) fn ask_changed(&mut self) {
        let old: Vec<u32> = self
            .resident
            .iter()
            .filter(|(subset, resident)| {
                resident.without != self.layer_applied.members_of(**subset) && !self.requested.contains(*subset)
            })
            .map(|(&subset, _)| subset)
            .collect();
        for subset in old {
            self.ask(subset);
        }
    }

    /// Asks the reader threads for a subset, without the members that the layer hides.
    pub(super) fn ask(&mut self, subset: u32) {
        let Some(requests) = self.requests.as_ref() else { return };
        let without = self.layer_applied.members_of(subset);
        let _ = requests.send(Ask { subset, without });
        self.requested.insert(subset);
        if let (Some(wait), Some(catalog)) = (self.wait.as_mut(), self.catalog.as_ref()) {
            wait.asked += 1;
            wait.asked_bytes += catalog.subsets[subset as usize].bytes();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::reader_tests::catalog_of_a_missing_shard;
    use super::*;
    use crate::renderer::layer::{ClearedGrass, HiddenObjects};
    use distantland::mge_xe::usage_data::{AddableMesh, NO_NODE, ObjectPart};

    fn instance(subset: u32, x: f32, group: u16) -> Instance {
        Instance {
            subset,
            world: [0.0; 16],
            center: [x, 0.0, 0.0],
            radius: 1.0,
            tier: 0,
            group,
        }
    }

    /// Place 0 is a static of its own in the vis group 2, place 3 a merged mesh of the members 0
    /// and 1, and there are two blades of grass, 100 and 3000 units east of the origin.
    fn catalog() -> Catalog {
        let mut catalog = catalog_of_a_missing_shard();
        let subset = || Arc::into_inner(catalog_of_a_missing_shard().subsets).unwrap().remove(0);
        let mut merged = subset();
        merged.triangle_count = 3;
        merged.components = [(0, 1, 0), (1, 1, 1), (2, 1, 0)]
            .map(|(first_triangle, triangle_count, member)| Component {
                first_triangle,
                triangle_count,
                tier: 0,
                member,
            })
            .to_vec();
        catalog.subsets = Arc::new(vec![subset(), merged]);
        catalog.instances = vec![instance(0, 10.0, 2), instance(1, 20.0, 0)];
        catalog.file_instances = 2;
        catalog.place_instances = HashMap::from([(0, 0..1), (3, 1..2)]);
        catalog.statics = vec![Static {
            kind: 0,
            radius: 50.0,
            center: [0.0; 3],
            first_subset: 0,
            subset_count: 1,
        }];
        let part = |index, place, member| ObjectPart {
            source: 0,
            index,
            place,
            member,
            look: 0,
            node_state: NO_NODE,
        };
        catalog.objects = ObjectTable {
            sources: vec!["a.esp".into()],
            parts: vec![part(1, 0, WHOLE_PLACE), part(5, 3, 0), part(6, 3, 1)],
            meshes: vec![AddableMesh {
                name: "ashfall\\tent.nif".into(),
                id: 0,
            }],
        };
        let mut exterior = World::default();
        exterior.cells.insert((0, 0), vec![0, 1]);
        for (number, x) in [(0, 100.0), (1, 3000.0)] {
            catalog.grass.push(GrassPlace {
                first_subset: 0,
                subset_count: 1,
                position: [x, 0.0, 0.0],
                rotation: [0.0; 3],
                scale: 1.0,
                radius: 10.0,
                group: 0,
                size: GrassPlace::WHOLE,
            });
            exterior.grass_cells.entry((0, 0)).or_default().places.push(number);
        }
        exterior.make_grass_tiles(&catalog.grass);
        catalog.worlds.insert(Vec::new(), exterior);
        catalog
    }

    fn change(catalog: &mut Catalog, layer: &Layer, applied: &mut Applied) -> Changes {
        let added = (layer.add != applied.add).then(|| catalog.added_places(&layer.add).places);
        let ground: Vec<_> = layer.grass.iter().map(|ground| Clearing::new(ground, (0.0, 0.0))).collect();
        let cleared = (ground != applied.ground).then(|| catalog.grass_on(ground));
        catalog.change_layer(layer, b"", added, cleared, applied)
    }

    fn hide(indexes: &[u32]) -> Vec<HiddenObjects> {
        vec![HiddenObjects {
            source: "a.esp".into(),
            indexes: indexes.to_vec(),
        }]
    }

    #[test]
    fn an_object_is_hidden_by_its_place_or_by_its_member() {
        let (mut catalog, mut applied) = (catalog(), Applied::default());
        let layer = Layer {
            hide: hide(&[1, 6, 99]),
            ..Default::default()
        };
        let changes = change(&mut catalog, &layer, &mut applied);
        assert_eq!(changes.places, [0]);
        assert!(hidden(&[], catalog.instances[0].group) && !hidden(&[], catalog.instances[1].group));
        assert_eq!(*applied.members_of(1), [1]);
        assert!(applied.members_of(0).is_empty());

        // The same layer again changes nothing, and an empty one gives the place its own group.
        assert_eq!(change(&mut catalog, &layer, &mut applied), Changes::default());
        let changes = change(&mut catalog, &Layer::default(), &mut applied);
        assert_eq!((changes.places, catalog.instances[0].group), (vec![0], 2));
        assert!(applied.members_of(1).is_empty());
    }

    /// What another state has is hidden. A switch without a state is in state 0, and a hidden object hides
    /// all states.
    #[test]
    fn a_switch_shows_one_of_two_looks() {
        let (mut catalog, mut applied) = (catalog(), Applied::default());
        let part = |place, node_state| ObjectPart {
            source: 0,
            index: 9,
            place,
            member: WHOLE_PLACE,
            look: 0,
            node_state,
        };
        catalog.objects.parts.extend([part(0, 0), part(3, 1)]);
        catalog.switches = catalog.objects.switches();
        let mut shown = |on: &[u8], hide: Vec<HiddenObjects>| {
            let layer = Layer {
                hide,
                ..Default::default()
            };
            catalog.change_layer(&layer, on, None, None, &mut applied);
            [0, 1].map(|at: usize| catalog.instances[at].group)
        };
        assert_eq!(shown(b"", vec![]), [2, HIDDEN_GROUP]);
        assert_eq!(shown(b"1", vec![]), [HIDDEN_GROUP, 0]);
        assert_eq!(shown(b"1", hide(&[9])), [HIDDEN_GROUP; 2]);
        assert_eq!(shown(b"0", vec![]), [2, HIDDEN_GROUP]);
    }

    /// The other mesh of an object in a merged mesh takes the place of its triangles there.
    #[test]
    fn a_switch_takes_an_object_out_of_its_merged_mesh() {
        let (mut catalog, mut applied) = (catalog(), Applied::default());
        catalog.objects.parts.push(ObjectPart {
            source: 0,
            index: 6,
            place: 0,
            member: WHOLE_PLACE,
            look: 1,
            node_state: NO_NODE,
        });
        catalog.switches = catalog.objects.switches();
        for (on, group, members) in [(b"0", HIDDEN_GROUP, vec![]), (b"1", 2, vec![1]), (b"0", HIDDEN_GROUP, vec![])] {
            catalog.change_layer(&Layer::default(), on, None, None, &mut applied);
            assert_eq!(catalog.instances[0].group, group);
            assert_eq!(*applied.members_of(1), *members);
        }
    }

    #[test]
    fn an_added_object_is_a_place_until_the_next_layer() {
        let (mut catalog, mut applied) = (catalog(), Applied::default());
        let object = |mesh: &str| AddedObject {
            mesh: mesh.into(),
            at: [-500.0, 9000.0, 20.0],
            turn: [0.0, 0.0, 1.0],
            scale: 2.0,
        };
        let layer = Layer {
            add: vec![object("Meshes/Ashfall/Tent.NIF"), object("other.nif")],
            ..Default::default()
        };
        assert_eq!(catalog.added_places(&layer.add).unknown, ["other.nif"]);
        for _ in 0..2 {
            change(&mut catalog, &layer, &mut applied);
            assert_eq!(catalog.instances.len(), 3);
            assert_eq!(catalog.worlds[&[][..]].cells[&(-1, 1)], [2]);
            assert_eq!(catalog.instances[2].world[12..15], [-500.0, 9000.0, 20.0]);
        }
        change(&mut catalog, &Layer::default(), &mut applied);
        assert_eq!(catalog.instances.len(), 2);
        assert!(!catalog.worlds[&[][..]].cells.contains_key(&(-1, 1)));
        assert_eq!(change(&mut catalog, &Layer::default(), &mut applied), Changes::default());
    }

    #[test]
    fn grass_goes_from_a_circle_and_comes_back() {
        let (mut catalog, mut applied) = (catalog(), Applied::default());
        let layer = Layer {
            grass: vec![ClearedGrass::Circle {
                at: [-200.0, 0.0],
                radius: 400.0,
            }],
            ..Default::default()
        };
        assert_eq!(change(&mut catalog, &layer, &mut applied).grass_cells, [(0, 0)]);
        assert_eq!([0, 1].map(|at: usize| catalog.grass[at].size), [0, GrassPlace::WHOLE]);
        assert_eq!(change(&mut catalog, &Layer::default(), &mut applied).grass_cells, [(0, 0)]);
        assert_eq!(catalog.grass[0].size, GrassPlace::WHOLE);
    }

    /// The tuft at 100 has a radius of 10. The object ends where the tuft has half of its place.
    #[test]
    fn a_tuft_takes_the_smallest_size_of_the_clearings_around_it() {
        let (mut catalog, mut applied) = (catalog(), Applied::default());
        let object = |end: f32, scale: f32| ClearedGrass::Object {
            at: [0.0; 3],
            turn: [0.0; 3],
            scale,
            min: [-10.0; 3],
            max: [end / scale, 10.0, 10.0],
            clearance: Some(0.0),
            variation: None,
        };
        let mut size = |grass: Vec<ClearedGrass>| {
            let layer = Layer {
                grass,
                ..Default::default()
            };
            let changes = change(&mut catalog, &layer, &mut applied);
            (catalog.grass[0].size, changes.grass_cells.len())
        };
        assert_eq!(size(vec![object(95.0, 1.0)]), (127, 1));
        assert_eq!(size(vec![object(95.0, 1.0), object(92.0, 2.0)]), (127, 0));
        assert_eq!(size(vec![object(92.0, 2.0)]), (204, 1));
        assert_eq!(size(vec![object(92.0, 1.0), object(99.0, 1.0)]), (0, 1));
        assert_eq!(size(vec![object(50.0, 1.0)]), (GrassPlace::WHOLE, 1));
    }

    /// An object of the cell to the west, which the blades of a wide tuft reach.
    #[test]
    fn a_clearing_counts_for_the_grass_of_the_next_cell() {
        let mut catalog = catalog();
        catalog.grass[0].radius = 150.0;
        catalog.worlds.get_mut(&[][..]).unwrap().make_grass_tiles(&catalog.grass);
        let ground = ClearedGrass::Object {
            at: [-20.0, 0.0, 0.0],
            turn: [0.0; 3],
            scale: 1.0,
            min: [-5.0; 3],
            max: [5.0; 3],
            clearance: Some(0.0),
            variation: None,
        };
        let cleared = catalog.grass_on(vec![Clearing::new(&ground, (64.0, 0.5))]);
        // 115 of 150 units are free.
        assert_eq!(cleared.sizes, HashMap::from([(0, 195)]));
    }

    /// The triangles of a hidden member are not among the indexes. A subset with all of its members
    /// hidden has one triangle without an area.
    #[test]
    fn a_merged_subset_is_read_without_its_hidden_members() {
        let folder = std::env::temp_dir().join(format!("mge-xe-layer-test-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("statics")).unwrap();
        let mut bytes = vec![0u8; 3 * VERTEX];
        let mut subsets = Arc::into_inner(catalog().subsets).unwrap();
        subsets[1].index_offset = bytes.len() as u64;
        bytes.extend((1..=3u8).flat_map(|triangle| [triangle; TRIANGLE]));
        std::fs::write(folder.join("statics").join(static_mesh_shard_file_name(7)), bytes).unwrap();
        let read = |without: &[u32]| {
            let ask = Ask {
                subset: 1,
                without: without.into(),
            };
            let arrival = read_subset(&folder, &subsets, &mut HashMap::new(), &ask).unwrap();
            (arrival.faces, arrival.indexes)
        };
        assert_eq!(read(&[]), ([3, 0, 0], [[1; TRIANGLE], [2; TRIANGLE], [3; TRIANGLE]].concat()));
        assert_eq!(read(&[0]), ([1, 0, 0], vec![2; TRIANGLE]));
        assert_eq!(read(&[0, 1]), ([1; 3], vec![0; TRIANGLE]));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
