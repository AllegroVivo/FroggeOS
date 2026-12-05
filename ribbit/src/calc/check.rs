// Ribbit static type checker.

use alloc::vec::Vec;
use super::error::{Error, Failure};
use super::token::Op;
use super::tree::{Block, BuiltIn, Expr, Stmt};
use super::value::{Type, Value, Variables};
use super::{Function, Functions, MAX_STACK, stack_address};

#[derive(Copy, Clone, PartialEq)]
enum Kind {
    Of(Type),   // a value of this type
    Integer,    // an integer literal
    Real,       // a decimal literal
    Unknown,    // a function name that's unknown to the current scope.
}

impl Kind {
    fn ty(self) -> Option<Type> {
        match self {
            Kind::Of(ty) => Some(ty),
            Kind::Integer => Some(Type::Int64),
            Kind::Real => Some(Type::Double),
            Kind::Unknown => None,
        }
    }

    fn name(self) -> &'static str {
        self.ty().map_or("?", Type::name)
    }

    fn is(self, test: fn(Type) -> bool) -> bool {
        self.ty().is_some_and(test)
    }

    fn fits(self, ty: Type) -> bool {
        match self {
            Kind::Of(own) => own == ty || own.common(ty) == Some(ty),
            Kind::Integer => ty.is_number(),
            Kind::Real => ty.is_float(),
            Kind::Unknown => true
        }
    }
}

fn integer(ty: Type) -> bool {
    ty.range().is_some()
}

fn binary<'a>(op: Op, a: Kind, b: Kind) -> Result<Kind, Error<'a>> {
    let place = op.symbol();
    let compare = matches!(op, Op::Equal | Op::NotEqual | Op::Less | Op::LessEqual | Op::Greater | Op::GreaterEqual);
    let equality = matches!(op, Op::Equal | Op::NotEqual | Op::BitAnd | Op::BitOr | Op::BitXor);
    let (boolean, string) = (Kind::Of(Type::Boolean), Kind::Of(Type::String));
    Ok(match (a, b) {
        _ if op == Op::Add && (a == string || b == string) => string,
        (Kind::Unknown, _) | (_, Kind::Unknown) => if compare { boolean } else { Kind::Unknown },
        _ if a.is(Type::is_number) && b.is(Type::is_number) => return numbers(op, a, b),
        _ if a == boolean && b == boolean && equality => boolean,
        (Kind::Of(Type::Char), Kind::Of(Type::Char)) if compare => boolean,
        _ if a == string && b == string && matches!(op, Op::Equal | Op::NotEqual) => boolean,
        _ if equality && a.ty() != b.ty() => {
            return Err(Error::WrongType { place, wanted: a.name(), found: b.name() });
        }
        _ => {
            let found = if a.is(Type::is_number) { b.name() } else { a.name() };
            return Err(Error::WrongType { place, wanted: "Int64", found });
        }
    })
}

fn numbers<'a>(op: Op, a: Kind, b: Kind) -> Result<Kind, Error<'a>> {
    let place = op.symbol();
    let compare = matches!(op, Op::Equal | Op::NotEqual | Op::Less | Op::LessEqual | Op::Greater | Op::GreaterEqual);
    let literals = matches!(a, Kind::Integer | Kind::Real) && matches!(b, Kind::Integer | Kind::Real);
    let (a_ty, b_ty) = (a.ty().unwrap_or(Type::Int64), b.ty().unwrap_or(Type::Int64));
    if a.is(Type::is_float) || b.is(Type::is_float) {
        let ty = match (a, b) {
            (Kind::Real, Kind::Of(Type::Single)) | (Kind::Of(Type::Single), Kind::Real) => Type::Single,
            _ => a_ty.common(b_ty).unwrap_or(Type::Double),
        };
        if matches!(op, Op::BitAnd | Op::BitOr | Op::BitXor | Op::ShiftLeft | Op::ShiftRight) {
            return Err(Error::WrongType { place, wanted: "Int64", found: ty.name() });
        }
        return Ok(if compare { Kind::Of(Type::Boolean) } else if literals { Kind::Real } else { Kind::Of(ty) });
    }
    let ty = match (a, b) {
        _ if matches!(op, Op::ShiftLeft | Op::ShiftRight) => a_ty,
        (Kind::Integer, _) => b_ty,
        (_, Kind::Integer) => a_ty,
        _ => a_ty.common(b_ty).ok_or(Error::WrongType { place, wanted: a.name(), found: b.name() })?,
    };
    Ok(if compare { Kind::Of(Type::Boolean) } else if literals { Kind::Integer } else { Kind::Of(ty) })
}

fn same(a: Kind, b: Kind) -> Option<Kind> {
    match (a, b) {
        _ if a == b => Some(a),
        (Kind::Unknown, _) | (_, Kind::Unknown) => Some(Kind::Unknown),
        (Kind::Integer, Kind::Real) | (Kind::Real, Kind::Integer) => Some(Kind::Real),
        (Kind::Integer, other) | (other, Kind::Integer) if other.is(Type::is_number) => Some(other),
        (Kind::Real, other) | (other, Kind::Real) if other.is(Type::is_float) => Some(other),
        _ => None,
    }
}

// A variable known by the type checker. (Name, Kind, Is_Constant)
type Known<'a> = (&'a str, Kind, bool);

struct Checker<'a, 'c> {
    globals: &'c Variables,
    functions: &'c Functions,
    declared: &'c [(&'a str, Function<'a>)],        // the functions declared by this line
    line: Vec<Known<'a>>,                           // globals declared by this line so far
    locals: Vec<Known<'a>>,
    depth: usize,                                   // how many blocks deep
    function: Option<(&'a str, Option<Type>)>,      // the function being checked and its return value
    stack_start: usize,
    statement_at: usize,                            // where the statement being currently checked starts
    expression_at: Option<usize>,                   // where the expression with the mistake starts
}

// Checks a line and the bodies of its declared functions before executing.
pub(super) fn check<'a>(
    program: &Block<'a>,
    declared: &[(&'a str, Function<'a>)],
    globals: &Variables,
    functions: &Functions,
    stack_start: usize,
) -> Result<(), Failure<'a>> {
    let mut checker = Checker {
        globals, functions, declared, line: Vec::new(), locals: Vec::new(), depth: 0,
        function: None, stack_start, statement_at: 0, expression_at: None,
    };
    checker.all(program).map_err(|error| {
        Failure { error, at: Some(checker.expression_at.unwrap_or(checker.statement_at)) }
    })
}

impl<'a> Checker<'a, '_> {
    fn all(&mut self, program: &Block<'a>) -> Result<(), Error<'a>> {
        for (name, function) in self.declared {
            self.function = Some((name, function.returns));
            self.locals = function.params.iter().map(|&(param, ty)| (param, Kind::Of(ty), false)).collect();
            self.depth = 1;
            self.statements(&function.body)?;
        }
        self.function = None;
        self.locals.clear();
        self.depth = 0;
        self.statements(program)
    }

    fn check_stack(&self) -> Result<(), Error<'a>> {
        if self.stack_start.saturating_sub(stack_address()) > MAX_STACK {
            return Err(Error::TooDeep);
        }
        Ok(())
    }

    fn statements(&mut self, block: &Block<'a>) -> Result<(), Error<'a>> {
        for (at, stmt) in block {
            self.statement_at = *at;
            self.statement(stmt)?;
        }
        Ok(())
    }

    // Implementation for a { } block.
    fn block(&mut self, block: &Block<'a>) -> Result<(), Error<'a>> {
        let start = self.locals.len();
        self.depth += 1;
        self.statements(block)?;
        self.depth -= 1;
        self.locals.truncate(start);
        Ok(())
    }

    fn statement(&mut self, stmt: &Stmt<'a>) -> Result<(), Error<'a>> {
        self.check_stack()?;
        match stmt {
            Stmt::Expr(Expr::Call(_, name, args)) => {
                self.call(name, args)?;
            },
            Stmt::Expr(Expr::BuiltIn(_, builtin, args)) => {
                self.builtin(*builtin, args)?;
            },
            Stmt::Expr(expr) => {
                self.expr(expr)?;
            },
            Stmt::Declare { name, ty, value, constant } => {
                let kind = self.expr(value)?;
                let kind = match ty.get() {
                    Some(declared) if kind.fits(declared) => Kind::Of(declared),
                    Some(declared) => {
                        return Err(Error::VariableType { name, wanted: declared.name(), found: kind.name() });
                    },
                    None => {
                        ty.set(kind.ty());
                        kind.ty().map_or(Kind::Unknown, Kind::Of)
                    },
                };
                self.declare(name, kind, *constant)?;
            },
            Stmt::Assign(name, value) => {
                let kind = self.expr(value)?;
                match self.find(name) {
                    Some((_, true)) => return Err(Error::Constant(name)),
                    Some((Kind::Of(ty), _)) if !kind.fits(ty) => {
                        return Err(Error::VariableType { name, wanted: ty.name(), found: kind.name() });
                    },
                    Some(_) => {},
                    None if self.function.is_some() => {},
                    None => return Err(Error::Undeclared(name)),
                }
            },
            Stmt::If(condition, then_block, else_block) => {
                self.condition(condition, "if")?;
                self.block(then_block)?;
                self.block(else_block)?;
            },
            Stmt::Loop { keyword, init, condition, step, body, body_first } => {
                let (start, at) = (self.locals.len(), self.statement_at);
                self.depth += 1;
                self.statements(init)?;
                if *body_first {
                    self.block(body)?;
                }
                self.statement_at = at;
                self.condition(condition, keyword)?;
                if !*body_first {
                    self.block(body)?;
                }
                self.statements(step)?;
                self.depth -= 1;
                self.locals.truncate(start);
            },
            Stmt::Return(value) => self.ret(value.as_ref())?,
            Stmt::Break | Stmt::Continue => {},
            Stmt::Assert(condition, message) => {
                self.condition(condition, "assert")?;
                if let Some(message) = message {
                    self.expr(message)?;
                }
            },
        }
        Ok(())
    }

    // Declaration of a variable.
    fn declare(&mut self, name: &'a str, kind: Kind, constant: bool) -> Result<(), Error<'a>> {
        if self.depth == 0 {
            self.line.push((name, kind, constant));
        } else if self.locals.iter().any(|(local, ..)| *local == name) {
            return Err(Error::AlreadyDeclared(name));
        } else {
            self.locals.push((name, kind, constant));
        }
        Ok(())
    }

    // Locate a variable by name. Returns (Kind, Is_Constant).
    fn find(&self, name: &str) -> Option<(Kind, bool)> {
        let known = self.locals.iter().rev().chain(self.line.iter().rev()).find(|(known, ..)| *known == name);
        match known {
            Some(&(_, kind, constant)) => Some((kind, constant)),
            None => self.globals.get(name).map(|variable| (Kind::Of(variable.value.type_of()), variable.constant)),
        }
    }

    fn condition(&mut self, condition: &Expr<'a>, place: &'static str) -> Result<(), Error<'a>> {
        match self.expr(condition)? {
            Kind::Of(Type::Boolean) | Kind::Unknown => Ok(()),
            kind => Err(Error::WrongType { place, wanted: "Boolean", found: kind.name() }),
        }
    }

    // A 'return' statement.
    fn ret(&mut self, value: Option<&Expr<'a>>) -> Result<(), Error<'a>> {
        let Some((name, returns)) = self.function else {
            return Ok(());
        };
        let kind = match value {
            Some(value) => Some(self.expr(value)?),
            None => None,
        };
        match (kind, returns) {
            (Some(kind), Some(ty)) if kind.fits(ty) => Ok(()),
            (None, None) => Ok(()),
            (None, Some(_)) => Err(Error::NoReturn(name)),
            (Some(kind), returns) => {
                Err(Error::VariableType { name, wanted: returns.map_or("Void", Type::name), found: kind.name() })
            },
        }
    }

    fn expr(&mut self, expr: &Expr<'a>) -> Result<Kind, Error<'a>> {
        let kind = self.kind_of(expr);
        if kind.is_err() && self.expression_at.is_none() {
            self.expression_at = expr.at();
        }
        kind
    }

    fn kind_of(&mut self, expr: &Expr<'a>) -> Result<Kind, Error<'a>> {
        self.check_stack()?;
        Ok(match expr {
            Expr::Literal(Value::Literal(_)) => Kind::Integer,
            Expr::Literal(Value::Real(_)) => Kind::Real,
            Expr::Literal(value) => Kind::Of(value.type_of()),
            Expr::Variable(_, name) => match self.find(name) {
                Some((kind, _)) => kind,
                None if self.function.is_some() => Kind::Unknown,
                None => return Err(Error::UnknownName(name)),
            },
            Expr::Negate(_, inner) => match self.expr(inner)? {
                kind if kind.is(Type::is_number) || kind == Kind::Unknown => kind,
                kind => return Err(Error::WrongType { place: "'-'", wanted: "Int64", found: kind.name() }),
            },
            Expr::BitNot(_, inner) => match self.expr(inner)? {
                kind if kind.is(integer) || kind == Kind::Unknown => kind,
                kind => return Err(Error::WrongType { place: "'~'", wanted: "Int64", found: kind.name() }),
            },
            Expr::Not(_, inner) => {
                self.condition(inner, "'!'")?;
                Kind::Of(Type::Boolean)
            },
            Expr::And(_, left, right) => {
                self.condition(left, "'&&'")?;
                self.condition(right, "'&&'")?;
                Kind::Of(Type::Boolean)
            },
            Expr::Or(_, left, right) => {
                self.condition(left, "'||'")?;
                self.condition(right, "'||'")?;
                Kind::Of(Type::Boolean)
            },
            Expr::Conditional(_, condition, yes, no) => {
                self.condition(condition, "'?:'")?;
                let (a, b) = (self.expr(yes)?, self.expr(no)?);
                same(a, b).ok_or(Error::WrongType { place: "'?:'", wanted: a.name(), found: b.name() })?
            },
            Expr::Binary(_, op, left, right) => {
                let (a, b) = (self.expr(left)?, self.expr(right)?);
                binary(*op, a, b)?
            },
            Expr::Call(_, name, args) => self.call(name, args)?.ok_or(Error::NoValue(name))?,
            Expr::BuiltIn(_, builtin, args) => self.builtin(*builtin, args)?.ok_or(Error::NoValue(builtin.name()))?,
            Expr::Hex(_, inner, ..) => match self.expr(inner)? {
                kind if kind.is(integer) || kind == Kind::Unknown => Kind::Of(Type::String),
                kind => return Err(Error::WrongType { place: "hex", wanted: "Int64", found: kind.name() }),
            },
            Expr::Index(_, text, index) => {
                let text = self.expr(text)?;
                let index = self.expr(index)?;
                if !index.fits(Type::Int64) {
                    return Err(Error::WrongType { place: "an index", wanted: "Int64", found: index.name() });
                }
                match text {
                    Kind::Of(Type::String) | Kind::Unknown => Kind::Of(Type::Char),
                    _ => return Err(Error::WrongType { place: "'[]'", wanted: "String", found: text.name() }),
                }
            },
            Expr::Member(_, value, name) => match (self.expr(value)?, *name) {
                (Kind::Of(Type::String), "Length") => Kind::Of(Type::Int64),
                (Kind::Unknown, _) => Kind::Unknown,
                (kind, name) => return Err(Error::NoMember { ty: kind.name(), name }),
            },
            Expr::Cast(_, ty, inner) => {
                let kind = self.expr(inner)?;
                if !(ty.is_number() || *ty == Type::Char) {
                    return Err(Error::WrongType { place: "a cast", wanted: "a number or Char", found: ty.name() });
                }
                if !(kind.is(Type::is_number) || kind == Kind::Of(Type::Char) || kind == Kind::Unknown) {
                    return Err(Error::WrongType { place: "a cast", wanted: "a number or Char", found: kind.name() });
                }
                Kind::Of(*ty)
            },
        })
    }

    fn call(&mut self, name: &'a str, args: &[Expr<'a>]) -> Result<Option<Kind>, Error<'a>> {
        let (declared, functions) = (self.declared, self.functions);
        let function = declared.iter().find(|(new, _)| *new == name)
            .map(|(_, function)| (&function.params[..], function.returns))
            .or_else(|| functions.get(name).map(|function| (&function.params[..], function.returns)));
        let Some((params, returns)) = function else {
            if self.function.is_none() {
                return Err(Error::UnknownFunction(name));
            }
            for arg in args {
                self.expr(arg)?;
            }
            return Ok(Some(Kind::Unknown));
        };
        if args.len() != params.len() {
            return Err(Error::ArgumentCount { name, wanted: params.len(), found: args.len() });
        }
        for ((param, ty), arg) in params.iter().zip(args) {
            let kind = self.expr(arg)?;
            if !kind.fits(*ty) {
                return Err(Error::VariableType { name: param, wanted: ty.name(), found: kind.name() });
            }
        }
        Ok(returns.map(Kind::Of))
    }

    // A call to a builtin function.
    fn builtin(&mut self, builtin: BuiltIn, args: &[Expr<'a>]) -> Result<Option<Kind>, Error<'a>> {
        let mut kinds = Vec::new();
        for arg in args {
            kinds.push(self.expr(arg)?);
        }
        let number = |kind: &Kind| kind.fits(Type::Int64);
        match (builtin, kinds.as_slice()) {
            (BuiltIn::Write, [_]) | (BuiltIn::WriteLine, [] | [_]) | (BuiltIn::Clear, []) => Ok(None),
            (BuiltIn::Uptime, []) => Ok(Some(Kind::Of(Type::Int64))),
            (BuiltIn::Sleep, [ms]) if number(ms) => Ok(None),
            (BuiltIn::Beep, [hz, ms]) if number(hz) && number(ms) => Ok(None),
            (BuiltIn::Play, [Kind::Of(Type::String) | Kind::Unknown]) => Ok(None),
            (BuiltIn::Sleep | BuiltIn::Play, [_]) | (BuiltIn::Beep, [_, _]) => {
                Err(Error::BadArgument { name: builtin.name(), needs: builtin.needs() })
            },
            _ => Err(Error::ArgumentCount { name: builtin.name(), wanted: builtin.arguments(), found: kinds.len() })
        }
    }
}
