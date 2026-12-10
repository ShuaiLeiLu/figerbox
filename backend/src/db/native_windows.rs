use super::{
    now_str,
    postgres_db::{numbered_parameters, SqlVal},
    Database,
};
use crate::models::UserAccount;
use anyhow::{anyhow, Context, Result};
use postgres::{types::ToSql, IsolationLevel, Transaction};
use std::fmt;
use uuid::Uuid;

pub struct NativeWindowRegistration {
    pub id: String,
    pub seq: i64,
    pub account_id: String,
    pub team_id: String,
    pub pid: u32,
    pub launch_id: Uuid,
}

#[derive(Debug)]
pub(crate) struct NativeWindowRegistrationConflict;

impl fmt::Display for NativeWindowRegistrationConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("窗口不可登记或已有不同的运行实例")
    }
}

impl std::error::Error for NativeWindowRegistrationConflict {}

struct RegistrationKey {
    id: String,
    account_id: String,
    team_id: String,
    pid: i64,
    launch_id: String,
}

impl RegistrationKey {
    fn new(user: &UserAccount, id: &str, pid: u32, launch_id: Uuid) -> Option<Self> {
        if user.id.is_empty() || id.is_empty() || pid == 0 || launch_id.is_nil() {
            return None;
        }
        Some(Self {
            id: id.to_owned(),
            account_id: user.id.clone(),
            team_id: user.team_id.clone(),
            pid: i64::from(pid),
            launch_id: launch_id.to_string(),
        })
    }

    fn params(&self) -> [&(dyn ToSql + Sync); 5] {
        [
            &self.id,
            &self.account_id,
            &self.team_id,
            &self.pid,
            &self.launch_id,
        ]
    }
}

fn profile_lock_query(user: &UserAccount, id: &str) -> (String, Vec<SqlVal>) {
    let mut params = Vec::new();
    let scope = Database::profile_access_scope(user, &mut params);
    params.push(id.into());
    let sql = numbered_parameters(&format!(
        "SELECT p.deleted_at = '', ({scope})
         FROM profiles p WHERE p.id = ? FOR UPDATE OF p"
    ));
    (sql, params)
}

fn lock_profile(
    tx: &mut Transaction<'_>,
    sql: &str,
    params: &[SqlVal],
) -> Result<Option<(bool, bool)>> {
    let bound: Vec<&(dyn ToSql + Sync)> = params.iter().map(|value| value as _).collect();
    tx.query_opt(sql, &bound)?
        .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
        .transpose()
}

fn matches_active(tx: &mut Transaction<'_>, key: &RegistrationKey) -> Result<Option<bool>> {
    tx.query_opt(
        "SELECT account_id = $2 AND team_id = $3 AND pid = $4 AND launch_id = $5::text::uuid
         FROM active_native_windows WHERE profile_id = $1",
        &key.params(),
    )?
    .map(|row| Ok(row.try_get(0)?))
    .transpose()
}

fn has_closed_marker(tx: &mut Transaction<'_>, key: &RegistrationKey) -> Result<bool> {
    Ok(tx
        .query_opt(
            "SELECT 1 FROM closed_native_windows WHERE profile_id = $1
             AND account_id = $2 AND team_id = $3 AND pid = $4 AND launch_id = $5::text::uuid",
            &key.params(),
        )?
        .is_some())
}

impl Database {
    pub(super) fn init_native_window_schema(&self) -> Result<()> {
        self.conn.exec_batch(
            "CREATE TABLE IF NOT EXISTS active_native_windows (
                 profile_id TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
                 account_id TEXT NOT NULL CHECK (account_id <> ''),
                 team_id TEXT NOT NULL,
                 pid BIGINT NOT NULL CHECK (pid BETWEEN 1 AND 4294967295),
                 launch_id UUID NOT NULL CHECK (launch_id <> '00000000-0000-0000-0000-000000000000')
             );
             CREATE TABLE IF NOT EXISTS closed_native_windows (
                 profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                 account_id TEXT NOT NULL CHECK (account_id <> ''),
                 team_id TEXT NOT NULL,
                 pid BIGINT NOT NULL CHECK (pid BETWEEN 1 AND 4294967295),
                 launch_id UUID NOT NULL CHECK (launch_id <> '00000000-0000-0000-0000-000000000000'),
                 PRIMARY KEY (profile_id, account_id, team_id, pid, launch_id)
             );",
        )
    }

    pub fn load_active_native_windows(&self) -> Result<Vec<NativeWindowRegistration>> {
        self.conn
            .query(
                "SELECT p.id, p.seq, w.account_id, w.team_id, w.pid, w.launch_id::text
                 FROM active_native_windows w JOIN profiles p ON p.id = w.profile_id
                 ORDER BY p.seq",
                &[],
            )
            .context("暂时无法读取本机窗口登记")?
            .into_iter()
            .map(|row| {
                let invalid = || anyhow!("本机窗口登记记录无效");
                let pid = u32::try_from(row.get_i64(4))
                    .ok()
                    .filter(|pid| *pid != 0)
                    .ok_or_else(invalid)?;
                let launch_id = Uuid::parse_str(&row.get_str(5))
                    .ok()
                    .filter(|id| !id.is_nil())
                    .ok_or_else(invalid)?;
                Ok(NativeWindowRegistration {
                    id: row.get_str(0),
                    seq: row.get_i64(1),
                    account_id: row.get_str(2),
                    team_id: row.get_str(3),
                    pid,
                    launch_id,
                })
            })
            .collect()
    }

    pub fn store_active_native_window(
        &self,
        user: &UserAccount,
        id: &str,
        pid: u32,
        launch_id: Uuid,
    ) -> Result<()> {
        let key = RegistrationKey::new(user, id, pid, launch_id)
            .ok_or(NativeWindowRegistrationConflict)?;
        let (sql, params) = profile_lock_query(user, id);
        self.conn
            .run(move |client| {
                let mut tx = client
                    .build_transaction()
                    .isolation_level(IsolationLevel::ReadCommitted)
                    .start()?;
                if lock_profile(&mut tx, &sql, &params)? != Some((true, true))
                    || has_closed_marker(&mut tx, &key)?
                {
                    return Err(NativeWindowRegistrationConflict.into());
                }
                match matches_active(&mut tx, &key)? {
                    Some(true) => return Ok(()),
                    Some(false) => return Err(NativeWindowRegistrationConflict.into()),
                    None => (),
                }
                let inserted = tx.execute(
                    "INSERT INTO active_native_windows (profile_id, account_id, team_id, pid, launch_id)
                     VALUES ($1, $2, $3, $4, $5::text::uuid)",
                    &key.params(),
                )?;
                anyhow::ensure!(inserted == 1, "未写入本机窗口登记");
                let logged = tx.execute(
                    "WITH opened AS (
                         UPDATE profiles SET last_open_time = $2 WHERE id = $1
                         RETURNING id, last_open_time
                     )
                     INSERT INTO open_logs (profile_id, opened_time)
                     SELECT id, last_open_time FROM opened",
                    &[&key.id, &now_str()],
                )?;
                anyhow::ensure!(logged == 1, "未写入窗口打开记录");
                tx.commit()?;
                Ok(())
            })
            .map_err(|error| {
                if error.is::<NativeWindowRegistrationConflict>() {
                    error
                } else {
                    error.context("暂时无法登记本机窗口")
                }
            })
    }

    pub fn clear_active_native_window(
        &self,
        user: &UserAccount,
        id: &str,
        pid: u32,
        launch_id: Uuid,
    ) -> Result<bool> {
        let Some(key) = RegistrationKey::new(user, id, pid, launch_id) else {
            return Ok(false);
        };
        let (sql, params) = profile_lock_query(user, id);
        self.conn
            .run(move |client| {
                let mut tx = client
                    .build_transaction()
                    .isolation_level(IsolationLevel::ReadCommitted)
                    .start()?;
                let Some((_, can_access)) = lock_profile(&mut tx, &sql, &params)? else {
                    // The profile's deletion cascades both records. New profiles
                    // receive fresh IDs, so a late open cannot use this one.
                    return Ok(true);
                };
                match matches_active(&mut tx, &key)? {
                    Some(false) => return Ok(false),
                    Some(true) => (),
                    None if !can_access => return has_closed_marker(&mut tx, &key),
                    None => (),
                }
                // A close can arrive before its open registration. Mark the
                // exact identity before releasing the shared profile lock.
                tx.execute(
                    "INSERT INTO closed_native_windows (profile_id, account_id, team_id, pid, launch_id)
                     VALUES ($1, $2, $3, $4, $5::text::uuid) ON CONFLICT DO NOTHING",
                    &key.params(),
                )?;
                tx.execute(
                    "DELETE FROM active_native_windows WHERE profile_id = $1
                     AND account_id = $2 AND team_id = $3 AND pid = $4 AND launch_id = $5::text::uuid",
                    &key.params(),
                )?;
                tx.commit()?;
                Ok(true)
            })
            .context("暂时无法确认本机窗口已关闭")
    }
}
