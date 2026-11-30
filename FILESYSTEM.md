# LilyPad: the FroggeOS filesystem

**Status (2026-11-29):** designed (roadmap ⚑ 5.1, 5.2.1 and 5.6). `storage` and `mkimage` write it, the kernel mounts it at boot, the shell's `ls`, `cat`, `cd` and `pwd` read it, and `cp`, `mv`, `rm`, `mkdir` and `rmdir` change it. ROADMAP.md tracks what's built.

**In one line:** a disk in fixed areas, and LilyPad, a small filesystem of our own in the spirit of TempleOS's RedSea: 512-byte blocks, a bitmap of free blocks, directories of 64-byte entries, and every file in one unbroken run of blocks.

---

## 1. The disk

`disk.img` is 8 MB: 16,384 sectors of 512 bytes, in four fixed areas.

| Sectors | Size | What |
|---|---|---|
| 0 | 512 bytes | Stage 1, the boot sector, ending in 55 AA |
| 1–4 | 2 KB | Stage 2 |
| 5–2047 | 1,021.5 KB | The kernel, which stage 2 loads by sector number. It can't pass 444 KB until 1.4 moves it, so the rest of this area stays empty. |
| 2048–16383 | 7 MB | LilyPad |

Stage 2 never reads LilyPad, and LilyPad doesn't record where the kernel is. Sector 2047, the last one in the kernel's area, is for tests: the selftest may write it, as long as it puts back what was there.

**A build keeps LilyPad.** `build.ps1` rewrites sectors 0–2047 (boot, stage 2 and the kernel) on every build and leaves LilyPad alone, so files saved inside FroggeOS survive the next build. It packs `files/` into a fresh LilyPad only when `disk.img` doesn't exist yet or isn't 8 MB, or when it's run with `-Fresh`. `build.ps1 -SelfTest` boots the kept disk too.

## 2. Blocks

- A block is 512 bytes, the same as a sector, so LilyPad's block n is disk sector 2048 + n.
- Every number is little-endian. Block numbers and counts take 32 bits, and sizes in bytes take 64.
- On the 8 MB disk, LilyPad has 14,336 blocks.

## 3. Block 0: the superblock

| Offset | Bytes | What |
|---|---|---|
| 0 | 8 | `LILYPAD!`, which the kernel checks before it trusts the disk |
| 8 | 4 | The version, 1 |
| 12 | 4 | The block size, 512 |
| 16 | 4 | How many blocks LilyPad has, this one included |
| 20 | 4 | The bitmap's first block, 1 |
| 24 | 4 | How many blocks the bitmap takes |
| 28 | 4 | Zero |
| 32 | 64 | The root directory's entry (§5), named `/` |
| 96 | 416 | Zero |

## 4. The bitmap

- It has one bit per block: bit b of the bitmap's byte i is block 8i + b, with bit 0 the lowest. 1 means used.
- The superblock, the bitmap, and every block of every file and directory are marked used.
- One bitmap block covers 4,096 blocks, so 14,336 blocks need 4 (blocks 1–4). The bits for blocks past the end are set, so they're never handed out.

## 5. Directory entries

Every file and directory is described by a 64-byte entry:

| Offset | Bytes | What |
|---|---|---|
| 0 | 32 | The name, padded with zero bytes. A first byte of 0 marks a free entry. |
| 32 | 4 | Flags: bit 0 is set for a directory, and the other bits are 0 |
| 36 | 4 | The first block, or 0 for an empty file |
| 40 | 8 | The size in bytes |
| 48 | 8 | When it last changed: the year (2 bytes), then the month, day, hour, minute and second (1 byte each), then a zero |
| 56 | 8 | Zero, for later |

Names:

- A name is 1 to 32 characters of printable ASCII, without spaces or `/`. The shell splits what's typed at spaces, so a name with one couldn't be typed.
- A name keeps its case, but looking one up ignores case: `cat readme.txt` finds `README.TXT`. So one directory can't hold two names that differ only in case.
- `.` and `..` aren't stored. The kernel works them out from the path.

## 6. Files and directories

- **A file is one unbroken run of blocks,** from its first block to first + ⌈size / 512⌉ − 1. The rest of its last block is zeros, and an empty file has no blocks.
- **A directory is a file of entries,** so its size is a multiple of 64. The root's entry lives in the superblock, and every other directory's lives in its parent.
- **A path** is names joined by `/`, starting from the root: `/docs/hello.txt`. In the shell and in Ribbit, a path without the leading `/` starts from the current directory: in `/docs`, `hello.txt` is `/docs/hello.txt`.
- **An open file** is held in memory from `open` to `close`, and the disk doesn't change until it's closed. A file that still fits stays in its run when it's closed, and any blocks it no longer needs are freed. A file that grows first takes the free blocks right after its run. Only when those are in use does it move: it's written to a new run, its entry points there, and only then is the old run freed, so the old contents stay whole until the new ones are in place. A crash during an in-place save can leave the file part old and part new; 5.5.4 (☆) is the fix.
- **A directory that changes** is saved the same way, so taking an entry out never needs a free block. Its entry is then rewritten where it is in its parent, which keeps its size, or in the superblock for the root.
- **A deleted file or removed directory** leaves its slot free, and the next entry made in that directory takes it. So a directory never shrinks.
- **A moved file or directory** keeps its blocks and its time. Only its entry moves: its old slot is left free, as a deleted file's is, and it takes a slot in its new directory as a new entry does. A directory can't move inside itself, and a name can't change only its case, because lookups ignore case and find the new name already there.
- **A new run** is the first free run that's long enough (first fit), looking only from the block after the bitmap to LilyPad's end.
- **Times** are local time from the CMOS clock, as `date` shows them. `mkimage` takes them from the Windows files it packs. A file's time is when it was last saved. A directory's is when it was made, or later when a file in it was saved or deleted, a directory in it made or removed, or something moved in or out. The directories above it keep their own times.

## 7. Open files (⚑ 5.6)

- **A file is opened, and gives a handle.** A handle has a position: reading and writing start there and move it on, and a seek sets it. A file is opened for reading, for writing (which starts it empty) or for appending (which starts at its end). The whole-file `read_file` and `write_file` are built on handles.
- **A handle holds the file's contents in memory.** Every file fits in RAM, since LilyPad holds 7 MB, and a writer's changes reach the disk only when it closes. Closing writes the contents to the file's run (§6), gives its entry the new size and time, and flushes the disk once.
- **Many readers or one writer.** A file may be open for reading any number of times, or for writing once, but not both. Opening it the other way fails with "the file is in use", so a writer can grow or move the file without surprising a reader. `storage`'s handles don't check this yet, so when a file is open twice, the one closed last wins; the kernel will check it once Ribbit can open files (6.6.2).
- **In Ribbit, a handle closes itself** when the last reference to it goes away, the way Rust drops a value at the end of its scope. Nothing has to remember to close it, and closing it earlier is allowed. Either way, it ends in `storage`'s `close()`.

## 8. Text files

- **Lines end with LF** (`\n`) alone, as on Unix. Ribbit's tokenizer and `cat` skip a stray CR, so a file with Windows line endings still works.
- **Text is ASCII for now.** Ribbit won't read bytes above 0x7F into a String until strings can hold all of code page 437 (LANGUAGE.md §4), the character set the screen shows. After that, text is CP437.
- **mkimage converts text files** (`.txt` and `.rbt`, in any case) as it packs them. It removes the CRs, and once text is CP437, it also converts UTF-8 to CP437 and refuses any character CP437 doesn't have. Every other file is copied byte for byte.

## 9. Limits

- 32-bit block numbers reach 2 TB.
- A file needs a free run as long as itself. Free space can end up in runs too short for a big file even when there's enough room in total.
- A move takes the entry out of one directory, then puts it in the other. If the disk is too full for the second step, or the power goes between the two, the entry is lost and its blocks stay in use; 5.5.4 (☆) is the fix.

## 10. What uses it

- The `storage` crate: the format in Rust, with `cargo test` tests on Windows (5.2.2).
- `mkimage` (5.3): a Windows program that packs a folder into `disk.img`'s LilyPad, using the `storage` crate.
- The kernel: reading (5.4), then writing (5.5).
- The shell: `ls`, `cat`, `cd` and `pwd` (5.4.4), then `cp`, `mv`, `rm` (with `-r` for a directory and everything in it), `mkdir` and `rmdir` (5.5.3).
