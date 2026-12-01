// A command prompt.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::arch::asm;
use ribbit::{calc, complete, notes};
use ribbit::command::{Arg, Kind, Values, explain, parse, split, usage};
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
    let mut cycle: Option<Cycle> = None;
    let mut vars = calc::Variables::new();
    let mut functions = calc::Functions::new();
    let mut cwd = String::from("/");
    let mut max = show_prompt(&cwd);

    loop {
        let key = wait_for_key();
        if !matches!(key, Key::Tab | Key::ShiftTab) {
            cycle = None;
        }
        match key {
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
            },
            Key::Down if back > 0 => {
                back -= 1;
                let text = if back == 0 { &draft } else { recall(&history, back, max).unwrap() };
                len = replace_line(&mut line, pos, len, text);
                pos = len;
            },
            Key::Tab | Key::ShiftTab if pending.is_empty() => {
                if cycle.is_none() {
                    cycle = completions(core::str::from_utf8(&line[..pos]).unwrap(), &cwd);
                }
                if let Some(current) = &mut cycle {
                    let at = complete::next(current.at, current.matches.len(), matches!(key, Key::ShiftTab));
                    current.at = Some(at);
                    let name = current.matches[at].as_str();
                    let total = len - (pos - current.start) + name.len();
                    if total <= max {
                        line.copy_within(pos..len, current.start + name.len());
                        line[current.start..current.start + name.len()].copy_from_slice(name.as_bytes());
                        vga::cursor_left(pos - current.start);
                        print!("{}", name);
                        pos = current.start + name.len();
                        redraw(&line[pos..total], len.saturating_sub(total));
                        len = total;
                    }
                }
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

// Tab-cycling behavior.
struct Cycle {
    start: usize,           // where the token starts in the line
    matches: Vec<String>,   // each name in full, sorted
    at: Option<usize>,      // the location in the line once Tab has created one
}

// Possible completions for the word ending at `before`.
#[inline(never)]
fn completions(before: &str, cwd: &str) -> Option<Cycle> {
    let start = before.rfind(' ').map_or(0, |space| space + 1);
    let word = &before[start..];
    let mut matches = Vec::new();
    match before[..start].split_whitespace().next() {
        None | Some("help") => {
            for name in complete::matches(word, commands().iter().map(|command| command.name)) {
                matches.push(String::from(name));
            }
        },
        Some(first) if commands().iter().any(|command| command.name == first) => {
            let folder = &word[..word.rfind('/').map_or(0, |slash| slash + 1)];
            let names = fs::names(cwd, folder).ok()?;
            for name in complete::matches(&word[folder.len()..], names.iter().map(String::as_str)) {
                matches.push(format!("{}{}", folder, name));
            }
        },
        Some(_) => return None,
    }
    if matches.is_empty() {
        return None;
    }
    Some(Cycle { start, matches, at: None })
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
    pub printed: bool,   // the line has printed something or cleared the screen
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

struct Shell<'a> {
    history: &'a [String],
    vars: &'a calc::Variables,
    boot_info: &'a boot::BootInfo,
    cwd: &'a mut String,
}

struct Command {
    name: &'static str,
    about: &'static str,
    args: &'static [Arg],
    run: fn(&Values, &mut Shell),
}

// Declares a command.
macro_rules! command {
    ($($field:ident: $value:expr),* $(,)?) => {
        const _: () = {
            #[used]
            #[unsafe(link_section = ".commands")]
            static COMMAND: Command = Command { $($field: $value),* };
        };
    };
}

// Returns an array of all commands declared by the `command!` macro.
// noinspection RsUnsafeError
fn commands() -> &'static [Command] {
    unsafe extern "Rust" {
        static __commands_start: Command;
        static __commands_end: Command;
    }
    let start = &raw const __commands_start;
    let end = &raw const __commands_end;
    let count = (end as usize - start as usize) / size_of::<Command>();
    // SAFETY: The section holds nothing but Commands, back to back, and unchanging.
    unsafe { core::slice::from_raw_parts(start, count) }
}

// Selftest-facing command checker.
pub fn check_commands() -> Result<(), &'static str> {
    let commands = commands();
    if !commands.iter().any(|command| command.name == "help") {
        return Err("there must be a 'help' command");
    }
    for (i, command) in commands.iter().enumerate() {
        if commands[..i].iter().any(|earlier| earlier.name == command.name) {
            return Err("two shell commands may not have the same name");
        }
    }
    Ok(())
}

/* Basic shell commands using lambdas. */
command! {
    name: "clear",
    about: "Clears the shell.",
    args: &[],
    run: |_, _| vga::clear_screen(),
}
command! {
    name: "echo",
    about: "Prints whatever text follows the command.",
    args: &[
        Arg::rest("text", "the text to print")
    ],
    run: |values, _| println!("{}", values.rest("text").join(" ")),
}
command! {
    name: "ls",
    about: "Lists files within a directory or the details of a single file.",
    args: &[
        Arg::positional("path", Kind::Text, "the directory or file").default("."),
    ],
    run: |values, shell| report("ls", fs::ls(shell.cwd, values.text("path"))),
}
command! {
    name: "cat",
    about: "Prints the contents of a file.",
    args: &[
        Arg::positional("file", Kind::Text, "the file to print"),
    ],
    run: |values, shell| report("cat", fs::cat(shell.cwd, values.text("file"))),
}
command! {
    name: "cd",
    about: "Changes the current working directory.",
    args: &[
        Arg::positional("dir", Kind::Text, "the directory to go to").default("/"),
    ],
    run: |values, shell| report("cd", fs::cd(shell.cwd, values.text("dir"))),
}
command! {
    name: "pwd",
    about: "Prints the current working directory.",
    args: &[],
    run: |_, shell| println!("{}", shell.cwd),
}
command! {
    name: "cp",
    about: "Copies a file to a new path or into a directory.",
    args: &[
        Arg::positional("from", Kind::Text, "the file to copy"),
        Arg::positional("to", Kind::Text, "the new filepath or directory"),
    ],
    run: |values, shell| report("cp", fs::cp(shell.cwd, values.text("from"), values.text("to"))),
}
command! {
    name: "mv",
    about: "Moves a file or directory to a new path.",
    args: &[
        Arg::positional("from", Kind::Text, "the file or directory to copy"),
        Arg::positional("to", Kind::Text, "the new filepath or directory"),
    ],
    run: |values, shell| report("mv", fs::mv(shell.cwd, values.text("from"), values.text("to"))),
}
command! {
    name: "rm",
    about: "Deletes a file or directory (using -r)",
    args: &[
        Arg::flag("recursive", "r", "delete a directory and all of its contents"),
        Arg::positional("path", Kind::Text, "the file or directory to remove"),
    ],
    run: |values, shell| report("rm", fs::rm(shell.cwd, values.text("path"), values.flag("recursive"))),
}
command! {
    name: "mkdir",
    about: "Creates a new directory.",
    args: &[
        Arg::positional("dir", Kind::Text, "the new directory"),
    ],
    run: |values, shell| report("mkdir", fs::mkdir(shell.cwd, values.text("dir"))),
}
command! {
    name: "rmdir",
    about: "Removes an empty directory.",
    args: &[
        Arg::positional("dir", Kind::Text, "the empty directory to remove"),
    ],
    run: |values, shell| report("rmdir", fs::rmdir(shell.cwd, values.text("dir"))),
}
command! {
    name: "selftest",
    about: "Performs a self-test on the kernel's internal structure.",
    args: &[],
    run: |_, _| { selftest::run(); },
}
command! {
    name: "lang",
    about: "Lists what the Ribbit language features are.",
    args: &[],
    run: |_, _| { _language_breakdown() },
}

fn run_command(
    line: &str,
    history: &[String],
    vars: &mut calc::Variables,
    functions: &mut calc::Functions,
    boot_info: &boot::BootInfo,
    cwd: &mut String,
) {
    let Some(first) = line.split_whitespace().next() else {
        return;
    };
    // If the first token of a line is a command, we run it.
    if let Some(command) = commands().iter().find(|command| command.name == first) {
        invoke(command, line, &mut Shell { history, vars, boot_info, cwd });
        return;
    }
    // Otherwise, treat as code.
    let mut kernel = Kernel { printed: false };
    match calc::evaluate(line, vars, functions, &mut kernel) {
        Ok(Some(value)) => println!("{}", value),
        Ok(None) => {}
        Err(failure) => match failure.at {
            Some(at) => mark(line, at, &failure.error, kernel.printed, prompt(cwd).len()),
            None => println!("Error: {}", failure.error),
        }
    }
}

// Checks the tokens in `line` against the arguments taken by `command`, then runs it.
fn invoke(command: &Command, line: &str, shell: &mut Shell) {
    let words = match split(line) {
        Ok(words) => words,
        Err(error) => {
            println!("{}: {}", command.name, error);
            return;
        }
    };
    if words.iter().any(|word| word == "--help") {
        print!("{}", explain(command.name, command.about, command.args));
        return;
    }
    match parse(command.args, &words[1..]) {
        Ok(values) => (command.run)(&values, shell),
        Err(error) => {
            println!("{}: {}", command.name, error);
            println!("{}", usage(command.name, command.args));
        }
    }
}

command! {
    name: "help",
    about: "Lists available commands, or explains a single command in further detail.",
    args: &[
        Arg::positional("command", Kind::Text, "the command to further describe").default(""),
    ],
    run: help
}
// Lists all command names, or explains a single command, depending on invocation.
fn help(values: &Values, _: &mut Shell) {
    let name = values.text("command");
    if name.is_empty() {
        let mut names: Vec<&str> = commands().iter().map(|command| command.name).collect();
        complete::sort(&mut names);
        for row in names.chunks(8) {
            for listed in row {
                print!("{:<10}", listed);
            }
            println!()
        }
        println!("Type 'help <command>' to see what a command does and how to use it.");
        return;
    }
    match commands().iter().find(|command| command.name == name) {
        Some(command) => print!("{}", explain(command.name, command.about, command.args)),
        None => println!("help: there's no command called '{}'", name),
    }
}

command! { name: "uptime", about: "Shows the time since the OS started.", args: &[], run: uptime }
fn uptime(_: &Values, _: &mut Shell) {
    let ticks = timer::ticks();
    println!("{}.{:02} seconds", ticks / timer::HZ, ticks % timer::HZ);
}

command! { name: "date", about: "Shows the current date and time.", args: &[], run: date }
fn date(_: &Values, _: &mut Shell) {
    let now = rtc::now();
    println!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}",
        now.year, now.month, now.day, now.hour, now.minute, now.second
    );
}

command! {
    name: "play",
    about: "Plays a tune on the PC speaker",
    args: &[
        Arg::rest("notes", "notes A-1 thru C8, add ':ms' for length, R for a rest")
    ],
    run: play,
}
fn play(values: &Values, _: &mut Shell) {
    let tune = values.rest("notes").join(" ");
    match notes::parse(&tune) {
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
        }
        Err(word) => println!("'{}' is not a valid notation", word),
    }
}

command! { name: "history", about: "Shows the shell history so far.", args: &[], run: history }
fn history(_: &Values, shell: &mut Shell) {
    for (i, entry) in shell.history.iter().enumerate() {
        println!("{:>3}  {}", i + 1, entry.replace('\n', "\n     "));
    }
}

command! { name: "heap", about: "Shows heap usage information", args: &[], run: heap }
fn heap(_: &Values, _: &mut Shell) {
    let (in_use, reusable, allocations) = heap::stats();
    println!(
        "{} bytes in use by {} allocations, {} bytes free for reuse",
        in_use, allocations, reusable
    );
    let (size, unit) = readable(heap::size() as u64);
    println!("{} {} mapped at {:#X}", size, unit, heap::START);
}

command! { name: "mem", about: "Lists the BIOS memory report.", args: &[], run: mem }
fn mem(_: &Values, shell: &mut Shell) {
    let mut usable = 0;
    for region in shell.boot_info.regions() {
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
}

command! { name: "disk", about: "Shows information on the model and size of the hard disk.", args: &[], run: disk }
fn disk(_: &Values, _: &mut Shell) {
    match ata::identify() {
        Some(disk) => {
            let (size, unit) = readable(disk.sectors() * SECTOR_SIZE as u64);
            println!("{}: {} sectors ({} {})", disk.model(), disk.sectors(), size, unit);
        }
        None => println!("no ATA disk available on the primary channel"),
    }
}

command! {
    name: "walk",
    about: "Shows how the page tables map an address.",
    args: &[
        Arg::positional("address", Kind::Text, "the address to view, in hex"),
    ],
    run: walk,
}
fn walk(values: &Values, _: &mut Shell) {
    let word = values.text("address");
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
            }
            paging::Target::Missing => println!("not present"),
        }
    }
    match paging::translate(virt) {
        Some(phys) => println!("{:#X} maps to {:#X}", virt, phys),
        None => println!("{:#X} isn't mapped", virt),
    }
}

command! { name: "vars", about: "Lists the stored variables in scope.", args: &[], run: vars }
fn vars(_: &Values, shell: &mut Shell) {
    for (name, variable) in shell.vars.iter() {
        let constant = if variable.constant { "const " } else { "" };
        println!("{}{} {} = {}", constant, variable.value.type_name(), name, variable.value);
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
    println!("math: + - * / %   compare: == != < <= > >=   logic: && || !   c ? a : b");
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
    println!("Comments: // runs to the end of the line, /* ... */ can span lines");
}

// Prints the error a command ended with if it had one.
fn report(command: &str, result: Result<(), &str>) {
    if let Err(error) = result {
        println!("{}: {}", command, error);
    }
}

// Displays a mistake found during processing.
fn mark(code: &str, at: usize, error: &calc::Error, printed: bool, prompt: usize) {
    let start = code[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = code[at..].find('\n').map_or(code.len(), |i| at + i);
    let width = (at - start + 3).min(MAX_LINE + 2);
    if end == code.len() && !printed {
        let indent = if start == 0 { prompt } else { 2 };
        println!("{:>width$}", "^", width = (at - start + indent + 1).min(MAX_LINE + 2));
        println!("Error: {}", error);
    } else {
        println!("  {}", &code[start..end]);
        println!("{:>width$}", "^");
        let number = code[..start].matches('\n').count() + 1;
        println!("Error on line {}: {}", number, error);
    }
}
