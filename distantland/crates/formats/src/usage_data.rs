//! MGE-XE `usage.data` binary structures and serializers.

use std::fs;
use std::io;
use std::path::Path;

use bstr::BString;
use bytemuck::NoUninit;
use bytes_io::{Load, LoadSave, Reader, Save, Writer};
use glam::Vec3;

/// Visibility-group data source used by MGE-XE `usage.data`.
#[repr(u8)]
#[derive(LoadSave, NoUninit, Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum DataSource {
    /// Group visibility is gated by a journal entry.
    #[default]
    Journal = 1,
    /// Group visibility is gated by a global variable.
    Global = 2,
    /// Group visibility is gated by a unique object state.
    UniqueObject = 3,
}

/// One dynamic-visibility group declaration in `usage.data`.
#[derive(Clone, Debug, PartialEq)]
pub struct DynamicVisGroup {
    /// Source that controls the group.
    pub data_source: DataSource,
    /// Source identifier, stored as a 64-byte padded string.
    pub id: BString,
    /// Half-open enabled ranges for journal/global data sources.
    pub enabled_ranges: Vec<[i32; 2]>,
}

/// One distant reference entry stored in `usage.data`.
#[derive(LoadSave, Clone, Debug, PartialEq)]
pub struct UsageDataReference {
    /// Index into the shard-major logical concatenation of this build's static-mesh shards.
    pub id: u32,
    /// Dynamic-visibility group index, or zero for always-visible statics.
    pub vis_index: u16,
    /// Padding to 4-byte-align the transform that follows on disk.
    pub _padding: u16,
    /// World-space translation.
    pub location: Vec3,
    /// World-space Euler rotation.
    pub rotation: Vec3,
    /// Uniform reference scale.
    pub scale: f32,
}

/// One interior cell section in `usage.data`.
#[derive(Clone, Debug, PartialEq)]
pub struct Interior {
    /// Interior cell name stored as a padded 64-byte string.
    pub name: BString,
    /// References that belong to the interior.
    pub references: Vec<UsageDataReference>,
}

/// The [`ObjectPart::member`] of an object that is a place of its own.
pub const WHOLE_PLACE: u32 = u32::MAX;
/// The [`ObjectPart::node_state`] of a part that is not below a switch node.
pub const NO_NODE: u32 = u32::MAX;

/// Where the geometry of one reference of a plugin is among the exterior places.
///
/// A reference is named by its plugin and its number there, so the name does not depend on the
/// load order. The parts are sorted by both, and then by `look`.
#[repr(C)]
#[derive(LoadSave, Clone, Copy, Debug, PartialEq)]
pub struct ObjectPart {
    /// Index into [`ObjectTable::sources`].
    pub source: u32,
    /// The number of the reference in its plugin.
    pub index: u32,
    /// The number of the place among [`UsageData::exterior`].
    pub place: u32,
    /// [`WHOLE_PLACE`], or for a place of a merged mesh, the number of
    /// the reference among its members: [`ComponentRecord::member`](crate::distant_statics::ComponentRecord::member).
    pub member: u32,
    /// 0 for the mesh of the plugin, or from 1 the number of the pair of `switch_meshes` whose new mesh
    /// this is, among the pairs that the references need. That one is hidden until a mod switches it on.
    pub look: u32,
    /// The state of the switch node in the mesh that shows this part, or [`NO_NODE`].
    pub node_state: u32,
}

/// What an object shows in the place of something else. A mod sets its state while the game runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Switch {
    /// Index into [`ObjectTable::sources`].
    pub source: u32,
    /// The number of the reference in its plugin.
    pub index: u32,
    /// The numbers of the pairs of meshes, one for each state from 1. Empty for a switch node in a
    /// mesh, which has the states of the node.
    pub pairs: Vec<u32>,
    /// The parts that only show in each state. The state 0, which all switches have at the start, is the
    /// mesh of the plugin or the first state of the node.
    pub states: Vec<Vec<ObjectPart>>,
}

/// A mesh that a mod declared for the objects that it adds while the game runs. One with a switch node is
/// there twice: with its own static, and with that of the node in the state 0.
#[derive(Clone, Debug, PartialEq)]
pub struct AddableMesh {
    /// The normalized name of the mesh.
    pub name: BString,
    /// The number of its static, as [`UsageDataReference::id`].
    pub id: u32,
}

/// What a running game needs to change single objects of the distant land.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectTable {
    /// The file names of the plugins, in lower case.
    pub sources: Vec<BString>,
    /// The exterior references that are not grass.
    pub parts: Vec<ObjectPart>,
    /// The meshes that can be added.
    pub meshes: Vec<AddableMesh>,
}

impl ObjectTable {
    /// The parts of the reference `index` of the plugin `source` (in lower case).
    pub fn parts_of(&self, source: &[u8], index: u32) -> &[ObjectPart] {
        let Some(source) = self.sources.iter().position(|name| **name == *source) else {
            return &[];
        };
        let key = (source as u32, index);
        let first = self.parts.partition_point(|part| (part.source, part.index) < key);
        let count = self.parts[first..].partition_point(|part| (part.source, part.index) == key);
        &self.parts[first..first + count]
    }

    /// The switches, in the order of [`UsageData::switches`]. A part can be in two of them: it shows when
    /// both say so.
    pub fn switches(&self) -> Vec<Switch> {
        let mut switches = Vec::new();
        for object in self.parts.chunk_by(|a, b| (a.source, a.index) == (b.source, b.index)) {
            let ObjectPart { source, index, .. } = object[0];
            let mut push = |pairs, states| {
                switches.push(Switch {
                    source,
                    index,
                    pairs,
                    states,
                });
            };
            // The mesh of the plugin comes first, if it has a part of its own.
            let looks = object.chunk_by(|a, b| a.look == b.look).filter(|parts| parts[0].look != 0);
            let pairs: Vec<u32> = looks.clone().map(|parts| parts[0].look).collect();
            if !pairs.is_empty() {
                let of_plugin = object.iter().copied().filter(|part| part.look == 0).collect();
                push(pairs, [of_plugin].into_iter().chain(looks.map(<[_]>::to_vec)).collect());
            }
            for parts in object.chunk_by(|a, b| a.look == b.look) {
                let state_of = |part: &ObjectPart| part.node_state.wrapping_add(1) as usize;
                let count = parts.iter().map(state_of).max().unwrap_or(0);
                let states = (1..=count).map(|state| parts.iter().copied().filter(|part| state_of(part) == state).collect());
                // A node with one state shows it always.
                if count > 1 {
                    push(Vec::new(), states.collect());
                }
            }
        }
        switches
    }
}

fn load_name(stream: &mut Reader<'_>) -> io::Result<BString> {
    let length: u32 = stream.load()?;
    let bytes: Vec<u8> = stream.load_seq(length)?;
    Ok(bytes.into())
}

fn save_name(stream: &mut Writer, name: &[u8]) -> io::Result<()> {
    stream.save(&(name.len() as u32))?;
    stream.save_seq(name)
}

impl Load for ObjectTable {
    fn load(stream: &mut Reader<'_>) -> io::Result<Self> {
        let source_count: u32 = stream.load()?;
        let sources = (0..source_count).map(|_| load_name(stream)).collect::<io::Result<_>>()?;
        let parts = stream.load()?;
        let mesh_count: u32 = stream.load()?;
        let meshes = (0..mesh_count)
            .map(|_| {
                Ok(AddableMesh {
                    name: load_name(stream)?,
                    id: stream.load()?,
                })
            })
            .collect::<io::Result<_>>()?;
        Ok(Self { sources, parts, meshes })
    }
}

impl Save for ObjectTable {
    fn save(&self, stream: &mut Writer) -> io::Result<()> {
        stream.save(&(self.sources.len() as u32))?;
        for name in &self.sources {
            save_name(stream, name)?;
        }
        stream.save(&(self.parts.len() as u32))?;
        stream.save_seq(&self.parts)?;
        stream.save(&(self.meshes.len() as u32))?;
        for mesh in &self.meshes {
            save_name(stream, &mesh.name)?;
            stream.save(&mesh.id)?;
        }
        Ok(())
    }
}

/// Writes [`UsageData::switches`], the last part of the file.
pub fn save_switches(stream: &mut Writer, text: &[u8]) -> io::Result<()> {
    save_name(stream, text)?;
    stream.save(&(text.len() as u32))
}

/// Top-level MGE-XE `usage.data` file container.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageData {
    /// Total static mesh count written at the start of the file.
    pub num_meshes: u32,
    /// Dynamic-visibility group table.
    pub vis_groups: Vec<DynamicVisGroup>,
    /// Exterior references.
    pub exterior: Vec<UsageDataReference>,
    /// Interior references grouped by cell.
    pub interiors: Vec<Interior>,
    /// Minimum static size, after the places.
    pub min_static_size: f32,
    /// Which reference each object is from, and the meshes that can be added.
    pub objects: ObjectTable,
    /// The switches, as JSON for the mods: `{"sources": ["a.esp", ...], "meshes": ["a.nif", ...],
    /// "nodes": [[name, [state, ...]], ...], "switches": [[source, index, x, y, z, [mesh, ...]], ...]}`, in
    /// the order of [`ObjectTable::switches`]. The last value of a switch has the mesh of each state. A
    /// switch node has two values there: the node and the mesh that has it. Sources, meshes and nodes are
    /// numbers in their lists, from 0. `addable` names [`ObjectTable::meshes`], and `missing` the meshes of
    /// pairs that are not in the distant land. The length of the
    /// text is before it and again after it, in the last 4 bytes of the file, so that a mod reads the
    /// text without the rest.
    pub switches: BString,
}

impl Load for DynamicVisGroup {
    fn load(stream: &mut Reader<'_>) -> io::Result<Self> {
        let data_source = stream.load()?;
        let id = stream.load_bytes_padded(64)?.into();
        let num_enabled_ranges: u8 = stream.load()?;
        if num_enabled_ranges > 8 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("usage.data dynamic visibility group has {num_enabled_ranges} enabled ranges, maximum is 8"),
            ));
        }
        let enabled_ranges = stream.load_seq(num_enabled_ranges)?;
        let padding_amount = 8 * (8 - num_enabled_ranges) as u32;
        stream.skip(padding_amount)?;
        Ok(Self {
            data_source,
            id,
            enabled_ranges,
        })
    }
}

impl Save for DynamicVisGroup {
    fn save(&self, stream: &mut Writer) -> io::Result<()> {
        stream.save(&self.data_source)?;
        stream.save_bytes_padded::<64>(self.id.as_ref())?;
        stream.save(&(self.enabled_ranges.len() as u8))?;
        stream.save_seq(&self.enabled_ranges)?;
        for _ in self.enabled_ranges.len()..8 {
            stream.save(&0i64)?;
        }
        Ok(())
    }
}

impl Load for UsageData {
    fn load(stream: &mut Reader<'_>) -> io::Result<Self> {
        let num_meshes = stream.load()?;
        let vis_groups = stream.load()?;
        let exterior = stream.load()?;
        let mut interiors = vec![];
        loop {
            let num_references: u32 = stream.load()?;
            if num_references == 0 {
                break;
            }
            let name = stream.load_bytes_padded(64)?.into();
            let references = stream.load_seq(num_references)?;
            interiors.push(Interior { name, references });
        }
        let min_static_size = stream.load()?;
        let objects = stream.load()?;
        let switches = load_name(stream)?;
        if stream.load::<u32>()? as usize != switches.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "usage.data has a cut list of switches",
            ));
        }
        Ok(Self {
            num_meshes,
            vis_groups,
            exterior,
            interiors,
            min_static_size,
            objects,
            switches,
        })
    }
}

/// Deserializes a complete MGE-XE `usage.data` payload.
///
/// # Errors
///
/// Returns an error if the payload is malformed, truncated, or contains trailing bytes.
pub fn deserialize_usage_data(bytes: &[u8]) -> io::Result<UsageData> {
    let mut reader = Reader::new(bytes);
    let usage_data = reader.load()?;
    let position = usize::try_from(reader.cursor.position())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "usage.data reader position exceeds usize"))?;
    if position != bytes.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("usage.data contains {} unexpected trailing bytes", bytes.len() - position),
        ));
    }
    Ok(usage_data)
}

/// Loads and deserializes an MGE-XE `usage.data` file.
///
/// # Errors
///
/// Returns an I/O error if the file cannot be read or if its contents fail
/// [`deserialize_usage_data`] validation.
pub fn load_usage_data(path: &Path) -> io::Result<UsageData> {
    let file = fs::File::open(path)?;
    // SAFETY: The mapping is read-only and remains alive for the complete decode.
    let bytes = unsafe { memmap2::MmapOptions::new().map(&file)? };
    deserialize_usage_data(&bytes)
}

#[cfg(test)]
mod tests;
