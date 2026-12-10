use crate::{Host, ServiceResponseError};
use serde::Deserialize;
use serde_json::json;
use std::{collections::HashSet, io};

const MAX_BATCH: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    pub(super) id: String,
    pub(super) pid: u32,
    pub(super) launch_id: String,
    pub(super) receipt_scope: String,
    pub(super) exited: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RestoreReply {
    receipt_scope: String,
    windows: Vec<RestoredWindow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RestoredWindow {
    id: String,
    pid: u32,
    launch_id: String,
}

pub(super) fn confirm(
    host: &Host,
    session: &str,
    candidates: &[Candidate],
) -> io::Result<Vec<Candidate>> {
    let mut ids = HashSet::new();
    if candidates.iter().any(|candidate| {
        candidate.id.len() > 128
            || !fingerbox_host::profile_selection::valid_id(&candidate.id)
            || !ids.insert(candidate.id.as_str())
            || candidate.pid == 0
            || !valid_launch_id(&candidate.launch_id)
            || !valid_scope(&candidate.receipt_scope)
    }) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "本机窗口恢复候选项无效",
        ));
    }

    let mut confirmed = Vec::new();
    for batch in candidates.chunks(MAX_BATCH) {
        let windows: Vec<_> = batch
            .iter()
            .map(|item| json!({"id": item.id, "pid": item.pid, "launchId": item.launch_id, "exited": item.exited}))
            .collect();
        let response = match host.service_request(
            session,
            "/browser/native-session/restore",
            Some(json!({"windows": windows})),
        ) {
            Ok(response) => response,
            Err(error)
                if error
                    .get_ref()
                    .and_then(|source| source.downcast_ref::<ServiceResponseError>())
                    .is_some_and(|response| response.status == reqwest::StatusCode::NOT_FOUND) =>
            {
                return Ok(Vec::new())
            }
            Err(error) => return Err(error),
        };
        let reply: RestoreReply = serde_json::from_value(response).map_err(|_| invalid_reply())?;
        if !valid_scope(&reply.receipt_scope) || reply.windows.len() > batch.len() {
            return Err(invalid_reply());
        }
        // Consume candidates forward so a duplicate, unknown or reordered ID
        // cannot pass, even when the server filters windows from other scopes.
        let mut ordered = batch.iter();
        for window in reply.windows {
            let candidate = ordered
                .find(|candidate| candidate.id == window.id)
                .ok_or_else(invalid_reply)?;
            if candidate.pid != window.pid
                || candidate.launch_id != window.launch_id
                || candidate.receipt_scope != reply.receipt_scope
            {
                return Err(invalid_reply());
            }
            confirmed.push(candidate.clone());
        }
    }
    Ok(confirmed)
}

fn valid_scope(scope: &str) -> bool {
    scope.len() == 64 && scope.bytes().all(lower_hex)
}

fn valid_launch_id(id: &str) -> bool {
    id.len() == 36
        && id != "00000000-0000-0000-0000-000000000000"
        && id.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                lower_hex(byte)
            }
        })
}

fn lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}

fn invalid_reply() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "服务端返回的本机窗口恢复回执无效",
    )
}
