use anyhow::{anyhow, Result};
use libloading::{Library, Symbol};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_double, c_int, c_void};
use std::ptr;
use std::sync::Mutex;

#[repr(C)]
pub struct Sqlite3 {
    _private: [u8; 0],
}

#[repr(C)]
pub struct Sqlite3Stmt {
    _private: [u8; 0],
}

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_OPEN_READWRITE: c_int = 0x00000002;
const SQLITE_OPEN_CREATE: c_int = 0x00000004;
const SQLITE_OPEN_FULLMUTEX: c_int = 0x00010000;
const SQLITE_NULL: c_int = 5;
const SQLITE_INTEGER: c_int = 1;
const SQLITE_FLOAT: c_int = 2;

type FnOpenV2 = unsafe extern "C" fn(*const c_char, *mut *mut Sqlite3, c_int, *const c_char) -> c_int;
type FnClose = unsafe extern "C" fn(*mut Sqlite3) -> c_int;
type FnExec = unsafe extern "C" fn(*mut Sqlite3, *const c_char, *const c_void, *mut c_void, *mut *mut c_char) -> c_int;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnPrepareV2 = unsafe extern "C" fn(*mut Sqlite3, *const c_char, c_int, *mut *mut Sqlite3Stmt, *mut *const c_char) -> c_int;
type FnStep = unsafe extern "C" fn(*mut Sqlite3Stmt) -> c_int;
type FnFinalize = unsafe extern "C" fn(*mut Sqlite3Stmt) -> c_int;
type FnBindText = unsafe extern "C" fn(*mut Sqlite3Stmt, c_int, *const c_char, c_int, isize) -> c_int;
type FnBindInt64 = unsafe extern "C" fn(*mut Sqlite3Stmt, c_int, i64) -> c_int;
type FnBindDouble = unsafe extern "C" fn(*mut Sqlite3Stmt, c_int, c_double) -> c_int;
type FnBindNull = unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> c_int;
type FnColumnText = unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> *const c_char;
type FnColumnInt64 = unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> i64;
type FnColumnDouble = unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> c_double;
type FnColumnType = unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> c_int;
type FnColumnCount = unsafe extern "C" fn(*mut Sqlite3Stmt) -> c_int;
type FnErrmsg = unsafe extern "C" fn(*mut Sqlite3) -> *const c_char;
type FnBusyTimeout = unsafe extern "C" fn(*mut Sqlite3, c_int) -> c_int;
type FnChanges = unsafe extern "C" fn(*mut Sqlite3) -> c_int;

#[derive(Debug, Clone)]
pub enum SqlVal {
    Null,
    Int(i64),
    Float(f64),
    Text(String),
}

impl From<i64> for SqlVal {
    fn from(v: i64) -> Self { SqlVal::Int(v) }
}
impl From<i32> for SqlVal {
    fn from(v: i32) -> Self { SqlVal::Int(v as i64) }
}
impl From<u32> for SqlVal {
    fn from(v: u32) -> Self { SqlVal::Int(v as i64) }
}
impl From<bool> for SqlVal {
    fn from(v: bool) -> Self { SqlVal::Int(if v { 1 } else { 0 }) }
}
impl From<f64> for SqlVal {
    fn from(v: f64) -> Self { SqlVal::Float(v) }
}
impl From<String> for SqlVal {
    fn from(v: String) -> Self { SqlVal::Text(v) }
}
impl From<&str> for SqlVal {
    fn from(v: &str) -> Self { SqlVal::Text(v.to_string()) }
}
impl From<Option<f64>> for SqlVal {
    fn from(v: Option<f64>) -> Self {
        match v {
            Some(x) => SqlVal::Float(x),
            None => SqlVal::Null,
        }
    }
}
impl From<Option<i64>> for SqlVal {
    fn from(v: Option<i64>) -> Self {
        match v {
            Some(x) => SqlVal::Int(x),
            None => SqlVal::Null,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SqlRow {
    cols: Vec<SqlVal>,
}

impl SqlRow {
    pub fn get_str(&self, idx: usize) -> String {
        match self.cols.get(idx) {
            Some(SqlVal::Text(s)) => s.clone(),
            Some(SqlVal::Int(i)) => i.to_string(),
            Some(SqlVal::Float(f)) => f.to_string(),
            _ => String::new(),
        }
    }

    pub fn get_i64(&self, idx: usize) -> i64 {
        match self.cols.get(idx) {
            Some(SqlVal::Int(i)) => *i,
            Some(SqlVal::Float(f)) => *f as i64,
            Some(SqlVal::Text(s)) => s.parse().unwrap_or(0),
            _ => 0,
        }
    }

    pub fn get_opt_i64(&self, idx: usize) -> Option<i64> {
        match self.cols.get(idx) {
            Some(SqlVal::Null) | None => None,
            _ => Some(self.get_i64(idx)),
        }
    }

    pub fn get_opt_f64(&self, idx: usize) -> Option<f64> {
        match self.cols.get(idx) {
            Some(SqlVal::Float(f)) => Some(*f),
            Some(SqlVal::Int(i)) => Some(*i as f64),
            Some(SqlVal::Text(s)) => s.parse().ok(),
            _ => None,
        }
    }

    pub fn get_bool(&self, idx: usize) -> bool {
        self.get_i64(idx) != 0
    }
}

struct SqliteApi {
    _lib: Library,
    open_v2: FnOpenV2,
    close: FnClose,
    exec: FnExec,
    free: FnFree,
    prepare_v2: FnPrepareV2,
    step: FnStep,
    finalize: FnFinalize,
    bind_text: FnBindText,
    bind_int64: FnBindInt64,
    bind_double: FnBindDouble,
    bind_null: FnBindNull,
    column_text: FnColumnText,
    column_int64: FnColumnInt64,
    column_double: FnColumnDouble,
    column_type: FnColumnType,
    column_count: FnColumnCount,
    errmsg: FnErrmsg,
    busy_timeout: FnBusyTimeout,
    changes: FnChanges,
}

unsafe impl Send for SqliteApi {}
unsafe impl Sync for SqliteApi {}

impl SqliteApi {
    fn load() -> Result<Self> {
        unsafe {
            #[cfg(windows)]
            let lib = Library::new("C:\\Windows\\System32\\winsqlite3.dll")
                .or_else(|_| Library::new("winsqlite3.dll"))
                .or_else(|_| Library::new("sqlite3.dll"))
                .map_err(|e| anyhow!("Failed to load winsqlite3.dll: {}", e))?;

            #[cfg(not(windows))]
            let lib = Library::new("libsqlite3.so.0")
                .or_else(|_| Library::new("libsqlite3.so"))
                .map_err(|e| anyhow!("Failed to load libsqlite3.so.0: {}", e))?;

            macro_rules! load_sym {
                ($name:literal, $ty:ty) => {{
                    let sym: Symbol<$ty> = lib
                        .get($name)
                        .map_err(|e| anyhow!("Missing sqlite3 symbol: {}", e))?;
                    *sym
                }};
            }

            let open_v2 = load_sym!(b"sqlite3_open_v2\0", FnOpenV2);
            let close = load_sym!(b"sqlite3_close\0", FnClose);
            let exec = load_sym!(b"sqlite3_exec\0", FnExec);
            let free = load_sym!(b"sqlite3_free\0", FnFree);
            let prepare_v2 = load_sym!(b"sqlite3_prepare_v2\0", FnPrepareV2);
            let step = load_sym!(b"sqlite3_step\0", FnStep);
            let finalize = load_sym!(b"sqlite3_finalize\0", FnFinalize);
            let bind_text = load_sym!(b"sqlite3_bind_text\0", FnBindText);
            let bind_int64 = load_sym!(b"sqlite3_bind_int64\0", FnBindInt64);
            let bind_double = load_sym!(b"sqlite3_bind_double\0", FnBindDouble);
            let bind_null = load_sym!(b"sqlite3_bind_null\0", FnBindNull);
            let column_text = load_sym!(b"sqlite3_column_text\0", FnColumnText);
            let column_int64 = load_sym!(b"sqlite3_column_int64\0", FnColumnInt64);
            let column_double = load_sym!(b"sqlite3_column_double\0", FnColumnDouble);
            let column_type = load_sym!(b"sqlite3_column_type\0", FnColumnType);
            let column_count = load_sym!(b"sqlite3_column_count\0", FnColumnCount);
            let errmsg = load_sym!(b"sqlite3_errmsg\0", FnErrmsg);
            let busy_timeout = load_sym!(b"sqlite3_busy_timeout\0", FnBusyTimeout);
            let changes = load_sym!(b"sqlite3_changes\0", FnChanges);

            Ok(Self {
                _lib: lib,
                open_v2,
                close,
                exec,
                free,
                prepare_v2,
                step,
                finalize,
                bind_text,
                bind_int64,
                bind_double,
                bind_null,
                column_text,
                column_int64,
                column_double,
                column_type,
                column_count,
                errmsg,
                busy_timeout,
                changes,
            })
        }
    }
}

struct InnerConn {
    api: SqliteApi,
    db: *mut Sqlite3,
}

unsafe impl Send for InnerConn {}

impl Drop for InnerConn {
    fn drop(&mut self) {
        if !self.db.is_null() {
            unsafe {
                (self.api.close)(self.db);
            }
            self.db = ptr::null_mut();
        }
    }
}

pub struct SqliteConn {
    inner: Mutex<InnerConn>,
}

impl SqliteConn {
    pub fn open(path: &str) -> Result<Self> {
        let api = SqliteApi::load()?;
        let c_path = CString::new(path)?;
        let mut db: *mut Sqlite3 = ptr::null_mut();
        let rc = unsafe {
            (api.open_v2)(
                c_path.as_ptr(),
                &mut db,
                SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX,
                ptr::null(),
            )
        };
        if rc != SQLITE_OK || db.is_null() {
            let msg = if !db.is_null() {
                unsafe {
                    let s = CStr::from_ptr((api.errmsg)(db)).to_string_lossy().into_owned();
                    (api.close)(db);
                    s
                }
            } else {
                format!("rc={}", rc)
            };
            return Err(anyhow!("sqlite3_open_v2 failed: {}", msg));
        }
        unsafe {
            (api.busy_timeout)(db, 5000);
        }
        let conn = Self {
            inner: Mutex::new(InnerConn { api, db }),
        };
        conn.exec_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;")?;
        Ok(conn)
    }

    pub fn exec_batch(&self, sql: &str) -> Result<()> {
        let guard = self.inner.lock().unwrap();
        let c_sql = CString::new(sql)?;
        let mut err_ptr: *mut c_char = ptr::null_mut();
        let rc = unsafe {
            (guard.api.exec)(
                guard.db,
                c_sql.as_ptr(),
                ptr::null(),
                ptr::null_mut(),
                &mut err_ptr,
            )
        };
        if rc != SQLITE_OK {
            let msg = if !err_ptr.is_null() {
                unsafe {
                    let s = CStr::from_ptr(err_ptr).to_string_lossy().into_owned();
                    (guard.api.free)(err_ptr as *mut c_void);
                    s
                }
            } else {
                unsafe { CStr::from_ptr((guard.api.errmsg)(guard.db)).to_string_lossy().into_owned() }
            };
            return Err(anyhow!("sqlite3_exec error: {}", msg));
        }
        Ok(())
    }

    pub fn execute(&self, sql: &str, params: &[SqlVal]) -> Result<i64> {
        let guard = self.inner.lock().unwrap();
        let c_sql = CString::new(sql)?;
        let mut stmt: *mut Sqlite3Stmt = ptr::null_mut();
        let rc = unsafe {
            (guard.api.prepare_v2)(guard.db, c_sql.as_ptr(), -1, &mut stmt, ptr::null_mut())
        };
        if rc != SQLITE_OK || stmt.is_null() {
            let msg = unsafe { CStr::from_ptr((guard.api.errmsg)(guard.db)).to_string_lossy().into_owned() };
            return Err(anyhow!("sqlite3_prepare_v2 failed: {} | sql={}", msg, sql));
        }

        let res = (|| -> Result<i64> {
            bind_params(&guard.api, stmt, params)?;
            let step_rc = unsafe { (guard.api.step)(stmt) };
            if step_rc != SQLITE_DONE && step_rc != SQLITE_ROW {
                let msg = unsafe { CStr::from_ptr((guard.api.errmsg)(guard.db)).to_string_lossy().into_owned() };
                return Err(anyhow!("sqlite3_step failed ({}): {}", step_rc, msg));
            }
            let changed = unsafe { (guard.api.changes)(guard.db) } as i64;
            Ok(changed)
        })();

        unsafe {
            (guard.api.finalize)(stmt);
        }
        res
    }

    pub fn query(&self, sql: &str, params: &[SqlVal]) -> Result<Vec<SqlRow>> {
        let guard = self.inner.lock().unwrap();
        let c_sql = CString::new(sql)?;
        let mut stmt: *mut Sqlite3Stmt = ptr::null_mut();
        let rc = unsafe {
            (guard.api.prepare_v2)(guard.db, c_sql.as_ptr(), -1, &mut stmt, ptr::null_mut())
        };
        if rc != SQLITE_OK || stmt.is_null() {
            let msg = unsafe { CStr::from_ptr((guard.api.errmsg)(guard.db)).to_string_lossy().into_owned() };
            return Err(anyhow!("sqlite3_prepare_v2 failed: {} | sql={}", msg, sql));
        }

        let res = (|| -> Result<Vec<SqlRow>> {
            bind_params(&guard.api, stmt, params)?;
            let col_count = unsafe { (guard.api.column_count)(stmt) };
            let mut rows = Vec::new();
            loop {
                let step_rc = unsafe { (guard.api.step)(stmt) };
                if step_rc == SQLITE_ROW {
                    let mut cols = Vec::with_capacity(col_count as usize);
                    for i in 0..col_count {
                        let ctype = unsafe { (guard.api.column_type)(stmt, i) };
                        let val = match ctype {
                            SQLITE_NULL => SqlVal::Null,
                            SQLITE_INTEGER => SqlVal::Int(unsafe { (guard.api.column_int64)(stmt, i) }),
                            SQLITE_FLOAT => SqlVal::Float(unsafe { (guard.api.column_double)(stmt, i) }),
                            _ => {
                                let p = unsafe { (guard.api.column_text)(stmt, i) };
                                if p.is_null() {
                                    SqlVal::Text(String::new())
                                } else {
                                    let s = unsafe { CStr::from_ptr(p).to_string_lossy().into_owned() };
                                    SqlVal::Text(s)
                                }
                            }
                        };
                        cols.push(val);
                    }
                    rows.push(SqlRow { cols });
                } else if step_rc == SQLITE_DONE {
                    break;
                } else {
                    let msg = unsafe { CStr::from_ptr((guard.api.errmsg)(guard.db)).to_string_lossy().into_owned() };
                    return Err(anyhow!("sqlite3_step query failed ({}): {}", step_rc, msg));
                }
            }
            Ok(rows)
        })();

        unsafe {
            (guard.api.finalize)(stmt);
        }
        res
    }

    pub fn query_one(&self, sql: &str, params: &[SqlVal]) -> Result<Option<SqlRow>> {
        let mut rows = self.query(sql, params)?;
        Ok(if rows.is_empty() { None } else { Some(rows.remove(0)) })
    }
}

fn bind_params(api: &SqliteApi, stmt: *mut Sqlite3Stmt, params: &[SqlVal]) -> Result<()> {
    const SQLITE_TRANSIENT: isize = -1;
    for (idx, val) in params.iter().enumerate() {
        let col = (idx + 1) as c_int;
        let rc = match val {
            SqlVal::Null => unsafe { (api.bind_null)(stmt, col) },
            SqlVal::Int(i) => unsafe { (api.bind_int64)(stmt, col, *i) },
            SqlVal::Float(f) => unsafe { (api.bind_double)(stmt, col, *f) },
            SqlVal::Text(s) => {
                let bytes = s.as_bytes();
                unsafe {
                    (api.bind_text)(
                        stmt,
                        col,
                        bytes.as_ptr() as *const c_char,
                        bytes.len() as c_int,
                        SQLITE_TRANSIENT,
                    )
                }
            }
        };
        if rc != SQLITE_OK {
            return Err(anyhow!("sqlite3_bind failed at index {} (rc={})", col, rc));
        }
    }
    Ok(())
}
