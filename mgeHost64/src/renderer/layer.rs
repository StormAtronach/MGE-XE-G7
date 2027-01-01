//! The layer of the loaded save on the distant land: the objects that a mod hid or added, its
//! lights and smoke, and the ground that it cleared of grass.
//!
//! The files of the distant land are the same for all saves, and nothing here changes them. The Lua
//! module `distantLand` keeps the list of a save in the save itself and sends all of it after each
//! change (`MGE_DistantLandLayerSet`, record [`super::LAYER_ID`]). So a record replaces the one
//! before it, and an empty one takes the layer away.

use serde::Deserialize;

/// All changes of a save, as the JSON text of the record has them. Places and turns are those of
/// references in the game.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    pub hide: Vec<HiddenObject>,
    pub add: Vec<AddedObject>,
    pub lights: Vec<AddedLight>,
    pub smoke: Vec<AddedSmoke>,
    pub grass: Vec<ClearedGrass>,
}

/// A reference of a plugin that the distant land no longer shows.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HiddenObject {
    /// The file name of the plugin, in lower case.
    pub source: String,
    /// The number of the reference in the plugin.
    pub index: u32,
    /// The place of the reference in the plugin, when it is a light: its lamp and its smoke go too.
    pub light: Option<[f32; 3]>,
}

/// An object that no plugin has. Its mesh must be declared for the generator
/// (`addable_meshes` in the metadata of the mod).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AddedObject {
    pub mesh: String,
    pub at: [f32; 3],
    pub turn: [f32; 3],
    pub scale: f32,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AddedLight {
    pub at: [f32; 3],
    pub radius: f32,
    /// From 0 to 255.
    pub color: [f32; 3],
    /// The flags of a light record (`tes3::esp::LightFlags`).
    #[serde(default)]
    pub flags: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct AddedSmoke {
    pub at: [f32; 3],
    /// 1 for a smoke effect, 0.5 for a fire.
    pub strength: f32,
}

/// A circle on the ground without grass.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct ClearedGrass {
    pub at: [f32; 2],
    pub radius: f32,
}

/// The bytes of a record before its text: the version and the length of the text.
pub const HEAD: usize = 8;

impl Layer {
    /// The layer of a record; an empty text is an empty layer.
    pub fn read(record: &[u8]) -> Result<Layer, String> {
        let word = |at: usize| record.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let (Some(version), Some(length)) = (word(0), word(4)) else {
            return Err(format!("{} bytes are no record", record.len()));
        };
        if version != super::version_of(super::LAYER_ID) {
            return Err(format!("version {version} is not known"));
        }
        let text = record
            .get(HEAD..HEAD.saturating_add(length as usize))
            .ok_or("the text is cut")?;
        if text.is_empty() {
            return Ok(Layer::default());
        }
        serde_json::from_slice(text).map_err(|error| error.to_string())
    }

    /// The line of the log.
    pub fn describe(&self) -> String {
        format!(
            "the layer of the save: {} objects hidden, {} added, {} lights, {} smoke sources, {} places without grass",
            self.hide.len(),
            self.add.len(),
            self.lights.len(),
            self.smoke.len(),
            self.grass.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(version: u32, text: &str) -> Vec<u8> {
        let mut bytes = version.to_le_bytes().to_vec();
        bytes.extend((text.len() as u32).to_le_bytes());
        bytes.extend(text.as_bytes());
        bytes
    }

    #[test]
    fn a_record_holds_the_whole_layer() {
        let text = r#"{"hide":[{"source":"morrowind.esm","index":42},{"source":"a.esp","index":1,"light":[1,2,3]}],
            "add":[{"mesh":"ashfall\\tent.nif","at":[1.5,2,3],"turn":[0,0,1],"scale":1}],
            "lights":[{"at":[1,2,3],"radius":512,"color":[255,150,40]}],"smoke":[],"grass":[{"at":[4,5],"radius":300}]}"#;
        let layer = Layer::read(&record(1, text)).unwrap();
        assert_eq!(layer.hide[0].light, None);
        assert_eq!(layer.hide[1].light, Some([1.0, 2.0, 3.0]));
        assert_eq!((layer.add[0].mesh.as_str(), layer.add[0].at[0]), ("ashfall\\tent.nif", 1.5));
        assert_eq!((layer.lights[0].flags, layer.grass[0].radius), (0, 300.0));
    }

    #[test]
    fn an_empty_text_is_an_empty_layer_and_a_bad_record_is_refused() {
        assert_eq!(Layer::read(&record(1, "")).unwrap(), Layer::default());
        assert_eq!(Layer::read(&record(1, "{}")).unwrap(), Layer::default());
        assert!(Layer::read(&record(2, "{}")).is_err());
        assert!(Layer::read(&record(1, "{\"hide\":1}")).is_err());
        assert!(Layer::read(&record(1, "{}")[..9]).is_err());
        assert!(Layer::read(&[]).is_err());
    }
}
