//! The layer of the loaded save on the distant land: the objects that a mod hid or added, its
//! lights and smoke, and the ground that it cleared of grass.
//!
//! The files of the distant land are the same for all saves, and nothing here changes them. The Lua
//! module `distantLand` keeps the list of a save in the save itself and sends all of it after each
//! change (`MGE_DistantLandLayerSet`, record [`super::LAYER_ID`]). So a record replaces the one
//! before it, and an empty one takes the layer away.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

/// All changes of a save, as the JSON text of the record has them. Places and turns are those of
/// references in the game.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    #[serde(deserialize_with = "good_ones")]
    pub hide: Vec<HiddenObjects>,
    #[serde(deserialize_with = "good_ones")]
    pub lamps: Vec<HiddenLamp>,
    #[serde(deserialize_with = "good_ones")]
    pub add: Vec<AddedObject>,
    #[serde(deserialize_with = "good_ones")]
    pub lights: Vec<AddedLight>,
    #[serde(deserialize_with = "good_ones")]
    pub smoke: Vec<AddedSmoke>,
    #[serde(deserialize_with = "good_ones")]
    pub grass: Vec<ClearedGrass>,
}

/// The entries that can be read: all mods share the record, so a bad entry of one does not stop the others.
fn good_ones<'de, D: Deserializer<'de>, T: DeserializeOwned>(list: D) -> Result<Vec<T>, D::Error> {
    let entries = Vec::<serde_json::Value>::deserialize(list)?.into_iter();
    Ok(entries
        .filter_map(|entry| {
            let problem = |error| println!("the layer of the save: an entry is left out: {error}");
            serde_json::from_value(entry).map_err(problem).ok()
        })
        .collect())
}

/// The references of a plugin that the distant land no longer shows.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HiddenObjects {
    /// The file name of the plugin, in lower case.
    pub source: String,
    /// The numbers of the references in the plugin.
    pub indexes: Vec<u32>,
}

/// A hidden reference to a light: its lamp and its smoke go too.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HiddenLamp {
    /// The place of the reference in its plugin.
    pub at: [f32; 3],
    /// The id of the light, in the bytes that the game has.
    pub id: Vec<u8>,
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

/// Ground without grass.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum ClearedGrass {
    /// What is under the bounding box of an object, and `clearance` around it, which changes by `variation` from
    /// place to place. Where the object has none of its own, the player's setting counts
    /// (`distant_land.grass.clearance` and `clearance_variation`).
    Object {
        at: [f32; 3],
        turn: [f32; 3],
        scale: f32,
        min: [f32; 3],
        max: [f32; 3],
        #[serde(default)]
        clearance: Option<f32>,
        #[serde(default)]
        variation: Option<f32>,
    },
    Circle {
        at: [f32; 2],
        radius: f32,
    },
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
            self.hide.iter().map(|plugin| plugin.indexes.len()).sum::<usize>(),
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
        let text = r#"{"hide":[{"source":"morrowind.esm","indexes":[42,7]}],"lamps":[{"at":[1,2,3],"id":[97,98]}],
            "add":[{"mesh":"ashfall\\tent.nif","at":[1.5,2,3],"turn":[0,0,1],"scale":1}],
            "lights":[{"at":[1,2,3],"radius":512,"color":[255,150,40]}],"smoke":[],"grass":[{"at":[4,5],"radius":300},
            {"at":[1,2,3],"turn":[0,0,1],"scale":2,"min":[-9,-8,0],"max":[9,8,7]},
            {"at":[1,2,3],"turn":[0,0,1],"scale":2,"min":[-9,-8,0],"max":[9,8,7],"clearance":0},
            {"at":[1,2,3],"turn":[0,0,1],"scale":2,"min":[-9,-8,0],"max":[9,8,7],"variation":0.25}]}"#;
        let layer = Layer::read(&record(3, text)).unwrap();
        assert_eq!(layer.hide[0].indexes, [42, 7]);
        assert_eq!((layer.lamps[0].at, &layer.lamps[0].id[..]), ([1.0, 2.0, 3.0], &b"ab"[..]));
        assert_eq!((layer.add[0].mesh.as_str(), layer.add[0].at[0]), ("ashfall\\tent.nif", 1.5));
        assert_eq!(layer.lights[0].flags, 0);
        let circle = ClearedGrass::Circle {
            at: [4.0, 5.0],
            radius: 300.0,
        };
        let object = |clearance, variation| ClearedGrass::Object {
            at: [1.0, 2.0, 3.0],
            turn: [0.0, 0.0, 1.0],
            scale: 2.0,
            min: [-9.0, -8.0, 0.0],
            max: [9.0, 8.0, 7.0],
            clearance,
            variation,
        };
        assert_eq!(
            layer.grass,
            [circle, object(None, None), object(Some(0.0), None), object(None, Some(0.25))]
        );
    }

    #[test]
    fn a_bad_entry_does_not_stop_the_others() {
        let text = r#"{"grass":[{"at":[4,5],"radius":true},{"at":[4,null],"radius":1},{"at":[6,7],"radius":300}]}"#;
        let layer = Layer::read(&record(3, text)).unwrap();
        assert_eq!(
            layer.grass,
            [ClearedGrass::Circle {
                at: [6.0, 7.0],
                radius: 300.0
            }]
        );
    }

    #[test]
    fn an_empty_text_is_an_empty_layer_and_a_bad_record_is_refused() {
        assert_eq!(Layer::read(&record(3, "")).unwrap(), Layer::default());
        assert_eq!(Layer::read(&record(3, "{}")).unwrap(), Layer::default());
        assert!(Layer::read(&record(2, "{}")).is_err());
        assert!(Layer::read(&record(3, "{\"hide\":1}")).is_err());
        assert!(Layer::read(&record(3, "{}")[..9]).is_err());
        assert!(Layer::read(&[]).is_err());
    }
}
