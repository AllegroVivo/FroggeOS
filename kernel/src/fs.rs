// The boot disk's filesystem. (See FILESYSTEM.md)

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use storage::Partition;
use storage::lilypad::{Entry, LilyPad, Mode, Time, join};
use crate::ata::{self, Ata};
use crate::lock::SpinLock;
use crate::rtc;
use crate::{print, println};

pub const FIRST_SECTOR: u64 = 2048;

// The boot disk's mounted LilyPad filesystem instance.
pub static LILYPAD: SpinLock<Option<LilyPad<Partition<Ata>>>> = SpinLock::new(None);

// Mounts the boot disk's LilyPad instance.
pub fn mount() {
    match mount_boot_disk() { 
        Ok((used, blocks)) => println!("LilyPad mounted: {} of {} blocks used", used, blocks),
        Err(error) => println!("LilyPad was not mounted: {}", error),
    }
}

fn mount_boot_disk() -> Result<(u32, u32), &'static str> {
    let disk = ata::identify().ok_or("no ATA disk found")?;
    let mut lilypad = LilyPad::mount(Partition::new(disk, FIRST_SECTOR))?;
    let used = lilypad.used()?;
    let blocks = lilypad.superblock().blocks;
    *LILYPAD.lock() = Some(lilypad);
    Ok((used, blocks))
}

// Runs `action` on the mounted LilyPad.
fn with_lilypad<T>(action: impl FnOnce(&mut LilyPad<Partition<Ata>>) -> Result<T, &'static str>) -> Result<T, &'static str> {
    let mut mounted = LILYPAD.lock();
    action(mounted.as_mut().ok_or("LilyPad isn't mounted")?)
}

// Lists the directory at `path` or shows the files there.
pub fn ls(cwd: &str, path: &str) -> Result<(), &'static str> {
    let entries = with_lilypad(|lilypad| {
        let entry = lilypad.find(&join(cwd, path))?;
        if entry.is_directory() { lilypad.list(&entry) } else { Ok(vec![entry]) }
    })?;
    for entry in entries {
        let mut name = String::from(entry.name());
        if entry.is_directory() {
            name.push('/');
        }
        let time = entry.time;
        println!("{:<14}{:>8}  {}-{:02}-{:02} {:02}:{:02}", name, entry.size, time.year, time.month, time.day, time.hour, time.minute);
    }
    Ok(())
}

// The names in the directory at `path`.
pub fn names(cwd: &str, path: &str) -> Result<Vec<String>, &'static str> {
    let entries = with_lilypad(|lilypad| {
        let entry = lilypad.find(&join(cwd, path))?;
        lilypad.list(&entry)
    })?;
    Ok(entries.iter().map(|entry| {
        let mut name = String::from(entry.name());
        if entry.is_directory() {
            name.push('/');
        }
        name
    }).collect())
}

// Prints the file at `path`
pub fn cat(cwd: &str, path: &str) -> Result<(), &'static str> {
    let contents = with_lilypad(|lilypad| {
        let entry = lilypad.find(&join(cwd, path))?;
        if entry.is_directory() {
            return Err("is a directory");
        }
        lilypad.read(&entry)
    })?;
    let text: String = contents.iter().filter(|&&byte| byte != b'\r').map(|&byte| if byte.is_ascii() { byte as char } else { '\x7F' }).collect();
    print!("{}", text);
    if !text.is_empty() && !text.ends_with('\n') {
        println!();
    }
    Ok(())
}

// Makes the directory at `path` the current working directory.
pub fn cd(cwd: &mut String, path: &str) -> Result<(), &'static str> {
    let (spelled, entry) = with_lilypad(|lilypad| lilypad.resolve(&join(cwd, path)))?;
    if !entry.is_directory() {
        return Err("not a directory");
    }
    *cwd = spelled;
    Ok(())
}

// Copies the file at `from` to/into `to`.
pub fn cp(cwd: &str, from: &str, to: &str) -> Result<(), &'static str> {
    with_lilypad(|lilypad| {
        let entry = lilypad.find(&join(cwd, from))?;
        if entry.is_directory() {
            return Err("is a directory");
        }
        let contents = lilypad.read(&entry)?;
        let to = target(lilypad, &entry, &join(&cwd, to))?;
        let mut copy = lilypad.open(&to, Mode::Write)?;
        copy.write(&contents)?;
        lilypad.close(copy, now())
    })
}

// Moves the file or directory at `from` to/into `to`.
pub fn mv(cwd: &str, from: &str, to: &str) -> Result<(), &'static str> {
    with_lilypad(|lilypad| {
        let (from, entry) = removable(lilypad, cwd, from)?;
        let to = target(lilypad, &entry, &join(cwd, to))?;
        lilypad.rename(&from, &to, now())
    })
}

// Deletes the file at `path`, or a directory using `tree`.
pub fn rm(cwd: &str, path: &str, tree: bool) -> Result<(), &'static str> {
    with_lilypad(|lilypad| {
        if !tree {
            return lilypad.delete(&join(cwd, path), now());
        }
        let(path, _) = removable(lilypad, cwd, path)?;
        lilypad.delete_tree(&path, now())
    })
}

// Makes an empty directory at `path`.
pub fn mkdir(cwd: &str, path: &str) -> Result<(), &'static str> {
    with_lilypad(|lilypad| lilypad.mkdir(&join(cwd, path), now()))
}

// Removes the directory at `path`.
pub fn rmdir(cwd: &str, path: &str) -> Result<(), &'static str> {
    with_lilypad(|lilypad| {
        let (path, _) = removable(lilypad, cwd, path)?;
        lilypad.rmdir(&path, now())
    })
}

// Finds `path` for the remove functions.
fn removable(lilypad: &mut LilyPad<Partition<Ata>>, cwd: &str, path: &str) -> Result<(String, Entry), &'static str> {
    let (spelled, entry) = lilypad.resolve(&join(cwd, path))?;
    if spelled == "/" {
        return Err("may not remove the root directory");
    }
    if cwd == spelled || cwd.starts_with(&(spelled.clone() + "/")) {
        return Err("may not delete the current directory or any parents while inside it");
    }
    Ok((spelled, entry))
}

// The location of `entry` when it's copied over ot moved to `to`.
fn target(lilypad: &mut LilyPad<Partition<Ata>>, entry: &Entry, to: &str) -> Result<String, &'static str> {
    let mut to = String::from(to);
    if lilypad.find(&to).is_ok_and(|found| found.is_directory()) {
        to = join(&to, entry.name());
    }
    if lilypad.find(&to).is_ok() {
        return Err("already exists");
    }
    Ok(to)
}

// The current time.
fn now() -> Time {
    let now = rtc::now();
    Time {
        year: now.year,
        month: now.month,
        day: now.day,
        hour: now.hour,
        minute: now.minute,
        second: now.second,
    }
}
