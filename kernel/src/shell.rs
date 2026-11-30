// A command prompt.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::arch::asm;
use ribbit::{calc, notes};
use storage::{BlockDevice, SECTOR_SIZE};
use crate::{ata, boot, frames, fs, heap, keyboard, paging, rtc, selftest, speaker, timer, vga};
use crate::keyboard::Key;
use crate::{print, println};

const MAX_LINE: usize = 78;
const PROMPT_MAX: usize = 40;

pub fn run(boot_info: &boot::BootInfo) -> ! {
    println!("FroggeOS shell. Type 'help' for a list of commands.");

    let mut pending = String::new();
    let mut line = [0u8; MAX_LINE];
    let mut len = 0;
    let mut pos = 0;
    let mut history: Vec<String> = Vec::new();
    let mut back = 0;
    let mut draft = String::new();
    let mut vars = calc::Variables::new();
    let mut functions = calc::Functions::new();
    let mut cwd = String::from("/");
    let mut max = show_prompt(&cwd);

    loop {
        match wait_for_key() {
            Key::Char('\n') => {
                let text = core::str::from_utf8(&line[..len]).unwrap();
                if text.trim().is_empty() && !pending.is_empty() {
                    for _ in 0..len + 2 {
                        print!("\x08");
                    }
                } else {
                    println!();
                }
                len = 0;
                pos = 0;
                back = 0;
                if !text.trim().is_empty() {
                    if !pending.is_empty() {
                        pending.push('\n');
                    }
                    pending.push_str(text);
                    if !calc::is_complete(&pending) {
                        print!(". ");
                        max = MAX_LINE;
                        continue;
                    }
                }
                if !pending.is_empty() {
                    history.push(pending.clone());
                    run_command(&pending, &history, &mut vars, &mut functions, boot_info, &mut cwd);
                    pending.clear();
                }
                max = show_prompt(&cwd);
            },
            Key::Char('\x08') => {
                if pos > 0 {
                    line.copy_within(pos..len, pos - 1);
                    pos -= 1;
                    len -= 1;
                    vga::cursor_left(1);
                    redraw(&line[pos..len], 1);
                }
            },
            Key::Char(c) => {
                if len < max {
                    line.copy_within(pos..len, pos + 1);
                    line[pos] = c as u8;
                    len += 1;
                    pos += 1;
                    print!("{}", c);
                    redraw(&line[pos..len], 0);
                }
            },
            Key::Delete => {
                if pos < len {
                    line.copy_within(pos + 1..len, pos);
                    len -= 1;
                    redraw(&line[pos..len], 1);
                }
            },
            Key::Left => {
                if pos > 0 {
                    pos -= 1;
                    vga::cursor_left(1);
                }
            },
            Key::Right => {
                if pos < len {
                    print!("{}", line[pos] as char);
                    pos += 1;
                }
            },
            Key::Home => {
                vga::cursor_left(pos);
                pos = 0;
            },
            Key::End => {
                print!("{}", core::str::from_utf8(&line[pos..len]).unwrap());
                pos = len;
            },
            Key::Up => {
                if let Some(entry) = recall(&history, back + 1, max) {
                    if back == 0 {
                        draft = String::from(core::str::from_utf8(&line[..len]).unwrap());
                    }
                    back += 1;
                    len = replace_line(&mut line, pos, len, entry);
                    pos = len;
                }
            }
            Key::Down if back > 0 => {
                back -= 1;
                let text = if back == 0 { &draft } else { recall(&history, back, max).unwrap() };
                len = replace_line(&mut line, pos, len, text);
                pos = len;
            },
            Key::Ctrl('c') => {
                println!("{}^C", core::str::from_utf8(&line[pos..len]).unwrap());
                len = 0;
                pos = 0;
                back = 0;
                pending.clear();
                max = show_prompt(&cwd);
            },
            _ => {}
        }
    }
}

fn wait_for_key() -> Key {
    loop {
        if let Some(key) = keyboard::read_key() {
            return key;
        }
        unsafe { asm!("hlt") };
    }
}

fn recall(history: &[String], back: usize, max: usize) -> Option<&String> {
    history.iter().rev().filter(|entry| !entry.contains('\n') && entry.len() <= max).nth(back - 1)
}

fn prompt(cwd: &str) -> String {
    if cwd.len() + 2 <= PROMPT_MAX {
        format!("{}> ", cwd)
    } else {
        format!("...{}> ", &cwd[cwd.len() + 5 - PROMPT_MAX..])
    }
}

fn show_prompt(cwd: &str) -> usize {
    let prompt = prompt(cwd);
    print!("{}", prompt);
    MAX_LINE + 2 - prompt.len()
}

fn replace_line(line: &mut [u8], pos: usize, len: usize, text: &str) -> usize {
    print!("{}", core::str::from_utf8(&line[pos..len]).unwrap());
    for _ in 0..len {
        print!("\x08");
    }
    line[..text.len()].copy_from_slice(text.as_bytes());
    print!("{}", text);
    text.len()
}

fn redraw(rest: &[u8], blanks: usize) {
    print!("{}", core::str::from_utf8(rest).unwrap());
    for _ in 0..blanks {
        print!(" ");
    }
    vga::cursor_left(rest.len() + blanks);
}

pub struct Kernel {
    pub printed: bool   // the line has printed something or cleared the screen
}

impl calc::Host for Kernel {
    fn write(&mut self, text: &str) {
        print!("{}", text);
        self.printed = true;
    }

    fn clear(&mut self) {
        vga::clear_screen();
        self.printed = true;
    }

    fn uptime_ms(&self) -> i64 {
        (timer::ticks() * 1000 / timer::HZ) as i64
    }

    fn beep(&mut self, hz: u32, ms: u64) {
        speaker::beep(hz, ms);
    }

    fn sleep(&mut self, ms: u64) {
        timer::sleep(ms);
    }

    fn cancelled(&mut self) -> bool { keyboard::take_ctrl_c() }
}

fn run_command(
    line: &str,
    history: &[String],
    vars: &mut calc::Variables,
    functions: &mut calc::Functions,
    boot_info: &boot::BootInfo,
    cwd: &mut String
) {
    let mut words = line.split_whitespace();
    let Some(command) = words.next() else {
        return;
    };

    match command {
        "help" => {
            println!("help         show this list");
            println!("clear        clear the screen");
            println!("echo <text>  print <text>");
            println!("uptime       time since the timer started");
            println!("date         show the date and time");
            println!("beep         play a tone: beep [hz] [ms], 440 Hz for 200 ms by default");
            println!("play         play a tune: play C4 E4 G4:500 R C5 (125 ms a note)");
            println!("history      list the commands typed so far");
            println!("heap         show how much of the heap is used");
            println!("mem          list the memory the BIOS reports");
            println!("disk         show the disk's model and size");
            println!("ls [path]    list a directory, or show a file's size and date");
            println!("cat <file>   print a file");
            println!("cd [dir]     change the current directory (/ if none is given)");
            println!("pwd          print the current directory");
            println!("cp <a> <b>   copy file a to b, or into b if it's a directory");
            println!("mv <a> <b>   move a to b, or into b if it's a directory");
            println!("rm [-r] <p>  delete a file, or with -r a directory and all it holds");
            println!("mkdir <dir>  make a directory");
            println!("rmdir <dir>  remove an empty directory");
            println!("walk <addr>  show how the page tables map an address");
            println!("selftest     check that the kernel's parts still work");
            println!("vars         list the stored variables");
            println!("lang         view a list of the current language features for Ribbit")
        },
        "clear" => vga::clear_screen(),
        "echo" => {
            let text = line.trim_start()["echo".len()..].trim();
            println!("{}", text);
        },
        "uptime" => {
            let ticks = timer::ticks();
            println!("{}.{:02} seconds", ticks / timer::HZ, ticks % timer::HZ);
        },
        "date" => {
            let now = rtc::now();
            println!(
                "{}-{:02}-{:02} {:02}:{:02}:{:02}",
                now.year, now.month, now.day, now.hour, now.minute, now.second
            );
        },
        "beep" => {
            let hz = words.next().map_or(Some(440), |word| word.parse().ok());
            let ms = words.next().map_or(Some(200), |word| word.parse().ok());
            match (hz, ms) {
                (Some(hz @ 20..=20_000), Some(ms @ 0..=10_000)) => speaker::beep(hz, ms),
                _ => println!("beep values must be between 20-20,000 hz and ms: 0-10,000 ms"),
            }
        },
        "play" => {
            let tune = line.trim_start()["play".len()..].trim();
            match notes::parse(tune) {
                Ok(tune) => {
                    for note in tune {
                        if keyboard::take_ctrl_c() {
                            println!("^C");
                            break;
                        }
                        match note.hz {
                            Some(hz) => speaker::beep(hz, note.ms),
                            None => timer::sleep(note.ms),
                        }
                    }
                },
                Err(word) => println!("'{}' is not a valid notation", word),
            }
        },
        "history" => {
            for (i, entry) in history.iter().enumerate() {
                println!("{:>3}  {}", i + 1, entry.replace('\n', "\n     "));
            }
        },
        "heap" => {
            let (in_use, reusable, allocations) = heap::stats();
            println!(
                "{} bytes in use by {} allocations, {} bytes free for reuse",
                in_use, allocations, reusable
            );
            let (size, unit) = readable(heap::size() as u64);
            println!("{} {} mapped at {:#X}", size, unit, heap::START);
        },
        "mem" => {
            let mut usable = 0;
            for region in boot_info.regions() {
                let (size, unit) = readable(region.length);
                println!("{:>#12X}  {:>3} {}  {}", region.base, size, unit, region.kind_name());
                if region.kind == boot::USABLE {
                    usable += region.length;
                }
            }
            let (size, unit) = readable(usable);
            println!("{} {} usable", size, unit);
            let free = frames::free_count();
            let (size, unit) = readable(free as u64 * frames::FRAME_SIZE);
            println!("{} {} free ({} frames)", size, unit, free);
        },
        "disk" => match ata::identify() {
            Some(disk) => {
                let (size, unit) = readable(disk.sectors() * SECTOR_SIZE as u64);
                println!("{}: {} sectors ({} {})", disk.model(), disk.sectors(), size, unit);
            },
            None => println!("no ATA disk available on the primary channel"),
        },
        "ls" => report("ls", fs::ls(cwd, words.next().unwrap_or("."))),
        "cat" => match words.next() {
            Some(path) => report("cat", fs::cat(cwd, path)),
            None => println!("usage: cat <file>"),
        },
        "cd" => report("cd", fs::cd(cwd, words.next().unwrap_or("/"))),
        "pwd" => println!("{}", cwd),
        "cp" => match (words.next(), words.next()) {
            (Some(from), Some(to)) => report("cp", fs::cp(cwd, from, to)),
            _ => println!("usage: cp <file> <path>"),
        }
        "mv" => match (words.next(), words.next()) {
            (Some(from), Some(to)) => report("mv", fs::mv(cwd, from, to)),
            _ => println!("usage: mv <path> <path>"),
        },
        "rm" => match (words.next(), words.next()) {
            (Some("-r"), Some(path)) => report("rm", fs::rm(cwd, path, true)),
            (Some(path), None) if path != "-r" => report("rm", fs::rm(cwd, path, false)),
            _ => println!("usage: rm [-r] <path>"),
        }
        "mkdir" => match words.next() {
            Some(path) => report("mkdir", fs::mkdir(cwd, path)),
            None => println!("usage: mkdir <dir>"),
        }
        "rmdir" => match words.next() {
            Some(path) => report("rmdir", fs::rmdir(cwd, path)),
            None => println!("usage: rmdir <dir>"),
        }
        "walk" => {
            let word = words.next().unwrap_or("");
            let digits = word.strip_prefix("0x").unwrap_or(word);
            let Ok(virt) = u64::from_str_radix(digits, 16) else {
                println!("usage: walk <hex address>, e.g. 'walk 0xB8000'");
                return;
            };
            for step in paging::walk(virt) {
                print!("{:<4} [{:>3}] = {:>#10X}  ", step.table, step.index, step.entry);
                match step.target {
                    paging::Target::Table(addr) => println!("table at {:#X}", addr),
                    paging::Target::Page(addr, size) => {
                        let (size, unit) = readable(size);
                        println!("{} {} page at {:#X}", size, unit, addr);
                    },
                    paging::Target::Missing => println!("not present"),
                }
            }
            match paging::translate(virt) {
                Some(phys) => println!("{:#X} maps to {:#X}", virt, phys),
                None => println!("{:#X} isn't mapped", virt),
            }
        },
        "selftest" => {
            selftest::run();
        },
        "vars" => {
            for (name, variable) in vars.iter() {
                let constant = if variable.constant { "const " } else { "" };
                println!("{}{} {} = {}", constant, variable.value.type_name(), name, variable.value);
            }
        },
        "lang" => _language_breakdown(),
        _ => {
            let mut kernel = Kernel { printed: false };
            match calc::evaluate(line, vars, functions, &mut kernel) {
                Ok(Some(value)) => println!("{}", value),
                Ok(None) => {},
                Err(failure) => match failure.at {
                    Some(at) => mark(line, at, &failure.error, kernel.printed, prompt(cwd).len()),
                    None => println!("Error: {}", failure.error),
                }
            }
        },
    }
}

fn readable(bytes: u64) -> (u64, &'static str) {
    const KB: u64 = 1 << 10;
    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;
    let (unit, name) = match bytes {
        GB.. => (GB, "GB"),
        MB.. => (MB, "MB"),
        KB.. => (KB, "KB"),
        _ => (1, "bytes")
    };
    ((bytes + unit / 2) / unit, name)
}

fn _language_breakdown() {
    println!("-----------------------------------------------");
    println!("The following operators are available:");
    println!("math: + - * / %   compare: == != < <= > >=   logic: && || !");
    println!("bits: & | ^ ~ << >>   assign: = += -= *= /= %= &= |= ^= <<= >>= ++ --");
    println!("-----------------------------------------------");
    println!("The following types are available:");
    println!("Int64 (42, 0x2A), Boolean (true), Char ('A'), String (\"hi\"), Void (functions)");
    println!("-----------------------------------------------");
    println!("The following language keywords are available:");
    println!("if, else, while, do, for, break, continue, return, assert,");
    println!("var, const, true, false");
    println!("-----------------------------------------------");
    println!("The following language features are available:");
    println!("Statements: each ends with ';', except after a block's '}}'");
    println!("Variables: Int64 x = 5; var y = x + 1; const Int64 N = 3; then x = 6;");
    println!("Loops: do {{ x++; }} while (x < 9); runs its body before the first check");
    println!("Checks: assert x > 0, \"x must be positive\"; (the message is optional)");
    println!("Strings: \"Hi, \" + name, s[0], s.Length, escapes \\n \\t \\\\ \\\" \\' \\0 \\x41");
    println!("Interpolation: $\"x = {{x}}, hex {{x:X8}}\"");
    println!("Built-ins: Console.WriteLine(x), Write(x), Clear(); Timer.Uptime() in ms");
    println!("Functions: Int64 Sq(Int64 n) {{ return n * n; }}, then Sq(5);");
    println!("Multi-line: an open {{ continues on '. ' lines, and a blank line runs it");
}

// Prints the error a command ended with if it had one.
fn report(command: &str, result: Result<(), &str>) {
    if let Err(error) = result {
        println!("{}: {}", command, error);
    }
}

// Displays a mistake found during processing.
fn mark(code: &str, at: usize, error: &calc::Error, printed: bool, prompt: usize) {
    let start = code [..at].rfind('\n').map_or(0, |i| i + 1);
    let end = code[at..].find('\n').map_or(code.len(), |i| at + i);
    let width = (at - start + 3).min(MAX_LINE + 2);
    if end == code.len() && !printed {
        let indent = if start == 0 { prompt } else { 2 };
        println!("{:>width$}", "^", width = (at - start + indent + 1).min(MAX_LINE+ 2));
        println!("Error: {}", error);
    } else {
        println!("  {}", &code[start..end]);
        println!("{:>width$}", "^");
        let number = code[..start].matches('\n').count() + 1;
        println!("Error on line {}: {}", number, error);
    }
}
