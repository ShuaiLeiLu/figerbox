use crate::api::AppState;
use crate::models::*;
use axum::{
    extract::{FromRequestParts, State},
    http::{header, request::Parts, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

/// Authenticated user extracted from `Authorization: Bearer <token>` or `?token=...`.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub token: String,
    pub user: UserAccount,
}

impl AuthUser {
    pub fn is_api_key(&self) -> bool {
        self.token.starts_with("apikey:")
    }

    pub fn has_perm(&self, perm: &str) -> bool {
        self.user.user_type == 1 || self.user.permissions.iter().any(|p| p == perm)
    }

    pub fn can_manage_team(&self) -> bool {
        self.user.user_type <= 3 || self.has_perm("user:manage")
    }
}

pub struct AuthRejection;

impl IntoResponse for AuthRejection {
    fn into_response(self) -> Response {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "success": false,
                "code": 401,
                "msg": "未登录或登录已失效，请重新登录"
            })),
        )
            .into_response()
    }
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AuthRejection;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let mut token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        if token.is_empty() {
            if let Some(q) = parts.uri.query() {
                for pair in q.split('&') {
                    if let Some(v) = pair.strip_prefix("token=") {
                        token = v.trim().to_string();
                        break;
                    }
                }
            }
        }

        if token.is_empty() {
            if let Some(api_key) = parts
                .headers
                .get("x-api-key")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                if let Ok(Some(user)) = state.db.authenticate_api_key(api_key) {
                    return Ok(AuthUser {
                        token: format!("apikey:{}", api_key),
                        user,
                    });
                }
            }
            return Err(AuthRejection);
        }

        match state.db.authenticate_token(&token) {
            Ok(Some(user)) => Ok(AuthUser { token, user }),
            _ => Err(AuthRejection),
        }
    }
}

// ==================== AUTH HANDLERS ====================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginReq {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub totp_code: Option<String>,
}

pub async fn auth_login(
    State(st): State<AppState>,
    Json(req): Json<LoginReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.login(&req.username, &req.password) {
        Ok((token, user)) => {
            match st.db.check_login_2fa(&user.id, req.totp_code.as_deref()) {
                Ok(true) => {}
                Ok(false) => {
                    let _ = st.db.logout(&token);
                    return Json(ApiResponse::ok(json!({
                        "require2fa": true,
                        "username": user.username
                    })));
                }
                Err(e) => {
                    let _ = st.db.logout(&token);
                    return Json(ApiResponse::err(e.to_string()));
                }
            }
            st.db.record_log(
                &user.team_id,
                &user.id,
                &user.username,
                "login",
                "app",
                "登录",
                &user.id,
                "用户登录客户端",
                "127.0.0.1",
            );
            Json(ApiResponse::ok(json!({
                "token": token,
                "user": user
            })))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterReq {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub name: String,
}

pub async fn auth_register(
    State(st): State<AppState>,
    Json(req): Json<RegisterReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.register_owner(&req.username, &req.password, &req.name) {
        Ok((token, user)) => Json(ApiResponse::ok(json!({
            "token": token,
            "user": user
        }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn auth_me(auth: AuthUser) -> Json<ApiResponse<UserAccount>> {
    Json(ApiResponse::ok(auth.user))
}

pub async fn auth_logout(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Json<ApiResponse<Value>> {
    let _ = st.db.logout(&auth.token);
    st.db.record_log(
        &auth.user.team_id,
        &auth.user.id,
        &auth.user.username,
        "login",
        "app",
        "退出",
        &auth.user.id,
        "用户退出登录",
        "127.0.0.1",
    );
    Json(ApiResponse::ok_empty())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordReq {
    pub old_password: String,
    pub new_password: String,
}

pub async fn auth_change_password(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ChangePasswordReq>,
) -> Json<ApiResponse<Value>> {
    match st
        .db
        .change_password(&auth.user.id, &req.old_password, &req.new_password)
    {
        Ok(_) => {
            st.db.record_log(
                &auth.user.team_id,
                &auth.user.id,
                &auth.user.username,
                "login",
                "users",
                "修改密码",
                &auth.user.id,
                "修改登录密码",
                "127.0.0.1",
            );
            Json(ApiResponse::ok_empty())
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== EMPLOYEE HANDLERS ====================

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UserListReq {
    #[serde(default)]
    pub keyword: String,
}

pub async fn user_list(
    State(st): State<AppState>,
    auth: AuthUser,
    body: Option<Json<UserListReq>>,
) -> Json<ApiResponse<Vec<UserAccount>>> {
    let req = body.map(|b| b.0).unwrap_or_default();
    match st.db.list_users(&auth.user, &req.keyword) {
        Ok(list) => Json(ApiResponse::ok(list)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserAddReq {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub tel: String,
    #[serde(default = "default_member_ut")]
    pub user_type: i64,
    #[serde(default)]
    pub role_id: String,
    #[serde(default)]
    pub manager_id: String,
    #[serde(default)]
    pub authorized_group_ids: Vec<String>,
}
fn default_member_ut() -> i64 { 4 }

pub async fn user_add(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UserAddReq>,
) -> Json<ApiResponse<UserAccount>> {
    if !auth.can_manage_team() {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.add_employee(
        &auth.user,
        &req.username,
        &req.password,
        &req.name,
        &req.email,
        &req.tel,
        req.user_type,
        &req.role_id,
        &req.manager_id,
        &req.authorized_group_ids,
    ) {
        Ok(u) => Json(ApiResponse::ok(u)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserEditReq {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub tel: String,
    #[serde(default = "default_member_ut")]
    pub user_type: i64,
    #[serde(default)]
    pub role_id: String,
    #[serde(default)]
    pub manager_id: String,
    #[serde(default)]
    pub authorized_group_ids: Vec<String>,
}

pub async fn user_edit(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UserEditReq>,
) -> Json<ApiResponse<UserAccount>> {
    if !auth.can_manage_team() {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.edit_employee(
        &auth.user,
        &req.id,
        &req.name,
        &req.email,
        &req.tel,
        req.user_type,
        &req.role_id,
        &req.manager_id,
        &req.authorized_group_ids,
    ) {
        Ok(u) => Json(ApiResponse::ok(u)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserStatusReq {
    pub id: String,
    pub status: i64,
}

pub async fn user_toggle_status(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UserStatusReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.can_manage_team() {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.toggle_user_status(&auth.user, &req.id, req.status) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserResetPwdReq {
    pub id: String,
    pub password: String,
}

pub async fn user_reset_password(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UserResetPwdReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.can_manage_team() {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.reset_user_password(&auth.user, &req.id, &req.password) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
pub struct UserIdReq {
    pub id: String,
}

pub async fn user_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UserIdReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.can_manage_team() {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.delete_employee(&auth.user, &req.id) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== ROLE HANDLERS ====================

pub async fn role_list(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Json<ApiResponse<Vec<Role>>> {
    match st.db.list_roles(&auth.user.team_id) {
        Ok(list) => Json(ApiResponse::ok(list)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleAddReq {
    pub role_name: String,
    pub permissions: Vec<String>,
}

pub async fn role_add(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<RoleAddReq>,
) -> Json<ApiResponse<Role>> {
    if !auth.can_manage_team() {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st
        .db
        .add_role(&auth.user.team_id, &req.role_name, &req.permissions)
    {
        Ok(r) => Json(ApiResponse::ok(r)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleEditReq {
    pub id: String,
    pub role_name: String,
    pub permissions: Vec<String>,
}

pub async fn role_edit(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<RoleEditReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.can_manage_team() {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st
        .db
        .edit_role(&auth.user.team_id, &req.id, &req.role_name, &req.permissions)
    {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn role_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UserIdReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.can_manage_team() {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.delete_role(&auth.user.team_id, &req.id) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== PROFILE SHARE & TRANSFER HANDLERS ====================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareProfileReq {
    pub profile_id: String,
    pub username: String,
    #[serde(default)]
    pub remark: String,
}

pub async fn browser_share_add(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ShareProfileReq>,
) -> Json<ApiResponse<ProfileShareItem>> {
    if !auth.has_perm("browser:share") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    if !st.db.can_edit_profile(&auth.user, &req.profile_id).unwrap_or(false) {
        return Json(ApiResponse::err("无权操作该窗口"));
    }
    match st
        .db
        .share_profile(&auth.user, &req.profile_id, &req.username, &req.remark)
    {
        Ok(item) => Json(ApiResponse::ok(item)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareListReq {
    pub profile_id: String,
}

pub async fn browser_share_list(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ShareListReq>,
) -> Json<ApiResponse<Vec<ProfileShareItem>>> {
    if !st.db.can_access_profile(&auth.user, &req.profile_id).unwrap_or(false) {
        return Json(ApiResponse::err("无权查看该窗口"));
    }
    match st.db.list_profile_shares(&req.profile_id) {
        Ok(list) => Json(ApiResponse::ok(list)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_share_remove(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UserIdReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:share") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.remove_profile_share(&auth.user, &req.id) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferProfilesReq {
    pub ids: Vec<String>,
    pub username: String,
    #[serde(default)]
    pub group_id: String,
}

pub async fn browser_transfer(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<TransferProfilesReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:transform") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st
        .db
        .transfer_profiles(&auth.user, &req.ids, &req.username, &req.group_id)
    {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GiftProfilesReq {
    pub ids: Vec<String>,
    pub username: String,
}

pub async fn browser_gift(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<GiftProfilesReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:transform") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st
        .browser
        .gift_profiles_if_closed(&auth.user, &req.ids, &req.username)
        .await
    {
        Ok((count, target_username, target_team_id)) => {
            let target_ids = if req.ids.len() == 1 {
                req.ids[0].as_str()
            } else {
                ""
            };
            st.db.record_user_action(
                &auth.user,
                "browsers",
                "赠送窗口",
                target_ids,
                &format!("将 {} 个窗口赠送给账号 {}", count, target_username),
            );
            if target_team_id != auth.user.team_id {
                st.db.record_log(
                    &target_team_id,
                    &auth.user.id,
                    &auth.user.username,
                    "action",
                    "browsers",
                    "收到赠送窗口",
                    target_ids,
                    &format!("收到来自 {} 赠送的 {} 个窗口", auth.user.username, count),
                    "127.0.0.1",
                );
            }
            Json(ApiResponse::ok(json!({
                "count": count,
                "username": target_username
            })))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}
