use ribbit::calc::{Functions, Host, Variables, evaluate, is_complete};

// Stands in for the kernel: keeps what Ribbit writes, notes each beep
// as [beep hz ms], has a clock that says 1234 ms plus however long
// the line has slept, and presses Ctrl+C the `cancel_at`-th time
// Ribbit asks (never, if it's 0).
#[derive(Default)]
struct TestHost {
    output: String,
    slept: i64,
    cancel_at: u64,
    asked: u64,
}

impl Host for TestHost {
    fn write(&mut self, text: &str) {
        self.output.push_str(text);
    }

    fn clear(&mut self) {
        self.output.clear();
    }

    fn uptime_ms(&self) -> i64 {
        1234 + self.slept
    }

    fn beep(&mut self, hz: u32, ms: u64) {
        self.output.push_str(&format!("[beep {} {}]", hz, ms));
    }

    fn sleep(&mut self, ms: u64) {
        self.slept += ms as i64;
    }

    fn cancelled(&mut self) -> bool {
        self.asked += 1;
        self.asked == self.cancel_at
    }
}

// What the shell would print after one line: anything the line wrote,
// then its value or error. Ctrl+C is pressed as TestHost describes.
fn shell_output(line: &str, vars: &mut Variables, functions: &mut Functions, cancel_at: u64) -> String {
    let mut host = TestHost { cancel_at, ..TestHost::default() };
    let printed = match evaluate(line, vars, functions, &mut host) {
        Ok(Some(value)) => value.to_string(),
        Ok(None) => String::new(),
        Err(failure) => format!("Error: {}", failure.error),
    };
    host.output + &printed
}

// Types the lines into one shell session and checks what the
// shell would print after each one.
fn check(session: &[(&str, &str)]) {
    let mut vars = Variables::new();
    let mut functions = Functions::new();
    for &(line, expected) in session {
        assert_eq!(shell_output(line, &mut vars, &mut functions, 0), expected, "after typing: {}", line);
    }
}

#[test]
fn arithmetic() {
    check(&[
        ("6 * 7;", "42"),
        ("1 + 2 * 3;", "7"),
        ("(1 + 2) * 3;", "9"),
        ("2 * (3 + 4) - 10 / 5;", "12"),
        ("10 - 3 - 2;", "5"), // left to right
        ("100 / 10 / 5;", "2"),
        ("17 % 5 % 3;", "2"),
        ("-7 / 2;", "-3"), // rounds toward zero, like C
        ("- -5;", "5"), // --5 is an error, as in C# (see shorthand)
        ("-(-(-(2 * 3)));", "-6"),
    ]);
}

#[test]
fn number_errors() {
    check(&[
        ("1 / 0;", "Error: division by zero"),
        ("7 % 0;", "Error: division by zero"),
        ("12345678901234567890;", "Error: number too big"),
        // A number too long to read is "too big"; a result that doesn't fit names its type.
        ("9223372036854775807 + 1;", "Error: Int64 may only hold -9223372036854775808 to 9223372036854775807"),
        ("-9223372036854775807 - 1;", "-9223372036854775808"), // the smallest i64
        ("-9223372036854775807 - 2;", "Error: Int64 may only hold -9223372036854775808 to 9223372036854775807"),
        ("-(-9223372036854775807 - 1);", "Error: Int64 may only hold -9223372036854775808 to 9223372036854775807"),
    ]);
}

#[test]
fn syntax_errors() {
    check(&[
        ("(1 + 2;", "Error: expected ')'"),
        ("1 +", "Error: unexpected end of input"),
        ("1 + );", "Error: expected a number, variable, or '('"),
        ("1 2;", "Error: expected ';'"),
        ("2x;", "Error: expected ';'"),
        ("3 $ 4;", "Error: unexpected character '$'"),
        ("1 # 2;", "Error: unexpected character '#'"),
        ("1 < = 2;", "Error: expected a number, variable, or '('"),
    ]);
}

#[test]
fn variables() {
    check(&[
        ("Int64 x = 6 * 7;", "42"),
        ("x + 1;", "43"),
        ("Int64 y = x - 2;", "40"),
        ("x = x + 1;", "43"),
        ("(x + y) * 2;", "166"),
        ("Int64 Big_1 = 10;", "10"),
        ("big_1;", "Error: 'big_1' is not a command or variable"), // case matters
        ("z + 1;", "Error: 'z' is not a command or variable"),
        // A line that fails changes nothing.
        ("x =", "Error: unexpected end of input"),
        ("x = 1 2;", "Error: expected ';'"),
        ("x = 1 / 0;", "Error: division by zero"),
        ("x = = 5;", "Error: expected a number, variable, or '('"),
        ("x;", "43"),
    ]);
}

#[test]
fn declarations() {
    check(&[
        ("Int64 n = 5;", "5"),
        ("Boolean done = n > 3;", "True"),
        ("Int64 count;", "0"), // everything starts zeroed
        ("Boolean flag;", "False"),
        ("var total = n * 2;", "10"), // var takes the type from the value
        ("var big = total > 5;", "True"),
        ("const Int64 Max = 100;", "100"),
        ("total = Max + 1;", "101"),
        ("y = 5;", "Error: 'y' isn't declared"),
        ("Max = 101;", "Error: 'Max' is a constant"),
        ("Max;", "100"),
        // A variable keeps its type, including one that var picked.
        ("n = true;", "Error: 'n' needs Int64, not Boolean"),
        ("big = 1;", "Error: 'big' needs Boolean, not Int64"),
        ("Int64 bad = false;", "Error: 'bad' needs Int64, not Boolean"),
        ("bad;", "Error: 'bad' is not a command or variable"), // it wasn't declared
        // At the prompt, declaring a name again replaces it.
        ("Boolean n = true;", "True"),
        ("n = false;", "False"),
    ]);
}

#[test]
fn declaration_errors() {
    check(&[
        ("var v;", "Error: expected '='"),
        ("const Int64 C;", "Error: expected '='"),
        ("const var c = 1;", "Error: expected a type"),
        ("Int64 5 = 3;", "Error: expected a name"),
        ("Int64 if = 3;", "Error: expected a name"),
        ("Int64 = 5;", "Error: expected a name"),
        ("Int64 x 5;", "Error: expected ';'"),
    ]);
}

#[test]
fn block_scope() {
    check(&[
        // A block's variables end at its `}`.
        ("if (true) { Int64 t = 1; }; t;", "Error: 't' is not a command or variable"),
        ("Int64 n = 0; while (n < 3) { Int64 sq = n * n; n = n + 1; }; n;", "3"),
        ("sq;", "Error: 'sq' is not a command or variable"),
        // Code in a block can see and change the prompt's variables.
        ("Int64 x = 1; if (true) { x = 5; }; x;", "5"),
        // A block may hide a prompt variable until its `}`, like a C# local
        // hiding a field.
        ("Int64 seen = 0; if (true) { Int64 x = 9; seen = x; }; seen;", "9"),
        ("x;", "5"),
        // An inner block can see an enclosing block's variables...
        ("Int64 r = 0; if (true) { Int64 a = 2; if (true) { r = a * 10; } }; r;", "20"),
        // ...but, as in C#, can't reuse their names, and a block can't declare
        // the same name twice.
        ("if (true) { Int64 a = 1; if (true) { Int64 a = 2; } }", "Error: 'a' is already declared"),
        ("if (true) { Int64 a = 1; Int64 a = 2; }", "Error: 'a' is already declared"),
        // Sibling blocks can reuse a name, because the first one's is gone.
        ("if (true) { Int64 a = 1; } else { Int64 a = 2; }; if (true) { Int64 a = 3; }", ""),
        // Each round of a loop is a fresh block.
        ("Int64 s = 0; Int64 i = 0; while (i < 4) { Int64 d = i * 2; s = s + d; i = i + 1; }; s;", "12"),
        ("if (true) { const Int64 K = 3; K = 4; }", "Error: 'K' is a constant"),
        // A block that fails leaves nothing behind.
        ("if (true) { Int64 q = 1; q = 1 / 0; }", "Error: division by zero"),
        ("q;", "Error: 'q' is not a command or variable"),
    ]);
}

#[test]
fn mistyped_commands() {
    check(&[
        // A mistyped command has no ;, but is reported as a mistyped command.
        ("hepl", "Error: 'hepl' is not a command or variable"),
        ("ecoh hi", "Error: 'ecoh' is not a command or variable"),
        ("foo =", "Error: unexpected end of input"),
        // Once x is a variable, `x y` is a syntax error, not a mistyped
        // command, and so is x without its ;.
        ("Int64 x = 5;", "5"),
        ("x y", "Error: expected ';'"),
        ("x", "Error: expected ';'"),
    ]);
}

#[test]
fn comparisons() {
    check(&[
        ("1 < 2;", "True"),
        ("2 < 1;", "False"),
        ("3 <= 3;", "True"),
        ("5 >= 5;", "True"),
        ("2 == 2;", "True"),
        ("2 != 2;", "False"),
        ("1 + 2 == 3;", "True"), // + comes before ==
        ("true == 1 < 2;", "True"), // < comes before ==, as in C#
        ("Boolean big = 7 > 3;", "True"),
        ("big == false;", "False"),
        // A comparison gives a Boolean, and a Boolean isn't a number.
        ("(1 < 2) + (3 < 4);", "Error: '+' needs Int64, not Boolean"),
        ("3 > 2 > 1;", "Error: '>' needs Int64, not Boolean"),
        ("1 == true;", "Error: '==' needs Int64, not Boolean"),
        ("true == 1;", "Error: '==' needs Boolean, not Int64"),
    ]);
}

#[test]
fn booleans() {
    check(&[
        ("true;", "True"),
        ("!true;", "False"),
        ("!!true;", "True"),
        ("true && false;", "False"),
        ("true || false;", "True"),
        ("true || true && false;", "True"), // && comes before ||
        ("1 < 2 && 2 < 3;", "True"),
        ("!(1 > 2);", "True"),
        ("var t = true; var f = !t; t != f;", "True"),
        ("!1;", "Error: '!' needs Boolean, not Int64"),
        ("-true;", "Error: '-' needs Int64, not Boolean"),
        ("true + 1;", "Error: '+' needs Int64, not Boolean"),
        ("1 && true;", "Error: '&&' needs Boolean, not Int64"),
    ]);
}

#[test]
fn short_circuit() {
    check(&[
        // && and || skip the right side when the left side decides the answer.
        ("false && 1 / 0 == 0;", "False"),
        ("true || 1 / 0 == 0;", "True"),
        ("true && 1 / 0 == 0;", "Error: division by zero"),
        ("Int64 x = 0; x != 0 && 10 / x > 1;", "False"),
        // Types are checked before the line runs, so a skipped right side is too.
        ("false && 5;", "Error: '&&' needs Boolean, not Int64"),
    ]);
}

#[test]
fn statements() {
    check(&[
        ("Int64 x = 1; Int64 y = 2; x + y;", "3"),
        // Every statement ends with ;, at the prompt too...
        ("x + y", "Error: expected ';'"),
        ("x = 1 y = 2;", "Error: expected ';'"),
        ("if (true) { x = 2 }", "Error: expected ';'"),
        // ...except one that ends with a block's }, though a ; there does no harm.
        ("if (true) { x = 2; } x;", "2"),
        ("while (false) { } for (; false;) { } x;", "2"),
        ("if (true) { x = 3; }; x;", "3"),
        (";", ""),
        (";;", ""),
        ("}", "Error: unexpected '}'"),
        ("x = 4; }", "Error: unexpected '}'"),
    ]);
}

#[test]
fn if_else() {
    check(&[
        ("Int64 x = 5; Int64 y; if (x > 3) { y = 1; } else { y = 2; }", ""),
        ("y;", "1"),
        ("if (x > 9) { y = 1; } else { y = 2; }; y;", "2"),
        ("Int64 z; if (false) { z = 1; }; z;", "0"),
        ("if (true) { z = 1; }; z;", "1"),
        ("if (1) { z = 2; }", "Error: if needs Boolean, not Int64"), // write (x != 0)
        ("Int64 n = 7; Int64 c; if (n < 5) { c = 1; } else if (n < 10) { c = 2; } else { c = 3; }; c;", "2"),
        ("if x > 1 { y = 1; }", "Error: expected '(' after if or while"),
        ("if (1 > 0 { 2; }", "Error: expected ')'"),
        ("if (1) y = 1;", "Error: expected '{'"),
        ("if (1) { y = 1;", "Error: expected '}'"),
        ("if = 5;", "Error: expected '(' after if or while"),
        ("else;", "Error: expected a number, variable, or '('"),
    ]);
}

#[test]
fn while_loops() {
    check(&[
        ("Int64 i = 0; Int64 s = 0; while (i < 10) { i = i + 1; s = s + i; }; s;", "55"),
        ("i = 0; while (i < 1000000) { i = i + 1; }; i;", "1000000"), // just fits
        ("while (true) {}", "Error: loop stopped after 1000000 rounds"),
        ("while (1) {}", "Error: while needs Boolean, not Int64"),
        // Statements before an error stay done: i is still 0.
        ("i = 0; while (i < 3) { i = i + 1 / 0; }", "Error: division by zero"),
        ("i;", "0"),
    ]);
}

#[test]
fn do_while() {
    check(&[
        // A do loop checks its condition after each round...
        ("Int64 n = 0; do { n++; } while (n < 3); n;", "3"),
        // ...so its body always runs at least once, unlike a while's.
        ("Int64 runs = 0; do { runs++; } while (false); runs;", "1"),
        ("Int64 w = 0; while (false) { w++; } w;", "0"),
        // That suits counting digits, where 0 still has one.
        ("Int64 Digits(Int64 n) { Int64 d = 0; do { d++; n /= 10; } while (n > 0); return d; }", ""),
        ("Digits(0);", "1"),
        ("Digits(12345);", "5"),
        // break and continue work as in the other loops. continue goes to the check.
        ("n = 0; do { n++; if (n == 2) { break; } } while (true); n;", "2"),
        ("Int64 odd = 0; Int64 i = 0; do { i++; if (i % 2 == 0) { continue; } odd += i; } while (i < 9); odd;", "25"),
        // The body is a block, so its variables are gone by the check.
        ("do { Int64 inner = 1; } while (inner < 3);", "Error: 'inner' is not a command or variable"),
        // Unlike while and for, it ends with its condition, so it needs its ;.
        ("do { n++; } while (n < 5)", "Error: expected ';'"),
        // Errors.
        ("do { } while (1);", "Error: do needs Boolean, not Int64"),
        ("do { } while (true);", "Error: loop stopped after 1000000 rounds"),
        ("do { }", "Error: expected 'while'"),
        ("do { } while n < 5;", "Error: expected '(' after if or while"),
        ("do n++; while (n < 5);", "Error: expected '{'"),
    ]);
}

#[test]
fn for_loops() {
    check(&[
        ("Int64 s = 0; for (Int64 i = 1; i <= 10; i = i + 1) { s = s + i; }; s;", "55"),
        // The loop's own variable is gone after the loop...
        ("i;", "Error: 'i' is not a command or variable"),
        // ...and it can hide a prompt variable until the loop ends.
        ("Int64 i = 100; for (Int64 i = 0; i < 3; i = i + 1) {}; i;", "100"),
        // A prompt variable can be the counter, and keeps its last value.
        ("Int64 n = 0; for (n = 1; n < 1000; n = n * 2) {}; n;", "1024"),
        // Any part can be left out. With no condition it loops until a break.
        ("Int64 k = 0; for (; k < 3;) { k = k + 1; }; k;", "3"),
        ("for (;;) {}", "Error: loop stopped after 1000000 rounds"),
        // Each round's body is a fresh block inside the loop's own one.
        ("Int64 t = 0; for (Int64 a = 1; a <= 3; a = a + 1) { Int64 sq = a * a; t = t + sq; }; t;", "14"),
        ("for (Int64 a = 0; a < 3; a = a + 1) { Int64 a = 5; }", "Error: 'a' is already declared"),
        (
            "t = 0; for (Int64 a = 1; a <= 3; a = a + 1) { for (Int64 b = 1; b <= 3; b = b + 1) { t = t + a * b; } }; t;",
            "36",
        ),
        ("for (; 1;) {}", "Error: for needs Boolean, not Int64"),
    ]);
}

#[test]
fn break_continue() {
    check(&[
        ("Int64 n = 0; while (true) { n = n + 1; if (n == 5) { break; } }; n;", "5"),
        ("for (;;) { n = n + 1; if (n >= 8) { break; } }; n;", "8"),
        // Nothing after a break runs.
        ("Int64 m = 0; while (true) { break; m = 99; }; m;", "0"),
        // continue skips the rest of the round...
        (
            "Int64 odd = 0; Int64 i = 0; while (i < 10) { i = i + 1; if (i % 2 == 0) { continue; } odd = odd + i; }; odd;",
            "25",
        ),
        // ...but a for's last part still runs, so the loop still counts.
        ("odd = 0; for (Int64 j = 1; j <= 10; j = j + 1) { if (j % 2 == 0) { continue; } odd = odd + j; }; odd;", "25"),
        // break only leaves the innermost loop.
        (
            "Int64 c = 0; for (Int64 a = 0; a < 3; a = a + 1) { for (Int64 b = 0; b < 3; b = b + 1) { if (b == 1) { break; } c = c + 1; } }; c;",
            "3",
        ),
        // A return inside a loop leaves the loop and the function at once...
        ("Int64 FirstPower(Int64 over) { for (Int64 p = 1; ; p = p * 2) { if (p > over) { return p; } } }", ""),
        ("FirstPower(100);", "128"),
        // ...and afterwards a declaration still goes to the prompt.
        ("FirstPower(5); Int64 after = 1;", "1"),
        ("after;", "1"),
    ]);
}

#[test]
fn loop_errors() {
    check(&[
        ("break;", "Error: break and continue are only allowed within a loop body"),
        ("continue;", "Error: break and continue are only allowed within a loop body"),
        ("if (true) { break; }", "Error: break and continue are only allowed within a loop body"),
        ("Void Stop() { break; }", "Error: break and continue are only allowed within a loop body"),
        // A for's last part isn't inside the loop's body.
        ("for (;; break) {}", "Error: break and continue are only allowed within a loop body"),
        ("for Int64 i = 0; i < 3; i = i + 1) {}", "Error: expected '(' after 'for'"),
        ("for (Int64 i = 0; i < 3) {}", "Error: expected ';'"),
        ("for (Int64 i = 0; i < 3; i = i + 1 {}", "Error: expected ')'"),
        ("for (;;) break;", "Error: expected '{'"),
    ]);
}

#[test]
fn asserts() {
    check(&[
        ("Int64 x = 5;", "5"),
        // A check that holds does nothing...
        ("assert x > 0;", ""),
        ("assert x == 5, \"x should be 5\";", ""),
        // ...and one that fails stops the line, with its message if it has one.
        ("assert x < 0;", "Error: assertion failed"),
        ("assert x < 0, \"x must be negative\";", "Error: assertion failed: x must be negative"),
        // The message can be any value. As in Python, it's only worked out
        // when the check fails.
        ("assert x < 0, $\"x is {x}\";", "Error: assertion failed: x is 5"),
        ("assert x < 0, x * 2;", "Error: assertion failed: 10"),
        ("assert true, 1 / 0;", ""),
        // What ran before a failed check stays done.
        ("x = 6; assert x == 5; x = 7;", "Error: assertion failed"),
        ("x;", "6"),
        // A check is a statement, so it works in blocks and functions too.
        ("Void Positive(Int64 n) { assert n > 0, \"n must be positive\"; }", ""),
        ("Positive(3);", ""),
        ("Positive(-3);", "Error: assertion failed: n must be positive"),
        // Errors.
        ("assert x;", "Error: assert needs Boolean, not Int64"),
        ("assert;", "Error: expected a number, variable, or '('"),
        ("assert x > 0, ;", "Error: expected a number, variable, or '('"),
        ("assert x > 0 \"why\";", "Error: expected ';'"),
    ]);
}

#[test]
fn shorthand() {
    check(&[
        ("Int64 x = 5;", "5"),
        ("x += 3;", "8"),
        ("x -= 1;", "7"),
        ("x *= 2 + 1;", "21"), // the whole right side first: x = x * (2 + 1)
        ("x /= 4;", "5"),
        ("x %= 3;", "2"),
        // x++ prints the new value, like x += 1.
        ("x++;", "3"),
        ("x--; x--;", "1"),
        ("x;", "1"),
        // The usual step of a for.
        ("Int64 s = 0; for (Int64 i = 0; i < 5; i++) { s += i; }; s;", "10"),
        ("for (Int64 i = 10; i > 0; i -= 3) { s++; }; s;", "14"),
        // Like x = x + 1, they need a declared Int64 that can change.
        ("y++;", "Error: 'y' is not a command or variable"),
        ("const Int64 C = 1; C += 1;", "Error: 'C' is a constant"),
        ("Boolean b = true; b++;", "Error: '+' needs Int64, not Boolean"),
        ("x += true;", "Error: '+' needs Int64, not Boolean"),
        ("x /= 0;", "Error: division by zero"),
        ("Int64 big = 9223372036854775807; big++;", "Error: Int64 may only hold -9223372036854775808 to 9223372036854775807"),
        // -- is always one token, as in C#: --5 isn't 5, but - -5 is.
        ("--5;", "Error: '++' and '--' only work as a statement"),
        ("++x;", "Error: '++' and '--' only work as a statement"),
        // Not inside an expression yet (LANGUAGE.md §6).
        ("Int64 y = x++;", "Error: '++' and '--' only work as a statement"),
        ("x;", "1"),
    ]);
}

#[test]
fn bits() {
    check(&[
        ("0x2A;", "42"),
        ("0xff + 0XFF;", "510"),
        ("0x7FFFFFFFFFFFFFFF;", "9223372036854775807"),
        ("0x8000000000000000;", "Error: number too big"),
        ("0x;", "Error: expected hex digits after '0x'"),
        ("0xG;", "Error: expected hex digits after '0x'"),
        ("12 & 10;", "8"),
        ("12 | 10;", "14"),
        ("12 ^ 10;", "6"),
        ("~0;", "-1"),
        ("~5;", "-6"),
        ("1 << 4;", "16"),
        ("-16 >> 2;", "-4"), // keeps the sign
        // As in C#: no overflow check, and only the low 6 bits of the count.
        ("1 << 63;", "-9223372036854775808"),
        ("1 << 64;", "1"),
        // C#'s order: << comes after + and before the comparisons, then & ^ |.
        ("1 << 2 + 1;", "8"),
        ("1 | 2 ^ 3 & 4;", "3"), // 1 | (2 ^ (3 & 4))
        ("0xF0 & ~0x30 | 1 << 2;", "196"),
        // C's trap: x & 1 == 0 means x & (1 == 0). Strict Booleans catch it.
        ("Int64 x = 6;", "6"),
        ("x & 1 == 0;", "Error: '&' needs Int64, not Boolean"),
        ("(x & 1) == 0;", "True"),
        // On Booleans, & | ^ always use both sides: no short-circuit.
        ("true & false;", "False"),
        ("true | false;", "True"),
        ("true ^ true;", "False"),
        ("false & 1 / 0 == 0;", "Error: division by zero"),
        ("false && 1 / 0 == 0;", "False"),
        ("true & 1;", "Error: '&' needs Boolean, not Int64"),
        ("~true;", "Error: '~' needs Int64, not Boolean"),
        // The shorthands.
        ("Int64 f = 0xF; f &= 6;", "6"),
        ("f |= 0x10;", "22"),
        ("f ^= 2;", "20"),
        ("f <<= 2;", "80"),
        ("f >>= 4;", "5"),
        ("Boolean ok = true; ok &= false;", "False"),
    ]);
}

#[test]
fn strings() {
    check(&[
        // A String prints as its text, without quotes.
        ("\"hi\";", "hi"),
        ("\"\";", ""),
        ("\"Hi, \" + \"there\";", "Hi, there"),
        ("String name = \"Ribbit\";", "Ribbit"),
        ("\"Hello, \" + name + \"!\";", "Hello, Ribbit!"),
        ("var s = \"a\"; s += \"b\"; s;", "ab"),
        ("const String Greeting = \"hey\";", "hey"),
        // As in C#, + with a String turns the other side into text...
        ("\"x = \" + 6 * 7;", "x = 42"),
        ("\"ok: \" + (1 < 2);", "ok: True"),
        // ...working left to right, like any other +.
        ("1 + 2 + \"!\";", "3!"),
        ("\"!\" + 1 + 2;", "!12"),
        // Two Strings are equal when they hold the same text.
        ("name == \"Rib\" + \"bit\";", "True"),
        ("name != \"Ribbit\";", "False"),
        // The escapes: \" \\ \n \t \0
        ("\"a\\\"b\\\\c\";", "a\"b\\c"),
        ("\"line\\nnext\";", "line\nnext"),
        ("\"tab\\there\";", "tab\there"),
        ("\"nul\\0\";", "nul\0"),
        // Functions can take and give back Strings.
        ("String Twice(String t) { return t + t; }", ""),
        ("Twice(\"ab\");", "abab"),
        // Errors.
        ("\"abc", "Error: missing a closing \""),
        ("\"a\\qb\";", "Error: unknown escape sequence"),
        ("String t;", "Error: a String must be assigned a value"),
        ("Greeting += \"!\";", "Error: 'Greeting' is a constant"),
        ("name - 1;", "Error: '-' needs Int64, not String"),
        ("-name;", "Error: '-' needs Int64, not String"),
        ("\"a\" < \"b\";", "Error: '<' needs Int64, not String"),
        ("\"a\" & \"b\";", "Error: '&' needs Int64, not String"),
        ("name == 5;", "Error: '==' needs String, not Int64"),
        ("Int64 n = \"5\";", "Error: 'n' needs Int64, not String"),
        ("if (name) {}", "Error: if needs Boolean, not String"),
    ]);
}

#[test]
fn chars() {
    check(&[
        // A Char is one character, and prints as itself.
        ("'A';", "A"),
        ("Char c = 'x';", "x"),
        ("Char nothing;", "\0"), // starts as '\0', like any zeroed value
        ("nothing == '\\0';", "True"),
        // The escapes work in a Char, and \' and \xNN work in Strings too.
        ("'\\n';", "\n"),
        ("'\\'';", "'"),
        ("'\\\\';", "\\"),
        ("'\\x41';", "A"),
        ("\"\\x48\\x69, it\\'s me\";", "Hi, it's me"),
        // Chars compare by their codes.
        ("'a' < 'b';", "True"),
        ("c == 'x';", "True"),
        ("'Z' >= 'a';", "False"),
        // + with a String joins a Char, either way round.
        ("\"a\" + 'b';", "ab"),
        ("'a' + \"b\";", "ab"),
        ("$\"[{c}]\";", "[x]"),
        // s[i] gives the Char at i, counting from 0, and s.Length how many.
        ("String s = \"Ribbit\";", "Ribbit"),
        ("s[0];", "R"),
        ("s[5];", "t"),
        ("\"abc\"[1];", "b"),
        ("s.Length;", "6"),
        ("\"\".Length;", "0"),
        ("(s + \"!\").Length;", "7"),
        ("Int64 count = 0; for (Int64 i = 0; i < s.Length; i++) { if (s[i] == 'b') { count++; } } count;", "2"),
        // Functions can take and give back Chars.
        ("Char First(String t) { return t[0]; }", ""),
        ("First(\"Hop\");", "H"),
        // A Console built-in still needs its brackets.
        ("Console.WriteLine;", "Error: expected '('"),
        // Errors.
        ("'ab';", "Error: a Char may only hold one character"),
        ("'';", "Error: a Char may only hold one character"),
        ("'a", "Error: missing a closing '"),
        ("'\\x7G';", "Error: '\\x' needs two hex digits"),
        ("'\\x80';", "Error: only supports '\\x00' to '\\x7F'"),
        ("s[6];", "Error: index 6 is outside a value of length 6"),
        ("s[-1];", "Error: index -1 is outside a value of length 6"),
        ("s[true];", "Error: an index needs Int64, not Boolean"),
        ("c[0];", "Error: '[]' needs String, not Char"),
        ("s.Size;", "Error: String has no member 'Size'"),
        ("c.Length;", "Error: Char has no member 'Length'"),
        ("s[0;", "Error: expected ']'"),
        ("'a' + 1;", "Error: '+' needs Int64, not Char"),
        ("'a' == \"a\";", "Error: '==' needs Char, not String"),
        ("Char d = \"d\";", "Error: 'd' needs Char, not String"),
        ("Int64 n = 'n';", "Error: 'n' needs Int64, not Char"),
    ]);
    // A '{' inside a Char doesn't open a block.
    assert!(is_complete("Char open = '{';"));
}

#[test]
fn console() {
    check(&[
        ("Console.WriteLine(\"Hello\");", "Hello\n"),
        ("Console.Write(\"a\"); Console.Write(1 + 1); Console.WriteLine();", "a2\n"),
        ("Console.WriteLine(1 < 2);", "True\n"),
        // Loops and functions can print as they run.
        ("for (Int64 i = 1; i <= 3; i++) { Console.WriteLine(\"i = \" + i); }", "i = 1\ni = 2\ni = 3\n"),
        ("Void Greet(String who) { Console.WriteLine(\"Hi, \" + who); }; Greet(\"Ribbit\");", "Hi, Ribbit\n"),
        // A line's own value comes after what it wrote.
        ("Console.Write(\"x is \"); 42;", "x is 42"),
        ("Console.Write(\"gone\"); Console.Clear(); Console.Write(\"fresh\");", "fresh"),
        ("Timer.Uptime();", "1234"), // the test host's clock
        ("Timer.Uptime() + 1;", "1235"),
        // Errors.
        ("Console.ReadLine();", "Error: 'Console.ReadLine' is not a built-in function"),
        ("Console.Write();", "Error: 'Console.Write' takes 1 argument, not 0"),
        ("Console.WriteLine(1, 2);", "Error: 'Console.WriteLine' takes 1 argument, not 2"),
        ("Console.Clear(1);", "Error: 'Console.Clear' takes 0 arguments, not 1"),
        ("Console.WriteLine;", "Error: expected '('"),
        ("Console.", "Error: expected a name after '.'"),
        ("Console.WriteLine(1 / 0);", "Error: division by zero"),
        // As with a Void function of your own, it's found before anything runs.
        ("Int64 n = Console.WriteLine(1);", "Error: 'Console.WriteLine' is void and has no value to be used"),
    ]);
}

#[test]
fn speaker_and_sleep() {
    check(&[
        ("Speaker.Beep(440, 200);", "[beep 440 200]"),
        ("Timer.Sleep(100); Timer.Uptime();", "1334"),
        // A tune: three beeps with a pause after each.
        (
            "for (Int64 n = 1; n <= 3; n++) { Speaker.Beep(220 * n, 50); Timer.Sleep(50); } Timer.Uptime();",
            "[beep 220 50][beep 440 50][beep 660 50]1384",
        ),
        // The limits themselves are allowed.
        ("Speaker.Beep(20, 0); Speaker.Beep(20000, 10000);", "[beep 20 0][beep 20000 10000]"),
        ("Timer.Sleep(0); Timer.Sleep(10000); Timer.Uptime();", "11234"),
        // Errors.
        ("Speaker.Beep(19, 200);", "Error: 'Speaker.Beep' needs 20 - 20000 hz, 0 - 10000 ms"),
        ("Speaker.Beep(440, 10001);", "Error: 'Speaker.Beep' needs 20 - 20000 hz, 0 - 10000 ms"),
        ("Speaker.Beep(\"A\", 200);", "Error: 'Speaker.Beep' needs 20 - 20000 hz, 0 - 10000 ms"),
        ("Timer.Sleep(-1);", "Error: 'Timer.Sleep' needs 0 - 10000 ms"),
        ("Timer.Sleep(true);", "Error: 'Timer.Sleep' needs 0 - 10000 ms"),
        ("Speaker.Beep(440);", "Error: 'Speaker.Beep' takes 2 arguments, not 1"),
        ("Timer.Sleep();", "Error: 'Timer.Sleep' takes 1 argument, not 0"),
        ("Speaker.Boop();", "Error: 'Speaker.Boop' is not a built-in function"),
        ("Int64 t = Timer.Sleep(1);", "Error: 'Timer.Sleep' is void and has no value to be used"),
    ]);
}

#[test]
fn speaker_play() {
    check(&[
        // Each note is a beep, and a rest is a sleep.
        ("Speaker.Play(\"C4 E4 G4:500\");", "[beep 262 125][beep 330 125][beep 392 500]"),
        ("Speaker.Play(\"A4 R:100 A5\"); Timer.Uptime();", "[beep 440 125][beep 880 125]1334"),
        ("Speaker.Play(\"\");", ""),
        // A tune with a mistake plays nothing.
        ("Speaker.Play(\"C4 H4\");", "Error: 'Speaker.Play' needs a valid String of Ribbit notation"),
        ("Speaker.Play(440);", "Error: 'Speaker.Play' needs a String of valid notation"),
        ("Speaker.Play();", "Error: 'Speaker.Play' takes 1 argument, not 0"),
    ]);
}

#[test]
fn ctrl_c() {
    let mut vars = Variables::new();
    let mut functions = Functions::new();
    let mut run = |line: &str, cancel_at: u64| shell_output(line, &mut vars, &mut functions, cancel_at);
    // A loop asks at the start of every round, so Ctrl+C on the fifth
    // ask stops it after four rounds, and the line's work so far stays.
    assert_eq!(run("Int64 n = 0;", 0), "0");
    assert_eq!(run("while (true) { n++; }", 5), "Error: keyboard interrupt (Ctrl+C) pressed");
    assert_eq!(run("n;", 0), "4");
    // Every kind of loop asks, even one that only sleeps.
    assert_eq!(run("do { Timer.Sleep(100); } while (true);", 3), "Error: keyboard interrupt (Ctrl+C) pressed");
    assert_eq!(run("for (Int64 i = 0; i < 10; i++) { }", 10), "Error: keyboard interrupt (Ctrl+C) pressed");
    assert_eq!(run("for (Int64 i = 0; i < 10; i++) { }", 11), ""); // done before the 11th ask
    // So does every function call, which stops a long recursion. (Fib(20)
    // makes 21,891 calls but is only 20 deep, well inside the stack limit.)
    assert_eq!(run("Int64 Fib(Int64 n) { if (n < 2) { return n; } return Fib(n - 1) + Fib(n - 2); }", 0), "");
    assert_eq!(run("Fib(20);", 1000), "Error: keyboard interrupt (Ctrl+C) pressed");
    assert_eq!(run("Fib(10);", 0), "55");
    // Speaker.Play asks before every note.
    assert_eq!(
        run("Speaker.Play(\"C4 D4 E4 F4\");", 3),
        "[beep 262 125][beep 294 125]Error: keyboard interrupt (Ctrl+C) pressed"
    );
    // A line with no loops or calls never asks.
    assert_eq!(run("6 * 7;", 1), "42");
}

#[test]
fn interpolation() {
    check(&[
        ("Int64 x = 42;", "42"),
        ("$\"x = {x}\";", "x = 42"),
        // Always a String, even with nothing but a hole...
        ("$\"{x}\";", "42"),
        ("$\"{x}\" + 1;", "421"),
        // ...and each hole is a whole expression.
        ("$\"{x / 2 + 1} and {x == 42}\";", "22 and True"),
        ("String name = \"Ribbit\"; $\"Hi, {name}!\";", "Hi, Ribbit!"),
        // Hex: X or x, and a width.
        ("$\"hex {x:X}, {255:x}, {x:X8}\";", "hex 2A, ff, 0000002A"),
        ("$\"{-1:X}\";", "FFFFFFFFFFFFFFFF"),
        // {{ and }} are braces, and the usual escapes work.
        ("$\"{{x}} is {x}\";", "{x} is 42"),
        ("$\"tab\\t{x}\";", "tab\t42"),
        ("$\"\";", ""),
        ("for (Int64 i = 1; i <= 2; i++) { Console.WriteLine($\"i = {i}\"); }", "i = 1\ni = 2\n"),
        ("String Show(Int64 n) { return $\"<{n}>\"; }; Show(7);", "<7>"),
        // Errors.
        ("$\"{x\";", "Error: missing closing '}' for string interpolation. escape brackets with '{{'"),
        ("$\"x}\";", "Error: missing opening '{' for string interpolation. escape brackets with '}}'"),
        ("$\"{x y}\";", "Error: an interpolate {hole} may only hold one expression"),
        ("$\"{}\";", "Error: unexpected end of input"),
        ("$\"{x:D}\";", "Error: an interpolation format must be in the style of {n:x8}"),
        ("$\"{x:X999}\";", "Error: an interpolation format must be in the style of {n:x8}"),
        ("$\"{name:X}\";", "Error: hex needs Int64, not String"),
        ("$\"{y}\";", "Error: 'y' is not a command or variable"),
        ("$\"abc", "Error: missing a closing \""),
    ]);
}

#[test]
fn multi_line() {
    // The shell keeps reading lines while a { is still open...
    assert!(!is_complete("Int64 Sq(Int64 n) {"));
    assert!(!is_complete("for (Int64 i = 0; i < 3; i++) {\n    if (i == 1) {\n    }"));
    assert!(!is_complete("{"));
    // ...and runs them once every { has its }.
    assert!(is_complete("Int64 Sq(Int64 n) {\n    return n * n;\n}"));
    assert!(is_complete("{ }"));
    assert!(is_complete("6 * 7;"));
    assert!(is_complete(""));
    // Braces inside strings don't count.
    assert!(is_complete("\"{\""));
    assert!(is_complete("$\"{{ and {1}\""));
    // A mistake counts as ready, so its error shows at once.
    assert!(is_complete("}"));
    assert!(is_complete("\"{"));
    assert!(is_complete("Int64 F() { ` }"));
    // The shell joins the lines with newlines, which only separate tokens.
    check(&[
        ("Int64 Sq(Int64 n) {\n    return n * n;\n}", ""),
        ("Sq(7);", "49"),
        ("for (Int64 i = 1; i <= 2; i++) {\n    Console.WriteLine($\"{i}: {Sq(i)}\");\n}", "1: 1\n2: 4\n"),
        ("Int64 a = 1;\nInt64 b = 2;\na + b;", "3"),
        ("1 +\t2;", "3"),
        // A new line doesn't end a statement, so ; still goes between them.
        ("Int64 c = 1\nc;", "Error: expected ';'"),
        // A blank line runs an unfinished block, which says what's missing.
        ("if (true) {", "Error: expected '}'"),
        ("Int64 F() {\n    return 1;", "Error: expected '}'"),
    ]);
}

#[test]
fn nesting() {
    // A whole 78-character shell line of brackets, 38 deep, fits easily.
    let deep = format!("{}1{};", "(".repeat(38), ")".repeat(38));
    check(&[
        ("var a=0;var b=0;while(a<3){a=a+1;if(a==2){b=b+10;}else{b=b+1;}};b;", "12"),
        ("var i=0;var t=0;while(i<3){var j=0;while(j<4){t=t+1;j=j+1;};i=i+1;};t;", "12"),
        (&deep, "1"),
    ]);
}

// `inside`, in `depth` pairs of brackets.
fn bracketed(depth: usize, inside: &str) -> String {
    format!("{}{}{}", "(".repeat(depth), inside, ")".repeat(depth))
}

#[test]
fn deep_nesting() {
    // Reading a line that nests too deeply stops with an error instead of
    // overflowing the stack, whatever does the nesting.
    let too_deep = "Error: nested too deeply (over 48 KB of stack)";
    let in_hole = |depth| format!("$\"{{{}}}\"", bracketed(depth, "1"));
    check(&[
        (&format!("{};", bracketed(200, "1")), too_deep),
        (&format!("{}true;", "!".repeat(1000)), too_deep),
        (&format!("{}{}", "if (true) {\n".repeat(100), "}\n".repeat(100)), too_deep),
        (&format!("{}{{ }}", "if (false) { } else ".repeat(300)), too_deep),
        (&format!("{};", in_hole(200)), too_deep),
        // A {hole} shares its line's budget: 35 brackets around one and 35
        // in it are too many together, though either half alone would fit.
        (&format!("{};", bracketed(20, &in_hole(20))), "1"),
        (&format!("{};", bracketed(35, &in_hole(35))), too_deep),
    ]);
}

#[test]
fn functions() {
    check(&[
        ("Int64 Square(Int64 n) { return n * n; }", ""),
        ("Square(7);", "49"),
        ("Square(2) + Square(3);", "13"),
        ("Square(Square(3));", "81"),
        ("Boolean IsEven(Int64 n) { return n % 2 == 0; }", ""),
        ("IsEven(10) && !IsEven(7);", "True"),
        ("Int64 Add(Int64 a, Int64 b) { return a + b; }; Add(2, 40);", "42"),
        // A body can have statements, loops, and a `return` from inside a loop.
        ("Int64 Sum(Int64 n) { Int64 s = 0; while (n > 0) { s = s + n; n = n - 1; } return s; }", ""),
        ("Sum(10);", "55"),
        ("Int64 Root(Int64 x) { Int64 i = 0; while (true) { i = i + 1; if (i * i > x) { return i - 1; } } }", ""),
        ("Root(50);", "7"),
        // A Void function gives nothing back, but can change the prompt's variables.
        ("Int64 count = 0;", "0"),
        ("Void Bump() { count = count + 1; }", ""),
        ("Bump(); Bump(); count;", "2"),
        ("Void Early(Int64 n) { if (n > 0) { return; } count = 100; }; Early(1); count;", "2"),
        // Parameters belong to the function, so the caller's `n` stays put.
        ("Int64 n = 5; Square(3); n;", "5"),
        // Declaring a function again replaces it.
        ("Int64 Square(Int64 n) { return n * n * n; }; Square(2);", "8"),
    ]);
}

#[test]
fn recursion() {
    check(&[
        ("Int64 Fib(Int64 n) { if (n < 2) { return n; } return Fib(n - 1) + Fib(n - 2); }", ""),
        ("Fib(10);", "55"),
        ("Fib(20);", "6765"),
        ("Int64 Fact(Int64 n) { if (n <= 1) { return 1; } return n * Fact(n - 1); }", ""),
        ("Fact(20);", "2432902008176640000"),
        ("Fact(21);", "Error: Int64 may only hold -9223372036854775808 to 9223372036854775807"),
        // Runaway recursion stops with an error instead of crashing.
        ("Int64 Forever(Int64 n) { return Forever(n + 1); }", ""),
        ("Forever(0);", "Error: nested too deeply (over 48 KB of stack)"),
        ("Void Spin() { Spin(); }", ""),
        ("Spin();", "Error: nested too deeply (over 48 KB of stack)"),
        // Everything still works afterwards.
        ("Fib(12);", "144"),
    ]);
}

#[test]
fn function_errors() {
    check(&[
        ("Nope(1);", "Error: 'Nope' is not a function"),
        ("Int64 Half(Int64 n) { return n / 2; }", ""),
        ("Half();", "Error: 'Half' takes 1 argument, not 0"),
        ("Half(1, 2);", "Error: 'Half' takes 1 argument, not 2"),
        ("Half(true);", "Error: 'n' needs Int64, not Boolean"),
        ("Half(4", "Error: expected ',' or ')'"),
        // A body's mistake is found when it's declared, and the function isn't kept.
        ("Int64 Bad(Int64 n) { return n > 0; }", "Error: 'Bad' needs Int64, not Boolean"),
        ("Bad(1);", "Error: 'Bad' is not a function"),
        ("Int64 NoEnd(Int64 n) { n = n + 1; }", ""),
        ("NoEnd(1);", "Error: 'NoEnd' must return a value"),
        ("Void Quiet() { return; }", ""),
        ("Quiet() + 1;", "Error: 'Quiet' is void and has no value to be used"),
        ("Int64 v = Quiet();", "Error: 'Quiet' is void and has no value to be used"),
        ("Void Loud() { return 5; }", "Error: 'Loud' needs Void, not Int64"),
        ("return 5;", "Error: return is only allowed within a function body"),
        ("Void x = 5;", "Error: cannot assign void to a variable"),
        ("if (true) { Int64 Inner() { return 1; } }", "Error: functions may only be declared at the prompt"),
        ("Int64 Two(Int64 a, Int64 a) { return a; }", "Error: 'a' is already declared"),
        ("Int64 Pair(Int64 a Int64 b) { return a; }", "Error: expected ',' or ')'"),
        ("Int64 NoType(a) { return a; }", "Error: expected a parameter type"),
        // A function can't see the caller's block variables.
        ("Int64 Peek() { return hidden; }", ""),
        ("if (true) { Int64 hidden = 1; Peek(); }", "Error: 'hidden' is not a command or variable"),
    ]);
}

// The text before the spot that a line's mistake points to, after typing
// the earlier lines, with Ctrl+C pressed as TestHost describes. None means
// the line had no mistake.
fn before_mistake_after<'a>(earlier: &[&str], text: &'a str, cancel_at: u64) -> Option<&'a str> {
    let (mut vars, mut functions) = (Variables::new(), Functions::new());
    for line in earlier {
        shell_output(line, &mut vars, &mut functions, 0);
    }
    let mut host = TestHost { cancel_at, ..TestHost::default() };
    let failure = evaluate(text, &mut vars, &mut functions, &mut host).err()?;
    failure.at.map(|at| &text[..at])
}

// The same, for a line typed on its own.
fn before_mistake(text: &str) -> Option<&str> {
    before_mistake_after(&[], text, 0)
}

#[test]
fn error_positions() {
    // A missing token is pointed at just after the token before it,
    // where it belongs...
    assert_eq!(before_mistake("6 * (7 + 1"), Some("6 * (7 + 1"));
    assert_eq!(before_mistake("Sq(7 8);"), Some("Sq(7"));
    assert_eq!(before_mistake("if x > 1 { }"), Some("if"));
    assert_eq!(before_mistake("Int64 a = 1 a;"), Some("Int64 a = 1"));
    assert_eq!(before_mistake("6 * 7"), Some("6 * 7"));
    assert_eq!(before_mistake("do { } while (false)"), Some("do { } while (false)"));
    assert_eq!(before_mistake("if (true) {"), Some("if (true) {"));
    assert_eq!(
        before_mistake("if (true) {\n    Int64 a = 1\n    a;\n}"),
        Some("if (true) {\n    Int64 a = 1")
    );
    // ...and any other mistake at the token that's wrong.
    assert_eq!(before_mistake("1 + );"), Some("1 + "));
    assert_eq!(before_mistake("6 * 7; }"), Some("6 * 7; "));
    assert_eq!(before_mistake("1 + x++;"), Some("1 + x"));
    assert_eq!(before_mistake("Console.Writeline(1);"), Some("Console."));
    assert_eq!(before_mistake("if (true) {\n    return 1;\n}"), Some("if (true) {\n    "));
    assert_eq!(before_mistake("ech hello"), Some(""));
    assert_eq!(before_mistake("hepl"), Some(""));
    // A mistake inside a token points at the token's start...
    assert_eq!(before_mistake("3 $ 4;"), Some("3 "));
    assert_eq!(before_mistake("x = \"abc"), Some("x = "));
    assert_eq!(before_mistake("x = 0xZ;"), Some("x = "));
    assert_eq!(before_mistake("x = \"\\q\";"), Some("x = "));
    // ...which for $"..." is the start of the whole string.
    assert_eq!(before_mistake("x = $\"{1 +}\";"), Some("x = "));
}

#[test]
fn running_positions() {
    // A mistake found while running points at the operator that went wrong...
    assert_eq!(before_mistake("1 + 10 / 0;"), Some("1 + 10 "));
    assert_eq!(before_mistake("Int64 a = 1; Int64 b = a / 0;"), Some("Int64 a = 1; Int64 b = a "));
    assert_eq!(before_mistake("9223372036854775807 + 1;"), Some("9223372036854775807 "));
    assert_eq!(before_mistake("Int64 m = -9223372036854775807 - 1; 1 + -m;"), Some("Int64 m = -9223372036854775807 - 1; 1 + "));
    assert_eq!(before_mistake("true && !5;"), Some("true && "));
    assert_eq!(before_mistake("1 + ~true;"), Some("1 + "));
    assert_eq!(before_mistake("1 && true;"), Some("1 "));
    assert_eq!(before_mistake("false || 2;"), Some("false "));
    assert_eq!(before_mistake("Int64 x = 1; x /= 0;"), Some("Int64 x = 1; x "));
    assert_eq!(before_mistake("Int64 x = 1; x += true;"), Some("Int64 x = 1; x "));
    assert_eq!(before_mistake("Int64 big = 9223372036854775807; big++;"), Some("Int64 big = 9223372036854775807; big"));
    // ...the innermost one, when one is inside another...
    assert_eq!(before_mistake("1 + 2 * (3 / 0);"), Some("1 + 2 * (3 "));
    assert_eq!(before_mistake("(1 / 0) + (2 / 0);"), Some("(1 "));
    // ...or the name, '[', member or {hole} that went wrong...
    assert_eq!(before_mistake("1 + nope;"), Some("1 + "));
    assert_eq!(before_mistake("q += 1;"), Some(""));
    assert_eq!(before_mistake("\"abc\"[5];"), Some("\"abc\""));
    assert_eq!(before_mistake("5[0];"), Some("5"));
    assert_eq!(before_mistake("\"abc\".Size;"), Some("\"abc\"."));
    assert_eq!(before_mistake("Int64 z = 0; $\"{z}{10 / z}\";"), Some("Int64 z = 0; $\"{z}{10 "));
    assert_eq!(before_mistake("$\"{true:X}\";"), Some("$\"{"));
    // ...or the built-in...
    assert_eq!(before_mistake("1 + Timer.Uptime(5);"), Some("1 + "));
    assert_eq!(before_mistake("Console.WriteLine(Console.Clear());"), Some("Console.WriteLine("));
    // ...in a loop's rounds or on a later line too.
    assert_eq!(before_mistake("for (Int64 i = 3; i >= 0; i--) { Int64 x = 10 / i; }"), Some("for (Int64 i = 3; i >= 0; i--) { Int64 x = 10 "));
    assert_eq!(before_mistake("Int64 i = 0; do { i++; } while (10 / (3 - i) > 0);"), Some("Int64 i = 0; do { i++; } while (10 "));
    assert_eq!(before_mistake("if (true) {\n    Int64 a = 1 / 0;\n}"), Some("if (true) {\n    Int64 a = 1 "));
    // A mistake that belongs to a whole statement points at its start...
    assert_eq!(before_mistake("y = 5;"), Some(""));
    assert_eq!(before_mistake("const Int64 N = 1; N++;"), Some("const Int64 N = 1; "));
    assert_eq!(before_mistake("if (5) { }"), Some(""));
    assert_eq!(before_mistake("assert 1 > 2, \"no\";"), Some(""));
    assert_eq!(before_mistake("6 * 7; Console.WriteLine(1, 2);"), Some("6 * 7; "));
    assert_eq!(before_mistake("6 * 7; Nope(1);"), Some("6 * 7; "));
    assert_eq!(before_mistake("if (true) { Int64 a = 1; Int64 a = 2; }"), Some("if (true) { Int64 a = 1; "));
    assert_eq!(before_mistake("for (Int64 i = true; i < 3; i++) { }"), Some("for ("));
    assert_eq!(before_mistake("Int64 a = 1;\nif (true) {\n    a = false;\n}"), Some("Int64 a = 1;\nif (true) {\n    "));
    // ...as does a loop, for a condition of the wrong type or too many rounds.
    assert_eq!(before_mistake("Int64 i = 0; while (i) { }"), Some("Int64 i = 0; "));
    assert_eq!(before_mistake("for (Int64 i = 0; i; i++) { }"), Some(""));
    assert_eq!(before_mistake("for (;;) { }"), Some(""));
    // A mistake inside a function points at the call, as the function may
    // come from another line: the outermost call, if one calls another.
    let earlier = [
        "Int64 Div(Int64 a, Int64 b) { return a / b; }",
        "Void Bad() { Int64 x = 1 / 0; }",
        "Int64 Two() { Int64 n = 2; return n; }",
        "Int64 Half(Int64 n) { return Div(n, 2 - n % 2 * 2); }",
    ];
    assert_eq!(before_mistake_after(&earlier, "Int64 x = 1 + Div(1, 0);", 0), Some("Int64 x = 1 + "));
    assert_eq!(before_mistake_after(&earlier, "1 + Div(Div(1, 0), 1);", 0), Some("1 + Div("));
    assert_eq!(before_mistake_after(&earlier, "2 * Half(4) + Half(1);", 0), Some("2 * Half(4) + "));
    assert_eq!(before_mistake_after(&earlier, "6 * 7; Bad();", 0), Some("6 * 7; "));
    assert_eq!(before_mistake("Int64 H() { return 1 / 0; } 1 + H();"), Some("Int64 H() { return 1 / 0; } 1 + "));
    assert_eq!(before_mistake("Void Oops() { y = 1; } Oops();"), Some("Void Oops() { y = 1; } "));
    assert_eq!(before_mistake("Int64 F(Int64 n) { return F(n + 1); } 1 + F(0);"), Some("Int64 F(Int64 n) { return F(n + 1); } 1 + "));
    // A mistake after a call that worked points at itself again.
    assert_eq!(before_mistake_after(&earlier, "6 * 7; Int64 x = Two() + true;", 0), Some("6 * 7; Int64 x = Two() "));
    // Ctrl+C points at what was running when it was pressed.
    assert_eq!(before_mistake_after(&[], "Int64 n = 0; while (true) { n++; }", 3), Some("Int64 n = 0; "));
    let fib = ["Int64 Fib(Int64 n) { if (n < 2) { return n; } return Fib(n - 1) + Fib(n - 2); }"];
    assert_eq!(before_mistake_after(&fib, "1 + Fib(20);", 1000), Some("1 + "));
}

#[test]
fn carriage_returns_only_separate_tokens() {
    // A script saved on Windows ends its lines with \r\n. The \r is skipped
    // like a space, so the script reads the same as with \n alone.
    assert!(!is_complete("Int64 Sq(Int64 n) {\r\n"));
    assert!(is_complete("Int64 Sq(Int64 n) {\r\n    return n * n;\r\n}\r\n"));
    check(&[
        ("Int64 Sq(Int64 n) {\r\n    return n * n;\r\n}\r\n", ""),
        ("Sq(7);\r", "49"),
        ("Int64 a = 1;\r\nInt64 b = 2;\r\na + b;", "3"),
        ("1 +\r2;", "3"),
    ]);
}

#[test]
fn comments() {
    check(&[
        // A // comment runs to the end of the line...
        ("6 * 7; // the answer", "42"),
        ("// only a comment", ""),
        ("Int64 x = 5; // five\nx + 1;", "6"),
        // ...and a /* */ comment can go anywhere a space can, lines and all.
        ("6 /* times */ * 7;", "42"),
        ("/* one\ntwo */ 3;", "3"),
        ("1 /**/ + /***/ 2;", "3"),
        ("/* 2 * 3 / 4 */ 5;", "5"),
        ("/* a // inside */ 4;", "4"),
        // Comments don't nest, as in C#: the first */ ends one.
        ("/* /* */ 5;", "5"),
        ("/* /* */ */ 5;", "Error: expected a number, variable, or '('"),
        // Inside a string or a Char, they're just text.
        ("\"// not a comment\";", "// not a comment"),
        ("\"/* nor this */\";", "/* nor this */"),
        ("'/';", "/"),
        // Division and /= still work.
        ("Int64 y = 84 / 2; y /= 3; y;", "14"),
        // A /* that never closes is a mistake, pointed at the /*.
        ("1 + /* oops", "Error: missing a closing */"),
    ]);
    assert_eq!(before_mistake("1 + /* oops"), Some("1 + "));
    // At the prompt, an open /* keeps reading lines, like an open {, and
    // braces inside comments don't count.
    assert!(!is_complete("/* a comment"));
    assert!(!is_complete("Int64 F() { /* } */"));
    assert!(is_complete("/* a comment */"));
    assert!(is_complete("// {"));
    assert!(is_complete("{ // }\n}"));
}

#[test]
fn conditional() {
    check(&[
        ("Int64 x = 7;", "7"),
        ("x > 5 ? 1 : 2;", "1"),
        ("x < 5 ? 1 : 2;", "2"),
        // It binds loosest of all, so each part can be a whole expression...
        ("x > 5 ? x * 2 : x + 1;", "14"),
        ("x == 7 || false ? \"yes\" : \"no\";", "yes"),
        // ...and it groups from the right, so a chain reads like else-ifs.
        ("x < 5 ? \"small\" : x < 10 ? \"medium\" : \"large\";", "medium"),
        ("true ? false ? 1 : 2 : 3;", "2"),
        // Only the branch that's chosen runs.
        ("true ? 1 : 1 / 0;", "1"),
        ("false ? 1 / 0 : 2;", "2"),
        // It goes anywhere an expression can.
        ("Int64 Abs(Int64 n) { return n < 0 ? -n : n; }; Abs(-5);", "5"),
        ("Int64 y = x > 0 ? 1 : 0;", "1"),
        ("Console.WriteLine(x % 2 == 0 ? \"even\" : \"odd\");", "odd\n"),
        // In a {hole}, brackets keep its : from starting a format, as in C#,
        // and a : inside a Char isn't a format either.
        ("$\"{(x > 5 ? 1 : 2)}\";", "1"),
        ("$\"{(x > 5 ? 255 : 0):X}\";", "FF"),
        ("$\"{x > 5 ? 1 : 2}\";", "Error: a ?: in a {hole} must have brackets around it"),
        ("Char c = ':';", ":"),
        ("$\"{c == ':'}\";", "True"),
        ("$\"{(c == ':' ? 1 : 2)}\";", "1"),
        // Mistakes.
        ("1 ? 2 : 3;", "Error: '?:' needs Boolean, not Int64"),
        ("x > 5 ? 1;", "Error: expected ':'"),
        ("x > 5 ? 1 : ;", "Error: expected a number, variable, or '('"),
    ]);
    // A mistake points at the ?, or just after the token a missing : follows.
    assert_eq!(before_mistake("1 ? 2 : 3;"), Some("1 "));
    assert_eq!(before_mistake("true ? 1;"), Some("true ? 1"));
}

#[test]
fn integer_types() {
    check(&[
        // Each type holds its own range, and prints as a number.
        ("Byte b = 200;", "200"),
        ("SByte s = -100;", "-100"),
        ("Int16 i = -30000;", "-30000"),
        ("UInt16 u = 60000;", "60000"),
        ("Int32 n = -2000000000;", "-2000000000"),
        ("UInt32 m = 4000000000;", "4000000000"),
        ("UInt64 big = 9223372036854775807;", "9223372036854775807"),
        ("Byte zero; zero;", "0"),
        ("Console.WriteLine(s);", "-100\n"),
        // A literal takes the type it's used with, if it fits. So does
        // arithmetic on literals, and a ?: that picks one.
        ("Byte bad = 256;", "Error: Byte may only hold 0 to 255"),
        ("SByte low = -129;", "Error: SByte may only hold -128 to 127"),
        ("UInt64 negative = -1;", "Error: UInt64 may only hold 0 to 18446744073709551615"),
        ("Byte sum = 2 + 3 * 4;", "14"),
        ("Byte pick = true ? 1 : 2;", "1"),
        ("b == 300;", "Error: Byte may only hold 0 to 255"),
        ("big == 5 - 6;", "Error: UInt64 may only hold 0 to 18446744073709551615"),
        // On its own a literal is an Int64, and once stored it stays one.
        ("Boolean t = 5;", "Error: 't' needs Boolean, not Int64"),
        ("var whole = 5; Boolean t = whole + b;", "Error: 't' needs Boolean, not Int64"),
        ("Int64 w = 0; w = 5; Boolean t = w + b;", "Error: 't' needs Boolean, not Int64"),
        ("Void Show(Int64 x) { Boolean t = x + b; }", "Error: 't' needs Boolean, not Int64"),
        // Arithmetic keeps its type, and the answer must fit it.
        ("Boolean t = b + 1;", "Error: 't' needs Boolean, not Byte"),
        ("b + 55;", "255"),
        ("Byte top = 255; top - 1;", "254"),
        ("b + 56;", "Error: Byte may only hold 0 to 255"),
        ("b * 2;", "Error: Byte may only hold 0 to 255"),
        ("b - 201;", "Error: Byte may only hold 0 to 255"),
        ("-b;", "Error: Byte may only hold 0 to 255"),
        ("s - 28;", "-128"),
        ("s - 29;", "Error: SByte may only hold -128 to 127"),
        ("-s;", "100"),
        ("b / 3;", "66"),
        ("b % 7;", "4"),
        ("var copy = b; copy += 50; copy++; copy;", "251"),
        ("copy += 5;", "Error: Byte may only hold 0 to 255"),
        // Two types give the smallest type that holds every value of both,
        // and a cast is needed when there isn't one.
        ("Boolean t = b + s;", "Error: 't' needs Boolean, not Int16"),
        ("Boolean t = u + i;", "Error: 't' needs Boolean, not Int32"),
        ("Boolean t = i + m;", "Error: 't' needs Boolean, not Int64"),
        ("Boolean t = b + big;", "Error: 't' needs Boolean, not UInt64"),
        ("b + s;", "100"),
        ("u + i;", "30000"),
        ("b < u;", "True"),
        ("big + n;", "Error: '+' needs UInt64, not Int32"),
        // A value goes into a bigger type by itself, but not into a smaller one.
        ("Int64 wide = b; wide;", "200"),
        ("Byte narrow = i;", "Error: 'narrow' needs Byte, not Int16"),
        ("UInt16 unsigned = s;", "Error: 'unsigned' needs UInt16, not SByte"),
        ("Int64 Twice(Int64 x) { return x * 2; }", ""),
        ("Twice(b);", "400"),
        ("Byte One() { return 1; }", ""),
        ("Boolean t = One();", "Error: 't' needs Boolean, not Byte"),
        ("Byte Low(Int64 x) { return x % 256; }", "Error: 'Low' needs Byte, not Int64"),
        // Bits keep the type too. A shift loses the bits shifted out, and its
        // count only uses as many low bits as the type needs: 3 for a Byte.
        ("b & 0x0F;", "8"),
        ("b | s;", "-36"),
        ("~b;", "55"),
        ("~s;", "99"),
        ("b << 1;", "144"),
        ("b << 9;", "144"),
        ("b >> 1;", "100"),
        ("s >> 1;", "-50"),
        ("Boolean t = 1 << b;", "Error: 't' needs Boolean, not Int64"),
        ("$\"{b:X} {s:X} {big:X} {u:x8}\";", "C8 9C 7FFFFFFFFFFFFFFF 0000ea60"),
        // Built-ins and indexes take any integer that an Int64 holds.
        ("\"hello\"[b - 199];", "e"),
        ("\"hello\"[big];", "Error: an index needs Int64, not UInt64"),
        ("Timer.Sleep(b); Timer.Uptime();", "1434"),
    ]);
}

#[test]
fn casts() {
    check(&[
        // A cast gives a number another type...
        ("Int64 x = 300;", "300"),
        ("(Int16)x;", "300"),
        ("Boolean t = (Int16)x;", "Error: 't' needs Boolean, not Int16"),
        // ...and keeps its low bits when it doesn't fit, as in C#.
        ("(Byte)x;", "44"),
        ("(SByte)200;", "-56"),
        ("(Byte)-1;", "255"),
        ("(UInt64)-1;", "18446744073709551615"),
        ("(Int64)(UInt64)-1;", "-1"),
        ("(UInt32)(Int16)-2;", "4294967294"),
        // It binds like '-', before any operator between two values.
        ("(Byte)x + 1;", "45"),
        ("(Byte)255 + 1;", "Error: Byte may only hold 0 to 255"),
        ("(Byte)(255 + 1);", "0"),
        ("UInt64 u = 5; x + (Int64)u;", "305"),
        // A Char becomes a number, or a number a Char, only with a cast.
        ("Char c = 'A';", "A"),
        ("(Byte)c;", "65"),
        ("(Int64)c + 1;", "66"),
        ("(Char)((Byte)c + 1);", "B"),
        ("(Char)353;", "a"),
        ("(Char)200;", "Error: Char may only hold '\\x00' to '\\x7F'"),
        ("Byte code = c;", "Error: 'code' needs Byte, not Char"),
        // Only numbers and Chars can be cast.
        ("(Byte)true;", "Error: a cast needs a number or Char, not Boolean"),
        ("(Int32)\"5\";", "Error: a cast needs a number or Char, not String"),
        ("(String)5;", "Error: a cast needs a number or Char, not String"),
        // A type's name in brackets is only a cast with a value after it.
        ("(Byte);", "Error: expected a number, variable, or '('"),
        ("(Byte x);", "Error: expected a number, variable, or '('"),
    ]);
    // A mistake in a cast points at its '('.
    assert_eq!(before_mistake("Char c = (Char)200;"), Some("Char c = "));
}

#[test]
fn floats() {
    check(&[
        // A number with a point is a Double. It prints as C# prints it: the
        // fewest digits that read back as the same number.
        ("3.14;", "3.14"),
        ("0.1 + 0.2;", "0.30000000000000004"),
        ("1.0;", "1"),
        ("-0.0;", "-0"),
        ("1.0 / 3;", "0.3333333333333333"),
        // 486634.125 is halfway between 486634.12 and 486634.13, and like C#,
        // a Single picks the one ending in an even digit.
        ("(Single)486634.125;", "486634.12"),
        // E notation can be typed, and prints past 17 digits or under 0.0001.
        ("1E15;", "1000000000000000"),
        ("1e17;", "1E+17"),
        ("1.5E-3;", "0.0015"),
        ("0.00001;", "1E-05"),
        ("6.02e+23;", "6.02E+23"),
        ("1e400;", "Error: Double may only hold -1.7976931348623157E+308 to 1.7976931348623157E+308"),
        // A point needs a digit after it, so this is 2's member Length.
        ("2.Length;", "Error: Int64 has no member 'Length'"),
        // Declared floats, and the zero they start at.
        ("Double d = 2.5;", "2.5"),
        ("var v = 0.5;", "0.5"),
        ("Boolean t = v;", "Error: 't' needs Boolean, not Double"),
        ("Double zero; zero;", "0"),
        ("Single none; none;", "0"),
        // A float literal takes a Single's type if it fits, as integer ones do.
        ("Single s = 0.1;", "0.1"),
        ("s * 3;", "0.3"),
        ("s + 2.5;", "2.6"),
        ("Boolean t = s + 2.5;", "Error: 't' needs Boolean, not Single"),
        ("Single big = 1e39;", "Error: Single may only hold -3.4028235E+38 to 3.4028235E+38"),
        ("s * 1e39;", "Error: Single may only hold -3.4028235E+38 to 3.4028235E+38"),
        // A Single holds fewer digits, so it prints fewer.
        ("Single third = 1.0 / 3; third;", "0.33333334"),
        ("Single many = 123456789; many;", "123456790"),
        ("Double wide = s; wide;", "0.10000000149011612"),
        // Integers go into floats by themselves, and a Single into a Double.
        // The other way needs a cast.
        ("Int64 n = 7; Double fromInt = n; fromInt;", "7"),
        ("Single narrow = d;", "Error: 'narrow' needs Single, not Double"),
        ("Int64 whole = d;", "Error: 'whole' needs Int64, not Double"),
        ("Byte b = 2.5;", "Error: 'b' needs Byte, not Double"),
        // An integer with a float gives that float, and a Single with a
        // Double gives a Double.
        ("n / 2;", "3"),
        ("n / 2.0;", "3.5"),
        ("n + d;", "9.5"),
        ("n * s;", "0.7"),
        ("Boolean t = n * s;", "Error: 't' needs Boolean, not Single"),
        ("Boolean t = s * d;", "Error: 't' needs Boolean, not Double"),
        ("d == 2.5;", "True"),
        ("n > d;", "True"),
        ("-d;", "-2.5"),
        ("-s;", "-0.1"),
        ("d % 1;", "0.5"),
        ("-5.5 % 2;", "-1.5"),
        ("var count = 1.5; count++; count += 0.25; count;", "2.75"),
        ("UInt64 top = (UInt64)-1; top + 0.0;", "1.8446744073709552E+19"),
        // As in C#, dividing by zero or going past the biggest Double gives
        // Infinity, and 0.0 / 0 gives NaN, which equals nothing, not even NaN.
        ("1.0 / 0;", "Infinity"),
        ("-1 / 0.0;", "-Infinity"),
        ("Double huge = 1e308; huge * 10;", "Infinity"),
        ("var nan = 0.0 / 0; nan;", "NaN"),
        ("nan == nan;", "False"),
        ("nan != nan;", "True"),
        ("d % 0;", "NaN"),
        ("n / 0;", "Error: division by zero"),
        // Bits, hex and indexes need integers, and a float only mixes with numbers.
        ("d & 1;", "Error: '&' needs Int64, not Double"),
        ("1 << 1.5;", "Error: '<<' needs Int64, not Double"),
        ("~d;", "Error: '~' needs Int64, not Double"),
        ("$\"{d:X}\";", "Error: hex needs Int64, not Double"),
        ("\"hello\"[1.0];", "Error: an index needs Int64, not Double"),
        ("d + true;", "Error: '+' needs Int64, not Boolean"),
        // Floats print in strings, and work in functions like other values.
        ("$\"{d} {s} {nan}\";", "2.5 0.1 NaN"),
        ("d + \"!\";", "2.5!"),
        ("Console.WriteLine(0.1 + 0.2);", "0.30000000000000004\n"),
        ("Double Half(Double x) { return x / 2; }", ""),
        ("Half(5);", "2.5"),
        ("Half(n);", "3.5"),
        ("Int64 Rounded() { return 2.5; }", "Error: 'Rounded' needs Int64, not Double"),
    ]);
    // A Double too big to read is a mistake at the number.
    assert_eq!(before_mistake("1 + 1e400;"), Some("1 + "));
}

#[test]
fn float_casts() {
    check(&[
        // A cast to an integer or a Char drops the fraction...
        ("(Int64)2.7;", "2"),
        ("(Int64)-2.7;", "-2"),
        ("(Byte)255.9;", "255"),
        ("(Char)65.7;", "A"),
        // ...and the whole part that's left must fit.
        ("(Byte)300.7;", "Error: Byte may only hold 0 to 255"),
        ("(Byte)-1.5;", "Error: Byte may only hold 0 to 255"),
        ("(Int32)1e10;", "Error: Int32 may only hold -2147483648 to 2147483647"),
        ("(Int64)(0.0 / 0);", "Error: Int64 may only hold -9223372036854775808 to 9223372036854775807"),
        ("(UInt64)(1.0 / 0);", "Error: UInt64 may only hold 0 to 18446744073709551615"),
        ("(Char)200.0;", "Error: Char may only hold '\\x00' to '\\x7F'"),
        ("(Char)353.0;", "Error: Char may only hold '\\x00' to '\\x7F'"),
        // Into a float, any number goes, rounded if it must be, and a
        // Double too big for a Single becomes Infinity.
        ("(Double)7;", "7"),
        ("(Double)'A';", "65"),
        ("(Single)0.1;", "0.1"),
        ("(Double)(Single)0.1;", "0.10000000149011612"),
        ("(Single)1e40;", "Infinity"),
        ("(Single)9007199254740993;", "9.007199E+15"),
        ("(Double)9007199254740993;", "9007199254740992"),
        ("Single f = (Single)2.5; Int64 i = (Int64)f; i;", "2"),
        // Only numbers and Chars can be cast.
        ("(Boolean)1.5;", "Error: a cast needs a number or Char, not Boolean"),
        ("(Double)true;", "Error: a cast needs a number or Char, not Boolean"),
        ("(Double)\"1.5\";", "Error: a cast needs a number or Char, not String"),
    ]);
}

#[test]
fn type_checks() {
    check(&[
        // A line's types are checked before any of it runs, so a mistake is
        // found even in a branch that never runs...
        ("if (false) { 1 + true; }", "Error: '+' needs Int64, not Boolean"),
        ("while (false) { Boolean t = 5; }", "Error: 't' needs Boolean, not Int64"),
        ("Int64 n = 1; if (n > 5) { n = \"big\"; }", "Error: 'n' needs Int64, not String"),
        // ...and none of the line runs, so it writes and declares nothing.
        ("Console.WriteLine(\"hi\"); 1 + true;", "Error: '+' needs Int64, not Boolean"),
        ("Int64 kept = 1; kept + true;", "Error: '+' needs Int64, not Boolean"),
        ("kept;", "Error: 'kept' is not a command or variable"),
        ("Console.WriteLine(1); missing + 1;", "Error: 'missing' is not a command or variable"),
        // Values are still checked as the line runs, not before.
        ("if (false) { Byte b = 300; } 1;", "1"),
        ("Byte b = 300;", "Error: Byte may only hold 0 to 255"),
        // Both sides of ?: must have the same type, though a literal takes the
        // other side's. var takes that type even when the literal is picked.
        ("true ? 1 : \"one\";", "Error: '?:' needs Int64, not String"),
        ("Byte small = 5; var picked = false ? small : 7; Byte other = picked; other;", "7"),
        ("Boolean t = picked;", "Error: 't' needs Boolean, not Byte"),
        ("var mixed = true ? 1 : 2.5; mixed;", "1"),
        ("Boolean t = mixed;", "Error: 't' needs Boolean, not Double"),
        // A function's body is checked when it's declared, and a function with a
        // mistake isn't declared...
        ("Int64 Wrong(Int64 n) { return n + \"x\"; }", "Error: 'Wrong' needs Int64, not String"),
        ("Wrong(1);", "Error: 'Wrong' is not a function"),
        ("Void Bad() { Int64 n = 1; n = false; }", "Error: 'n' needs Int64, not Boolean"),
        // ...but a name in it that doesn't exist yet is checked when it runs, so
        // two functions can call each other.
        ("Boolean Even(Int64 n) { return n == 0 || Odd(n - 1); }", ""),
        ("Boolean Odd(Int64 n) { return n != 0 && Even(n - 1); }", ""),
        ("Even(10);", "True"),
        ("Odd(7);", "True"),
        ("Int64 Typo() { return nope + 1; }", ""),
        ("Typo();", "Error: 'nope' is not a command or variable"),
        // Calls are checked against what they call, built-ins too.
        ("Int64 Twice(Int64 n) { return n * 2; }", ""),
        ("if (false) { Twice(\"x\"); }", "Error: 'n' needs Int64, not String"),
        ("if (false) { Twice(1, 2); }", "Error: 'Twice' takes 1 argument, not 2"),
        ("if (false) { Timer.Sleep(\"x\"); }", "Error: 'Timer.Sleep' needs 0 - 10000 ms"),
        ("if (false) { Speaker.Play(5); }", "Error: 'Speaker.Play' needs a String of valid notation"),
        ("if (false) { Int64 v = Console.Clear(); }", "Error: 'Console.Clear' is void and has no value to be used"),
    ]);
    // A mistake is shown where it is, even in a branch that never runs or in
    // a function's body.
    assert_eq!(before_mistake("if (false) { Int64 a = 1; a = true; }"), Some("if (false) { Int64 a = 1; "));
    assert_eq!(before_mistake("if (false) { 1 + true; }"), Some("if (false) { 1 "));
    assert_eq!(before_mistake("Int64 F(Int64 n) { return n + true; }"), Some("Int64 F(Int64 n) { return n "));
    assert_eq!(before_mistake("Int64 G(Int64 n) { return n > 0; }"), Some("Int64 G(Int64 n) { "));
    assert_eq!(before_mistake("Int64 H() { return; }"), Some("Int64 H() { "));
}

// Each line is a mistake in its types, found before the line runs: so it's
// found in a branch that never runs, and in a function's body when the
// function is declared, with the message running it would give. A name that
// doesn't exist yet is only a mistake outside a function's body.
#[test]
fn found_before_running() {
    let setup = [
        "Int64 n = 1; Int32 n32 = 2; UInt64 big = 3; Double d = 1.5; Boolean t = true; Char c = 'c'; String s = \"s\";",
        "const Int64 k = 1;",
        "Int64 Twice(Int64 x) { return x * 2; }",
        "Void Nothing() { }",
    ];
    let mistakes = [
        ("Int64 a = true;", "'a' needs Int64, not Boolean"),
        ("Byte a = 2.5;", "'a' needs Byte, not Double"),
        ("Int64 a = 1; Int64 a = true;", "'a' needs Int64, not Boolean"),
        ("Int64 a = 1; Int64 a = 2;", "'a' is already declared"),
        ("n = \"x\";", "'n' needs Int64, not String"),
        ("k = 2;", "'k' is a constant"),
        ("k = \"x\";", "'k' is a constant"),
        ("-t;", "'-' needs Int64, not Boolean"),
        ("~d;", "'~' needs Int64, not Double"),
        ("!n;", "'!' needs Boolean, not Int64"),
        ("t && n;", "'&&' needs Boolean, not Int64"),
        ("n || t;", "'||' needs Boolean, not Int64"),
        ("n == t;", "'==' needs Int64, not Boolean"),
        ("s < s;", "'<' needs Int64, not String"),
        ("c + 1;", "'+' needs Int64, not Char"),
        ("big + n32;", "'+' needs UInt64, not Int32"),
        ("d & 1;", "'&' needs Int64, not Double"),
        ("1 << d;", "'<<' needs Int64, not Double"),
        ("t ? 1 : s;", "'?:' needs Int64, not String"),
        ("n ? 1 : 2;", "'?:' needs Boolean, not Int64"),
        ("s[t];", "an index needs Int64, not Boolean"),
        ("n[t];", "an index needs Int64, not Boolean"),
        ("n[0];", "'[]' needs String, not Int64"),
        ("n.Length;", "Int64 has no member 'Length'"),
        ("$\"{d:X}\";", "hex needs Int64, not Double"),
        ("(Byte)s;", "a cast needs a number or Char, not String"),
        ("(String)t;", "a cast needs a number or Char, not String"),
        ("if (n) { }", "if needs Boolean, not Int64"),
        ("while (s) { }", "while needs Boolean, not String"),
        ("for (; d;) { }", "for needs Boolean, not Double"),
        ("do { } while (c);", "do needs Boolean, not Char"),
        ("assert n;", "assert needs Boolean, not Int64"),
        ("Int64 a = Twice(t);", "'x' needs Int64, not Boolean"),
        ("Twice(t, t);", "'Twice' takes 1 argument, not 2"),
        ("Int64 a = Nothing();", "'Nothing' is void and has no value to be used"),
        ("Console.WriteLine(1 + t, 2);", "'+' needs Int64, not Boolean"),
        ("Console.WriteLine(1, 2);", "'Console.WriteLine' takes 1 argument, not 2"),
        ("Timer.Sleep(d);", "'Timer.Sleep' needs 0 - 10000 ms"),
        ("Speaker.Beep(1, s);", "'Speaker.Beep' needs 20 - 20000 hz, 0 - 10000 ms"),
        ("Int64 a = Timer.Sleep(1);", "'Timer.Sleep' is void and has no value to be used"),
        ("nope + 1;", "'nope' is not a command or variable"),
        ("nope = 1;", "'nope' isn't declared"),
        ("Nope(1);", "'Nope' is not a function"),
    ];
    for (mistake, error) in mistakes {
        let (mut vars, mut functions) = (Variables::new(), Functions::new());
        for line in setup {
            shell_output(line, &mut vars, &mut functions, 0);
        }
        let hidden = format!("if (false) {{ {} }}", mistake);
        assert_eq!(shell_output(&hidden, &mut vars, &mut functions, 0), format!("Error: {}", error), "{}", hidden);
        let body = format!("Void Body() {{ {} }}", mistake);
        let later = error.contains("nope") || error.contains("Nope");
        let wanted = if later { String::new() } else { format!("Error: {}", error) };
        assert_eq!(shell_output(&body, &mut vars, &mut functions, 0), wanted, "{}", body);
    }
}
