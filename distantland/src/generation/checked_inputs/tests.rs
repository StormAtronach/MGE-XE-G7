use std::fs;
use std::path::Path;

use crate::generation::startup::{OutputStatusKind, check_output_status};
use crate::generation::{GenerationJob, NullProgressReporter, OutputPaths, generate, take_front_half_invocations};
use crate::test_support::{self, BASELINE_WORLD_V1};

/// A generated world with the note of one check, and the folder of its data files.
fn checked_world(folder: &Path) -> (GenerationJob, std::path::PathBuf, OutputPaths) {
    let fixture = test_support::build_hermetic_fixture(BASELINE_WORLD_V1, &folder.join("inputs")).unwrap();
    let job = test_support::hermetic_generation_job(&fixture, &folder.join("output"));
    generate(&job, &mut NullProgressReporter).unwrap();
    let paths = OutputPaths::new(job.output_root.as_ref().unwrap());
    assert!(!paths.checked_inputs_path.exists());
    assert_eq!(check(&job), (OutputStatusKind::Valid, 1));
    assert!(paths.checked_inputs_path.exists());
    (job, fixture.data_dir.clone(), paths)
}

/// The answer of a check, and how many times it parsed the load order.
fn check(job: &GenerationJob) -> (OutputStatusKind, usize) {
    take_front_half_invocations();
    let status = check_output_status(job).unwrap();
    (status.kind(), take_front_half_invocations())
}

#[test]
fn the_second_check_parses_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let (job, _, _) = checked_world(folder.path());
    assert_eq!(check(&job), (OutputStatusKind::Valid, 0));
    assert_eq!(check(&job), (OutputStatusKind::Valid, 0));
}

/// The date of a file is not its content: a mod manager sets the dates of the plugins.
#[test]
fn a_new_date_of_a_plugin_changes_nothing_and_an_old_date_hides_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let (job, data, _) = checked_world(folder.path());
    let plugin = crate::vfs::resolve_selected_plugins(job.plugins.as_ref().unwrap(), &[data.clone()])
        .unwrap()
        .remove(0);
    let set_date = |date| {
        fs::File::options()
            .write(true)
            .open(&plugin)
            .unwrap()
            .set_modified(date)
            .unwrap()
    };
    let date = fs::metadata(&plugin).unwrap().modified().unwrap();
    set_date(date + std::time::Duration::from_secs(86_400));
    assert_eq!(check(&job), (OutputStatusKind::Valid, 0));

    // One more byte at the end, with the old date.
    let mut bytes = fs::read(&plugin).unwrap();
    bytes.push(0);
    fs::write(&plugin, bytes).unwrap();
    set_date(date);
    assert_eq!(check(&job).1, 1);
}

#[test]
fn a_changed_mesh_and_a_new_asset_lead_to_the_full_check() {
    let folder = tempfile::tempdir().unwrap();
    let (job, data, _) = checked_world(folder.path());
    // A new mesh that nothing uses: checked in full, still current, and noted again.
    fs::write(data.join("Meshes/unused.nif"), b"not used").unwrap();
    assert_eq!(check(&job), (OutputStatusKind::Valid, 1));
    assert_eq!(check(&job), (OutputStatusKind::Valid, 0));

    test_support::edit_fixture_nif_geometry(&data, "Meshes/fixture_alpha.nif", 0, [-24.0, 0.0, 16.0]).unwrap();
    assert_eq!(check(&job), (OutputStatusKind::Stale, 1));
    // A stale answer leaves the note as it was, so it is not taken for current.
    assert_eq!(check(&job), (OutputStatusKind::Stale, 1));
}

#[test]
fn a_changed_texture_leads_to_the_full_check() {
    let folder = tempfile::tempdir().unwrap();
    let (job, _, paths) = checked_world(folder.path());
    let note = fs::read_to_string(&paths.checked_inputs_path).unwrap();
    let vfs = crate::Vfs::load(&crate::vfs::VfsLoadOptions {
        morrowind_ini: job.morrowind_ini.clone(),
        data_dirs: job.data_dirs.clone(),
        plugins: job.plugins.clone(),
    })
    .unwrap();
    let textures: Vec<_> = note
        .lines()
        .filter_map(|line| line.strip_prefix("texture "))
        .filter_map(|line| {
            vfs.resolve_texture(line.split_once(' ').unwrap().1)?
                .source
                .path()
                .map(Path::to_owned)
        })
        .collect();
    assert!(!textures.is_empty(), "{note}");
    for texture in textures {
        let old = fs::read(&texture).unwrap();
        let mut new = old.clone();
        *new.last_mut().unwrap() ^= 1;
        fs::write(&texture, new).unwrap();
        assert_eq!(check(&job).1, 1, "{}", texture.display());
        fs::write(&texture, old).unwrap();
        assert_eq!(check(&job).0, OutputStatusKind::Valid);
    }
}

#[test]
fn a_changed_setting_state_or_note_leads_to_the_full_check() {
    let folder = tempfile::tempdir().unwrap();
    let (job, _, paths) = checked_world(folder.path());
    let mut other = job.clone();
    other.settings.min_static_size += 1.0;
    assert_eq!(check(&other).1, 1);
    assert_eq!(check(&job).0, OutputStatusKind::Valid);

    let note = fs::read_to_string(&paths.checked_inputs_path).unwrap();
    for (from, to) in [
        ("code ", "code 0"),
        ("state ", "state 0"),
        ("checked inputs 1", "checked inputs 0"),
    ] {
        fs::write(&paths.checked_inputs_path, note.replacen(from, to, 1)).unwrap();
        assert_eq!(check(&job), (OutputStatusKind::Valid, 1), "{from}");
        assert_eq!(fs::read_to_string(&paths.checked_inputs_path).unwrap(), note);
    }
    fs::write(&paths.checked_inputs_path, "").unwrap();
    assert_eq!(check(&job), (OutputStatusKind::Valid, 1));
}
