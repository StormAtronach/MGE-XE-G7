//! The note of the inputs that the last start check found current (`checked_inputs.txt`).
//!
//! The full check parses every plugin and every mesh to make the fingerprints of the units, which
//! takes gigabytes for some seconds. With the same inputs it has the same answer, so a check that
//! finds the distant land current writes what it read, with the hash of each file. The next check
//! reads the files again, without parsing them, and makes the note once more: the same text is the
//! same answer. Any difference leads to the full check.
//!
//! The note has the content of the files and never their dates: a mod manager sets the dates of the
//! plugins.

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use tracing::{debug, info, warn};

use crate::Vfs;
use crate::generation::identity::ContentIdentityCollector;
use crate::generation::{GenerationJob, OutputPaths};
use crate::statics::OverrideReport;
use crate::statics::ReportLevel;
use crate::statics::metadata::discover_metadata;
use crate::vfs::directory_map::{AssetMap, UNREADABLE};
use crate::vfs::{NormalizedStr, VfsLoadOptions, hash_file, resolve_selected_plugins};

/// The first line of the note. A change of the layout needs a new number.
const FORMAT: &str = "checked inputs 1";

/// The lines of the report of the mesh overrides, which the check writes into the log.
type Report = [(ReportLevel, String)];

fn hex(hash: [u8; 32]) -> String {
    blake3::Hash::from(hash).to_hex().to_string()
}

/// The files that a run reads for itself, in the order of the job.
fn input_files(job: &GenerationJob, vfs: &Vfs) -> Result<Vec<PathBuf>> {
    let mut files = vfs.active_plugins().to_vec();
    files.extend(resolve_selected_plugins(
        job.grass_plugins.as_deref().unwrap_or_default(),
        vfs.data_dirs(),
    )?);
    if job.settings.use_override_list {
        files.extend(job.settings.override_files.iter().cloned());
    }
    if job.settings.use_plugin_metadata {
        files.extend(discover_metadata(vfs.data_dirs(), vfs.active_plugins()));
    }
    Ok(files)
}

/// The text of a note. `state` is the hash of the generation state that the check compared with.
fn note(
    job: &GenerationJob,
    vfs: &Vfs,
    state: [u8; 32],
    files: &[(PathBuf, [u8; 32])],
    meshes: &[(String, [u8; 32])],
    textures: &[(String, [u8; 32])],
    report: &Report,
) -> String {
    // The whole job, and not only what a list of fields names: a new setting is then in it too.
    let mut job = job.clone();
    job.settings.force_rebuild = false;
    let job = blake3::hash(format!("{job:?}").as_bytes());
    let mut text = format!(
        "{FORMAT}\ncode {}\njob {}\nstate {}\nlisting {}\n",
        env!("DISTANTLAND_CODE"),
        job.to_hex(),
        hex(state),
        hex(vfs.listing_digest()),
    );
    for (path, hash) in files {
        let _ = writeln!(text, "file {} {}", hex(*hash), path.display());
    }
    for (kind, assets) in [("mesh", meshes), ("texture", textures)] {
        for (key, hash) in assets {
            let _ = writeln!(text, "{kind} {} {key}", hex(*hash));
        }
    }
    for (level, line) in report {
        let _ = writeln!(text, "report {} {line}", level.name());
    }
    text
}

/// Writes the note of a run that found the distant land current. A note that cannot be written only
/// costs the next start its time.
pub(super) fn write(
    job: &GenerationJob,
    paths: &OutputPaths,
    vfs: &Vfs,
    identities: &ContentIdentityCollector,
    state: [u8; 32],
    report: &Report,
) {
    let written = || -> Result<()> {
        let files: Vec<_> = [
            identities.plugins(),
            identities.grass_plugins(),
            identities.overrides(),
            identities.metadata(),
        ]
        .concat()
        .into_iter()
        .map(|file| (file.path, file.content.hash.0))
        .collect();
        // A file that the run could not read has no identity: such a run leaves no note.
        ensure!(
            files.iter().map(|(path, _)| path).eq(&input_files(job, vfs)?),
            "a file of the load order was not read"
        );
        let reads = |map: &AssetMap| -> Vec<_> { map.reads().into_iter().collect() };
        let text = note(
            job,
            vfs,
            state,
            &files,
            &reads(&vfs.maps.meshes),
            &reads(&vfs.maps.textures),
            report,
        );
        let new = paths.checked_inputs_path.with_extension("new");
        fs::write(&new, text)?;
        fs::rename(&new, &paths.checked_inputs_path)?;
        Ok(())
    };
    if let Err(error) = written() {
        warn!("No note of the checked inputs, so the next start checks everything again: {error:#}");
    }
}

/// The hash of the generation state on disk, for [`write`].
pub(super) fn state_hash(paths: &OutputPaths) -> [u8; 32] {
    hash_file(&paths.generation_state_path)
}

/// Whether the inputs are those of the note of the last check, so that the full check has the same
/// answer: current. It writes the report of the mesh overrides, as the full check does.
pub(super) fn unchanged(job: &GenerationJob, paths: &OutputPaths) -> bool {
    let Ok(old) = fs::read_to_string(&paths.checked_inputs_path) else {
        return false;
    };
    let begin = Instant::now();
    match compare(job, paths, &old) {
        Ok((files, report)) => {
            OverrideReport::write_log(&report);
            info!(
                "Distant land inputs unchanged: {files} files read in {:.2} s",
                begin.elapsed().as_secs_f64()
            );
            true
        }
        Err(difference) => {
            info!("Distant land inputs differ from the last check: {difference:#}");
            false
        }
    }
}

/// The number of files read and the report of the note `old`, or the first difference.
fn compare(job: &GenerationJob, paths: &OutputPaths, old: &str) -> Result<(usize, Vec<(ReportLevel, String)>)> {
    let state = state_hash(paths);
    ensure!(state != UNREADABLE, "the generation state cannot be read");
    // The lines that need no file, first: a new build or a new setting ends here.
    let code = format!("{FORMAT}\ncode {}\n", env!("DISTANTLAND_CODE"));
    ensure!(old.starts_with(&code), "another build made the note");

    let (mut meshes, mut textures, mut report) = (Vec::new(), Vec::new(), Vec::new());
    for line in old.lines() {
        let mut words = line.splitn(3, ' ');
        match (words.next(), words.next(), words.next()) {
            (Some("mesh"), Some(_), Some(key)) => meshes.push(key),
            (Some("texture"), Some(_), Some(key)) => textures.push(key),
            (Some("report"), Some(level), Some(text)) => {
                let level = ReportLevel::from_name(level).context("a line of the report has no level")?;
                report.push((level, text.to_owned()));
            }
            _ => {}
        }
    }

    let vfs = Vfs::load(&VfsLoadOptions {
        morrowind_ini: job.morrowind_ini.clone(),
        data_dirs: job.data_dirs.clone(),
        plugins: job.plugins.clone(),
    })?;
    let files: Vec<_> = input_files(job, &vfs)?
        .into_par_iter()
        .map(|path| {
            let hash = hash_file(&path);
            (path, hash)
        })
        .collect();
    let hashed = |map: &AssetMap, keys: &[&str]| -> Vec<(String, [u8; 32])> {
        keys.par_iter()
            .map(|key| {
                let source = map.get(NormalizedStr::from_normalized(key));
                ((*key).to_owned(), source.map_or(UNREADABLE, |source| vfs.hash_source(source)))
            })
            .collect()
    };
    let meshes = hashed(&vfs.maps.meshes, &meshes);
    let textures = hashed(&vfs.maps.textures, &textures);
    let new = note(job, &vfs, state, &files, &meshes, &textures, &report);
    if new != old {
        let line = new.lines().zip(old.lines()).find(|(new, old)| new != old);
        debug!("the first line that differs: {line:?}");
        anyhow::bail!("{}", line.map_or("the number of files", |(new, _)| new));
    }
    Ok((files.len() + meshes.len() + textures.len(), report))
}

#[cfg(test)]
mod tests;
