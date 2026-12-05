//! One sequential, uncompressed recovery copy keeps a large Workshop tree
//! durable without flushing a separate file for each asset.
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Write};
use std::path::Path;

use zip::read::ZipFile;
use zip::write::{SimpleFileOptions, StreamWriter};
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::files::{self, Entry};
use super::progress::Progress;
use crate::steam_depot::{check_plain, invalid, open_read, relative};

pub(super) struct ArchiveWriter(ZipWriter<StreamWriter<BufWriter<File>>>);

impl ArchiveWriter {
    pub(super) fn new(path: &Path) -> io::Result<Self> {
        check_plain(
            path.parent()
                .ok_or_else(|| invalid("archive has no parent"))?,
            true,
        )?;
        let output = BufWriter::with_capacity(256 * 1024, File::create_new(path)?);
        // Data descriptors let the writer finish a member without seeking back
        // to its local header and flushing the buffer for each small file.
        Ok(Self(ZipWriter::new_stream(output)))
    }

    pub(super) fn add_file(
        &mut self,
        key: &str,
        input: &mut File,
        length: u64,
        check: &mut dyn FnMut() -> io::Result<()>,
        progress: &mut Progress,
    ) -> io::Result<(u64, String)> {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(length >= u64::from(u32::MAX));
        self.0.start_file(key, options)?;
        files::copy_and_hash(input, &mut self.0, length, check, progress)
    }

    pub(super) fn finish(self) -> io::Result<()> {
        let mut output = self.0.finish()?.into_inner();
        output.flush()?;
        output.get_ref().sync_all()
    }
}

pub(super) struct ArchiveReader(ZipArchive<BufReader<File>>);

impl ArchiveReader {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let input = open_read(path)?;
        if files::file_identity(&input, false)? != files::identity(path, false)? {
            return Err(invalid("recovery archive changed while opening it"));
        }
        let archive = ZipArchive::new(BufReader::new(input))?;
        if archive.has_duplicate_names() {
            return Err(invalid("duplicate file in recovery archive"));
        }
        Ok(Self(archive))
    }

    pub(super) fn verify(
        &mut self,
        entries: &[Entry],
        check: &mut dyn FnMut() -> io::Result<()>,
        progress: &mut Progress,
    ) -> io::Result<()> {
        let mut inventory = HashMap::with_capacity(entries.len());
        let mut files = 0;
        for entry in entries {
            check()?;
            if relative(&entry.path)? != entry.path
                || inventory.insert(entry.path.as_bytes(), entry).is_some()
            {
                return Err(invalid("invalid or duplicate path in recovery inventory"));
            }
            files += usize::from(!entry.directory);
        }
        if self.0.len() != files {
            return Err(invalid(
                "recovery archive file count differs from inventory",
            ));
        }
        // Walk the writer's physical order. The path-sorted inventory can be
        // in an entirely different order from a recursive directory walk.
        for index in 0..self.0.len() {
            check()?;
            let mut member = self.0.by_index(index)?;
            let entry = inventory
                .get(member.name_raw())
                .ok_or_else(|| invalid("unexpected file in recovery archive"))?;
            read_verified(&mut member, entry, &mut io::sink(), check, progress)?;
            progress.advance(0, 1);
        }
        Ok(())
    }

    pub(super) fn restore_file(
        &mut self,
        entry: &Entry,
        stage: &Path,
        modified: std::time::SystemTime,
        progress: &mut Progress,
    ) -> io::Result<()> {
        let mut member = self.0.by_name_raw(entry.path.as_bytes())?;
        check_plain(
            stage
                .parent()
                .ok_or_else(|| invalid("restore target has no parent"))?,
            true,
        )?;
        let mut output = File::create_new(stage)?;
        read_verified(&mut member, entry, &mut output, &mut || Ok(()), progress)?;
        output.set_times(std::fs::FileTimes::new().set_modified(modified))?;
        output.sync_all()?;
        drop(output);
        let (length, digest) = files::fingerprint(stage, &mut || Ok(()), progress)?;
        if length != entry.bytes || digest != entry.sha256 {
            return Err(invalid(format!(
                "restored file checksum mismatch: {}",
                entry.path
            )));
        }
        Ok(())
    }
}

fn read_verified(
    member: &mut ZipFile<'_, BufReader<File>>,
    entry: &Entry,
    output: &mut impl Write,
    check: &mut dyn FnMut() -> io::Result<()>,
    progress: &mut Progress,
) -> io::Result<()> {
    if entry.directory
        || !member.is_file()
        || member
            .unix_mode()
            .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
        || member.encrypted()
        || member.compression() != CompressionMethod::Stored
        || member.size() != entry.bytes
        || member.compressed_size() != entry.bytes
    {
        return Err(invalid(format!(
            "unexpected recovery member metadata: {}",
            entry.path
        )));
    }
    // A full read through ZipFile also checks its CRC32 on the final EOF.
    let (_, digest) = files::copy_and_hash(member, output, entry.bytes, check, progress)?;
    if digest != entry.sha256 {
        return Err(invalid(format!(
            "recovery member checksum mismatch: {}",
            entry.path
        )));
    }
    Ok(())
}
