// Custom filesystem for FroggeOS. (See FILESYSTEM.md)

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use crate::{BlockDevice, SECTOR_SIZE};

pub const ENTRY_SIZE: usize = 64;
pub const NAME_SIZE: usize = 32;

// Flag bit set in a directory's entry.
pub const DIRECTORY: u32 = 1 << 0;

// A block is one sector.
pub const BLOCK_SIZE: usize = SECTOR_SIZE;

// The byte string starting every superblock.
pub const MAGIC: [u8; 8] = *b"LILYPAD!";
pub const VERSION: u32 = 1;

// How many blocks covered by one block of the bitmap.
pub const BITS_PER_BLOCK: u32 = BLOCK_SIZE as u32 * 8;

// When a file last changed. (In local time)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Time {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

// A file or directory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    name: [u8; NAME_SIZE],
    pub flags: u32,
    pub first: u32,     // The first block
    pub size: u64,      // in bytes
    pub time: Time,
}

impl Entry {
    // Creates an entry named `name`.
    pub fn new(name: &str, flags: u32, first: u32, size: u64, time: Time) -> Result<Entry, &'static str> {
        if !valid_name(name) {
            return Err("a name is 1 to 32 printable ASCII characters, without spaces or '/'");
        }
        let mut padded = [0; NAME_SIZE];
        padded[..name.len()].copy_from_slice(name.as_bytes());
        Ok(Entry { name: padded, flags, first, size, time })
    }

    // The root directory's entry.
    pub fn root(time: Time) -> Entry {
        let mut name = [0; NAME_SIZE];
        name[0] = b'/';
        Entry { name, flags: DIRECTORY, first: 0, size: 0, time }
    }

    // The entry's name without any padding zeros.
    pub fn name(&self) -> &str {
        let length = self.name.iter().position(|&byte| byte == 0).unwrap_or(NAME_SIZE);
        str::from_utf8(&self.name[..length]).unwrap_or("?")
    }

    // Case-insensitively compares this entry's name.
    pub fn is_named(&self, name: &str) -> bool {
        self.name().eq_ignore_ascii_case(name)
    }

    pub fn is_directory(&self) -> bool {
        self.flags & DIRECTORY != 0
    }

    // The entry as stored by the disk.
    pub fn to_bytes(&self) -> [u8; ENTRY_SIZE] {
        let time = self.time;
        let mut bytes = [0; ENTRY_SIZE];
        bytes[0..32].copy_from_slice(&self.name);
        bytes[32..36].copy_from_slice(&self.flags.to_le_bytes());
        bytes[36..40].copy_from_slice(&self.first.to_le_bytes());
        bytes[40..48].copy_from_slice(&self.size.to_le_bytes());
        bytes[48..50].copy_from_slice(&time.year.to_le_bytes());
        bytes[50..55].copy_from_slice(&[time.month, time.day, time.hour, time.minute, time.second]);
        bytes
    }

    // The Entry stored in `bytes`.
    pub fn from_bytes(bytes: &[u8; ENTRY_SIZE]) -> Option<Entry> {
        if bytes[0] == 0 {
            return None;
        }
        Some(Entry {
            name: bytes[0..32].try_into().unwrap(),
            flags: u32_at(bytes, 32),
            first: u32_at(bytes, 36),
            size: u64::from_le_bytes(bytes[40..48].try_into().unwrap()),
            time: Time {
                year: u16::from_le_bytes([bytes[48], bytes[49]]),
                month: bytes[50],
                day: bytes[51],
                hour: bytes[52],
                minute: bytes[53],
                second: bytes[54],
            },
        })
    }
}

// Whether `name` follows the filesystem's naming convention rules.
pub fn valid_name(name: &str) -> bool {
    (1..=NAME_SIZE).contains(&name.len())
        && name.bytes().all(|byte| byte.is_ascii_graphic() && byte != b'/')
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Superblock {
    pub blocks: u32,        // all blocks in the filesystem,
    pub bitmap_start: u32,
    pub bitmap_blocks: u32,
    pub root: Entry,
}

impl Superblock {
    pub fn to_bytes(&self) -> [u8; BLOCK_SIZE] {
        let mut bytes = [0; BLOCK_SIZE ];
        bytes[0..8].copy_from_slice(&MAGIC);
        bytes[8..12].copy_from_slice(&VERSION.to_le_bytes());
        bytes[12..16].copy_from_slice(&(BLOCK_SIZE as u32).to_le_bytes());
        bytes[16..20].copy_from_slice(&self.blocks.to_le_bytes());
        bytes[20..24].copy_from_slice(&self.bitmap_start.to_le_bytes());
        bytes[24..28].copy_from_slice(&self.bitmap_blocks.to_le_bytes());
        bytes[32..96].copy_from_slice(&self.root.to_bytes());
        bytes
    }

    pub fn from_bytes(bytes: &[u8; BLOCK_SIZE]) -> Result<Superblock, &'static str> {
        if bytes[0..8] != MAGIC {
            return Err("the disk isn't formatted with LilyPad")
        }
        if u32_at(bytes, 8) != VERSION || u32_at(bytes, 12) != BLOCK_SIZE as u32 {
            return Err("this LilyPad version isn't supported :(")
        }
        let root = Entry::from_bytes(bytes[32..96].try_into().unwrap());
        Ok(Superblock {
            blocks: u32_at(bytes, 16),
            bitmap_start: u32_at(bytes, 20),
            bitmap_blocks: u32_at(bytes, 24),
            root: root.ok_or("the superblock has no root directory")?,
        })
    }
}

pub struct Bitmap {
    bytes: Vec<u8>,
}

impl Bitmap {
    pub fn new(blocks: u32) -> Bitmap {
        let size = blocks.div_ceil(BITS_PER_BLOCK) as usize * BLOCK_SIZE;
        let mut bitmap = Bitmap { bytes: vec![0; size] };
        for block in blocks as usize..size * 8 {
            bitmap.mark_used(block as u32);
        }
        bitmap
    }

    // How many blocks the bitmap takes on the disk.
    pub fn blocks(&self) -> u32 {
        (self.bytes.len() / BLOCK_SIZE) as u32
    }

    pub fn is_used(&self, block: u32) -> bool {
        self.bytes[block as usize / 8] & (1 << (block % 8)) != 0
    }

    pub fn mark_used(&mut self, block: u32) {
        self.bytes[block as usize / 8] |= 1 << (block % 8);
    }

    pub fn mark_free(&mut self, block: u32) {
        self.bytes[block as usize / 8] &= !(1 << (block % 8));
    }

    // Locates the first run of `count` free blocks in `start..end`, if any.
    pub fn find_free(&self, count: u32, start: u32, end: u32) -> Option<u32> {
        let mut run = 0;
        for block in start..end {
            if self.is_used(block) {
                run = 0;
            } else {
                run += 1;
                if run == count {
                    return Some(block + 1 - count);
                }
            }
        }
        None
    }

    // Writes the bitmap to `disk`, starting at block `start`.
    pub fn write(&self, disk: &mut dyn BlockDevice, start: u32) -> Result<(), &'static str> {
        for (i, chunk) in self.bytes.chunks_exact(BLOCK_SIZE).enumerate() {
            disk.write(start as u64 + i as u64, chunk.try_into().unwrap())?;
        }
        Ok(())
    }

    // Reads a bitmap from `disk` for `blocks blocks, beginning at `start`.
    pub fn read(disk: &mut dyn BlockDevice, start: u32, blocks: u32) -> Result<Bitmap, &'static str> {
        let mut bitmap = Bitmap::new(blocks);
        for (i, chunk) in bitmap.bytes.chunks_exact_mut(BLOCK_SIZE).enumerate() {
            disk.read(start as u64 + i as u64, chunk.try_into().unwrap())?;
        }
        Ok(bitmap)
    }
}

// Builds a new LilyPad on all of a disk.
pub struct Packer<'a> {
    disk: &'a mut dyn BlockDevice,
    blocks: u32,
    bitmap: Bitmap,
    next: u32       // the first block with no file yet
}

impl<'a> Packer<'a> {
    pub fn new(disk: &'a mut dyn BlockDevice) -> Result<Packer<'a>, &'static str> {
        let blocks = u32::try_from(disk.sectors()).map_err(|_| "the disk is too big for the LilyPad filesystem")?;
        let mut bitmap = Bitmap::new(blocks);
        let next = 1 + bitmap.blocks();
        if next > blocks {
            return Err("the disk is too small for the LilyPad filesystem");
        }
        for block in 0..next {
            bitmap.mark_used(block);
        }
        Ok(Packer { disk, blocks, bitmap, next })
    }

    // Writes a file's contents to the next free block(s), returning the first.
    pub fn add(&mut self, contents: &[u8]) -> Result<u32, &'static str> {
        if contents.is_empty() {
            return Ok(0);
        }
        if contents.len().div_ceil(BLOCK_SIZE) > (self.blocks - self.next) as usize {
            return Err("LilyPad is full");
        }
        let first = self.next;
        for chunk in contents.chunks(BLOCK_SIZE) {
            let mut block = [0; BLOCK_SIZE];
            block[..chunk.len()].copy_from_slice(chunk);
            self.disk.write(self.next as u64, &block)?;
            self.bitmap.mark_used(self.next);
            self.next += 1;
        }
        Ok(first)
    }

    // Writes the bitmap, a superblock containing `root`, then flushes.
    pub fn finish(self, root: Entry) -> Result<(), &'static str> {
        let superblock = Superblock { blocks: self.blocks, bitmap_start: 1, bitmap_blocks: self.bitmap.blocks(), root };
        self.bitmap.write(self.disk, superblock.bitmap_start)?;
        self.disk.write(0, &superblock.to_bytes())?;
        self.disk.flush()
    }
}

// Formats all of `disk` as an empty LilyPad.
pub fn format(disk: &mut dyn BlockDevice, time: Time) -> Result<(), &'static str> {
    Packer::new(disk)?.finish(Entry::root(time))
}

// A LilyPad with validated structure.
pub struct LilyPad<D: BlockDevice> {
    disk: D,
    superblock: Superblock
}

impl<D: BlockDevice> LilyPad<D> {
    // Reads the superblock at `disk` and checks that it fits the disk.
    pub fn mount(mut disk: D) -> Result<LilyPad<D>, &'static str> {
        let mut block = [0; BLOCK_SIZE];
        disk.read(0, &mut block)?;
        let superblock = Superblock::from_bytes(&block)?;
        let blocks = superblock.blocks;
        if blocks as u64 > disk.sectors() {
            return Err("LilyPad is bigger than its assigned disk");
        }
        let bitmap_blocks = blocks.div_ceil(BITS_PER_BLOCK);
        if superblock.bitmap_start != 1 || superblock.bitmap_blocks != bitmap_blocks || blocks <= bitmap_blocks {
            return Err("the superblock's bitmap doesn't fit LilyPad");
        }
        if !superblock.root.is_directory() {
            return Err("the root isn't a directory");
        }
        Ok(LilyPad { disk, superblock })
    }

    pub fn superblock(&self) -> &Superblock {
        &self.superblock
    }

    // How many blocks are used by the bitmap marks.
    pub fn used(&mut self) -> Result<u32, &'static str> {
        let blocks = self.superblock.blocks;
        let bitmap = Bitmap::read(&mut self.disk, self.superblock.bitmap_start, blocks)?;
        Ok((0..blocks).filter(|&block| bitmap.is_used(block)).count() as u32)
    }

    // Locates and marks used `count` free blocks in a row, returning the first.
    pub fn allocate(&mut self, count: u32) -> Result<u32, &'static str> {
        if count == 0 {
            return Ok(0);
        }
        let start = self.superblock.bitmap_start;
        let mut bitmap = Bitmap::read(&mut self.disk, start, self.superblock.blocks)?;
        let files_start = 1 + self.superblock.bitmap_blocks;
        let first = bitmap.find_free(count, files_start, self.superblock.blocks).ok_or("LilyPad has no free run of that length")?;
        for block in first..first + count {
            bitmap.mark_used(block);
        }
        bitmap.write(&mut self.disk, start)?;
        Ok(first)
    }

    // Locates and marks `count` blocks from `first` as freed.
    pub fn free(&mut self, first: u32, count: u32) -> Result<(), &'static str> {
        if count == 0 {
            return Ok(());
        }
        let files_start = 1 + self.superblock.bitmap_blocks;
        if first < files_start || first as u64 + count as u64 > self.superblock.blocks as u64 {
            return Err("the blocks to free are outside the LilyPad block");
        }
        let start = self.superblock.bitmap_start;
        let mut bitmap = Bitmap::read(&mut self.disk, start, self.superblock.blocks)?;
        for block in first..first + count {
            if !bitmap.is_used(block) {
                return Err("a block to free has already been freed.");
            }
            bitmap.mark_free(block);
        }
        bitmap.write(&mut self.disk, start)
    }

    // Reads a whole file or directory.
    pub fn read(&mut self, entry: &Entry) -> Result<Vec<u8>, &'static str> {
        let blocks = entry.size.div_ceil(BLOCK_SIZE as u64);
        let files_start = 1 + self.superblock.bitmap_blocks;
        if blocks > 0 && (entry.first < files_start || entry.first as u64 + blocks > self.superblock.blocks as u64) {
            return Err("the files blocks are outside the LilyPad-managed file structure");
        }
        let mut contents = vec![0; blocks as usize * BLOCK_SIZE];
        for (i, chunk) in contents.chunks_exact_mut(BLOCK_SIZE).enumerate() {
            self.disk.read(entry.first as u64 + i as u64, chunk.try_into().unwrap())?;
        }
        contents.truncate(entry.size as usize);
        Ok(contents)
    }

    // The files and other directories within `directory`.
    pub fn list(&mut self, directory: &Entry) -> Result<Vec<Entry>, &'static str> {
        if !directory.is_directory() {
            return Err("not a directory");
        }
        let contents = self.read(directory)?;
        Ok(contents.chunks_exact(ENTRY_SIZE).filter_map(|bytes| Entry::from_bytes(bytes.try_into().unwrap())).collect())
    }

    // Locates the file or directory at `path`.
    pub fn find(&mut self, path: &str) -> Result<Entry, &'static str> {
        Ok(self.resolve(path)?.1)
    }

    pub fn resolve(&mut self, path: &str) -> Result<(String, Entry), &'static str> {
        let chain = self.chain(&path_names(path)?)?;
        let mut spelled = String::new();
        for entry in &chain[1..] {
            spelled.push('/');
            spelled.push_str(entry.name());
        }
        if spelled.is_empty() {
            spelled.push('/');
        }
        Ok((spelled, chain[chain.len() - 1]))
    }

    // Opens the file at `path` and reads contents into memory.
    pub fn open(&mut self, path: &str, mode: Mode) -> Result<File, &'static str> {
        let (_, name, entry) = self.locate(path)?;
        let contents = match entry {
            Some(entry) if entry.is_directory() => return Err("is a directory"),
            Some(_) if mode == Mode::Write => Vec::new(),
            Some(entry) => self.read(&entry)?,
            None if mode == Mode::Read => return Err("no such file or directory"),
            None if !valid_name(name) => return Err("invalid name entered"),
            None => Vec::new(),
        };
        let position = if mode == Mode::Append { contents.len() } else { 0 };
        Ok(File { path: String::from(path), mode, contents, position })
    }

    // Saves an open file unless it was opened for reading.
    pub fn close(&mut self, file: File, time: Time) -> Result<(), &'static str> {
        if file.mode == Mode::Read {
            return Ok(());
        }
        let (chain, name, old) = self.locate(&file.path)?;
        let old = match old {
            Some(old) if old.is_directory() => return Err("is a directory"),
            Some(old) => old,
            None => Entry::new(name, 0, 0, 0, time)?,
        };
        let mut entry = old;
        entry.first = self.place(&old, file.contents.len() as u64)?;
        self.write_at(entry.first, &file.contents)?;
        entry.size = file.contents.len() as u64;
        entry.time = time;
        self.change(&chain, name, Some(entry), time)?;
        self.free_unused(&old, &entry)?;
        self.disk.flush()
    }

    // Deletes the file at `path`.
    pub fn delete(&mut self, path: &str, time: Time) -> Result<(), &'static str> {
        let (chain, name, entry) = self.locate(path)?;
        let entry = entry.ok_or("no such file or directory")?;
        if entry.is_directory() {
            return Err("is a directory");
        }
        self.change(&chain, name, None, time)?;
        self.free(entry.first, blocks(entry.size))?;
        self.disk.flush()
    }

    // Makes an empty directory at `path`.
    pub fn mkdir(&mut self, path: &str, time: Time) -> Result<(), &'static str> {
        let (chain, name, entry) = self.locate(path)?;
        if entry.is_some() {
            return Err("already exists");
        }
        let directory = Entry::new(name, DIRECTORY, 0, 0, time)?;
        self.change(&chain, name, Some(directory), time)?;
        self.disk.flush()
    }

    // Removes the empty directory at `path`.
    pub fn rmdir(&mut self, path: &str, time: Time) -> Result<(), &'static str> {
        let (chain, name, entry) = self.locate(path)?;
        let entry = entry.ok_or("no such file or directory")?;
        if !self.list(&entry)?.is_empty() {
            return Err("the directory isn't empty");
        }
        self.change(&chain, name, None, time)?;
        self.free(entry.first, blocks(entry.size))?;
        self.disk.flush()
    }

    // Moves the entry at `from` to `to`.
    pub fn rename(&mut self, from: &str, to: &str, time: Time) -> Result<(), &'static str> {
        let (chain, name, entry) = self.locate(from)?;
        let entry = entry.ok_or("no such file or directory")?;
        let (_, new_name, existing) = self.locate(to)?;
        if existing.is_some() {
            return Err("already exists");
        }
        // A directory cannot be placed inside itself.
        let (names, new_names) = (path_names(from)?, path_names(to)?);
        if new_names.len() > names.len() && names.iter().zip(&new_names).all(|(old, new)| old.eq_ignore_ascii_case(new)) {
            return Err("a directory may not be placed within itself");
        }
        let moved = Entry::new(new_name, entry.flags, entry.first, entry.size, entry.time)?;
        self.change(&chain, name, None, time)?;
        let (chain, new_name, _) = self.locate(to)?;
        self.change(&chain, new_name, Some(moved), time)?;
        self.disk.flush()
    }

    // Deletes the entry at `path`.
    pub fn delete_tree(&mut self, path: &str, time: Time) -> Result<(), &'static str> {
        let (_, _, entry) = self.locate(path)?;
        entry.ok_or("no such file or directory")?;
        let mut found = vec![String::from(path)];
        let mut directories = Vec::new();
        while let Some(path) = found.pop() {
            let entry = self.find(&path)?;
            if entry.is_directory() {
                for child in self.list(&entry)? {
                    found.push(join(&path, child.name()));
                }
                directories.push(path);
            } else {
                self.delete(&path, time)?;
            }
        }
        while let Some(path) = directories.pop() {
            self.rmdir(&path, time)?;
        }
        Ok(())
    }

    fn locate<'p>(&mut self, path: &'p str) -> Result<(Vec<Entry>, &'p str, Option<Entry>), &'static str> {
        let mut names = path_names(path)?;
        let name = names.pop().ok_or("that's the root directory")?;
        let chain = self.chain(&names)?;
        let entry = self.list(&chain[chain.len() - 1])?.into_iter().find(|entry| entry.is_named(name));
        Ok((chain, name, entry))
    }

    fn chain(&mut self, names: &[&str]) -> Result<Vec<Entry>, &'static str> {
        let mut chain = vec![self.superblock.root];
        for name in names {
            let children = self.list(&chain[chain.len() - 1])?;
            chain.push(children.into_iter().find(|child| child.is_named(name)).ok_or("no such file or directory")?);
        }
        Ok(chain)
    }

    // Places `entry` or None into the last directory in `chain`,
    // replacing the file named `name`.
    fn change(&mut self, chain: &[Entry], name: &str, entry: Option<Entry>, time: Time) -> Result<(), &'static str> {
        let old = chain[chain.len() - 1];
        let mut contents = self.read(&old)?;
        let bytes = entry.map_or([0; ENTRY_SIZE], |entry| entry.to_bytes());
        match slot(&contents, name).or_else(||contents.chunks_exact(ENTRY_SIZE).position(|slot| slot[0] == 0)) {
            Some(i) => contents[i * ENTRY_SIZE..(i + 1) * ENTRY_SIZE].copy_from_slice(&bytes),
            None => contents.extend_from_slice(&bytes),
        }
        let mut directory = old;
        directory.first = self.place(&old, contents.len() as u64)?;
        self.write_at(directory.first, &contents)?;
        directory.size = contents.len() as u64;
        directory.time = time;
        if chain.len() == 1 {
            self.superblock.root = directory;
            self.disk.write(0, &self.superblock.to_bytes())?;
        } else {
            let parent = chain[chain.len() - 2];
            let mut siblings = self.read(&parent)?;
            let i = slot(&siblings, directory.name()).ok_or("a directory is missing from its parent")?;
            siblings[i * ENTRY_SIZE..(i + 1) * ENTRY_SIZE].copy_from_slice(&directory.to_bytes());
            self.write_at(parent.first, &siblings)?;
        }
        self.free_unused(&old, &directory)
    }

    // Writes `contents` into blocks from `first` on.
    fn write_at(&mut self, first: u32, contents: &[u8]) -> Result<(), &'static str> {
        for (i, chunk) in contents.chunks(BLOCK_SIZE).enumerate() {
            let mut block = [0; BLOCK_SIZE];
            block[..chunk.len()].copy_from_slice(chunk);
            self.disk.write(first as u64 + i as u64, &block)?;
        }
        Ok(())
    }

    // Where `size` bytes go when what `old` holds is saved again.
    fn place(&mut self, old: &Entry, size: u64) -> Result<u32, &'static str> {
        let (had, needs) = (blocks(old.size), blocks(size));
        if needs == 0 {
            return Ok(0);
        }
        if had > 0 && (needs <= had || self.take(old.first + had, needs - had)?) {
            return Ok(old.first);
        }
        self.allocate(needs)
    }

    // Makes `count` blocks from `first` used if they're all free.
    fn take(&mut self, first: u32, count: u32) -> Result<bool, &'static str> {
        if first as u64 + count as u64 > self.superblock.blocks as u64 {
            return Ok(false);
        }
        let start = self.superblock.bitmap_start;
        let mut bitmap = Bitmap::read(&mut self.disk, start, self.superblock.blocks)?;
        if (first..first + count).any(|block| bitmap.is_used(block)) {
            return Ok(false);
        }
        for block in first..first + count {
            bitmap.mark_used(block);
        }
        bitmap.write(&mut self.disk, start)?;
        Ok(true)
    }

    // Frees the blocks of `old`'s run what ` new` doesn't use.
    fn free_unused(&mut self, old: &Entry, new: &Entry) -> Result<(), &'static str> {
        let (had, has) = (blocks(old.size), blocks(new.size));
        if new.first == old.first {
            self.free(old.first + has, had.saturating_sub(has))
        } else {
            self.free(old.first, had)
        }
    }
}

// What a file is opened for.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Mode {
    Read,       // reads the contents without changing them
    Write,      // overwrites and replaces any contents of the file
    Append,     // starts writing at the end of the existing contents
}

// An open file and it's contents.
pub struct File {
    path: String,
    mode: Mode,
    contents: Vec<u8>,
    position: usize,
}

impl File {
    // Reads from the position on into `buffer`, and returns how many bytes it read
    pub fn read(&mut self, buffer: &mut [u8]) -> usize {
        let count = buffer.len().min(self.contents.len() - self.position);
        buffer[..count].copy_from_slice(&self.contents[self.position..self.position + count]);
        self.position += count;
        count
    }

    // Writes `bytes` at the position, overwriting existing contents.
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), &'static str> {
        if self.mode == Mode::Read {
            return Err("the file is open for reading only");
        }
        let end = self.position + bytes.len();
        if end > self.contents.len() {
            self.contents.resize(end, 0);
        }
        self.contents[self.position..end].copy_from_slice(bytes);
        self.position = end;
        Ok(())
    }

    // Moves the position to `position` bytes from the start.
    pub fn seek(&mut self, position: usize) -> Result<(), &'static str> {
        if position > self.contents.len() {
            return Err("position is past the end of the file");
        }
        self.position = position;
        Ok(())
    }
}

// `path` as a path from the root.
pub fn join(directory: &str, path: &str) -> String {
    if path.starts_with('/') {
        return String::from(path);
    }
    let mut joined = String::from(directory);
    if !joined.ends_with('/') {
        joined.push('/');
    }
    joined.push_str(path);
    joined
}

fn path_names(path: &str) -> Result<Vec<&str>, &'static str> {
    let rest = path.strip_prefix('/').ok_or("a path must start with '/'")?;
    let mut names = Vec::new();
    for name in rest.split('/') {
        match name {
            "" | "." => {},
            ".." => {
                names.pop();
            }
            _ => names.push(name),
        }
    }
    Ok(names)
}

fn slot(contents: &[u8], name: &str) -> Option<usize> {
    contents.chunks_exact(ENTRY_SIZE).position(|bytes| Entry::from_bytes(bytes.try_into().unwrap()).is_some_and(|entry| entry.is_named(name)))
}

// How many blocks `size` bytes will take.
fn blocks(size: u64) -> u32 {
    size.div_ceil(BLOCK_SIZE as u64) as u32
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}
