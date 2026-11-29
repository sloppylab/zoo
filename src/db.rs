//! The Postgres connection and a thin rusqlite-shaped layer over the sync `postgres` crate
//! (docs/PLAN_POSTGRES.md section 3): `execute`, `query_row`, `prepare`/`query_map`, `transaction`, `?` placeholders.
//!
//! The connection comes from `ZOO_DB_URL` (default [`DEFAULT_URL`]). Values are read leniently: any integer, float,
//! numeric, bool, text, date or timestamp column converts to the Rust type asked for, so `SUM()` (numeric) and
//! `COUNT()` (bigint) read like they did in SQLite.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Deref;
use std::str::FromStr;

use anyhow::Context;
use postgres::types::{FromSql as PgFromSql, IsNull, ToSql as PgToSql, Type, to_sql_checked};
use postgres::{Client, NoTls};

pub const DEFAULT_URL: &str = "postgresql://rumata@localhost:5433/zoo";

/// Connection string: `ZOO_DB_URL` or [`DEFAULT_URL`].
pub fn url() -> String {
    std::env::var("ZOO_DB_URL").unwrap_or_else(|_| DEFAULT_URL.to_string())
}

/// Opens the database named by `ZOO_DB_URL`.
pub fn open() -> anyhow::Result<Connection> {
    Connection::open_url(&url()).with_context(|| "connect to Postgres (ZOO_DB_URL)")
}

/// Opens it read-only (reports must never write the registry).
pub fn open_ro() -> anyhow::Result<Connection> {
    let c = open()?;
    c.execute_batch("SET default_transaction_read_only = on")?;
    Ok(c)
}

/// Creates the tables of `schema/pg.sql` in the current schema (the `search_path` of the connection).
pub fn init() -> anyhow::Result<()> {
    let conn = open()?;
    conn.execute_batch(SCHEMA).context("apply schema/pg.sql")?;
    Ok(())
}

pub(crate) const SCHEMA: &str = concat!(
    include_str!("../schema/pg.sql"),
    "\n",
    include_str!("../sql/seed_registry.sql"),
    "\n",
    include_str!("../schema/pg_post.sql"),
    "\n",
    include_str!("../schema/pg_fk.sql")
);

// ---------------------------------------------------------------------------------------------------------------
// Errors

#[derive(Debug)]
pub enum Error {
    Pg(postgres::Error),
    /// `query_row` found no row.
    NoRows,
    /// A value could not be converted to the asked Rust type.
    Conv(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Pg(e) => match e.as_db_error() {
                Some(d) => write!(f, "{}", d.message()),
                None => write!(f, "{e}"),
            },
            Error::NoRows => write!(f, "query returned no rows"),
            Error::Conv(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<postgres::Error> for Error {
    fn from(e: postgres::Error) -> Self {
        Error::Pg(e)
    }
}

pub trait OptionalExt<T> {
    /// `NoRows` becomes `None`.
    fn optional(self) -> Result<Option<T>>;
}

impl<T> OptionalExt<T> for Result<T> {
    fn optional(self) -> Result<Option<T>> {
        match self {
            Ok(v) => Ok(Some(v)),
            Err(Error::NoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Parameters

/// A bound value; converted to whatever type Postgres inferred for the placeholder.
#[derive(Debug, Clone)]
pub enum Param {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Bool(bool),
    Json(serde_json::Value),
    Blob(Vec<u8>),
}

pub trait ToSql {
    fn to_param(&self) -> Param;
}

impl<T: ToSql + ?Sized> ToSql for &T {
    fn to_param(&self) -> Param {
        (**self).to_param()
    }
}
impl<T: ToSql> ToSql for Option<T> {
    fn to_param(&self) -> Param {
        self.as_ref().map_or(Param::Null, ToSql::to_param)
    }
}
macro_rules! int_param {
    ($($t:ty),*) => {$(impl ToSql for $t { fn to_param(&self) -> Param { Param::Int(*self as i64) } })*};
}
int_param!(i8, i16, i32, i64, u8, u16, u32, u64, usize, isize);
impl ToSql for f64 {
    fn to_param(&self) -> Param {
        Param::Real(*self)
    }
}
impl ToSql for f32 {
    fn to_param(&self) -> Param {
        Param::Real(f64::from(*self))
    }
}
impl ToSql for bool {
    fn to_param(&self) -> Param {
        Param::Bool(*self)
    }
}
impl ToSql for str {
    fn to_param(&self) -> Param {
        Param::Text(self.to_string())
    }
}
impl ToSql for String {
    fn to_param(&self) -> Param {
        Param::Text(self.clone())
    }
}
impl ToSql for std::borrow::Cow<'_, str> {
    fn to_param(&self) -> Param {
        Param::Text(self.to_string())
    }
}
impl ToSql for serde_json::Value {
    fn to_param(&self) -> Param {
        Param::Json(self.clone())
    }
}
impl ToSql for Vec<u8> {
    fn to_param(&self) -> Param {
        Param::Blob(self.clone())
    }
}
impl ToSql for Param {
    fn to_param(&self) -> Param {
        self.clone()
    }
}
impl ToSql for Value {
    fn to_param(&self) -> Param {
        match self {
            Value::Null => Param::Null,
            Value::Integer(i) => Param::Int(*i),
            Value::Real(f) => Param::Real(*f),
            Value::Text(s) => Param::Text(s.clone()),
            Value::Blob(b) => Param::Blob(b.clone()),
        }
    }
}

/// Anything `execute`/`query_*` accept as parameters.
pub trait Params {
    fn to_params(&self) -> Vec<Param>;
}
impl Params for () {
    fn to_params(&self) -> Vec<Param> {
        Vec::new()
    }
}
impl<T: ToSql, const N: usize> Params for [T; N] {
    fn to_params(&self) -> Vec<Param> {
        self.iter().map(ToSql::to_param).collect()
    }
}
impl<T: ToSql, const N: usize> Params for &[T; N] {
    fn to_params(&self) -> Vec<Param> {
        self.iter().map(ToSql::to_param).collect()
    }
}
impl<T: ToSql> Params for &[T] {
    fn to_params(&self) -> Vec<Param> {
        self.iter().map(ToSql::to_param).collect()
    }
}
impl<T: ToSql> Params for Vec<T> {
    fn to_params(&self) -> Vec<Param> {
        self.iter().map(ToSql::to_param).collect()
    }
}

/// `params![a, b]`: a parameter list of mixed types.
macro_rules! params {
    () => { &[] as &[&dyn $crate::db::ToSql] };
    ($($p:expr),+ $(,)?) => { &[$(&$p as &dyn $crate::db::ToSql),+] as &[&dyn $crate::db::ToSql] };
}
pub(crate) use params;

/// Appends the base-10000 digits of a decimal string in Postgres binary `numeric` format.
fn numeric_from_str(s: &str) -> Vec<u8> {
    let (neg, s) = s.strip_prefix('-').map_or((false, s), |r| (true, r));
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let int = int.trim_start_matches('0');
    let dscale = frac.len();
    // Pad so groups of four align on the decimal point.
    let ip = format!("{}{}", "0".repeat((4 - int.len() % 4) % 4), int);
    let fp = format!("{}{}", frac, "0".repeat((4 - frac.len() % 4) % 4));
    let mut digits: Vec<i16> = Vec::new();
    for chunk in ip.as_bytes().chunks(4).chain(fp.as_bytes().chunks(4)) {
        let d = std::str::from_utf8(chunk).unwrap_or("0").parse::<i16>().unwrap_or(0);
        digits.push(d);
    }
    let mut weight = (ip.len() / 4) as i16 - 1;
    while digits.first() == Some(&0) {
        digits.remove(0);
        weight -= 1;
    }
    while digits.last() == Some(&0) {
        digits.pop();
    }
    if digits.is_empty() {
        weight = 0;
    }
    let mut out = Vec::new();
    out.extend((digits.len() as i16).to_be_bytes());
    out.extend(weight.to_be_bytes());
    out.extend((if neg && !digits.is_empty() { 0x4000u16 } else { 0 }).to_be_bytes());
    out.extend((dscale as u16).to_be_bytes());
    for d in digits {
        out.extend(d.to_be_bytes());
    }
    out
}

type BoxErr = Box<dyn std::error::Error + Sync + Send>;

impl PgToSql for Param {
    fn to_sql(&self, ty: &Type, out: &mut postgres::types::private::BytesMut) -> std::result::Result<IsNull, BoxErr> {
        match self {
            Param::Null => Ok(IsNull::Yes),
            Param::Bool(b) => match *ty {
                Type::BOOL => b.to_sql(ty, out),
                Type::INT2 | Type::INT4 | Type::INT8 | Type::FLOAT4 | Type::FLOAT8 => {
                    Param::Int(i64::from(*b)).to_sql(ty, out)
                }
                _ => b.to_string().to_sql(ty, out),
            },
            Param::Int(i) => match *ty {
                Type::INT2 => i16::try_from(*i)?.to_sql(ty, out),
                Type::INT4 => i32::try_from(*i)?.to_sql(ty, out),
                Type::INT8 => i.to_sql(ty, out),
                Type::FLOAT4 => (*i as f32).to_sql(ty, out),
                Type::FLOAT8 => (*i as f64).to_sql(ty, out),
                Type::BOOL => (*i != 0).to_sql(ty, out),
                Type::NUMERIC => {
                    out.extend_from_slice(&numeric_from_str(&i.to_string()));
                    Ok(IsNull::No)
                }
                Type::JSON | Type::JSONB => serde_json::Value::from(*i).to_sql(ty, out),
                _ => i.to_string().to_sql(&Type::TEXT, out),
            },
            Param::Real(f) => match *ty {
                Type::FLOAT4 => (*f as f32).to_sql(ty, out),
                Type::FLOAT8 => f.to_sql(ty, out),
                Type::INT2 | Type::INT4 | Type::INT8 => Param::Int(f.round() as i64).to_sql(ty, out),
                Type::NUMERIC => {
                    out.extend_from_slice(&numeric_from_str(&format!("{f}")));
                    Ok(IsNull::No)
                }
                _ => f.to_string().to_sql(&Type::TEXT, out),
            },
            Param::Text(s) => match *ty {
                Type::INT2 | Type::INT4 | Type::INT8 => Param::Int(s.trim().parse()?).to_sql(ty, out),
                Type::FLOAT4 | Type::FLOAT8 | Type::NUMERIC => Param::Real(s.trim().parse()?).to_sql(ty, out),
                Type::BOOL => matches!(s.as_str(), "1" | "t" | "true" | "TRUE").to_sql(ty, out),
                Type::JSON | Type::JSONB => serde_json::from_str::<serde_json::Value>(s)?.to_sql(ty, out),
                _ => s.to_sql(&Type::TEXT, out),
            },
            Param::Json(v) => match *ty {
                Type::JSON | Type::JSONB => v.to_sql(ty, out),
                _ => v.to_string().to_sql(&Type::TEXT, out),
            },
            Param::Blob(b) => b.to_sql(&Type::BYTEA, out),
        }
    }
    fn accepts(_: &Type) -> bool {
        true
    }
    to_sql_checked!();
}

/// Rewrites `?` and `?N` placeholders to `$n`, leaving quoted strings alone.
pub fn placeholders(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut n = 0;
    let mut quote: Option<char> = None;
    let mut it = sql.chars().peekable();
    while let Some(c) = it.next() {
        match (quote, c) {
            (Some(q), c) if c == q => {
                quote = None;
                out.push(c);
            }
            (Some(_), c) => out.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                out.push(c);
            }
            (None, '?') => {
                let mut num = String::new();
                while let Some(d) = it.peek().filter(|d| d.is_ascii_digit()) {
                    num.push(*d);
                    it.next();
                }
                if num.is_empty() {
                    n += 1;
                    out.push_str(&format!("${n}"));
                } else {
                    out.push_str(&format!("${num}"));
                }
            }
            (None, c) => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Values and rows

/// A dynamically typed cell, like SQLite's.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

struct Raw(Value);

fn days_to_ymd(days: i64) -> (i64, i64, i64) {
    // Days since 2000-01-01 (Postgres epoch) to a civil date.
    let z = days + 730_425; // days since 0000-03-01
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

fn numeric_to_value(raw: &[u8]) -> Value {
    let rd = |i: usize| i16::from_be_bytes([raw[i], raw[i + 1]]);
    if raw.len() < 8 {
        return Value::Null;
    }
    let nd = rd(0) as usize;
    let weight = i64::from(rd(2));
    let sign = u16::from_be_bytes([raw[4], raw[5]]);
    let dscale = rd(6);
    if sign == 0xC000 {
        return Value::Real(f64::NAN);
    }
    let mut v = 0f64;
    let mut int = 0i128;
    for i in 0..nd {
        let d = i64::from(rd(8 + 2 * i));
        v += d as f64 * 10f64.powi(4 * (weight - i as i64) as i32);
        if weight - i as i64 >= 0 {
            int = int * 10_000 + i128::from(d);
        }
    }
    // Integer digits beyond the stored groups are zeros.
    for _ in nd as i64..=weight {
        int *= 10_000;
    }
    let neg = sign == 0x4000;
    if dscale == 0 {
        let i = if neg { -int } else { int };
        return i64::try_from(i).map_or(Value::Real(if neg { -v } else { v }), Value::Integer);
    }
    Value::Real(if neg { -v } else { v })
}

impl<'a> PgFromSql<'a> for Raw {
    fn from_sql(ty: &Type, raw: &'a [u8]) -> std::result::Result<Self, BoxErr> {
        let be = |n: usize| -> std::result::Result<&[u8], BoxErr> { raw.get(..n).ok_or_else(|| "short value".into()) };
        Ok(Raw(match *ty {
            Type::INT2 => Value::Integer(i64::from(i16::from_be_bytes(be(2)?.try_into()?))),
            Type::INT4 | Type::OID => Value::Integer(i64::from(i32::from_be_bytes(be(4)?.try_into()?))),
            Type::INT8 => Value::Integer(i64::from_be_bytes(be(8)?.try_into()?)),
            Type::FLOAT4 => {
                let f = f32::from_be_bytes(be(4)?.try_into()?);
                Value::Real(f.to_string().parse().unwrap_or(f64::from(f)))
            }
            Type::FLOAT8 => Value::Real(f64::from_be_bytes(be(8)?.try_into()?)),
            Type::NUMERIC => numeric_to_value(raw),
            Type::BOOL => Value::Integer(i64::from(be(1)?[0] != 0)),
            Type::BYTEA => Value::Blob(raw.to_vec()),
            Type::JSONB => Value::Text(String::from_utf8(raw.get(1..).unwrap_or_default().to_vec())?),
            Type::DATE => {
                let (y, m, d) = days_to_ymd(i64::from(i32::from_be_bytes(be(4)?.try_into()?)));
                Value::Text(format!("{y:04}-{m:02}-{d:02}"))
            }
            Type::TIMESTAMP | Type::TIMESTAMPTZ => {
                let us = i64::from_be_bytes(be(8)?.try_into()?);
                let (y, m, d) = days_to_ymd(us.div_euclid(86_400_000_000));
                let s = us.rem_euclid(86_400_000_000) / 1_000_000;
                Value::Text(format!(
                    "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
                    s / 3600,
                    s / 60 % 60,
                    s % 60
                ))
            }
            _ => Value::Text(String::from_utf8(raw.to_vec())?),
        }))
    }
    fn from_sql_null(_: &Type) -> std::result::Result<Self, BoxErr> {
        Ok(Raw(Value::Null))
    }
    fn accepts(_: &Type) -> bool {
        true
    }
}

/// Reads a cell as a Rust type (leniently: ints read as floats, integral floats as ints, numbers as text).
pub trait FromSql: Sized {
    fn from_value(v: Value) -> Result<Self>;
}

fn conv<T>(v: &Value, want: &str) -> Result<T> {
    Err(Error::Conv(format!("cannot read {v:?} as {want}")))
}

macro_rules! int_from {
    ($($t:ty),*) => {$(impl FromSql for $t {
        fn from_value(v: Value) -> Result<Self> {
            let i = match &v {
                Value::Integer(i) => *i,
                Value::Real(f) if f.fract() == 0.0 => *f as i64,
                Value::Text(s) => s.trim().parse::<i64>().or_else(|_| conv(&v, stringify!($t)))?,
                _ => return conv(&v, stringify!($t)),
            };
            <$t>::try_from(i).or_else(|_| conv(&v, stringify!($t)))
        }
    })*};
}
int_from!(i8, i16, i32, i64, u8, u16, u32, u64, usize, isize);

impl FromSql for f64 {
    fn from_value(v: Value) -> Result<Self> {
        match &v {
            Value::Integer(i) => Ok(*i as f64),
            Value::Real(f) => Ok(*f),
            Value::Text(s) => s.trim().parse().or_else(|_| conv(&v, "f64")),
            _ => conv(&v, "f64"),
        }
    }
}
impl FromSql for bool {
    fn from_value(v: Value) -> Result<Self> {
        match &v {
            Value::Integer(i) => Ok(*i != 0),
            _ => conv(&v, "bool"),
        }
    }
}
impl FromSql for String {
    fn from_value(v: Value) -> Result<Self> {
        match v {
            Value::Text(s) => Ok(s),
            Value::Integer(i) => Ok(i.to_string()),
            Value::Real(f) => Ok(f.to_string()),
            v => conv(&v, "String"),
        }
    }
}
impl FromSql for Vec<u8> {
    fn from_value(v: Value) -> Result<Self> {
        match v {
            Value::Blob(b) => Ok(b),
            Value::Text(s) => Ok(s.into_bytes()),
            v => conv(&v, "Vec<u8>"),
        }
    }
}
impl FromSql for Value {
    fn from_value(v: Value) -> Result<Self> {
        Ok(v)
    }
}
impl FromSql for serde_json::Value {
    fn from_value(v: Value) -> Result<Self> {
        match v {
            Value::Text(s) => serde_json::from_str(&s).map_err(|e| Error::Conv(e.to_string())),
            v => conv(&v, "json"),
        }
    }
}
impl<T: FromSql> FromSql for Option<T> {
    fn from_value(v: Value) -> Result<Self> {
        match v {
            Value::Null => Ok(None),
            v => T::from_value(v).map(Some),
        }
    }
}

/// Column index: position or name.
pub trait RowIndex {
    fn idx(&self, names: &[String]) -> Result<usize>;
}
impl RowIndex for usize {
    fn idx(&self, names: &[String]) -> Result<usize> {
        if *self < names.len() {
            Ok(*self)
        } else {
            Err(Error::Conv(format!(
                "column {self} out of range ({} columns)",
                names.len()
            )))
        }
    }
}
impl RowIndex for &str {
    fn idx(&self, names: &[String]) -> Result<usize> {
        names
            .iter()
            .position(|n| n == self)
            .ok_or_else(|| Error::Conv(format!("no column named {self}")))
    }
}

/// One result row, converted up front.
pub struct Row {
    vals: Vec<Value>,
    names: Vec<String>,
}

impl Row {
    pub fn get<I: RowIndex, T: FromSql>(&self, idx: I) -> Result<T> {
        let i = idx.idx(&self.names)?;
        T::from_value(self.vals[i].clone()).map_err(|e| match e {
            Error::Conv(s) => Error::Conv(format!("column {} ({}): {s}", i, self.names[i])),
            e => e,
        })
    }
    #[allow(dead_code)] // used by tests
    pub fn column_count(&self) -> usize {
        self.vals.len()
    }
}

fn convert_row(r: &postgres::Row) -> Result<Row> {
    let mut vals = Vec::with_capacity(r.len());
    let mut names = Vec::with_capacity(r.len());
    for (i, c) in r.columns().iter().enumerate() {
        let raw: Raw = r
            .try_get(i)
            .map_err(|e| Error::Conv(format!("column {}: {e}", c.name())))?;
        vals.push(raw.0);
        names.push(c.name().to_string());
    }
    Ok(Row { vals, names })
}

// ---------------------------------------------------------------------------------------------------------------
// Connection

pub struct Connection {
    client: RefCell<Client>,
    cache: RefCell<HashMap<String, postgres::Statement>>,
    in_tx: Cell<bool>,
}

impl Connection {
    pub fn open_url(url: &str) -> std::result::Result<Self, postgres::Error> {
        let cfg = postgres::Config::from_str(url)?;
        let mut client = cfg.connect(NoTls)?;
        // Like py/pgdb.py: without an explicit search_path in the URL, read the schema `ZOO_SCHEMA` names (default `live`).
        if cfg.get_options().is_none() {
            let schema = std::env::var("ZOO_SCHEMA").unwrap_or_else(|_| "live".to_string());
            if schema.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                client.batch_execute(&format!("SET search_path = {schema}, public"))?;
            }
        }
        Ok(Connection {
            client: RefCell::new(client),
            cache: RefCell::new(HashMap::new()),
            in_tx: Cell::new(false),
        })
    }

    fn statement(&self, sql: &str) -> Result<postgres::Statement> {
        if let Some(s) = self.cache.borrow().get(sql) {
            return Ok(s.clone());
        }
        // A placeholder whose type nothing fixes (`$2 is not null`) is a text parameter: parameters convert to any type.
        let mut text = placeholders(sql);
        let s = loop {
            // A failed prepare aborts the transaction, so inside one it runs under a savepoint.
            let sp = self.in_tx.get();
            if sp {
                self.client.borrow_mut().batch_execute("SAVEPOINT zoo_prepare")?;
            }
            let prepared = self.client.borrow_mut().prepare(&text);
            if sp {
                let end = if prepared.is_ok() {
                    "RELEASE SAVEPOINT"
                } else {
                    "ROLLBACK TO SAVEPOINT"
                };
                self.client.borrow_mut().batch_execute(&format!("{end} zoo_prepare"))?;
            }
            match prepared {
                Ok(s) => break s,
                Err(e) if e.code().is_some_and(|c| matches!(c.code(), "42P18" | "42P08")) => {
                    let msg = e.as_db_error().map_or("", |d| d.message());
                    let n: String = msg
                        .split_once('$')
                        .map(|(_, r)| r.chars().take_while(char::is_ascii_digit).collect())
                        .unwrap_or_default();
                    if n.is_empty() || text.contains(&format!("(${n})::text")) {
                        return Err(Error::Conv(format!("{}: {text}", Error::Pg(e))));
                    }
                    let re = format!("${n}");
                    let mut out = String::new();
                    let mut rest = text.as_str();
                    while let Some(i) = rest.find(&re) {
                        let after = &rest[i + re.len()..];
                        out.push_str(&rest[..i]);
                        if after.starts_with(|c: char| c.is_ascii_digit()) {
                            out.push_str(&re);
                        } else {
                            out.push_str(&format!("(${n})::text"));
                        }
                        rest = after;
                    }
                    out.push_str(rest);
                    text = out;
                }
                Err(e) => {
                    let sql: String = sql.split_whitespace().collect::<Vec<_>>().join(" ");
                    return Err(Error::Conv(format!(
                        "{}: {}",
                        Error::Pg(e),
                        sql.chars().take(300).collect::<String>()
                    )));
                }
            }
        };
        self.cache.borrow_mut().insert(sql.to_string(), s.clone());
        Ok(s)
    }

    fn run(&self, sql: &str, p: &dyn Params) -> Result<Vec<Row>> {
        let st = self.statement(sql)?;
        let params = p.to_params();
        let refs: Vec<&(dyn PgToSql + Sync)> = params.iter().map(|p| p as &(dyn PgToSql + Sync)).collect();
        let rows = self.client.borrow_mut().query(&st, &refs)?;
        rows.iter().map(convert_row).collect()
    }

    /// Runs a statement, returns the number of rows it changed.
    pub fn execute<P: Params>(&self, sql: &str, p: P) -> Result<usize> {
        let st = self.statement(sql)?;
        let params = p.to_params();
        let refs: Vec<&(dyn PgToSql + Sync)> = params.iter().map(|p| p as &(dyn PgToSql + Sync)).collect();
        let n = self.client.borrow_mut().execute(&st, &refs)?;
        Ok(n as usize)
    }

    /// Several statements separated by `;`, no parameters.
    pub fn execute_batch(&self, sql: &str) -> Result<()> {
        self.client.borrow_mut().batch_execute(sql)?;
        Ok(())
    }

    pub fn query_row<T, P: Params, F: FnOnce(&Row) -> Result<T>>(&self, sql: &str, p: P, f: F) -> Result<T> {
        let rows = self.run(sql, &p)?;
        f(rows.first().ok_or(Error::NoRows)?)
    }

    /// Runs an `INSERT` and returns the new row's `id` (replaces SQLite's `last_insert_rowid`).
    pub fn insert<P: Params>(&self, sql: &str, p: P) -> Result<i64> {
        self.query_row(
            &format!("{} RETURNING id", sql.trim_end().trim_end_matches(';')),
            p,
            |r| r.get(0),
        )
    }

    /// SQLite's `UPDATE OR IGNORE`: moves rows one by one, skipping those that would break a unique key.
    /// `set` uses `?1` (the new value), `where_` uses `?1` (the old one).
    pub fn update_or_ignore<A: ToSql, B: ToSql>(
        &self,
        table: &str,
        set: &str,
        where_: &str,
        new: A,
        old: B,
    ) -> Result<()> {
        let ctids: Vec<String> = self
            .run(
                &format!("select ctid::text from {table} where {where_}"),
                &[&old as &dyn ToSql],
            )?
            .iter()
            .map(|r| r.get(0))
            .collect::<Result<_>>()?;
        let sql = format!("update {table} set {set} where ctid = (?2::text)::tid");
        for ct in ctids {
            self.execute_batch("SAVEPOINT zoo_update_or_ignore")?;
            match self.execute(&sql, params![new, ct]) {
                Ok(_) => self.execute_batch("RELEASE SAVEPOINT zoo_update_or_ignore")?,
                Err(Error::Pg(e)) if e.code() == Some(&postgres::error::SqlState::UNIQUE_VIOLATION) => {
                    self.execute_batch("ROLLBACK TO SAVEPOINT zoo_update_or_ignore")?;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    pub fn prepare(&self, sql: &str) -> Result<Statement<'_>> {
        self.statement(sql)?; // surfaces SQL errors now, like SQLite
        Ok(Statement {
            conn: self,
            sql: sql.to_string(),
        })
    }

    pub fn prepare_cached(&self, sql: &str) -> Result<Statement<'_>> {
        self.prepare(sql)
    }

    /// Starts a transaction; rolled back on drop unless committed.
    pub fn transaction(&self) -> Result<Transaction<'_>> {
        self.execute_batch("BEGIN")?;
        self.in_tx.set(true);
        Ok(Transaction {
            conn: self,
            done: Cell::new(false),
        })
    }
}

pub struct Transaction<'a> {
    conn: &'a Connection,
    done: Cell<bool>,
}

impl Transaction<'_> {
    pub fn commit(self) -> Result<()> {
        self.done.set(true);
        self.conn.in_tx.set(false);
        self.conn.execute_batch("COMMIT")
    }
}

impl Deref for Transaction<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.conn
    }
}

impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        if !self.done.get() {
            self.conn.in_tx.set(false);
            let _ = self.conn.execute_batch("ROLLBACK");
        }
    }
}

pub struct Statement<'a> {
    conn: &'a Connection,
    sql: String,
}

/// Result rows of [`Statement::query`], read with `next()`.
pub struct Rows {
    rows: std::vec::IntoIter<Row>,
    cur: Option<Row>,
}

impl Rows {
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<&Row>> {
        self.cur = self.rows.next();
        Ok(self.cur.as_ref())
    }
}

impl Statement<'_> {
    pub fn execute<P: Params>(&mut self, p: P) -> Result<usize> {
        self.conn.execute(&self.sql, p)
    }

    pub fn insert<P: Params>(&mut self, p: P) -> Result<i64> {
        self.conn.insert(&self.sql, p)
    }

    pub fn query<P: Params>(&mut self, p: P) -> Result<Rows> {
        Ok(Rows {
            rows: self.conn.run(&self.sql, &p)?.into_iter(),
            cur: None,
        })
    }

    pub fn query_map<T, P: Params, F: FnMut(&Row) -> Result<T>>(
        &mut self,
        p: P,
        mut f: F,
    ) -> Result<std::vec::IntoIter<Result<T>>> {
        let rows = self.conn.run(&self.sql, &p)?;
        Ok(rows.iter().map(&mut f).collect::<Vec<_>>().into_iter())
    }

    pub fn query_row<T, P: Params, F: FnOnce(&Row) -> Result<T>>(&mut self, p: P, f: F) -> Result<T> {
        self.conn.query_row(&self.sql, p, f)
    }

    pub fn exists<P: Params>(&mut self, p: P) -> Result<bool> {
        Ok(!self.conn.run(&self.sql, &p)?.is_empty())
    }
}
