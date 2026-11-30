use std::cell::RefCell;
use std::rc::Rc;
use storage::lilypad::{
    BITS_PER_BLOCK, BLOCK_SIZE, Bitmap, DIRECTORY, ENTRY_SIZE, Entry, LilyPad, MAGIC, Mode, Packer, Superblock,
    Time, VERSION, format, join, valid_name,
};
use storage::{BlockDevice, Partition, RamDisk, SECTOR_SIZE};

const TIME: Time = Time { year: 2026, month: 11, day: 26, hour: 13, minute: 45, second: 7 };

// A file entry with numbers whose every byte differs, so a field at the
// wrong offset, or in the wrong byte order, would show.
fn sample() -> Entry {
    Entry::new("ReadMe.txt", 0, 0x0403_0201, 0x0F0E_0D0C_0B0A_0908, TIME).unwrap()
}

#[test]
fn names_follow_the_rules() {
    let longest = "x".repeat(32);
    for name in ["a", "README.TXT", "hello_world-2.rbt", "~!#$%^&*()", longest.as_str()] {
        assert!(valid_name(name), "{name:?} should be allowed");
    }
    let too_long = "x".repeat(33);
    for name in ["", "two words", "a/b", "/", "tab\there", "\u{e9}t\u{e9}", "nul\0", too_long.as_str()] {
        assert!(!valid_name(name), "{name:?} should be refused");
    }
}

#[test]
fn new_checks_the_name() {
    let refused = Err("a name is 1 to 32 printable ASCII characters, without spaces or '/'");
    assert_eq!(Entry::new("two words", 0, 0, 0, TIME), refused);
    assert_eq!(Entry::new("", DIRECTORY, 0, 0, TIME), refused);
    assert_eq!(sample().name(), "ReadMe.txt");
}

#[test]
fn bytes_match_the_spec() {
    let bytes = sample().to_bytes();
    assert_eq!(bytes.len(), ENTRY_SIZE);
    assert_eq!(&bytes[0..10], b"ReadMe.txt");
    assert_eq!(bytes[10..32], [0; 22]);
    assert_eq!(bytes[32..36], [0, 0, 0, 0]);
    assert_eq!(bytes[36..40], [0x01, 0x02, 0x03, 0x04]);
    assert_eq!(bytes[40..48], [0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F]);
    // 2026 is 0x07EA, then the month, day, hour, minute and second.
    assert_eq!(bytes[48..55], [0xEA, 0x07, 11, 26, 13, 45, 7]);
    assert_eq!(bytes[55..64], [0; 9]);
}

#[test]
fn bytes_read_back_as_the_same_entry() {
    let longest = "Z".repeat(32);
    let directory = Entry::new(&longest, DIRECTORY, 5, 128, TIME).unwrap();
    for entry in [sample(), directory] {
        assert_eq!(Entry::from_bytes(&entry.to_bytes()), Some(entry));
    }
    // A 32-letter name fills its field, with no zero after it.
    assert_eq!(Entry::from_bytes(&directory.to_bytes()).unwrap().name(), longest);
}

#[test]
fn free_entries_read_as_none() {
    assert_eq!(Entry::from_bytes(&[0; ENTRY_SIZE]), None);
    // Only the first byte counts: a deleted entry may keep its other bytes.
    let mut deleted = sample().to_bytes();
    deleted[0] = 0;
    assert_eq!(Entry::from_bytes(&deleted), None);
}

#[test]
fn case_is_kept_but_ignored() {
    let entry = sample();
    assert_eq!(entry.name(), "ReadMe.txt");
    for name in ["ReadMe.txt", "readme.txt", "README.TXT", "rEaDmE.TxT"] {
        assert!(entry.is_named(name), "{name:?}");
    }
    for name in ["ReadMe.tx", "ReadMe.txt2", "ReadMe", ""] {
        assert!(!entry.is_named(name), "{name:?}");
    }
}

#[test]
fn directories_have_the_flag() {
    assert!(!sample().is_directory());
    assert!(Entry::new("docs", DIRECTORY, 5, 64, TIME).unwrap().is_directory());
}

// Block `n` of `disk`.
fn read_block(disk: &mut dyn BlockDevice, n: u64) -> [u8; BLOCK_SIZE] {
    let mut buffer = [0; BLOCK_SIZE];
    disk.read(n, &mut buffer).unwrap();
    buffer
}

#[test]
fn the_root_is_an_empty_directory() {
    let root = Entry::root(TIME);
    assert_eq!(root.name(), "/");
    assert!(root.is_directory());
    assert_eq!((root.first, root.size, root.time), (0, 0, TIME));
    // No other entry may be called "/".
    assert!(Entry::new("/", DIRECTORY, 0, 0, TIME).is_err());
}

// A superblock with numbers whose every byte differs, like sample()'s.
fn sample_superblock() -> Superblock {
    Superblock { blocks: 0x0403_0201, bitmap_start: 0x0807_0605, bitmap_blocks: 0x0C0B_0A09, root: Entry::root(TIME) }
}

#[test]
fn superblock_bytes_match_the_spec() {
    assert_eq!((MAGIC, VERSION, BLOCK_SIZE, BITS_PER_BLOCK), (*b"LILYPAD!", 1, 512, 4096));
    let bytes = sample_superblock().to_bytes();
    assert_eq!(&bytes[0..8], b"LILYPAD!");
    assert_eq!(bytes[8..12], [1, 0, 0, 0]);
    // 512 is 0x0200.
    assert_eq!(bytes[12..16], [0x00, 0x02, 0, 0]);
    assert_eq!(bytes[16..20], [1, 2, 3, 4]);
    assert_eq!(bytes[20..24], [5, 6, 7, 8]);
    assert_eq!(bytes[24..28], [9, 10, 11, 12]);
    assert_eq!(bytes[28..32], [0; 4]);
    assert_eq!(bytes[32..96], Entry::root(TIME).to_bytes());
    assert_eq!(&bytes[32..34], b"/\0");
    assert_eq!(bytes[96..], [0; 416]);
}

#[test]
fn superblocks_read_back() {
    let superblock = sample_superblock();
    assert_eq!(Superblock::from_bytes(&superblock.to_bytes()), Ok(superblock));
}

#[test]
fn only_lilypad_superblocks_are_read() {
    let not_lilypad = Err("the disk isn't formatted with LilyPad");
    let unsupported = Err("this LilyPad version isn't supported :(");
    // The sample superblock with one byte changed.
    let changed = |at: usize, byte: u8| {
        let mut bytes = sample_superblock().to_bytes();
        bytes[at] = byte;
        Superblock::from_bytes(&bytes)
    };
    assert_eq!(Superblock::from_bytes(&[0; BLOCK_SIZE]), not_lilypad);
    assert_eq!(changed(7, b'?'), not_lilypad);
    // Version 2, then 1024-byte blocks.
    assert_eq!(changed(8, 2), unsupported);
    assert_eq!(changed(13, 4), unsupported);
    assert_eq!(changed(32, 0), Err("the superblock has no root directory"));
}

#[test]
fn bitmaps_cover_whole_blocks() {
    // 14,336 blocks, as on the 8 MB disk, need 4 bitmap blocks. Those have
    // room for 16,384 bits, and the 2,048 past the end are set.
    let bitmap = Bitmap::new(14_336);
    assert_eq!(bitmap.blocks(), 4);
    assert!((0..14_336).all(|block| !bitmap.is_used(block)));
    assert!((14_336..16_384).all(|block| bitmap.is_used(block)));
    // One block more than a bitmap block covers needs a second one.
    assert_eq!(Bitmap::new(4096).blocks(), 1);
    let bitmap = Bitmap::new(4097);
    assert_eq!(bitmap.blocks(), 2);
    assert!(!bitmap.is_used(4096));
    assert!((4097..8192).all(|block| bitmap.is_used(block)));
}

#[test]
fn bits_go_lowest_first() {
    let mut bitmap = Bitmap::new(8192);
    for block in [0, 9, 4095, 4096] {
        bitmap.mark_used(block);
    }
    assert!(bitmap.is_used(9) && !bitmap.is_used(8) && !bitmap.is_used(10));
    let mut disk = RamDisk::new(3);
    bitmap.write(&mut disk, 1).unwrap();
    assert_eq!(read_block(&mut disk, 0), [0; BLOCK_SIZE]);
    // Block 9 is bit 1 of byte 1, and block 4095 is the top bit of the last
    // byte. Block 4096 starts the second bitmap block.
    let first = read_block(&mut disk, 1);
    assert_eq!((first[0], first[1], first[511]), (0b0000_0001, 0b0000_0010, 0b1000_0000));
    assert_eq!(first[2..511], [0; 509]);
    let second = read_block(&mut disk, 2);
    assert_eq!(second[0], 0b0000_0001);
    assert_eq!(second[1..], [0; 511]);
}

#[test]
fn the_first_free_run_that_fits_is_found() {
    let mut bitmap = Bitmap::new(64);
    // Blocks 0-4, 7 and 10-11 are used, which leaves free runs of 2 blocks
    // (5-6), 2 blocks (8-9) and 52 blocks (12-63).
    for block in [0, 1, 2, 3, 4, 7, 10, 11] {
        bitmap.mark_used(block);
    }
    assert_eq!(bitmap.find_free(1, 0, 64), Some(5));
    assert_eq!(bitmap.find_free(2, 0, 64), Some(5));
    // A used block ends a run, so 3 blocks only fit after block 11.
    assert_eq!(bitmap.find_free(3, 0, 64), Some(12));
    assert_eq!(bitmap.find_free(52, 0, 64), Some(12));
    assert_eq!(bitmap.find_free(53, 0, 64), None);
    // Only start..end is searched, and a run may end right at end.
    assert_eq!(bitmap.find_free(2, 6, 64), Some(8));
    assert_eq!(bitmap.find_free(2, 6, 10), Some(8));
    assert_eq!(bitmap.find_free(2, 6, 9), None);
    assert_eq!(bitmap.find_free(1, 0, 5), None);
}

#[test]
fn freeing_a_block_clears_only_its_bit() {
    let mut bitmap = Bitmap::new(4096);
    for block in 0..4096 {
        bitmap.mark_used(block);
    }
    bitmap.mark_free(9);
    bitmap.mark_free(4095);
    assert!(!bitmap.is_used(9) && bitmap.is_used(8) && bitmap.is_used(10));
    assert!(!bitmap.is_used(4095) && bitmap.is_used(4094));
    // A free block stays free.
    bitmap.mark_free(9);
    assert!(!bitmap.is_used(9));
    assert_eq!((0..4096).filter(|&block| !bitmap.is_used(block)).count(), 2);
}

#[test]
fn format_writes_an_empty_lilypad() {
    let mut disk = RamDisk::new(14_336);
    let marker = [0xAB; BLOCK_SIZE];
    for n in [5, 14_335] {
        disk.write(n, &marker).unwrap();
    }
    format(&mut disk, TIME).unwrap();
    let expected = Superblock { blocks: 14_336, bitmap_start: 1, bitmap_blocks: 4, root: Entry::root(TIME) };
    assert_eq!(Superblock::from_bytes(&read_block(&mut disk, 0)), Ok(expected));
    // Blocks 0 to 4, the superblock and the bitmap, are used.
    let first = read_block(&mut disk, 1);
    assert_eq!(first[0], 0b0001_1111);
    assert_eq!(first[1..], [0; 511]);
    assert_eq!(read_block(&mut disk, 2), [0; BLOCK_SIZE]);
    assert_eq!(read_block(&mut disk, 3), [0; BLOCK_SIZE]);
    // The last bitmap block covers blocks 12,288 to 16,383, so its bits past
    // the end fill its last 256 bytes.
    let last = read_block(&mut disk, 4);
    assert_eq!(last[..256], [0; 256]);
    assert_eq!(last[256..], [0xFF; 256]);
    // The blocks after the bitmap are left as they were.
    for n in [5, 14_335] {
        assert_eq!(read_block(&mut disk, n), marker);
    }
}

// A RAM disk that logs each write (as its sector) and each flush (as None).
struct Logged {
    disk: RamDisk,
    log: Vec<Option<u64>>,
}

impl BlockDevice for Logged {
    fn sectors(&self) -> u64 {
        self.disk.sectors()
    }

    fn read(&mut self, sector: u64, buffer: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        self.disk.read(sector, buffer)
    }

    fn write(&mut self, sector: u64, buffer: &[u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        self.log.push(Some(sector));
        self.disk.write(sector, buffer)
    }

    fn flush(&mut self) -> Result<(), &'static str> {
        self.log.push(None);
        Ok(())
    }
}

#[test]
fn format_writes_the_superblock_last_then_flushes() {
    let mut disk = Logged { disk: RamDisk::new(14_336), log: Vec::new() };
    format(&mut disk, TIME).unwrap();
    assert_eq!(disk.log, [Some(1), Some(2), Some(3), Some(4), Some(0), None]);
}

// A disk with more sectors than 32-bit block numbers can reach. It refuses
// every read, write and flush, so format() mustn't try any.
struct Huge;

impl BlockDevice for Huge {
    fn sectors(&self) -> u64 {
        1 << 32
    }

    fn read(&mut self, _: u64, _: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        Err("read")
    }

    fn write(&mut self, _: u64, _: &[u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        Err("written")
    }

    fn flush(&mut self) -> Result<(), &'static str> {
        Err("flushed")
    }
}

#[test]
fn format_needs_a_disk_of_the_right_size() {
    assert_eq!(format(&mut Huge, TIME), Err("the disk is too big for the LilyPad filesystem"));
    for sectors in [0, 1] {
        assert_eq!(format(&mut RamDisk::new(sectors), TIME), Err("the disk is too small for the LilyPad filesystem"));
    }
    // Two blocks hold the superblock and the bitmap, with no room for files.
    let mut disk = RamDisk::new(2);
    format(&mut disk, TIME).unwrap();
    assert_eq!(Superblock::from_bytes(&read_block(&mut disk, 0)).unwrap().bitmap_blocks, 1);
    assert_eq!(read_block(&mut disk, 1), [0xFF; BLOCK_SIZE]);
}

#[test]
fn packed_files_follow_one_another() {
    let mut disk = RamDisk::new(64);
    let mut packer = Packer::new(&mut disk).unwrap();
    // Block 0 is the superblock and block 1 the bitmap, so files start at 2.
    assert_eq!(packer.add(b"hello"), Ok(2));
    let long: Vec<u8> = (0..600).map(|i| i as u8).collect();
    assert_eq!(packer.add(&long), Ok(3));
    // An empty file has no blocks.
    assert_eq!(packer.add(b""), Ok(0));
    assert_eq!(packer.add(&[7; BLOCK_SIZE]), Ok(5));
    let mut root = Entry::root(TIME);
    root.first = 5;
    root.size = BLOCK_SIZE as u64;
    packer.finish(root).unwrap();
    let expected = Superblock { blocks: 64, bitmap_start: 1, bitmap_blocks: 1, root };
    assert_eq!(Superblock::from_bytes(&read_block(&mut disk, 0)), Ok(expected));
    // The rest of a file's last block is zeros.
    let hello = read_block(&mut disk, 2);
    assert_eq!((&hello[..5], &hello[5..]), (&b"hello"[..], &[0; 507][..]));
    assert_eq!(read_block(&mut disk, 3)[..], long[..512]);
    let end = read_block(&mut disk, 4);
    assert_eq!((&end[..88], &end[88..]), (&long[512..], &[0; 424][..]));
    assert_eq!(read_block(&mut disk, 5), [7; BLOCK_SIZE]);
    assert_eq!(read_block(&mut disk, 6), [0; BLOCK_SIZE]);
    // Blocks 0 to 5 are used, and those from 64 on are past the end.
    let bitmap = read_block(&mut disk, 1);
    assert_eq!(bitmap[..8], [0b0011_1111, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(bitmap[8..], [0xFF; 504]);
}

#[test]
fn a_full_lilypad_takes_no_more() {
    // 4 blocks: the superblock, the bitmap and room for 2 blocks of files.
    let mut disk = Logged { disk: RamDisk::new(4), log: Vec::new() };
    let mut packer = Packer::new(&mut disk).unwrap();
    // A file a byte too big is refused before any of it is written.
    assert_eq!(packer.add(&[1; 2 * BLOCK_SIZE + 1]), Err("LilyPad is full"));
    assert_eq!(packer.add(&[2; 2 * BLOCK_SIZE]), Ok(2));
    assert_eq!(packer.add(&[3]), Err("LilyPad is full"));
    // An empty file still fits.
    assert_eq!(packer.add(b""), Ok(0));
    packer.finish(Entry::root(TIME)).unwrap();
    // The files go first, then the bitmap and the superblock.
    assert_eq!(disk.log, [Some(2), Some(3), Some(1), Some(0), None]);
    assert_eq!(read_block(&mut disk.disk, 3), [2; BLOCK_SIZE]);
    assert_eq!(read_block(&mut disk.disk, 1), [0xFF; BLOCK_SIZE]);
}

#[test]
fn a_formatted_disk_mounts() {
    let mut disk = RamDisk::new(100);
    format(&mut disk, TIME).unwrap();
    let mut lilypad = LilyPad::mount(disk).unwrap();
    let expected = Superblock { blocks: 100, bitmap_start: 1, bitmap_blocks: 1, root: Entry::root(TIME) };
    assert_eq!(*lilypad.superblock(), expected);
    // Only the superblock and the bitmap are used.
    assert_eq!(lilypad.used(), Ok(2));
}

#[test]
fn lilypad_mounts_after_the_first_megabyte() {
    // Like the boot disk: LilyPad starts at sector 2048.
    let mut partition = Partition::new(RamDisk::new(2048 + 14_336), 2048);
    format(&mut partition, TIME).unwrap();
    let mut lilypad = LilyPad::mount(partition).unwrap();
    assert_eq!((lilypad.superblock().blocks, lilypad.superblock().bitmap_blocks), (14_336, 4));
    assert_eq!(lilypad.used(), Ok(5));
}

#[test]
fn used_counts_what_the_bitmap_marks() {
    // 5,000 blocks need 2 bitmap blocks, and 3,192 bits past the end are set.
    let mut disk = RamDisk::new(5000);
    let mut packer = Packer::new(&mut disk).unwrap();
    packer.add(&[1; 3 * BLOCK_SIZE]).unwrap();
    packer.finish(Entry::root(TIME)).unwrap();
    let mut lilypad = LilyPad::mount(disk).unwrap();
    // The superblock, 2 bitmap blocks and the 3-block file. The bits past the
    // end don't count.
    assert_eq!(lilypad.used(), Ok(6));
    // In a full LilyPad, the last block counts too.
    let mut disk = RamDisk::new(4);
    let mut packer = Packer::new(&mut disk).unwrap();
    packer.add(&[1; 2 * BLOCK_SIZE]).unwrap();
    packer.finish(Entry::root(TIME)).unwrap();
    assert_eq!(LilyPad::mount(disk).unwrap().used(), Ok(4));
}

#[test]
fn only_a_superblock_that_fits_its_disk_mounts() {
    // A disk of `sectors` sectors with `superblock` in sector 0, mounted.
    let mount = |superblock: Superblock, sectors: u64| {
        let mut disk = RamDisk::new(sectors);
        disk.write(0, &superblock.to_bytes()).unwrap();
        LilyPad::mount(disk).err()
    };
    let fits = Superblock { blocks: 100, bitmap_start: 1, bitmap_blocks: 1, root: Entry::root(TIME) };
    assert_eq!(mount(fits, 100), None);
    // A LilyPad may be smaller than its disk, but not bigger.
    assert_eq!(mount(fits, 101), None);
    assert_eq!(mount(fits, 99), Some("LilyPad is bigger than its assigned disk"));
    assert_eq!(LilyPad::mount(RamDisk::new(100)).err(), Some("the disk isn't formatted with LilyPad"));
    assert_eq!(LilyPad::mount(RamDisk::new(0)).err(), Some("the sector is past the end of the disk"));
    // The bitmap must start at block 1 and have a bit for every block.
    let misplaced = Some("the superblock's bitmap doesn't fit LilyPad");
    assert_eq!(mount(Superblock { bitmap_start: 2, ..fits }, 100), misplaced);
    assert_eq!(mount(Superblock { bitmap_blocks: 2, ..fits }, 100), misplaced);
    assert_eq!(mount(Superblock { blocks: 4097, ..fits }, 5000), misplaced);
    assert_eq!(mount(Superblock { blocks: 4097, bitmap_blocks: 2, ..fits }, 5000), None);
    // One block holds the superblock, so the bitmap has no room.
    assert_eq!(mount(Superblock { blocks: 1, ..fits }, 100), misplaced);
    let file = Entry::new("root", 0, 0, 0, TIME).unwrap();
    assert_eq!(mount(Superblock { root: file, ..fits }, 100), Some("the root isn't a directory"));
}

// A disk whose LilyPad holds:
//   /README.TXT       "Welcome!"
//   /big.bin          1,500 bytes, over 3 blocks
//   /docs/            two files, with a free entry between them
//   /docs/hello.txt   "Hello from LilyPad!"
//   /docs/empty.txt   nothing
fn sample_disk() -> RamDisk {
    let mut disk = RamDisk::new(64);
    let mut packer = Packer::new(&mut disk).unwrap();
    let file = |name: &str, first: u32, size: usize| Entry::new(name, 0, first, size as u64, TIME).unwrap();
    let readme = packer.add(b"Welcome!").unwrap();
    let big = packer.add(&big_contents()).unwrap();
    let hello = packer.add(b"Hello from LilyPad!").unwrap();
    let mut docs = Vec::new();
    docs.extend_from_slice(&file("hello.txt", hello, 19).to_bytes());
    docs.extend_from_slice(&[0; ENTRY_SIZE]);
    docs.extend_from_slice(&file("empty.txt", 0, 0).to_bytes());
    let docs_first = packer.add(&docs).unwrap();
    let mut top = Vec::new();
    top.extend_from_slice(&file("README.TXT", readme, 8).to_bytes());
    top.extend_from_slice(&file("big.bin", big, 1500).to_bytes());
    top.extend_from_slice(&Entry::new("docs", DIRECTORY, docs_first, docs.len() as u64, TIME).unwrap().to_bytes());
    let mut root = Entry::root(TIME);
    root.first = packer.add(&top).unwrap();
    root.size = top.len() as u64;
    packer.finish(root).unwrap();
    disk
}

fn sample_lilypad() -> LilyPad<RamDisk> {
    LilyPad::mount(sample_disk()).unwrap()
}

fn big_contents() -> Vec<u8> {
    (0..1500).map(|i| (i % 251) as u8).collect()
}

fn names(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name()).collect()
}

#[test]
fn files_read_back_whole() {
    let mut lilypad = sample_lilypad();
    let readme = lilypad.find("/README.TXT").unwrap();
    assert_eq!(lilypad.read(&readme), Ok(b"Welcome!".to_vec()));
    // Its last block is cut at the file's size.
    let big = lilypad.find("/big.bin").unwrap();
    assert_eq!(lilypad.read(&big), Ok(big_contents()));
    // An empty file has no blocks to read.
    let empty = lilypad.find("/docs/empty.txt").unwrap();
    assert_eq!(lilypad.read(&empty), Ok(Vec::new()));
}

#[test]
fn entries_outside_lilypad_are_not_read() {
    // 64 blocks: the superblock, the bitmap, then 62 for files.
    let mut lilypad = sample_lilypad();
    let file = |first: u32, size: u64| Entry::new("x", 0, first, size, TIME).unwrap();
    let outside = Err("the files blocks are outside the LilyPad-managed file structure");
    assert_eq!(lilypad.read(&file(0, 10)), outside);
    assert_eq!(lilypad.read(&file(1, 10)), outside);
    // Block 63 is the last one, so a 2-block file can't start there.
    assert_eq!(lilypad.read(&file(63, 513)), outside);
    assert_eq!(lilypad.read(&file(63, 512)), Ok(vec![0; 512]));
    assert_eq!(lilypad.read(&file(2, 0)), Ok(Vec::new()));
}

#[test]
fn directories_list_their_entries() {
    let mut lilypad = sample_lilypad();
    let root = lilypad.superblock().root;
    assert_eq!(names(&lilypad.list(&root).unwrap()), ["README.TXT", "big.bin", "docs"]);
    // The free entry between the two files is left out.
    let docs = lilypad.find("/docs").unwrap();
    assert_eq!(names(&lilypad.list(&docs).unwrap()), ["hello.txt", "empty.txt"]);
    let readme = lilypad.find("/README.TXT").unwrap();
    assert_eq!(lilypad.list(&readme), Err("not a directory"));
}

#[test]
fn paths_find_files_and_directories() {
    let mut lilypad = sample_lilypad();
    let root = lilypad.superblock().root;
    assert_eq!(lilypad.find("/"), Ok(root));
    let hello = lilypad.find("/docs/hello.txt").unwrap();
    assert_eq!((hello.name(), hello.size), ("hello.txt", 19));
    assert!(lilypad.find("/docs").unwrap().is_directory());
    // Names ignore case, and extra slashes don't count.
    for path in ["/DOCS/Hello.TXT", "//docs//hello.txt", "/docs/hello.txt/"] {
        assert_eq!(lilypad.find(path), Ok(hello), "{path}");
    }
    // `.` stays put and `..` goes up a level, worked out from the path
    // alone, and `..` at the root stays there.
    for path in ["/docs/./hello.txt", "/docs/../docs/hello.txt", "/../docs/hello.txt", "/docs/hello.txt/../hello.txt"] {
        assert_eq!(lilypad.find(path), Ok(hello), "{path}");
    }
    assert_eq!(lilypad.find("/docs/.."), Ok(root));
    assert_eq!(lilypad.find("/.."), Ok(root));
}

#[test]
fn bad_paths_are_refused() {
    let mut lilypad = sample_lilypad();
    assert_eq!(lilypad.find("docs/hello.txt"), Err("a path must start with '/'"));
    assert_eq!(lilypad.find(""), Err("a path must start with '/'"));
    let missing = Err("no such file or directory");
    assert_eq!(lilypad.find("/nothing"), missing);
    assert_eq!(lilypad.find("/docs/nothing.txt"), missing);
    assert_eq!(lilypad.find("/docs/hello"), missing);
    // A path can't go on through a file.
    assert_eq!(lilypad.find("/README.TXT/x"), Err("not a directory"));
    assert_eq!(lilypad.find("/docs/hello.txt/more"), Err("not a directory"));
}

#[test]
fn relative_paths_start_from_a_directory() {
    assert_eq!(join("/", "docs"), "/docs");
    assert_eq!(join("/docs", "hello.txt"), "/docs/hello.txt");
    assert_eq!(join("/docs", "../README.TXT"), "/docs/../README.TXT");
    // A path from the root stays as it is.
    assert_eq!(join("/docs", "/big.bin"), "/big.bin");
    let mut lilypad = sample_lilypad();
    let root = lilypad.superblock().root;
    assert_eq!(lilypad.find(&join("/docs", "..")), Ok(root));
    assert_eq!(lilypad.find(&join("/docs", ".")), lilypad.find("/docs"));
}

#[test]
fn resolve_spells_paths_the_way_lilypad_does() {
    let mut lilypad = sample_lilypad();
    let mut spelled = |path: &str| lilypad.resolve(path).map(|(spelled, _)| spelled);
    assert_eq!(spelled("/"), Ok(String::from("/")));
    // Names in the case they're stored in, with no `.`, `..` or extra slashes.
    assert_eq!(spelled("/DOCS/HELLO.TXT"), Ok(String::from("/docs/hello.txt")));
    assert_eq!(spelled("//docs/./../readme.txt"), Ok(String::from("/README.TXT")));
    assert_eq!(spelled("/docs/.."), Ok(String::from("/")));
    assert_eq!(spelled("/docs/"), Ok(String::from("/docs")));
    // resolve() finds the same entries as find(), and refuses the same paths.
    let (_, hello) = lilypad.resolve("/docs/hello.txt").unwrap();
    assert_eq!(lilypad.find("/docs/HELLO.txt"), Ok(hello));
    assert_eq!(lilypad.resolve("docs"), Err("a path must start with '/'"));
    assert_eq!(lilypad.resolve("/nothing"), Err("no such file or directory"));
    assert_eq!(lilypad.resolve("/README.TXT/x"), Err("not a directory"));
}

#[test]
fn allocated_runs_come_from_the_free_blocks() {
    // The sample uses blocks 0 to 8: the superblock, the bitmap, then files.
    let mut lilypad = sample_lilypad();
    assert_eq!(lilypad.used(), Ok(9));
    assert_eq!(lilypad.allocate(3), Ok(9));
    assert_eq!(lilypad.allocate(1), Ok(12));
    assert_eq!(lilypad.used(), Ok(13));
    // An empty file has no blocks.
    assert_eq!(lilypad.allocate(0), Ok(0));
    assert_eq!(lilypad.used(), Ok(13));
    // Blocks 13 to 63 are the last 51 free ones.
    let full = Err("LilyPad has no free run of that length");
    assert_eq!(lilypad.allocate(52), full);
    assert_eq!(lilypad.allocate(51), Ok(13));
    assert_eq!(lilypad.used(), Ok(64));
    assert_eq!(lilypad.allocate(1), full);
}

#[test]
fn freed_blocks_are_handed_out_again() {
    let mut lilypad = sample_lilypad();
    assert_eq!(lilypad.allocate(2), Ok(9));
    assert_eq!(lilypad.allocate(3), Ok(11));
    assert_eq!(lilypad.free(9, 2), Ok(()));
    assert_eq!(lilypad.used(), Ok(12));
    // First fit: 3 blocks don't fit in 9-10, so they go after 13, but 2 do.
    assert_eq!(lilypad.allocate(3), Ok(14));
    assert_eq!(lilypad.allocate(2), Ok(9));
    // Freeing big.bin's 3 blocks (3 to 5) makes room there.
    let big = lilypad.find("/big.bin").unwrap();
    assert_eq!(lilypad.free(big.first, 3), Ok(()));
    assert_eq!(lilypad.allocate(3), Ok(3));
    // An empty file has nothing to free.
    assert_eq!(lilypad.free(0, 0), Ok(()));
}

#[test]
fn only_used_blocks_among_the_files_are_freed() {
    // 64 blocks: the superblock, the bitmap, then 62 for files.
    let mut lilypad = sample_lilypad();
    let outside = Err("the blocks to free are outside the LilyPad block");
    assert_eq!(lilypad.free(0, 1), outside);
    assert_eq!(lilypad.free(1, 1), outside);
    assert_eq!(lilypad.free(63, 2), outside);
    assert_eq!(lilypad.free(u32::MAX, 2), outside);
    assert_eq!(lilypad.used(), Ok(9));
    // A run with a free block in it is refused whole.
    assert_eq!(lilypad.allocate(3), Ok(9));
    assert_eq!(lilypad.free(10, 1), Ok(()));
    let already = Err("a block to free has already been freed.");
    assert_eq!(lilypad.free(9, 3), already);
    assert_eq!(lilypad.used(), Ok(11));
    assert_eq!(lilypad.free(10, 1), already);
}

#[test]
fn allocate_keeps_to_the_files_whatever_the_bitmap_says() {
    // A broken bitmap that marks no block used: not the superblock, not the
    // bitmap itself, and none of the bits past the end.
    let mut disk = RamDisk::new(64);
    format(&mut disk, TIME).unwrap();
    disk.write(1, &[0; BLOCK_SIZE]).unwrap();
    let mut lilypad = LilyPad::mount(disk).unwrap();
    assert_eq!(lilypad.used(), Ok(0));
    assert_eq!(lilypad.allocate(1), Ok(2));
    // Blocks 3 to 63 are all that's left.
    assert_eq!(lilypad.allocate(62), Err("LilyPad has no free run of that length"));
    assert_eq!(lilypad.allocate(61), Ok(3));
}

#[test]
fn runs_can_cross_from_one_bitmap_block_to_the_next() {
    // Like the boot disk: 14,336 blocks after the first megabyte and a
    // 4-block bitmap, so files start at block 5. Block 4096 is the first one
    // whose bit is in the bitmap's second block.
    let mut partition = Partition::new(RamDisk::new(2048 + 14_336), 2048);
    format(&mut partition, TIME).unwrap();
    let mut lilypad = LilyPad::mount(partition).unwrap();
    assert_eq!(lilypad.allocate(4090), Ok(5));
    assert_eq!(lilypad.allocate(3), Ok(4095));
    assert_eq!(lilypad.used(), Ok(5 + 4090 + 3));
    assert_eq!(lilypad.free(4094, 3), Ok(()));
    assert_eq!(lilypad.used(), Ok(5 + 4089 + 1));
    assert_eq!(lilypad.allocate(3), Ok(4094));
}

// Later than TIME, for the files and directories that change.
const LATER: Time = Time { year: 2026, month: 11, day: 28, hour: 9, minute: 30, second: 0 };

// A disk with two owners, so a test can mount it again after a LilyPad has
// changed it, as after a reboot, and see the writes and flushes it got.
#[derive(Clone)]
struct Shared(Rc<RefCell<Logged>>);

impl Shared {
    // The writes and flushes since the last call, as Logged records them.
    fn take_log(&self) -> Vec<Option<u64>> {
        std::mem::take(&mut self.0.borrow_mut().log)
    }
}

impl BlockDevice for Shared {
    fn sectors(&self) -> u64 {
        self.0.borrow().sectors()
    }

    fn read(&mut self, sector: u64, buffer: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        self.0.borrow_mut().read(sector, buffer)
    }

    fn write(&mut self, sector: u64, buffer: &[u8; SECTOR_SIZE]) -> Result<(), &'static str> {
        self.0.borrow_mut().write(sector, buffer)
    }

    fn flush(&mut self) -> Result<(), &'static str> {
        self.0.borrow_mut().flush()
    }
}

// The sample LilyPad, mounted from a Shared disk, and that disk.
fn shared_sample() -> (Shared, LilyPad<Shared>) {
    let disk = Shared(Rc::new(RefCell::new(Logged { disk: sample_disk(), log: Vec::new() })));
    (disk.clone(), LilyPad::mount(disk).unwrap())
}

// The whole of the file at `path`.
fn contents<D: BlockDevice>(lilypad: &mut LilyPad<D>, path: &str) -> Vec<u8> {
    let entry = lilypad.find(path).unwrap();
    lilypad.read(&entry).unwrap()
}

// How many flushes `log` has, and whether it ends with one.
fn flushes(log: &[Option<u64>]) -> (usize, bool) {
    (log.iter().filter(|write| write.is_none()).count(), log.last() == Some(&None))
}

#[test]
fn a_file_open_for_reading_reads_back_in_pieces() {
    let (disk, mut lilypad) = shared_sample();
    let mut file = lilypad.open("/docs/hello.txt", Mode::Read).unwrap();
    let mut buffer = [0; 8];
    assert_eq!((file.read(&mut buffer), &buffer), (8, b"Hello fr"));
    assert_eq!((file.read(&mut buffer), &buffer), (8, b"om LilyP"));
    // Near the end it reads fewer bytes, and at the end none.
    assert_eq!((file.read(&mut buffer), &buffer[..3]), (3, &b"ad!"[..]));
    assert_eq!(file.read(&mut buffer), 0);
    // seek() goes anywhere up to the end, but not past it.
    assert_eq!(file.seek(6), Ok(()));
    assert_eq!((file.read(&mut buffer), &buffer), (8, b"from Lil"));
    assert_eq!(file.seek(20), Err("position is past the end of the file"));
    assert_eq!(file.seek(19), Ok(()));
    assert_eq!(file.read(&mut buffer), 0);
    // It can't be written, and closing it writes nothing.
    assert_eq!(file.write(b"!"), Err("the file is open for reading only"));
    assert_eq!(lilypad.close(file, LATER), Ok(()));
    assert!(disk.take_log().is_empty());
}

#[test]
fn only_files_open() {
    let mut lilypad = sample_lilypad();
    assert_eq!(lilypad.open("/nothing.txt", Mode::Read).err(), Some("no such file or directory"));
    assert_eq!(lilypad.open("/DOCS", Mode::Read).err(), Some("is a directory"));
    assert_eq!(lilypad.open("/docs", Mode::Write).err(), Some("is a directory"));
    assert_eq!(lilypad.open("/", Mode::Append).err(), Some("that's the root directory"));
    assert_eq!(lilypad.open("/docs/..", Mode::Write).err(), Some("that's the root directory"));
    assert_eq!(lilypad.open("docs/hello.txt", Mode::Read).err(), Some("a path must start with '/'"));
    // A new file needs a directory to go in, and a name LilyPad allows.
    assert_eq!(lilypad.open("/nowhere/new.txt", Mode::Write).err(), Some("no such file or directory"));
    assert_eq!(lilypad.open("/README.TXT/new.txt", Mode::Append).err(), Some("not a directory"));
    let bad_name = Some("invalid name entered");
    assert_eq!(lilypad.open("/a b.txt", Mode::Write).err(), bad_name);
    assert_eq!(lilypad.open(&format!("/{}", "x".repeat(33)), Mode::Append).err(), bad_name);
}

#[test]
fn a_new_file_reaches_the_disk_when_it_is_closed() {
    let (disk, mut lilypad) = shared_sample();
    let mut file = lilypad.open("/notes.txt", Mode::Write).unwrap();
    file.write(b"first line\n").unwrap();
    file.write(b"second line\n").unwrap();
    // Until it's closed, nothing is written, and the file isn't there.
    assert!(disk.take_log().is_empty());
    assert_eq!(lilypad.find("/notes.txt").err(), Some("no such file or directory"));
    assert_eq!(lilypad.close(file, LATER), Ok(()));
    let notes = lilypad.find("/notes.txt").unwrap();
    assert_eq!((notes.size, notes.time), (23, LATER));
    assert_eq!(lilypad.read(&notes), Ok(b"first line\nsecond line\n".to_vec()));
    // Its directory, the root, gets the time too.
    assert_eq!(lilypad.superblock().root.time, LATER);
    // One flush, at the very end.
    assert_eq!(flushes(&disk.take_log()), (1, true));
    // It's still there when the disk is mounted again, as after a reboot.
    let mut again = LilyPad::mount(disk).unwrap();
    assert_eq!(contents(&mut again, "/notes.txt"), b"first line\nsecond line\n");
    assert_eq!(again.superblock().root.time, LATER);
}

#[test]
fn writing_replaces_a_file_but_keeps_its_name() {
    // The sample uses blocks 0 to 8, and big.bin's 1,500 bytes take 3 of them.
    let mut lilypad = sample_lilypad();
    let mut file = lilypad.open("/BIG.BIN", Mode::Write).unwrap();
    file.write(b"0123456789").unwrap();
    lilypad.close(file, LATER).unwrap();
    // Write starts empty, so the 10 bytes are all that's left. The name keeps
    // its case.
    let big = lilypad.find("/big.bin").unwrap();
    assert_eq!((big.name(), big.size, big.time), ("big.bin", 10, LATER));
    assert_eq!(lilypad.read(&big), Ok(b"0123456789".to_vec()));
    // It keeps the first of its 3 blocks, and the other 2 are free again.
    assert_eq!(lilypad.used(), Ok(9 - 2));
    // The root still has its 3 entries, in the same order.
    let root = lilypad.superblock().root;
    assert_eq!(names(&lilypad.list(&root).unwrap()), ["README.TXT", "big.bin", "docs"]);
    // Closing a file open for writing straight away empties it.
    let file = lilypad.open("/README.TXT", Mode::Write).unwrap();
    lilypad.close(file, LATER).unwrap();
    let readme = lilypad.find("/README.TXT").unwrap();
    assert_eq!((readme.first, readme.size), (0, 0));
    assert_eq!(lilypad.used(), Ok(9 - 2 - 1));
}

#[test]
fn appending_starts_at_the_end_of_whats_there() {
    let mut lilypad = sample_lilypad();
    let mut file = lilypad.open("/docs/hello.txt", Mode::Append).unwrap();
    file.write(b" Bye!").unwrap();
    // A file open for appending can be read as well.
    file.seek(0).unwrap();
    let mut buffer = [0; 5];
    assert_eq!((file.read(&mut buffer), &buffer), (5, b"Hello"));
    lilypad.close(file, LATER).unwrap();
    assert_eq!(contents(&mut lilypad, "/docs/hello.txt"), b"Hello from LilyPad! Bye!");
    // Appending to a file that isn't there makes it.
    for line in [&b"one\n"[..], b"two\n"] {
        let mut file = lilypad.open("/docs/log.txt", Mode::Append).unwrap();
        file.write(line).unwrap();
        lilypad.close(file, LATER).unwrap();
    }
    assert_eq!(contents(&mut lilypad, "/docs/log.txt"), b"one\ntwo\n");
}

#[test]
fn writes_go_over_whats_there_and_on_past_the_end() {
    let mut lilypad = sample_lilypad();
    let mut file = lilypad.open("/new.bin", Mode::Write).unwrap();
    file.write(b"abcdef").unwrap();
    file.seek(2).unwrap();
    file.write(b"XYZWV").unwrap();
    // A file open for writing can be read back before it's closed.
    file.seek(0).unwrap();
    let mut buffer = [0; 10];
    assert_eq!((file.read(&mut buffer), &buffer[..7]), (7, &b"abXYZWV"[..]));
    lilypad.close(file, LATER).unwrap();
    assert_eq!(contents(&mut lilypad, "/new.bin"), b"abXYZWV");
}

#[test]
fn only_the_directory_that_changes_gets_the_new_time() {
    let mut lilypad = sample_lilypad();
    let file = lilypad.open("/docs/new.txt", Mode::Write).unwrap();
    lilypad.close(file, LATER).unwrap();
    // docs/ changed, so its entry in the root has the new time. The root's
    // own entry, in the superblock, keeps its time, and so does every file
    // that didn't change.
    assert_eq!(lilypad.find("/docs").unwrap().time, LATER);
    assert_eq!(lilypad.superblock().root.time, TIME);
    assert_eq!(lilypad.find("/docs/hello.txt").unwrap().time, TIME);
    assert_eq!(lilypad.find("/README.TXT").unwrap().time, TIME);
}

#[test]
fn a_full_directory_grows_into_a_new_run() {
    let (disk, mut lilypad) = shared_sample();
    // docs/ has 3 slots, one of them free. The first new file takes the free
    // slot, and the others go on the end, until 8 slots fill its block.
    let paths: Vec<String> = (1..=7).map(|i| format!("/docs/{}.txt", i)).collect();
    for path in &paths[..6] {
        let mut file = lilypad.open(path, Mode::Write).unwrap();
        file.write(path.as_bytes()).unwrap();
        lilypad.close(file, LATER).unwrap();
    }
    assert_eq!(lilypad.find("/docs").unwrap().size, 512);
    // A ninth entry needs a second block.
    let mut file = lilypad.open(&paths[6], Mode::Write).unwrap();
    file.write(paths[6].as_bytes()).unwrap();
    lilypad.close(file, LATER).unwrap();
    let docs = lilypad.find("/docs").unwrap();
    assert_eq!(docs.size, 9 * 64);
    // It was in block 7, with the root right after it, so it moved.
    assert_ne!(docs.first, 7);
    let listed = ["hello.txt", "1.txt", "empty.txt", "2.txt", "3.txt", "4.txt", "5.txt", "6.txt", "7.txt"];
    assert_eq!(names(&lilypad.list(&docs).unwrap()), listed);
    // Everything reads back after mounting the disk again.
    let mut again = LilyPad::mount(disk).unwrap();
    for path in &paths {
        assert_eq!(contents(&mut again, path), path.as_bytes());
    }
    assert_eq!(contents(&mut again, "/docs/hello.txt"), b"Hello from LilyPad!");
}

#[test]
fn deleting_a_file_frees_its_blocks_and_its_slot() {
    let mut lilypad = sample_lilypad();
    assert_eq!(lilypad.delete("/BIG.bin", LATER), Ok(()));
    assert_eq!(lilypad.find("/big.bin").err(), Some("no such file or directory"));
    assert_eq!(lilypad.used(), Ok(9 - 3));
    // Its slot is left free, so the root keeps its size, and the next new
    // file goes there.
    let root = lilypad.superblock().root;
    assert_eq!((root.size, root.time), (3 * 64, LATER));
    let file = lilypad.open("/new.txt", Mode::Write).unwrap();
    lilypad.close(file, LATER).unwrap();
    let root = lilypad.superblock().root;
    assert_eq!(root.size, 3 * 64);
    assert_eq!(names(&lilypad.list(&root).unwrap()), ["README.TXT", "new.txt", "docs"]);
    // An empty file has no blocks to free.
    assert_eq!(lilypad.delete("/docs/empty.txt", LATER), Ok(()));
    assert_eq!(lilypad.used(), Ok(9 - 3));
    // Only files are deleted.
    assert_eq!(lilypad.delete("/big.bin", LATER), Err("no such file or directory"));
    assert_eq!(lilypad.delete("/docs", LATER), Err("is a directory"));
    assert_eq!(lilypad.delete("/", LATER), Err("that's the root directory"));
}

#[test]
fn mkdir_makes_an_empty_directory() {
    let mut lilypad = sample_lilypad();
    assert_eq!(lilypad.mkdir("/games", LATER), Ok(()));
    let games = lilypad.find("/games").unwrap();
    assert!(games.is_directory());
    // An empty directory has no blocks, like an empty file.
    assert_eq!((games.first, games.size, games.time), (0, 0, LATER));
    assert_eq!(lilypad.list(&games), Ok(Vec::new()));
    // The root changed, so it gets the time too.
    assert_eq!(lilypad.superblock().root.time, LATER);
    // Directories and files can go in it.
    assert_eq!(lilypad.mkdir("/games/frog", LATER), Ok(()));
    let mut file = lilypad.open("/games/frog/hop.rbt", Mode::Write).unwrap();
    file.write(b"Hop();").unwrap();
    lilypad.close(file, LATER).unwrap();
    assert_eq!(contents(&mut lilypad, "/Games/Frog/HOP.rbt"), b"Hop();");
    // A name is only used once in a directory, whatever its case.
    assert_eq!(lilypad.mkdir("/GAMES", LATER), Err("already exists"));
    assert_eq!(lilypad.mkdir("/readme.txt", LATER), Err("already exists"));
    assert_eq!(lilypad.mkdir("/nowhere/x", LATER), Err("no such file or directory"));
    assert_eq!(lilypad.mkdir("/", LATER), Err("that's the root directory"));
    assert_eq!(lilypad.mkdir("/a b", LATER), Err("a name is 1 to 32 printable ASCII characters, without spaces or '/'"));
}

#[test]
fn only_empty_directories_are_removed() {
    let mut lilypad = sample_lilypad();
    lilypad.mkdir("/games", LATER).unwrap();
    lilypad.mkdir("/games/frog", LATER).unwrap();
    let file = lilypad.open("/games/frog/hop.rbt", Mode::Write).unwrap();
    lilypad.close(file, LATER).unwrap();
    assert_eq!(lilypad.rmdir("/games/frog", LATER), Err("the directory isn't empty"));
    assert_eq!(lilypad.rmdir("/README.TXT", LATER), Err("not a directory"));
    assert_eq!(lilypad.rmdir("/nothing", LATER), Err("no such file or directory"));
    assert_eq!(lilypad.rmdir("/", LATER), Err("that's the root directory"));
    // With its file deleted, frog/ is empty, but it still has a block,
    // holding a free slot. Removing it frees that block, and then games/ is
    // empty too.
    lilypad.delete("/games/frog/hop.rbt", LATER).unwrap();
    let used = lilypad.used().unwrap();
    assert_eq!(lilypad.rmdir("/games/frog", LATER), Ok(()));
    assert_eq!(lilypad.used(), Ok(used - 1));
    assert_eq!(lilypad.rmdir("/GAMES", LATER), Ok(()));
    assert_eq!(lilypad.used(), Ok(used - 2));
    assert_eq!(lilypad.find("/games").err(), Some("no such file or directory"));
}

#[test]
fn a_file_is_saved_to_a_new_run_before_its_old_one_is_freed() {
    let (disk, mut lilypad) = shared_sample();
    // README.TXT is in block 2, and big.bin starts in block 3, so 600 bytes,
    // which need 2 blocks, move it to a new run.
    let mut file = lilypad.open("/README.TXT", Mode::Write).unwrap();
    file.write(&[7; 600]).unwrap();
    lilypad.close(file, LATER).unwrap();
    let readme = lilypad.find("/README.TXT").unwrap();
    assert_ne!(readme.first, 2);
    // The old block still holds the old contents: it was freed, not written
    // over. Being free, it's the next one handed out.
    assert_eq!(read_block(&mut disk.clone(), 2)[..8], *b"Welcome!");
    assert_eq!(lilypad.allocate(1), Ok(2));
    // The rest of the new run's last block is zeros.
    let last = read_block(&mut disk.clone(), readme.first as u64 + 1);
    assert_eq!((&last[..88], &last[88..]), (&[7; 88][..], &[0; 424][..]));
}

#[test]
fn every_change_ends_with_one_flush() {
    let (disk, mut lilypad) = shared_sample();
    lilypad.mkdir("/games", LATER).unwrap();
    assert_eq!(flushes(&disk.take_log()), (1, true));
    let file = lilypad.open("/games/a.txt", Mode::Write).unwrap();
    assert!(disk.take_log().is_empty());
    lilypad.close(file, LATER).unwrap();
    assert_eq!(flushes(&disk.take_log()), (1, true));
    lilypad.delete("/games/a.txt", LATER).unwrap();
    assert_eq!(flushes(&disk.take_log()), (1, true));
    lilypad.rmdir("/games", LATER).unwrap();
    assert_eq!(flushes(&disk.take_log()), (1, true));
}

#[test]
fn the_file_closed_last_wins() {
    let mut lilypad = sample_lilypad();
    // Two files open on the same path each have their own contents.
    let mut first = lilypad.open("/README.TXT", Mode::Write).unwrap();
    let mut second = lilypad.open("/readme.txt", Mode::Append).unwrap();
    first.write(b"first").unwrap();
    second.write(b" and second").unwrap();
    lilypad.close(first, LATER).unwrap();
    assert_eq!(contents(&mut lilypad, "/README.TXT"), b"first");
    lilypad.close(second, LATER).unwrap();
    assert_eq!(contents(&mut lilypad, "/README.TXT"), b"Welcome! and second");
    // Neither left blocks behind.
    assert_eq!(lilypad.used(), Ok(9));
}

#[test]
fn closing_fails_if_the_files_place_has_gone() {
    let mut lilypad = sample_lilypad();
    lilypad.mkdir("/games", LATER).unwrap();
    // Its directory was removed while it was open.
    let file = lilypad.open("/games/a.txt", Mode::Write).unwrap();
    lilypad.rmdir("/games", LATER).unwrap();
    assert_eq!(lilypad.close(file, LATER), Err("no such file or directory"));
    // A directory took its name while it was open.
    let file = lilypad.open("/thing", Mode::Write).unwrap();
    lilypad.mkdir("/thing", LATER).unwrap();
    assert_eq!(lilypad.close(file, LATER), Err("is a directory"));
    // Neither left blocks behind: the root, and thing/ with no blocks.
    assert_eq!(lilypad.used(), Ok(9));
}

#[test]
fn rename_moves_an_entry_but_not_its_blocks() {
    let (disk, mut lilypad) = shared_sample();
    let hello = lilypad.find("/docs/hello.txt").unwrap();
    assert_eq!(lilypad.rename("/docs/hello.txt", "/Hi.txt", LATER), Ok(()));
    // The entry has its new name, with the same blocks, size and time.
    let hi = lilypad.find("/hi.txt").unwrap();
    assert_eq!((hi.name(), hi.first, hi.size, hi.time), ("Hi.txt", hello.first, hello.size, TIME));
    assert_eq!(lilypad.find("/docs/hello.txt").err(), Some("no such file or directory"));
    // Both directories changed, so both get the time. One flush ends it, and
    // no blocks were used up or left behind.
    assert_eq!(lilypad.find("/docs").unwrap().time, LATER);
    assert_eq!(lilypad.superblock().root.time, LATER);
    assert_eq!(flushes(&disk.take_log()), (1, true));
    assert_eq!(lilypad.used(), Ok(9));
    // It's all there after mounting the disk again.
    let mut again = LilyPad::mount(disk).unwrap();
    assert_eq!(contents(&mut again, "/hi.txt"), b"Hello from LilyPad!");
    let docs = again.find("/docs").unwrap();
    assert_eq!(names(&again.list(&docs).unwrap()), ["empty.txt"]);
}

#[test]
fn a_rename_in_the_same_directory_reuses_the_slot() {
    let mut lilypad = sample_lilypad();
    assert_eq!(lilypad.rename("/README.TXT", "/Notes.txt", LATER), Ok(()));
    assert_eq!(contents(&mut lilypad, "/notes.txt"), b"Welcome!");
    // README.TXT's slot was freed first, so the new entry takes its place.
    let root = lilypad.superblock().root;
    assert_eq!(names(&lilypad.list(&root).unwrap()), ["Notes.txt", "big.bin", "docs"]);
    assert_eq!((root.size, root.time), (3 * 64, LATER));
}

#[test]
fn a_directory_moves_with_everything_in_it() {
    let (disk, mut lilypad) = shared_sample();
    lilypad.mkdir("/papers", TIME).unwrap();
    assert_eq!(lilypad.rename("/docs", "/papers/Docs", LATER), Ok(()));
    assert_eq!(lilypad.find("/docs").err(), Some("no such file or directory"));
    // Only its place changed, not what's in it, so it keeps its time.
    let docs = lilypad.find("/papers/docs").unwrap();
    assert_eq!((docs.name(), docs.is_directory(), docs.time), ("Docs", true, TIME));
    assert_eq!(lilypad.find("/papers").unwrap().time, LATER);
    // Its files came with it. papers/ took one more block.
    let mut again = LilyPad::mount(disk).unwrap();
    assert_eq!(contents(&mut again, "/papers/docs/hello.txt"), b"Hello from LilyPad!");
    assert_eq!(again.used(), Ok(10));
}

#[test]
fn rename_refuses_what_it_cant_do() {
    let (disk, mut lilypad) = shared_sample();
    assert_eq!(lilypad.rename("/nothing", "/x", LATER), Err("no such file or directory"));
    assert_eq!(lilypad.rename("/", "/x", LATER), Err("that's the root directory"));
    // The new name mustn't be taken, whatever its case, so a name can't
    // change only its case either.
    assert_eq!(lilypad.rename("/README.TXT", "/big.bin", LATER), Err("already exists"));
    assert_eq!(lilypad.rename("/README.TXT", "/DOCS", LATER), Err("already exists"));
    assert_eq!(lilypad.rename("/README.TXT", "/readme.txt", LATER), Err("already exists"));
    // The new place has to be a directory that's there.
    assert_eq!(lilypad.rename("/README.TXT", "/nowhere/x", LATER), Err("no such file or directory"));
    assert_eq!(lilypad.rename("/README.TXT", "/big.bin/x", LATER), Err("not a directory"));
    assert_eq!(lilypad.rename("/docs", "/", LATER), Err("that's the root directory"));
    // A directory can't go inside itself, however the path is spelled.
    assert_eq!(lilypad.rename("/docs", "/docs/inside", LATER), Err("a directory may not be placed within itself"));
    assert_eq!(lilypad.rename("/docs", "/DOCS/./x/../inside", LATER), Err("a directory may not be placed within itself"));
    // The new name follows the rules.
    let long = format!("/{}", "x".repeat(33));
    assert_eq!(lilypad.rename("/README.TXT", &long, LATER), Err("a name is 1 to 32 printable ASCII characters, without spaces or '/'"));
    // Nothing was written.
    assert!(disk.take_log().is_empty());
}

#[test]
fn a_directory_can_move_into_one_whose_name_starts_like_its_own() {
    let mut lilypad = sample_lilypad();
    lilypad.mkdir("/doc", TIME).unwrap();
    // docs/ starts with the letters of doc/, but it isn't inside doc/.
    assert_eq!(lilypad.rename("/doc", "/docs/doc", LATER), Ok(()));
    assert!(lilypad.find("/docs/doc").unwrap().is_directory());
}

#[test]
fn delete_tree_deletes_a_directory_and_everything_in_it() {
    let (disk, mut lilypad) = shared_sample();
    // games/ holds a file and frog/, which holds two more files and an empty
    // directory.
    for path in ["/games", "/games/frog", "/games/frog/empty"] {
        lilypad.mkdir(path, TIME).unwrap();
    }
    for path in ["/games/list.txt", "/games/frog/hop.rbt", "/games/frog/jump.rbt"] {
        let mut file = lilypad.open(path, Mode::Write).unwrap();
        file.write(&[1; 700]).unwrap();
        lilypad.close(file, TIME).unwrap();
    }
    assert_eq!(lilypad.used(), Ok(9 + 2 + 3 * 2));
    disk.take_log();
    assert_eq!(lilypad.delete_tree("/Games", LATER), Ok(()));
    // Every block they had is free again, the root got the time, and the
    // last thing written was a flush.
    assert_eq!(lilypad.find("/games").err(), Some("no such file or directory"));
    assert_eq!(lilypad.used(), Ok(9));
    assert_eq!(lilypad.superblock().root.time, LATER);
    assert!(flushes(&disk.take_log()).1);
    let mut again = LilyPad::mount(disk).unwrap();
    assert_eq!(again.used(), Ok(9));
    assert_eq!(again.find("/games").err(), Some("no such file or directory"));
}

#[test]
fn delete_tree_deletes_a_file_too_but_never_the_root() {
    let (disk, mut lilypad) = shared_sample();
    // What it refuses, it refuses before deleting anything.
    assert_eq!(lilypad.delete_tree("/", LATER), Err("that's the root directory"));
    assert_eq!(lilypad.delete_tree("/docs/..", LATER), Err("that's the root directory"));
    assert_eq!(lilypad.delete_tree("/nothing", LATER), Err("no such file or directory"));
    assert!(disk.take_log().is_empty());
    assert_eq!(lilypad.delete_tree("/big.bin", LATER), Ok(()));
    assert_eq!(lilypad.find("/big.bin").err(), Some("no such file or directory"));
    assert_eq!(lilypad.used(), Ok(9 - 3));
}

#[test]
fn delete_tree_works_up_from_the_deepest_directory() {
    let mut lilypad = sample_lilypad();
    // 20 directories, one inside the next, each with a file.
    let mut path = String::new();
    for _ in 0..20 {
        path.push_str("/deep");
        lilypad.mkdir(&path, TIME).unwrap();
        let mut file = lilypad.open(&format!("{}/note.txt", path), Mode::Write).unwrap();
        file.write(b"down").unwrap();
        lilypad.close(file, TIME).unwrap();
    }
    assert_eq!(lilypad.used(), Ok(9 + 20 + 20));
    assert_eq!(lilypad.delete_tree("/deep", LATER), Ok(()));
    assert_eq!(lilypad.used(), Ok(9));
}

#[test]
fn a_file_that_still_fits_stays_in_its_run() {
    let (disk, mut lilypad) = shared_sample();
    // big.bin has blocks 3 to 5. Its new 1,000 bytes need only 2 of them, so
    // it keeps blocks 3 and 4.
    let mut file = lilypad.open("/big.bin", Mode::Write).unwrap();
    file.write(&[7; 1000]).unwrap();
    lilypad.close(file, LATER).unwrap();
    let big = lilypad.find("/big.bin").unwrap();
    assert_eq!((big.first, big.size, big.time), (3, 1000, LATER));
    assert_eq!(contents(&mut lilypad, "/big.bin"), [7; 1000]);
    // It wrote its own blocks, then the root, then the root's entry in the
    // superblock, and only then the bitmap, to free block 5. Then a flush.
    assert_eq!(disk.take_log(), [Some(3), Some(4), Some(8), Some(0), Some(1), None]);
    assert_eq!(lilypad.used(), Ok(9 - 1));
    assert_eq!(lilypad.allocate(1), Ok(5));
    // The rest of its last block is zeros, where the old contents went on.
    let last = read_block(&mut disk.clone(), 4);
    assert_eq!((&last[..488], &last[488..]), (&[7; 488][..], &[0; 24][..]));
    // A file that keeps its length stays too.
    let mut file = lilypad.open("/README.TXT", Mode::Write).unwrap();
    file.write(b"Bonjour!").unwrap();
    lilypad.close(file, LATER).unwrap();
    assert_eq!(lilypad.find("/README.TXT").unwrap().first, 2);
    assert_eq!(read_block(&mut disk.clone(), 2)[..8], *b"Bonjour!");
}

#[test]
fn a_file_that_grows_takes_the_free_blocks_right_after_it() {
    let mut lilypad = sample_lilypad();
    // Deleting hello.txt frees block 6, right after big.bin's blocks 3 to 5.
    lilypad.delete("/docs/hello.txt", LATER).unwrap();
    let mut file = lilypad.open("/big.bin", Mode::Append).unwrap();
    file.write(&[1; 500]).unwrap();
    lilypad.close(file, LATER).unwrap();
    // 2,000 bytes need 4 blocks, so big.bin took block 6 and stayed put.
    let big = lilypad.find("/big.bin").unwrap();
    assert_eq!((big.first, big.size), (3, 2000));
    assert_eq!(lilypad.used(), Ok(9));
    let mut expected = big_contents();
    expected.extend_from_slice(&[1; 500]);
    assert_eq!(contents(&mut lilypad, "/big.bin"), expected);
    // docs/ is in block 7, so a fifth block means a move, to the first free
    // run. Its 4 old blocks are freed once it's there.
    let mut file = lilypad.open("/big.bin", Mode::Append).unwrap();
    file.write(&[2; 100]).unwrap();
    lilypad.close(file, LATER).unwrap();
    let big = lilypad.find("/big.bin").unwrap();
    assert_eq!((big.first, big.size), (9, 2100));
    assert_eq!(lilypad.used(), Ok(9 - 4 + 5));
    expected.extend_from_slice(&[2; 100]);
    assert_eq!(contents(&mut lilypad, "/big.bin"), expected);
}

#[test]
fn a_directory_changes_where_it_is() {
    let (disk, mut lilypad) = shared_sample();
    // Making a directory rewrites the root in its block, 8, then its entry
    // in the superblock, and needs nothing from the bitmap.
    lilypad.mkdir("/games", LATER).unwrap();
    assert_eq!(disk.take_log(), [Some(8), Some(0), None]);
    // Deleting a file rewrites docs/ in block 7, then its entry in the root,
    // and the bitmap changes only to free the file's block.
    lilypad.delete("/docs/hello.txt", LATER).unwrap();
    assert_eq!(disk.take_log(), [Some(7), Some(8), Some(1), None]);
    assert_eq!(lilypad.find("/docs").unwrap().first, 7);
    assert_eq!(lilypad.superblock().root.first, 8);
}

#[test]
fn a_directory_that_needs_another_block_takes_the_next_one_if_free() {
    let mut lilypad = sample_lilypad();
    // The root, in block 8, has 3 entries. Five more fill its block.
    for i in 1..=5 {
        lilypad.mkdir(&format!("/d{i}"), LATER).unwrap();
    }
    let root = lilypad.superblock().root;
    assert_eq!((root.first, root.size), (8, 512));
    // The ninth entry needs a second block, and block 9 is free, so the root
    // takes it and stays where it is.
    lilypad.mkdir("/d6", LATER).unwrap();
    let root = lilypad.superblock().root;
    assert_eq!((root.first, root.size), (8, 9 * 64));
    assert_eq!(lilypad.used(), Ok(10));
    assert_eq!(lilypad.list(&root).unwrap().len(), 9);
}

#[test]
fn a_full_lilypad_can_still_move_and_delete() {
    let mut lilypad = sample_lilypad();
    // One file takes all 55 free blocks, 9 to 63, and the root takes its
    // entry in the block it already has.
    let mut file = lilypad.open("/fill.bin", Mode::Write).unwrap();
    file.write(&[3; 55 * 512]).unwrap();
    lilypad.close(file, LATER).unwrap();
    assert_eq!(lilypad.used(), Ok(64));
    // Nothing that needs a block fits now: not a new file, and not fill.bin
    // growing past the end of LilyPad.
    let full = Err("LilyPad has no free run of that length");
    for path in ["/more.txt", "/fill.bin"] {
        let mut file = lilypad.open(path, Mode::Append).unwrap();
        file.write(b"x").unwrap();
        assert_eq!(lilypad.close(file, LATER), full);
    }
    assert_eq!(lilypad.find("/fill.bin").unwrap().size, 55 * 512);
    // Taking an entry out of a directory needs no blocks, so moving and
    // deleting still work.
    assert_eq!(lilypad.rename("/README.TXT", "/docs/README.TXT", LATER), Ok(()));
    assert_eq!(lilypad.delete("/fill.bin", LATER), Ok(()));
    assert_eq!(lilypad.used(), Ok(9));
}
