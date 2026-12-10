use anyhow::{anyhow, Context, Result};
use bytes::BytesMut;
use postgres::types::{to_sql_checked, IsNull, ToSql, Type};
use postgres::{Client, Config, NoTls, Row};
use std::error::Error;
use std::fmt::Write;
use std::sync::mpsc::{self, SyncSender};
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum SqlVal {
    Null,
    Int(i64),
    Float(f64),
    Text(String),
}

impl From<i64> for SqlVal {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<i32> for SqlVal {
    fn from(value: i32) -> Self {
        Self::Int(value.into())
    }
}

impl From<u32> for SqlVal {
    fn from(value: u32) -> Self {
        Self::Int(value.into())
    }
}

impl From<bool> for SqlVal {
    fn from(value: bool) -> Self {
        Self::Int(value.into())
    }
}

impl From<f64> for SqlVal {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<String> for SqlVal {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&str> for SqlVal {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<Option<f64>> for SqlVal {
    fn from(value: Option<f64>) -> Self {
        value.map_or(Self::Null, Self::Float)
    }
}

impl From<Option<i64>> for SqlVal {
    fn from(value: Option<i64>) -> Self {
        value.map_or(Self::Null, Self::Int)
    }
}

impl ToSql for SqlVal {
    fn to_sql(
        &self,
        ty: &Type,
        out: &mut BytesMut,
    ) -> std::result::Result<IsNull, Box<dyn Error + Send + Sync>> {
        match self {
            Self::Null => Ok(IsNull::Yes),
            Self::Int(value) if *ty == Type::INT2 => i16::try_from(*value)?.to_sql_checked(ty, out),
            Self::Int(value) if *ty == Type::INT4 => i32::try_from(*value)?.to_sql_checked(ty, out),
            Self::Int(value) => value.to_sql_checked(ty, out),
            Self::Float(value) => value.to_sql_checked(ty, out),
            Self::Text(value) => value.to_sql_checked(ty, out),
        }
    }

    fn accepts(_: &Type) -> bool {
        true
    }

    to_sql_checked!();
}

pub struct SqlRow {
    cols: Vec<SqlVal>,
}

impl TryFrom<Row> for SqlRow {
    type Error = anyhow::Error;

    fn try_from(row: Row) -> Result<Self> {
        let mut cols = Vec::with_capacity(row.len());
        for (index, column) in row.columns().iter().enumerate() {
            let value = match *column.type_() {
                Type::INT2 => row.try_get::<_, Option<i16>>(index)?.map(|v| SqlVal::Int(v.into())),
                Type::INT4 => row.try_get::<_, Option<i32>>(index)?.map(|v| SqlVal::Int(v.into())),
                Type::INT8 => row.try_get::<_, Option<i64>>(index)?.map(SqlVal::Int),
                Type::FLOAT4 => row.try_get::<_, Option<f32>>(index)?.map(|v| SqlVal::Float(v.into())),
                Type::FLOAT8 => row.try_get::<_, Option<f64>>(index)?.map(SqlVal::Float),
                Type::BOOL => row.try_get::<_, Option<bool>>(index)?.map(SqlVal::from),
                Type::TEXT | Type::VARCHAR | Type::BPCHAR | Type::NAME => {
                    row.try_get::<_, Option<String>>(index)?.map(SqlVal::Text)
                }
                ref ty => return Err(anyhow!("Unsupported PostgreSQL column type {ty}")),
            };
            cols.push(value.unwrap_or(SqlVal::Null));
        }
        Ok(Self { cols })
    }
}

impl SqlRow {
    pub fn get_str(&self, index: usize) -> String {
        match self.cols.get(index) {
            Some(SqlVal::Text(value)) => value.clone(),
            Some(SqlVal::Int(value)) => value.to_string(),
            Some(SqlVal::Float(value)) => value.to_string(),
            _ => String::new(),
        }
    }

    pub fn get_i64(&self, index: usize) -> i64 {
        match self.cols.get(index) {
            Some(SqlVal::Int(value)) => *value,
            Some(SqlVal::Float(value)) => *value as i64,
            Some(SqlVal::Text(value)) => value.parse().unwrap_or_default(),
            _ => 0,
        }
    }

    pub fn get_opt_i64(&self, index: usize) -> Option<i64> {
        match self.cols.get(index) {
            None | Some(SqlVal::Null) => None,
            _ => Some(self.get_i64(index)),
        }
    }

    pub fn get_opt_f64(&self, index: usize) -> Option<f64> {
        match self.cols.get(index) {
            Some(SqlVal::Float(value)) => Some(*value),
            Some(SqlVal::Int(value)) => Some(*value as f64),
            Some(SqlVal::Text(value)) => value.parse().ok(),
            _ => None,
        }
    }

    pub fn get_bool(&self, index: usize) -> bool {
        self.get_i64(index) != 0
    }
}

type Request = Box<dyn FnOnce(Result<&mut Client>) + Send>;

pub struct PgConnection {
    requests: SyncSender<Request>,
}

impl PgConnection {
    pub fn open(url: &str) -> Result<Self> {
        let mut config: Config = url.parse().map_err(|_| anyhow!("Invalid PostgreSQL connection configuration"))?;
        config
            .application_name("fingerbox")
            .connect_timeout(Duration::from_secs(3))
            .options("-c statement_timeout=15000 -c lock_timeout=5000 -c client_min_messages=warning");

        let (requests, receiver) = mpsc::sync_channel::<Request>(32);
        // The synchronous PostgreSQL client owns a Tokio runtime. Keep it on its
        // own thread so the existing synchronous database API can serve Axum.
        std::thread::Builder::new()
            .name("fingerbox-postgres".into())
            .spawn(move || {
                let mut client = None;
                while let Ok(request) = receiver.recv() {
                    if client.as_ref().is_none_or(Client::is_closed) {
                        match config.connect(NoTls) {
                            Ok(connection) => client = Some(connection),
                            Err(err) => {
                                request(Err(err).context("PostgreSQL connection failed"));
                                continue;
                            }
                        }
                    }
                    request(client.as_mut().context("PostgreSQL connection unavailable"));
                }
            })?;
        Ok(Self { requests })
    }

    pub(super) fn run<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut Client) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let wait = || {
            let (reply, result) = mpsc::sync_channel(1);
            self.requests
                .send(Box::new(move |client| {
                    let _ = reply.send(client.and_then(operation));
                }))
                .map_err(|_| anyhow!("PostgreSQL worker stopped"))?;
            result.recv().context("PostgreSQL worker stopped")?
        };
        match tokio::runtime::Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(wait)
            }
            _ => wait(),
        }
    }

    pub fn exec_batch(&self, sql: &str) -> Result<()> {
        let sql = sql.to_owned();
        self.run(move |client| Ok(client.batch_execute(&sql)?))
    }

    pub fn execute(&self, sql: &str, params: &[SqlVal]) -> Result<i64> {
        let sql = numbered_parameters(sql);
        let params = params.to_vec();
        self.run(move |client| {
            let bound: Vec<&(dyn ToSql + Sync)> = params.iter().map(|value| value as _).collect();
            Ok(i64::try_from(client.execute(&sql, &bound)?)?)
        })
    }

    pub fn query(&self, sql: &str, params: &[SqlVal]) -> Result<Vec<SqlRow>> {
        let sql = numbered_parameters(sql);
        let params = params.to_vec();
        self.run(move |client| {
            let bound: Vec<&(dyn ToSql + Sync)> = params.iter().map(|value| value as _).collect();
            client.query(&sql, &bound)?.into_iter().map(SqlRow::try_from).collect()
        })
    }

    pub fn query_one(&self, sql: &str, params: &[SqlVal]) -> Result<Option<SqlRow>> {
        Ok(self.query(sql, params)?.into_iter().next())
    }
}

// Existing query builders append conditions and values in the same order.
// Number parameter markers after assembling the statement and preserve quoted text.
pub(super) fn numbered_parameters(sql: &str) -> String {
    let mut statement = String::with_capacity(sql.len());
    let mut quote = None;
    let mut position = 0;
    for ch in sql.chars() {
        match (quote, ch) {
            (Some(end), ch) if ch == end => quote = None,
            (None, '\'' | '"') => quote = Some(ch),
            (None, '?') => {
                position += 1;
                let _ = write!(statement, "${position}");
                continue;
            }
            _ => {}
        }
        statement.push(ch);
    }
    statement
}
