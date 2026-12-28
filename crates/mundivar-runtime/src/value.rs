//! Runtime values and lexical environments.

use crate::evidence::Evidence;
use crate::hash::Fnv;
use mundivar_syntax::ast::FnDef;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

#[derive(Clone)]
pub enum Value {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Rc<str>),
    List(Rc<Vec<Value>>),
    Record(Rc<BTreeMap<String, Value>>),
    Func(Rc<Closure>),
    Builtin(&'static str),
    World(Rc<WorldHandle>),
    /// A number (or distribution) with a unit, e.g. `100 usd`.
    Quantity(Rc<Quantity>),
    /// An uncertain value, represented by samples.
    Dist(Rc<Dist>),
    /// A value that carries its recorded evidence.
    Tracked(Rc<Tracked>),
}

pub struct Quantity {
    /// A plain number or a distribution; never another quantity.
    pub v: Value,
    /// Sorted, with no zero exponents; never empty.
    pub unit: mundivar_syntax::ast::Unit,
}

pub struct Dist {
    pub xs: Vec<f64>,
    /// True for the result of a comparison: each sample is 0 or 1.
    pub boolean: bool,
}

pub struct Closure {
    pub def: Rc<FnDef>,
    pub env: Env,
    pub id: u64,
}

/// Shared handle so that renaming a forked world (`s = base with x = 1`)
/// is visible through every copy of the value.
pub struct WorldHandle {
    pub id: usize,
    pub name: RefCell<String>,
}

pub struct Tracked {
    pub value: Value,
    pub evidence: Rc<Evidence>,
}

impl Value {
    pub fn str(s: &str) -> Value {
        Value::Str(Rc::from(s))
    }

    pub fn list(items: Vec<Value>) -> Value {
        Value::List(Rc::new(items))
    }

    /// The plain value underneath any evidence wrapper.
    pub fn plain(&self) -> &Value {
        match self {
            Value::Tracked(t) => t.value.plain(),
            v => v,
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self.plain() {
            Value::None => "none",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "string",
            Value::List(_) => "list",
            Value::Record(_) => "record",
            Value::Func(_) | Value::Builtin(_) => "function",
            Value::World(_) => "world",
            Value::Quantity(_) => "quantity",
            Value::Dist(_) => "distribution",
            Value::Tracked(_) => unreachable!(),
        }
    }

    /// The type with its article, for messages: "an int", "a list".
    pub fn a_type(&self) -> String {
        match self.type_name() {
            "none" => "none".to_string(),
            "int" => "an int".to_string(),
            name => format!("a {name}"),
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self.plain() {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn is_numeric(&self) -> bool {
        matches!(self.plain(), Value::Int(_) | Value::Float(_))
    }

    /// Text for `print`/`show`: strings appear without quotes.
    pub fn display(&self) -> String {
        match self.plain() {
            Value::Str(s) => s.to_string(),
            v => v.repr(),
        }
    }

    /// Text inside collections and evidence: strings are quoted.
    pub fn repr(&self) -> String {
        match self.plain() {
            Value::None => "none".into(),
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => fmt_float(*f),
            Value::Str(s) => format!("{:?}", &**s),
            Value::List(xs) => {
                let inner: Vec<String> = xs.iter().map(|x| x.repr()).collect();
                format!("[{}]", inner.join(", "))
            }
            Value::Record(fs) => {
                let inner: Vec<String> = fs.iter().map(|(k, v)| format!("{k}: {}", v.repr())).collect();
                format!("{{{}}}", inner.join(", "))
            }
            Value::Func(c) => match &c.def.name {
                Some(n) => format!("<fn {n}>"),
                None => "<fn>".into(),
            },
            Value::Builtin(n) => format!("<builtin {n}>"),
            Value::World(h) => format!("<world {}>", h.name.borrow()),
            Value::Quantity(q) => {
                let u = mundivar_syntax::ast::unit_text(&q.unit);
                match &q.v {
                    Value::Dist(_) => format!("({}) {u}", q.v.repr()),
                    v => format!("{} {u}", v.repr()),
                }
            }
            Value::Dist(d) => crate::numeric::dist_text(d),
            Value::Tracked(_) => unreachable!(),
        }
    }

    /// Structural equality; `1 == 1.0` holds.
    pub fn equals(&self, other: &Value) -> bool {
        match (self.plain(), other.plain()) {
            (Value::None, Value::None) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Int(_), Value::Float(_))
            | (Value::Float(_), Value::Int(_))
            | (Value::Float(_), Value::Float(_)) => self.as_f64() == other.as_f64(),
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::List(a), Value::List(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.equals(y)),
            (Value::Record(a), Value::Record(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b.iter())
                        .all(|((ka, va), (kb, vb))| ka == kb && va.equals(vb))
            }
            (Value::Func(a), Value::Func(b)) => Rc::ptr_eq(a, b),
            (Value::Builtin(a), Value::Builtin(b)) => a == b,
            (Value::World(a), Value::World(b)) => a.id == b.id,
            (Value::Quantity(a), Value::Quantity(b)) => a.unit == b.unit && a.v.equals(&b.v),
            (Value::Dist(a), Value::Dist(b)) => Rc::ptr_eq(a, b) || (a.boolean == b.boolean && a.xs == b.xs),
            _ => false,
        }
    }

    /// Feed a canonical encoding into `h`. Numbers hash by value so that
    /// `1` and `1.0` (which compare equal) also hash equally.
    pub fn hash_into(&self, h: &mut Fnv) {
        match self.plain() {
            Value::None => h.u64(0),
            Value::Bool(b) => {
                h.u64(1);
                h.u64(*b as u64)
            }
            Value::Int(i) => {
                h.u64(2);
                h.u64((*i as f64).to_bits())
            }
            Value::Float(f) => {
                h.u64(2);
                let f = if *f == 0.0 { 0.0 } else { *f };
                h.u64(f.to_bits())
            }
            Value::Str(s) => {
                h.u64(3);
                h.str(s)
            }
            Value::List(xs) => {
                h.u64(4);
                h.u64(xs.len() as u64);
                xs.iter().for_each(|x| x.hash_into(h));
            }
            Value::Record(fs) => {
                h.u64(5);
                h.u64(fs.len() as u64);
                for (k, v) in fs.iter() {
                    h.str(k);
                    v.hash_into(h);
                }
            }
            Value::Func(c) => {
                h.u64(6);
                h.u64(c.id)
            }
            Value::Builtin(n) => {
                h.u64(7);
                h.str(n)
            }
            Value::World(w) => {
                h.u64(8);
                h.u64(w.id as u64)
            }
            Value::Quantity(q) => {
                h.u64(9);
                for (n, e) in &q.unit {
                    h.str(n);
                    h.u64(*e as i64 as u64);
                }
                q.v.hash_into(h);
            }
            Value::Dist(d) => {
                h.u64(10);
                h.u64(d.boolean as u64);
                h.u64(d.xs.len() as u64);
                d.xs.iter().for_each(|x| h.u64(x.to_bits()));
            }
            Value::Tracked(_) => unreachable!(),
        }
    }
}

/// Display text for a float. Values are rounded to 12 significant digits
/// for display only (so `55.00000000000001` shows as `55`); computation and
/// equality always use the exact binary value. The whole part is never
/// rounded while a float can hold it exactly (below 2^53).
pub fn fmt_float(f: f64) -> String {
    if !f.is_finite() || f == 0.0 {
        return format!("{f}");
    }
    if (1e12..9_007_199_254_740_992.0).contains(&f.abs()) {
        return format!("{}", f.round());
    }
    let rounded: f64 = format!("{f:.11e}").parse().unwrap_or(f);
    format!("{rounded}")
}

/// Human formatting for report numbers: integers without decimals, other
/// values with up to six decimals, trailing zeros removed.
pub fn fmt_num(x: f64) -> String {
    if !x.is_finite() {
        return format!("{x}");
    }
    if (x - x.round()).abs() < 1e-9 && x.abs() < 1e15 {
        let r = x.round();
        return format!("{}", if r == 0.0 { 0 } else { r as i64 });
    }
    let s = format!("{x:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `fmt_num` for a number that belongs with others of size `scale`: a small
/// one keeps six significant digits instead of six decimals, and one that is
/// only rounding error at that scale is 0.
pub fn fmt_scaled(x: f64, scale: f64) -> String {
    if x.abs() <= scale.abs() * 1e-12 {
        "0".into()
    } else if x.abs() < 1e-3 {
        fmt_float(crate::numeric::sig(x, 6))
    } else {
        fmt_num(x)
    }
}

pub fn fmt_signed(x: f64) -> String {
    signed(fmt_num(x))
}

pub fn fmt_signed_scaled(x: f64, scale: f64) -> String {
    signed(fmt_scaled(x, scale))
}

fn signed(s: String) -> String {
    if s.starts_with('-') {
        s
    } else {
        format!("+{s}")
    }
}

// ---------------------------------------------------------------- environments

/// When a scope has a `world` frame, free names are looked up in that world
/// after the scope's own variables.
#[derive(Clone)]
pub struct WorldFrame {
    pub world: usize,
    /// While evaluating binding `name` defined in world D, a reference to
    /// `name` itself resolves starting at D's parent (`super` semantics).
    pub shadow: Option<(String, Option<usize>)>,
}

pub struct Scope {
    pub vars: RefCell<HashMap<String, Value>>,
    pub parent: Option<Env>,
    pub world: Option<WorldFrame>,
}

pub type Env = Rc<Scope>;

impl Value {
    /// Equal, or the same written function made in two worlds: that is not a
    /// changed input, though a name it reads may be.
    pub fn same_input(&self, other: &Value) -> bool {
        match (self.plain(), other.plain()) {
            (Value::Func(a), Value::Func(b)) => Rc::ptr_eq(&a.def, &b.def),
            (Value::List(a), Value::List(b)) => {
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.same_input(y))
            }
            (Value::Record(a), Value::Record(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b.iter())
                        .all(|((ka, x), (kb, y))| ka == kb && x.same_input(y))
            }
            (a, b) => a.equals(b),
        }
    }

    /// Does this value hold a function that looks names up in a world?
    pub fn reads_a_world(&self) -> bool {
        fn value(v: &Value, seen: &mut Vec<*const Scope>) -> bool {
            match v {
                Value::Func(c) => scope(&c.env, seen),
                Value::List(xs) => xs.iter().any(|x| value(x, seen)),
                Value::Record(fs) => fs.values().any(|x| value(x, seen)),
                Value::Tracked(_) => value(v.plain(), seen),
                _ => false,
            }
        }
        // the root scope belongs to the whole program, not to a world
        fn scope(env: &Env, seen: &mut Vec<*const Scope>) -> bool {
            let mut cur = env;
            while let Some(parent) = &cur.parent {
                if cur.world.is_some() {
                    return true;
                }
                if seen.contains(&Rc::as_ptr(cur)) {
                    return false;
                }
                seen.push(Rc::as_ptr(cur));
                if cur.vars.borrow().values().any(|v| value(v, seen)) {
                    return true;
                }
                cur = parent;
            }
            false
        }
        value(self, &mut Vec::new())
    }
}

impl Scope {
    pub fn root() -> Env {
        Rc::new(Scope {
            vars: RefCell::new(HashMap::new()),
            parent: None,
            world: None,
        })
    }
    pub fn child(parent: &Env) -> Env {
        Rc::new(Scope {
            vars: RefCell::new(HashMap::new()),
            parent: Some(parent.clone()),
            world: None,
        })
    }
    pub fn world(parent: &Env, frame: WorldFrame) -> Env {
        Rc::new(Scope {
            vars: RefCell::new(HashMap::new()),
            parent: Some(parent.clone()),
            world: Some(frame),
        })
    }
}
