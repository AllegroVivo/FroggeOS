# Ribbit: the FroggeOS language

**Status (2026-11-29):** design decided (roadmap ⚑ 6.1), and refined on 2026-11-29 for the milestones still to come. Ribbit's core now runs at the FroggeOS prompt: integer (`Byte` to `UInt64`), float (`Single`, `Double`), Boolean, Char and String values, blocks, loops, functions and recursion. ROADMAP.md tracks what's built. Ribbit scripts are `.rbt` files, and the Rust crate is `ribbit`.

**In one line:** C#-style syntax with CLR type names, C#'s keywords and operator precedence, full generics, `$"..."` strings, .NET-style namespaces, reference counting with a small cycle collector, raw pointers inside `unsafe`, and argparse-style shell commands next to the code.

**On size:** this is most of C#, plus pointers. A C# compiler is a large program, so each feature has its own roadmap step, and milestone M2 only needs the small core (§11). The costliest features are generics, `async`/`await`, `yield`, and exceptions in the x86 compiler (6.8).

---

## 1. A taste

```csharp
using Speaker;

namespace Demo
{
    Int64 Fib(Int64 n)
    {
        if (n < 2) {
            return n;
        }
        return Fib(n - 1) + Fib(n - 2);
    }

    IEnumerable<Int64> Evens(Int64 max)
    {
        for (Int64 i = 0; i <= max; i += 2) {
            yield return i;
        }
    }
}

foreach (Int64 n in Demo.Evens(10)) {
    Console.WriteLine($"Fib({n}) = {Demo.Fib(n)}");
}
Beep(440, 200);
```

At the prompt:

```
> uptime
12.4 s
> play C4 E4 G4
> Int64 x = 6 * 7;
42
> x + 1;
43
> y = 5;
Error: 'y' isn't declared
> Console.WriteLine($"x is {x:X}");
x is 2A
```

## 2. The prompt: commands and code

- **The first word decides.** If it's a registered command, the line is a command: plain words plus `-f`/`--flag` options. They're checked against the arguments the command declares, like Python's argparse, and there's no `;`. Double quotes make one argument out of several words (`echo "two  spaces"`), and `\"` inside them is a quote. An option's value follows a space or an `=`: `--ms 200` or `--ms=200`. `help cp` and `cp --help` print usage text generated from those declarations, and a plain `help` lists every command's name.
- **Anything else is code,** and it needs its `;`. Declarations, `using`, functions and classes typed at the prompt last for the whole session. If the last statement is an expression, its value is printed.
- **A block can span lines.** While a `{` or a `/*` comment is still open, the prompt shows `. ` and keeps reading. A new line only separates tokens, so `;` still goes between statements. To give up, press Enter on a blank `. ` line: it runs what's there, which reports the missing `}` or `*/`.
- **A mistake is pointed at.** A `^` goes under the spot, either on the line just typed or on a copy of an earlier line of the block, whose number the message gives. A missing token is pointed at just after the token before it, as in C#. A mistake found while running points at the operator, name, `[` or call that went wrong, or at the start of its statement when the whole statement is at fault (such as assigning to a `const`). One inside a function points at the call on the line that was typed. If the line printed something first, the line is shown again above the `^`.
- **Commands are lowercase.** You can't declare a variable or function with a command's name.
- **Code can't use a command's output.** Code calls the matching function instead (`Timer.Uptime()`). A command and its function can share one Rust implementation.
- **`run` runs a file.** `run game.rbt 5 hard` runs a file of top-level statements, as C#'s top-level programs do. Every run starts fresh: the file can't see the prompt's variables, and what it declares is gone when it ends. It gets its words as `String[] args`, here `{ "5", "hard" }`. A mistake shows the file's name and line number, with the `^` under a copy of the line.
- **`#include` shares.** `#include "lib.rbt";` runs another file in the current scope, so its functions and variables stay. Inside a file, that's how one file uses another; typed at the prompt, it loads a library into the session. A relative path starts from the including file's directory, or at the prompt from the current one.
- **At boot,** `/Startup.rbt` runs if it exists, in its own scope like `run`. A mistake in it is reported, and the shell still starts.

A command is declared in Rust, next to its code in `kernel/src/shell.rs`, and `ribbit::command` parses it. `command!` puts the declaration in the kernel's `.commands` section, and the linker gathers every one, so there's no list to add it to:

```rust
command! {
    name: "rm",
    about: "Deletes a file or directory (using -r)",
    args: &[
        Arg::flag("recursive", "r", "delete a directory and all of its contents"),
        Arg::positional("path", Kind::Text, "the file or directory to remove"),
    ],
    run: |values, shell| report("rm", fs::rm(shell.cwd, values.text("path"), values.flag("recursive"))),
}
```

## 3. Keywords

All keywords are lowercase and fully reserved. C# treats `var`, `yield`, `async`, `await` and `where` as contextual (usable as names outside their special place). Here they're reserved everywhere, which keeps the tokenizer simple.

| Group | Keywords |
|---|---|
| Control flow | `if else while do for break continue return switch case default` |
| Sequences | `foreach in yield` |
| Errors | `try catch finally throw` |
| Cleanup and checks | `using lock assert` |
| Values | `true false null this base` |
| Declarations | `var const static readonly volatile extern params ref out` |
| Unsafe code | `unsafe fixed sizeof` |
| Kinds of type | `struct class interface enum delegate namespace new` |
| Access and inheritance | `public private protected virtual override abstract sealed` |
| Type operators | `is as typeof operator` |
| Generics | `where` |
| Async | `async await` |

`using` has two jobs, as in C#. `using Speaker;` imports a namespace, and `using (...) { }` cleans up at the end of a block.

**Reserved type names:** `Void Boolean Char Byte SByte Int16 UInt16 Int32 UInt32 Int64 UInt64 Single Double String Object`. There are no C# aliases (`int`, `long`, `string`): each type has one name.

**Left out on purpose:**
- C#: `goto`, `checked`/`unchecked`, properties (`get`/`set`), `event` and LINQ.
- Python: the word spellings (`and`/`or`/`not`, `elif`, `pass`, `del`, `in` as a test) and `import`/`from`.

`using` already covers Python's `with`, and `=>` covers `lambda`.

## 4. Types

| Kind | Types | Size |
|---|---|---|
| Values | `Boolean`, `Char`, `Byte`, `SByte` | 1 byte |
| | `Int16`, `UInt16` | 2 |
| | `Int32`, `UInt32` | 4 |
| | `Int64`, `UInt64` | 8 |
| | `Single`, `Double` (software floats until 2.2.4) | 4 / 8 |
| | `struct`s, `enum`s, pointers `T*` | varies |
| References | `String`, `Object`, arrays `T[]`, classes, interfaces, delegates | 8 (the address) |
| Return type only | `Void` | none |

- **`Boolean` is strict, as in C#.** Comparisons give `true` or `false`, and `if`, `while`, `!`, `&&` and `||` only accept a Boolean. `if (n)` has to be written `if (n != 0)`. It prints as `True` or `False`, like C#'s `ToString()`.
- **A `Char` is 1 byte,** a code-page-437 character: what the VGA text screen shows and what the keyboard driver produces. C#'s Char is 2 bytes (UTF-16). `Char` and `Byte` are the same size but different types: a `Byte` prints as a number (`70`), a `Char` as text (`F`). For now Chars, and the characters in a String, are ASCII only (`'\x00'` to `'\x7F'`); the rest of code page 437 comes when strings are stored as bytes. From then on, mkimage converts UTF-8 text files to CP437 as it packs them (FILESYSTEM.md §8).
- **`String` works like C#'s.** It's immutable and supports `+`, `.Length` and `s[i]` (which gives a `Char`). At the prompt it prints as its text, without quotes, as `Console.WriteLine` would. Until Ribbit has `null`, a String must be given a value: `String s;` is an error.
- **`Object` is the base of every class.** `is`, `as` and `typeof` need it.
- **Conversions follow C#.** Widening is automatic (`Int32` to `Int64`). Narrowing needs a cast: `(Byte)x`. Integer literals, and arithmetic on literals alone, adapt to the type they're used with: `b + 1` is a Byte when `b` is one, `Byte b = 2 + 3;` needs no cast, and a literal on its own is an Int64. A cast keeps the low bits of a number that doesn't fit, as in C#: `(Byte)300` is 44 and `(SByte)200` is -56. A Char becomes a number, or a number a Char, only with a cast: `(Byte)c`, `(Char)65`. Any integer goes into a `Single` or a `Double` by itself, and a Single into a Double. Float literals adapt too: `Single s = 3.14;` needs no cast, `s * 2.5` is a Single, and on its own a float literal is a Double. A cast from a float to an integer or a Char drops the fraction, and what's left must fit, as in a C# `checked` block: `(Int64)-2.7` is -2, and `(Byte)300.7` is an error.
- **Integer arithmetic keeps its type,** unlike C#, which turns anything smaller than `Int32` into an `Int32` first. `Byte + Byte` is a Byte, so `Byte c = a + b;` needs no cast. Two different types give the smallest type that holds every value of both: `Int32 + Int64` is an Int64, `UInt16 + Int32` an Int32, and `Int16 + UInt32` an Int64. When no type holds both, as with `Int64 + UInt64`, a cast is needed. With a float, as in C#, the answer is that float, or a Double if either side is one: `Int64 * Single` is a Single.
- **Types are checked before code runs,** as in C#. The prompt checks a whole line, and `run` a whole file, before any of it runs, so a type mistake is reported even in a branch that never runs. A line with a mistake runs none of its statements and declares nothing. Values are still checked as the line runs, so `Byte b = 300;` and a division by zero are found then. A function's body is checked when it's declared, but a name in it that doesn't exist yet, such as a function declared later, is checked when the body runs, so two functions can call each other. `var` takes the type the checker works out for its value.
- **Integer overflow and division by zero are always errors.** C# wraps silently on overflow by default, so this is one place we differ. A result that doesn't fit its type stops with an error that says so: `Byte may only hold 0 to 255`. Shifts are the exception, as in C#: bits shifted out are lost, and the count only uses as many low bits as the type needs (3 for a Byte, 6 for an Int64), so `1 << 63` is the most negative Int64 and `1 << 64` is 1. Casts are the other exception (see above).
- **Floats follow C# and IEEE 754 instead.** `1.0 / 0` is Infinity, `0.0 / 0` is NaN, which equals nothing, not even itself, and a result too big for its type becomes Infinity. They print as C# prints them: the fewest digits that read back as the same number (`0.1 + 0.2` is 0.30000000000000004), in E notation past 17 digits for a Double (9 for a Single) or below 0.0001: `1E+20`, `1E-05`.
- **Everything starts zeroed:** `0`, `false`, `'\0'` or `null`. C# instead refuses to compile a read of an unassigned local; zeroing is simpler.
- **References can be `null`.** Using a null reference is an error.

## 5. Tokens

- **Names:** letters, digits and `_`, not starting with a digit. Case matters. Follow the .NET conventions: PascalCase for types, functions and namespaces, camelCase for locals and parameters, and lowercase for shell commands.
- **Numbers:** `42`, `0x2A`, `3.14` and `1.5E-3` (a point needs a digit after it)
- **Characters:** `'A'`, `'\n'`, `'\x41'`
- **Strings:** `"..."`, with the escapes `\n \t \\ \" \' \0 \xNN`
- **Interpolated strings:** `$"x = {x}, hex {x:X8}"`. Each `{...}` is ordinary code and is checked like any other expression. As in C#, `{{` and `}}` stand for `{` and `}`. After a `:`, `X` or `x` prints hex in upper or lower case, padded with zeros to the width that follows: `{255:X4}` is `00FF`. For now, unlike C#, a `{...}` can't hold a `"`. A `?:` inside one needs brackets, as in C#: `{(c ? a : b):X}`, since its `:` would otherwise start the format.
- **Comments:** `//` to the end of the line, and `/* ... */`, which can span lines. As in C#, they don't nest: the first `*/` ends one.
- **Whitespace:** spaces, tabs and newlines only separate tokens. FroggeOS text uses LF line endings, but a stray `\r` is skipped too.

## 6. Statements

- **Declarations:** `Int64 x = 5;`, `var w = new Window();` (`var` takes the type from the right-hand side) and `const Int64 Max = 10;`
  - At the prompt, declaring a name again replaces it, as in C#'s interactive window.
  - Inside a block, as in C#, a name can't be declared twice or reuse the name of an enclosing block's variable. A block may hide a variable from the prompt until its `}`, the way a C# local can hide a field.
- **Assignment:** `x = e;`, `x += e;` (and `-= *= /= %= &= |= ^= <<= >>=`), `x++;` and `x--;`
  - These are statements only in version 1. C# also allows them inside expressions (`a[i++]`), and adding that later won't break existing code.
  - At the prompt, `x++` prints x's new value, as `x += 1` does. (C#'s prompt prints the old one, because there `x++` is an expression.)
  - As in C#, `++` and `--` are always one token, so `--5` is an error. Write `- -5` to negate twice.
- **Branches and loops:** `if (c) { } else if (c) { } else { }`, `while (c) { }`, `do { } while (c);`, `for (init; cond; step) { }` and `foreach (T x in seq) { }`
- **Switch:** `switch (x) { case 1: ... break; default: ... break; }`. As in C#, one case can't fall through into the next.
- **Jumps:** `break;`, `continue;`, `return e;` and `return;`
- **Errors:** `try { } catch (Exception e) { } finally { }` and `throw new Exception("...");`. Compiled code (M8) finds the `catch` by following the chain of saved frame pointers (RBP) up the stack, with a table that says which code each `try` covers.
- **Cleanup:** `using (var f = File.Open("/a")) { }` calls `f.Dispose()` at the end of the block, even after an error. A file closes on its own anyway when its last reference goes (§10); `using` makes the moment explicit.
- **Locking:** `lock (m) { }` holds a lock for the whole block.
- **Checks:** `assert x > 0, "x must be positive";` uses Python's form, and the message is optional. A failed check stops the line with `assertion failed`, followed by its message if it has one. As in Python, the message is only worked out when the check fails.
- **Braces:** every body needs `{ }`, unlike C#. This avoids the "dangling else" ambiguity.

**The `;` rule:** every statement ends with `;`, at the prompt too. The exception is the `}` that closes a block, function, class, struct, enum, interface or namespace, which needs no `;` after it. `do { } while (c);` keeps its `;`.

## 7. Operators

From tightest to loosest, in C#'s order:

```
x.y  f(x)  a[i]  p->y  new  typeof  sizeof
-x  !x  ~x  (T)x  await  &x  *x
*  /  %
+  -
<<  >>
<  >  <=  >=  is  as
==  !=
&
^
|
&&
||
c ? a : b
=  +=  -=  *=  /=  %=  &=  |=  ^=  <<=  >>=  =>
```

C's precedence has a trap: `x & 1 == 0` means `x & (1 == 0)`. Strict Booleans turn that into a type error, so C#'s order is safe to use. ☆ C#'s null shortcuts `??` and `?.` can come later.

`c ? a : b` gives `a` when the Boolean `c` is true and `b` when it's false, and runs only the one it picks. It groups from the right, so `a ? b : c ? d : e` means `a ? b : (c ? d : e)`. `a` and `b` must have the same type, though a literal takes the other side's type: `c ? b : 0` is a Byte when `b` is one.

## 8. Functions, delegates, lambdas and yield

- **Where functions live:** `Int64 Fib(Int64 n) { }` can sit at the top level or inside a namespace. Unlike C#, a function doesn't need a class around it.
- **Calls** always need `()`.
- **Parameters:** `params Int64[] values`, `ref Int64 x` and `out Int64 result`
- **Overloading:** functions may share a name if their parameter types differ, such as `Max(Int64, Int64)` and `Max(Double, Double)`. The type checker picks one from the arguments.
- **Default values and named arguments:** `Void Tone(Int64 hz = 440, Int64 ms = 200)` can be called as `Tone();`, `Tone(880);` or `Tone(ms: 500);`. As in C#, parameters with defaults come last, and named arguments come after the others.
- **Expression bodies:** `Int64 Square(Int64 x) => x * x;` is short for a body that returns one expression. With no `}` to close it, it needs its `;`.
- **Built-ins:** `extern Void Beep(Int64 hz, Int64 ms);` declares a function whose body is written in Rust. The built-in library becomes a FroggeOS source file full of these.
- **Recursion limit:** a call that recurses too deep reports an error instead of overflowing the kernel stack (6.5.2). Ribbit code may use 48 KB of the kernel's 64 KB stack, which is about 35 nested calls of a small function. Reading code counts against the same 48 KB, so code nested too deeply to read, such as dozens of blocks inside each other, reports the same error.

```csharp
delegate Int64 Op(Int64 a, Int64 b);
Op add = (a, b) => a + b;
Func<Int64, Int64> square = x => x * x;
Action<String> say = s => Console.WriteLine(s);

IEnumerable<Int64> Countdown(Int64 from)
{
    while (from > 0) {
        yield return from;
        from -= 1;
    }
}
```

A lambda can use variables from around it, and it keeps them alive.

**async and await.** Calling an `async` function starts it on its own kernel thread and gives back a `Task<T>` at once, and `await` sleeps until that thread finishes, then hands back its value. Ribbit calls the kernel's tasks `Thread`, as .NET does, so `Task<T>` keeps its C# meaning.

## 9. Classes, structs, interfaces, enums, generics and arrays

```csharp
interface IShape { Double Area(); }

abstract class Shape : IShape
{
    public abstract Double Area();
    public virtual String Name() { return "shape"; }
}

sealed class Circle : Shape
{
    private readonly Double radius;
    public static Int64 Count;

    public Circle(Double r) { radius = r; Count += 1; }
    public override Double Area() { return 3.14159 * radius * radius; }
    public override String Name() { return "circle"; }
}

struct Vector
{
    public Int64 X;
    public Int64 Y;
    public static Vector operator +(Vector a, Vector b) { ... }
}

enum Color : Byte { Black, Blue, Green, Cyan, Red }

class Stack<T>
{
    private List<T> items = new List<T>();
    public Void Push(T item) { items.Add(item); }
}

T Larger<T>(T a, T b) where T : IComparable<T>
{
    if (a.CompareTo(b) > 0) { return a; }
    return b;
}

Int64[] a = new Int64[10];     // a.Length is 10, and indexes are checked
Int64[] b = { 1, 2, 3 };
```

- **`struct` vs `class`:** a `struct` is a value that's copied when assigned. A `class` is a shared object made with `new`.
- **Defaults:** members are `private` unless you mark them otherwise, as in C#.
- **Inheritance:** a class has one base class and can implement many interfaces.
- **No properties (`get`/`set`).** Classes have fields and methods. Built-in types can still offer read-only members like `s.Length`.
- **Library types:** `List<T>`, `Dictionary<K, V>`, `IEnumerable<T>`, `Func<...>`, `Action<...>`, `IComparable<T>` and `Exception`
- **Compiled generics:** each `List<T>` that's used gets its own copy of the code, as in C++ and Rust, so values are never boxed. It's the fastest and simplest way to compile them, and it makes the most code.

## 10. Unsafe code, namespaces and memory

```csharp
unsafe Void PutChar(Int64 col, Int64 row, Char c)
{
    volatile Byte* vga = (Byte*)0xB8000;
    Int64 cell = (row * 80 + col) * 2;
    vga[cell] = (Byte)c;
    vga[cell + 1] = 0x0F;      // white on black
}
```

- **Pointers:** `T*`, `&x`, `*p`, `p->x`, `p[i]` and pointer casts are only allowed inside `unsafe` blocks and functions.
- **`fixed`:** `fixed (Char* p = name) { }` keeps a String alive while you hold a raw pointer into it.
- **`volatile`** also works on what a pointer points at, so hardware registers are always really read and written. C# doesn't allow that.
- **Ring 3:** unlike TempleOS, a program runs in ring 3 in its own address space (roadmap ⚑ 2.4.6), so a bad pointer can only hurt its own program. A program reaches hardware such as the screen at 0xB8000 only if the kernel maps it in. `unsafe` and `private` are still rules the compiler checks.
- **Where Ribbit runs:** until the compiler (M8), the prompt and `run` are interpreted inside the kernel, each running file as a kernel thread. From M8, `run` compiles a file into a Tadpole program (`.tad`, roadmap 2.8.7) and runs it in ring 3. The prompt stays in the kernel, so `unsafe` code typed there has ring-0 power, as in TempleOS.

**Namespaces.** `namespace Gfx { ... }` groups names, which you then use as `Gfx.Line(...)`. `using Gfx;` lets you write `Line(...)`, and a `using` typed at the prompt lasts for the session. A file can pull in another with `#include "gfx.rbt"` (6.6.3), which is a directive rather than a keyword.

Built-in namespaces, first draft (they grow with the roadmap):

| Namespace | Functions |
|---|---|
| `Console` | `Write`, `WriteLine`, `Clear`, `ReadLine`, `ReadKey` (waits for a key without showing it), `KeyAvailable` (a read-only Boolean, like `s.Length`), `SetCursorPosition(col, row)`, and setting the text and background colours |
| `Speaker` | `Beep(hz, ms)`, with 20 to 20000 Hz and up to 10000 ms; `Play(tune)`, with notes such as `"C4 E4 G4:500 R C5"` |
| `Timer` | `Uptime` (milliseconds, as an Int64), `Sleep(ms)`, up to 10000 ms |
| `File` | Whole files: `ReadAllText`, `WriteAllText`, `AppendAllText`, `Exists`, `Delete`, `Copy`, `Move`. Handles: `OpenText` gives a `StreamReader` (`ReadLine`, `ReadToEnd`, `EndOfStream`); `CreateText` and `AppendText` give a `StreamWriter` (`Write`, `WriteLine`); `Open` gives a `FileStream` of bytes, with `Seek` |
| `Directory` | `CreateDirectory`, `Delete`, `Exists`, `GetFiles` and `GetDirectories` (each a `String[]`), `GetCurrentDirectory` |
| `Int64` and the other number types | `Parse(text)` |
| `Thread` | The kernel's tasks (M5) |
| `Math` | |

Until namespaces are built (6.6.4), the interpreter treats `Console.WriteLine` as one dotted name.

**Memory: reference counting.** Strings, arrays, objects, lambdas and open files each carry a hidden count of how many references point at them. They're freed the moment that count reaches 0, so an open file closes itself. There's no tracing garbage collector and so no long GC pauses, which suits an OS. `using (...) { }` frees things at a moment you choose.
- **The catch:** two objects that point at each other never reach 0. For example, a Window that holds its Button while the Button holds its Window. So a small cycle collector, like CPython's, now and then looks for groups of objects that only point at each other, and frees them (⚑ 6.7.9).

## 11. Build order

Step IDs are from [ROADMAP.md](ROADMAP.md).

| When | What |
|---|---|
| M2: 6.3–6.5 | Typed declarations with `Int64`, `Boolean` and `Void`, plus `var`, `const`, `true` and `false` (6.3.5); `&& \|\| !`, bitwise operators, shifts and hex literals (6.3.1); `String`, `Char` and `$"..."` (6.3.3); blocks, `if`, `while`, `do`, `for`, `break` and `continue` (6.4); the `;` rule and `assert` (6.4.4); functions and recursion (6.5); built-ins named `Console.WriteLine` and so on (6.5.3) |
| M4a: 6.6.1 | argparse-style commands, with quotes (6.6.1) |
| M4b: language v2 | Comments, `?:`, `Byte` to `UInt64` with casts, and `Single` and `Double` (6.3.6–6.3.9); the type checker (6.7.3); arrays and `foreach` (from 6.7.1); overloading, default parameters, named arguments and `=>` bodies (6.5.4) |
| M4c: 6.6.2–6.6.4 | File and console built-ins (6.6.2); `run`, `#include`, `/Startup.rbt` and `args` (6.6.3); namespaces, `using`, and the `extern` library compiled into the kernel (6.6.4) |
| M5 | `Thread` built-ins for the kernel's tasks (6.6.2) |
| M8: 6.7 | `struct`, `enum` and `switch` (the rest of 6.7.1); `unsafe` (6.7.2); classes (6.7.4); interfaces and inheritance (6.7.5); delegates and lambdas (6.7.6); generics and `yield` (6.7.7); exceptions and `using` blocks (6.7.8); the cycle collector (6.7.9); `lock` and `async`/`await`, which need threads from M5 (6.7.10) |
| M8: 6.8 | Compiling all of it to bytecode for a VM, then to x86-64 from the bytecode; `run` then makes Tadpole programs for ring 3 |

## 12. Still to decide

Generics (§9), reference-count cycles (§10), `async`/`await` (§8) and exception unwinding (§6) were decided on 2026-11-29.

| What | Needed by |
|---|---|
| What `Console.ReadKey` gives for keys that aren't characters (arrows, F-keys) before `enum` exists | 6.6.2 |
| How the console's text and background colours are named before `enum` exists | 6.6.2 |
