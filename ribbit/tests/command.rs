// The command line's parser: splitting a line at spaces and quotes, checking
// the words against the arguments a command takes, and its usage text.

use ribbit::command::{Arg, Kind, Values, explain, parse, split, usage};

// rm, cp, echo and help as the shell declares them, and beep as an example
// of a number and an option, since no command takes one yet.
const BEEP: &[Arg] = &[
    Arg::positional("hz", Kind::Int64, "the pitch, from 20 to 20,000 Hz").default("440"),
    Arg::option("ms", Kind::Int64, "how long, up to 10,000 ms").default("200"),
];
const RM: &[Arg] = &[
    Arg::flag("recursive", "r", "delete a directory and all of its contents"),
    Arg::positional("path", Kind::Text, "the file or directory to remove"),
];
const CP: &[Arg] = &[
    Arg::positional("from", Kind::Text, "the file to copy"),
    Arg::positional("to", Kind::Text, "the new filepath or directory"),
];
const ECHO: &[Arg] = &[Arg::rest("text", "the text to print")];
const HELP: &[Arg] = &[Arg::positional("command", Kind::Text, "the command to further describe").default("")];

// The words in `line`, which has to split.
fn words(line: &str) -> Vec<String> {
    split(line).unwrap()
}

// What parse() makes of `line`, the words after a command's name.
fn parsed(args: &[Arg], line: &str) -> Result<Values, String> {
    parse(args, &words(line))
}

// The message parse() gives for `line`.
fn mistake(args: &[Arg], line: &str) -> String {
    parsed(args, line).err().unwrap()
}

#[test]
fn words_are_split_at_spaces() {
    assert_eq!(words("cp  a.txt\tb.txt "), ["cp", "a.txt", "b.txt"]);
    assert_eq!(words(""), Vec::<String>::new());
    assert_eq!(words("   "), Vec::<String>::new());
}

#[test]
fn quotes_make_one_word_of_several() {
    assert_eq!(words("echo \"two  spaces\" after"), ["echo", "two  spaces", "after"]);
    // A quote can start or end in the middle of a word, and "" is an empty
    // word.
    assert_eq!(words("a\"b c\"d \"\""), ["ab cd", ""]);
    // \" inside quotes is a quote. Anywhere else, \ is just a \.
    assert_eq!(words("echo \"say \\\"hi\\\"\" a\\b"), ["echo", "say \"hi\"", "a\\b"]);
    assert_eq!(split("echo \"oops"), Err("missing a closing \""));
}

#[test]
fn positional_words_go_in_order_and_can_have_defaults() {
    let values = parsed(CP, "a.txt docs").unwrap();
    assert_eq!((values.text("from"), values.text("to")), ("a.txt", "docs"));
    assert_eq!(mistake(CP, "a.txt"), "missing <to>");
    assert_eq!(mistake(CP, ""), "missing <from>");
    assert_eq!(mistake(CP, "a b c"), "unexpected 'c'");
    // One with a default can be left out.
    let values = parsed(BEEP, "").unwrap();
    assert_eq!((values.int("hz"), values.int("ms")), (440, 200));
    assert_eq!(parsed(BEEP, "880").unwrap().int("hz"), 880);
    assert_eq!(parsed(HELP, "").unwrap().text("command"), "");
}

#[test]
fn numbers_are_checked() {
    assert_eq!(mistake(BEEP, "loud"), "'loud' is not a number");
    assert_eq!(mistake(BEEP, "--ms=long"), "'long' is not a number");
    // A word that starts with - is an option, even a negative number.
    assert_eq!(mistake(BEEP, "-5"), "no option -5 exists");
}

#[test]
fn an_option_takes_its_value_after_a_space_or_an_equals_sign() {
    for line in ["--ms 50", "--ms=50", "880 --ms 50", "--ms 50 880"] {
        assert_eq!(parsed(BEEP, line).unwrap().int("ms"), 50, "{line}");
    }
    assert_eq!(parsed(BEEP, "--ms 50 880").unwrap().int("hz"), 880);
    // Given twice, the last one counts.
    assert_eq!(parsed(BEEP, "--ms 50 --ms=60").unwrap().int("ms"), 60);
    assert_eq!(mistake(BEEP, "--ms"), "--ms requires a value");
    assert_eq!(mistake(BEEP, "--loud"), "no option --loud exists");
    // An option has only its long name.
    assert_eq!(mistake(BEEP, "-m 50"), "no option -m exists");
    // A positional word's name isn't an option.
    assert_eq!(mistake(BEEP, "--hz 880"), "no option --hz exists");
}

#[test]
fn a_flag_is_off_unless_its_given() {
    let values = parsed(RM, "a.txt").unwrap();
    assert_eq!((values.flag("recursive"), values.text("path")), (false, "a.txt"));
    for line in ["-r docs", "--recursive docs", "docs -r"] {
        let values = parsed(RM, line).unwrap();
        assert_eq!((values.flag("recursive"), values.text("path")), (true, "docs"), "{line}");
    }
    assert_eq!(mistake(RM, "--recursive=yes docs"), "--recursive does not take a value");
    assert_eq!(mistake(RM, "-x docs"), "no option -x exists");
    assert_eq!(mistake(RM, "-rf docs"), "no option -rf exists");
    assert_eq!(mistake(RM, "-r"), "missing <path>");
    // A - on its own is a word.
    assert_eq!(parsed(RM, "-").unwrap().text("path"), "-");
}

#[test]
fn the_rest_takes_every_word_from_its_place_on() {
    assert_eq!(parsed(ECHO, "").unwrap().rest("text"), Vec::<String>::new());
    assert_eq!(parsed(ECHO, "a \"b  c\" d").unwrap().rest("text"), ["a", "b  c", "d"]);
    // Once it's started, words that look like options are words too...
    assert_eq!(parsed(ECHO, "hi -r --x").unwrap().rest("text"), ["hi", "-r", "--x"]);
    // ...but not before.
    assert_eq!(mistake(ECHO, "-n hi"), "no option -n exists");
}

#[test]
fn usage_shows_what_a_command_takes() {
    assert_eq!(usage("beep", BEEP), "usage: beep [hz] [--ms <ms>]");
    assert_eq!(usage("rm", RM), "usage: rm [-r] <path>");
    assert_eq!(usage("cp", CP), "usage: cp <from> <to>");
    assert_eq!(usage("echo", ECHO), "usage: echo [text...]");
    assert_eq!(usage("help", HELP), "usage: help [command]");
    assert_eq!(usage("pwd", &[]), "usage: pwd");
}

#[test]
fn explain_adds_what_a_command_does_and_a_line_for_each_argument() {
    let beep = [
        "usage: beep [hz] [--ms <ms>]",
        "Plays a tone on the PC speaker.",
        "  hz               the pitch, from 20 to 20,000 Hz (default 440)",
        "  --ms <ms>        how long, up to 10,000 ms (default 200)",
    ];
    assert_eq!(explain("beep", "Plays a tone on the PC speaker.", BEEP), beep.join("\n") + "\n");
    let rm = [
        "usage: rm [-r] <path>",
        "Deletes a file.",
        "  -r, --recursive  delete a directory and all of its contents",
        "  path             the file or directory to remove",
    ];
    assert_eq!(explain("rm", "Deletes a file.", RM), rm.join("\n") + "\n");
    // An empty default isn't shown, and a command with no arguments has no
    // lines for them.
    assert_eq!(explain("help", "Helps.", HELP), "usage: help [command]\nHelps.\n  command          the command to further describe\n");
    assert_eq!(explain("pwd", "Prints the current directory.", &[]), "usage: pwd\nPrints the current directory.\n");
}

#[test]
#[should_panic(expected = "no argument is named size")]
fn asking_for_an_argument_that_was_never_declared_is_a_bug() {
    parsed(CP, "a b").unwrap().text("size");
}
