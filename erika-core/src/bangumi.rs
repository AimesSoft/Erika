//! Independent Bangumi website session; never share it with dandanplay.
use super::*;
use std::sync::Mutex;

#[cfg(not(target_arch = "wasm32"))]
mod http;
#[cfg(target_arch = "wasm32")]
mod http {
    const UNAVAILABLE: &str = "纯网页版无法直接访问 Bangumi 登录，请使用桌面版、手机版或 WebUI";
    pub struct Session;
    pub struct User {
        pub id: String,
        pub name: String,
        pub avatar: Option<String>,
        pub email: Option<String>,
    }
    pub struct Challenge {
        pub session: Session,
        pub image: std::path::PathBuf,
    }
    impl Session {
        pub fn user_agent(&self) -> &str {
            ""
        }
        pub fn restore(_: &str, _: Option<&str>) -> Result<Self, String> {
            Err(UNAVAILABLE.into())
        }
        pub fn save(&self) -> Result<String, String> {
            Err(UNAVAILABLE.into())
        }
        pub fn check(&self, _: bool) -> Result<Option<User>, String> {
            Err(UNAVAILABLE.into())
        }
    }
    impl Challenge {
        pub fn submit(&self, _: &str, _: &str, _: &str) -> Result<User, String> {
            Err(UNAVAILABLE.into())
        }
    }
    pub fn prepare(_: std::path::PathBuf) -> Result<Challenge, String> {
        Err(UNAVAILABLE.into())
    }
}

const SECRET: &str = "bangumi-cookies";
const USER: &str = "bangumi.user";
const EMAIL: &str = "bangumi.email";
const NAME: &str = "bangumi.name";
const AVATAR: &str = "bangumi.avatar";
const USER_AGENT: &str = "bangumi.user_agent";
const CHECK_AFTER: i64 = 6 * 3600;
const RETRY_AFTER: i64 = 5 * 60;

enum Done {
    Prepared(Result<http::Challenge, String>),
    Submitted(http::Challenge, Result<http::User, String>),
    Checked(http::Session, Result<Option<http::User>, String>),
}

#[derive(Default)]
pub(super) struct Runtime {
    inbox: Arc<Mutex<Vec<Done>>>,
    challenge: Option<http::Challenge>,
    session: Option<http::Session>,
    next_check: i64,
}

impl ErikaEngine {
    fn notify_bangumi_account(&mut self) {
        self.refresh_account_profile();
        if !self.state.bangumi.signed_in {
            erika_dandanplay::bangumi::site::set_session(None);
        }
        erika_dandanplay::reviews::set_bangumi_signed_in(self.state.bangumi.signed_in);
        #[cfg(feature = "bern-module-anime")]
        erika_anime_protocol::anime::calls::bangumi_account_changed(self.state.bangumi.signed_in);
    }

    pub(super) fn restore_bangumi(&mut self) {
        self.bangumi = Runtime::default();
        self.state.bangumi = BangumiAccount::default();
        match bern::secrets::read(SECRET) {
            Ok(Some(cookies)) => {
                let saved_ua = self.db.setting(USER_AGENT);
                match http::Session::restore(&cookies, saved_ua.as_deref()) {
                    Ok(session) => {
                        let ua = session.user_agent().to_string();
                        // The anime module syncs the collection with the same session.
                        erika_dandanplay::bangumi::site::set_account(
                            &self.db.setting(USER).unwrap_or_default(),
                            Some(cookies.clone()),
                        );
                        erika_dandanplay::bangumi::site::set_user_agent(Some(ua));
                        self.bangumi.session = Some(session);
                        self.state.bangumi.signed_in = true;
                        self.state.bangumi.name =
                            self.db.setting(NAME).unwrap_or_else(|| "Bangumi".into());
                        self.state.bangumi.user = self.db.setting(USER).unwrap_or_default();
                        self.state.bangumi.email = self.db.setting(EMAIL).unwrap_or_default();
                        self.state.bangumi.avatar = self.db.setting(AVATAR).map(|url| {
                            MediaSource::new(erika_catalog::artwork::accelerate_bangumi_image(&url))
                        });
                    }
                    Err(error) => {
                        self.state.bangumi.error = error;
                        self.state.bangumi.expired = true;
                    }
                }
            }
            Ok(None) => self.state.bangumi.expired = self.db.setting(USER).is_some(),
            // An unreadable store leaves the account signed out, without a
            // word: signing in again saves it anew.
            Err(_) => {}
        }
        self.notify_bangumi_account();
    }

    pub(super) fn suspend_bangumi(&mut self) {
        self.bangumi = Runtime::default();
        self.state.bangumi = BangumiAccount::default();
        self.notify_bangumi_account();
    }

    pub(super) fn open_bangumi(&mut self, settings_window: bool) {
        if self.state.bangumi.signed_in {
            return;
        }
        self.state.bangumi.prompt = true;
        self.state.bangumi.settings_window = settings_window;
        self.state.bangumi.expired = false;
        self.prepare_bangumi();
    }

    pub(super) fn prepare_bangumi(&mut self) {
        if !self.state.bangumi.prompt || self.state.bangumi.busy {
            return;
        }
        self.bangumi.inbox = Arc::default();
        self.bangumi.challenge = None;
        self.state.bangumi.captcha = None;
        self.state.bangumi.error.clear();
        self.state.bangumi.busy = true;
        let directory = bern::storage::cache_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("bangumi");
        in_background(&self.bangumi.inbox, move || {
            vec![Done::Prepared(http::prepare(directory))]
        });
    }

    pub(super) fn close_bangumi(&mut self) {
        if !self.state.bangumi.prompt {
            return;
        }
        // Old work can finish, but cannot change a cancelled/newer login.
        self.bangumi.inbox = Arc::default();
        self.bangumi.challenge = None;
        self.state.bangumi.prompt = false;
        self.state.bangumi.busy = false;
        self.state.bangumi.captcha = None;
        self.state.bangumi.error.clear();
    }

    pub(super) fn submit_bangumi(&mut self, email: String, password: String, captcha: String) {
        if self.state.bangumi.busy || !self.state.bangumi.prompt {
            return;
        }
        if email.trim().is_empty() || password.is_empty() || captcha.trim().is_empty() {
            self.state.bangumi.error = "请填写邮箱、密码和图片验证码".into();
            return;
        }
        let Some(challenge) = self.bangumi.challenge.take() else {
            self.state.bangumi.error = "请先刷新验证码".into();
            return;
        };
        self.state.bangumi.busy = true;
        self.state.bangumi.error.clear();
        in_background(&self.bangumi.inbox, move || {
            let result = challenge.submit(&email, &password, &captcha);
            vec![Done::Submitted(challenge, result)]
        });
    }

    pub(super) fn forget_bangumi(&mut self) -> Result<(), CommandError> {
        // Do not claim logout succeeded if the persisted credential remains.
        bern::secrets::delete(SECRET)?;
        self.suspend_bangumi();
        for key in [USER, EMAIL, NAME, AVATAR, USER_AGENT] {
            self.db.set_setting(key, None);
        }
        Ok(())
    }

    pub(super) fn check_bangumi(&mut self) {
        if !self.state.features.account
            || !self.state.bangumi.signed_in
            || self.state.bangumi.busy
            || erika_store::now() < self.bangumi.next_check
        {
            return;
        }
        let Some(session) = self.bangumi.session.take() else {
            return;
        };
        self.state.bangumi.busy = true;
        let needs_email = self.state.bangumi.email.is_empty();
        in_background(&self.bangumi.inbox, move || {
            let result = session.check(needs_email);
            vec![Done::Checked(session, result)]
        });
    }

    fn keep_bangumi(&mut self, session: &http::Session, user: http::User) {
        let was_signed_in = self.state.bangumi.signed_in;
        let user_agent = session.user_agent().to_string();
        let saved = session.save().and_then(|cookies| {
            erika_dandanplay::bangumi::site::set_account(&user.id, Some(cookies.clone()));
            erika_dandanplay::bangumi::site::set_user_agent(Some(user_agent.clone()));
            bern::secrets::write(SECRET, &cookies)
                .map_err(|_| "已登录，但无法安全保存登录信息；关闭应用后需要重新登录".to_string())
        });
        self.state.bangumi.signed_in = true;
        let same_user = self.state.bangumi.user == user.id;
        if let Some(email) = user.email {
            self.state.bangumi.email = email;
        } else if !same_user {
            self.state.bangumi.email.clear();
        }
        if !same_user
            || self.state.bangumi.name.is_empty()
            || !user.name.starts_with("Bangumi 用户 ")
        {
            self.state.bangumi.name = user.name;
        }
        self.state.bangumi.user = user.id;
        if user.avatar.is_some() || !same_user {
            self.db.set_setting(AVATAR, user.avatar.as_deref());
            self.state.bangumi.avatar = user.avatar.map(|url| {
                MediaSource::new(erika_catalog::artwork::accelerate_bangumi_image(&url))
            });
        }
        self.state.bangumi.error = saved.err().unwrap_or_default();
        self.state.bangumi.expired = false;
        self.db.set_setting(USER, Some(&self.state.bangumi.user));
        self.db.set_setting(EMAIL, Some(&self.state.bangumi.email));
        self.db.set_setting(NAME, Some(&self.state.bangumi.name));
        self.db.set_setting(USER_AGENT, Some(&user_agent));
        self.bangumi.next_check = erika_store::now() + CHECK_AFTER;
        self.refresh_account_profile();
        if !was_signed_in || !same_user {
            self.notify_bangumi_account();
        }
    }

    pub(super) fn take_bangumi_results(&mut self) {
        let done =
            std::mem::take(&mut *self.bangumi.inbox.lock().unwrap_or_else(|e| e.into_inner()));
        if !self.state.features.account {
            return;
        }
        for done in done {
            self.state.bangumi.busy = false;
            match done {
                Done::Prepared(Ok(challenge)) => {
                    self.state.bangumi.captcha = Some(MediaSource::file(&challenge.image));
                    self.bangumi.challenge = Some(challenge);
                }
                Done::Prepared(Err(error)) => self.state.bangumi.error = error,
                Done::Submitted(challenge, Ok(user)) => {
                    self.keep_bangumi(&challenge.session, user);
                    // A fresh session loads only persistent cookies, as a restart would.
                    self.bangumi.session = challenge
                        .session
                        .save()
                        .ok()
                        .and_then(|s| {
                            http::Session::restore(&s, Some(challenge.session.user_agent())).ok()
                        });
                    self.state.bangumi.prompt = false;
                    self.state.bangumi.captcha = None;
                }
                Done::Submitted(challenge, Err(error)) => {
                    // Keep the image and its matching cookie jar available for
                    // retry/refresh; dropping it made every failure a dead end.
                    self.bangumi.challenge = Some(challenge);
                    self.state.bangumi.error = error;
                }
                Done::Checked(session, Ok(Some(user))) => {
                    self.keep_bangumi(&session, user);
                    self.bangumi.session = Some(session);
                }
                Done::Checked(_, Ok(None)) => {
                    // Keep the account marker so dismissal is per launch, not forever.
                    let _ = bern::secrets::delete(SECRET);
                    self.db.set_setting(USER_AGENT, None);
                    self.state.bangumi.signed_in = false;
                    self.state.bangumi.expired = true;
                    self.state.bangumi.error = "Bangumi 登录已过期，请重新登录".into();
                    self.notify_bangumi_account();
                }
                Done::Checked(session, Err(error)) => {
                    self.bangumi.session = Some(session);
                    self.bangumi.next_check = erika_store::now() + RETRY_AFTER;
                    self.state.bangumi.error = error;
                }
            }
        }
    }
    pub(super) fn bangumi_update_collection(
        &mut self,
        subject_id: i64,
        status: Option<String>,
        score: Option<i64>,
        comment: Option<String>,
        tags: Option<String>,
        private: Option<bool>,
    ) -> Result<erika::BangumiCollectionResult, CommandError> {
        if subject_id <= 0 {
            return Err(CommandError::new(
                "invalid_arguments",
                "Bangumi subject_id 必须为正整数",
            ));
        }
        if status.is_none()
            && score.is_none()
            && comment.is_none()
            && tags.is_none()
            && private.is_none()
        {
            return Err(CommandError::new(
                "invalid_arguments",
                "至少提供一个要修改的字段（status / score / comment / tags / private）",
            ));
        }
        let parsed_status = match status.as_deref() {
            Some(raw) => Some(parse_bangumi_interest(raw)?),
            None => None,
        };
        if let Some(points) = score
            && !(0..=10).contains(&points)
        {
            return Err(CommandError::new(
                "invalid_arguments",
                "Bangumi 评分必须在 0 到 10 之间（0 表示清除评分）",
            ));
        }
        let session = self.require_bangumi_session()?;
        let mut collection =
            erika_dandanplay::bangumi::site::collection_with(&session, subject_id)
                .map_err(|error| self.map_bangumi_error(error))?;
        if let Some(interest) = parsed_status {
            collection.interest = Some(interest);
        }
        if let Some(points) = score {
            collection.rating = points;
        }
        if let Some(text) = comment {
            collection.comment = text;
        }
        if let Some(text) = tags {
            collection.tags = text;
        }
        if let Some(is_private) = private {
            collection.private = is_private;
        }
        collection
            .interest
            .get_or_insert(erika_dandanplay::bangumi::site::Interest::Wish);
        erika_dandanplay::bangumi::site::save_with(&session, subject_id, &collection)
            .map_err(|error| self.map_bangumi_error(error))?;
        let final_collection =
            erika_dandanplay::bangumi::site::collection_with(&session, subject_id)
                .unwrap_or(collection);
        #[cfg(feature = "bern-module-anime")]
        erika_anime_protocol::anime::calls::history_changed();
        Ok(bangumi_collection_result(subject_id, &final_collection))
    }

    pub(super) fn bangumi_mark_episodes(
        &mut self,
        subject_id: i64,
        episode_ids: Vec<i64>,
        watched: bool,
    ) -> Result<erika::BangumiCollectionResult, CommandError> {
        if subject_id <= 0 {
            return Err(CommandError::new(
                "invalid_arguments",
                "Bangumi subject_id 必须为正整数",
            ));
        }
        let mut ids = Vec::new();
        for id in episode_ids {
            if id <= 0 {
                return Err(CommandError::new(
                    "invalid_arguments",
                    "episode_ids 中每一项都必须是正整数 Bangumi 分集 ID",
                ));
            }
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            return Err(CommandError::new(
                "invalid_arguments",
                "episode_ids 不能为空；请先通过 erika.bangumi_subject 获取 Bangumi 分集 ID",
            ));
        }
        let session = self.require_bangumi_session()?;
        let mut collection =
            erika_dandanplay::bangumi::site::collection_with(&session, subject_id)
                .map_err(|error| self.map_bangumi_error(error))?;
        if ids
            .iter()
            .any(|id| !collection.episodes.iter().any(|ep| ep.id == *id))
        {
            return Err(CommandError::new(
                "invalid_arguments",
                "指定的 episode_ids 不属于该 Bangumi 条目；请使用 erika.bangumi_subject 返回的分集 id",
            ));
        }
        erika_dandanplay::bangumi::site::mark_with(&session, subject_id, &collection, &ids, watched)
            .map_err(|error| self.map_bangumi_error(error))?;
        for ep in &mut collection.episodes {
            if ids.contains(&ep.id) {
                ep.watched = watched;
            }
        }
        let final_collection =
            erika_dandanplay::bangumi::site::collection_with(&session, subject_id)
                .unwrap_or(collection);
        #[cfg(feature = "bern-module-anime")]
        erika_anime_protocol::anime::calls::history_changed();
        Ok(bangumi_collection_result(subject_id, &final_collection))
    }

    fn require_bangumi_session(&self) -> Result<erika_dandanplay::auth::Session, CommandError> {
        if !self.state.bangumi.signed_in {
            return Err(CommandError::new(
                "bangumi_required",
                "请先登录 Bangumi 账号",
            ));
        }
        erika_dandanplay::bangumi::site::account_session().ok_or_else(|| {
            CommandError::new("bangumi_required", "请先登录 Bangumi 账号")
        })
    }

    fn map_bangumi_error(&mut self, error: erika_dandanplay::Error) -> CommandError {
        if error.sign_in {
            self.state.bangumi.expired = true;
            self.state.bangumi.error = error.message.clone();
            return CommandError::new("bangumi_required", error.message);
        }
        CommandError::new("bangumi_failed", error.message)
    }
}

pub(super) fn parse_bangumi_interest(
    raw: &str,
) -> Result<erika_dandanplay::bangumi::site::Interest, CommandError> {
    use erika_dandanplay::bangumi::site::Interest;
    match raw.trim().to_ascii_lowercase().as_str() {
        "wish" | "want" | "想看" => Ok(Interest::Wish),
        "do" | "watching" | "在看" => Ok(Interest::Do),
        "collect" | "watched" | "completed" | "看过" => Ok(Interest::Collect),
        "on_hold" | "onhold" | "paused" | "搁置" => Ok(Interest::OnHold),
        "dropped" | "抛弃" => Ok(Interest::Dropped),
        _ => Err(CommandError::new(
            "invalid_arguments",
            "status 仅支持 wish / do / collect / on_hold / dropped",
        )),
    }
}

pub(super) fn bangumi_interest_key(
    interest: Option<erika_dandanplay::bangumi::site::Interest>,
) -> String {
    use erika_dandanplay::bangumi::site::Interest;
    match interest {
        Some(Interest::Wish) => "wish".into(),
        Some(Interest::Collect) => "collect".into(),
        Some(Interest::Do) => "do".into(),
        Some(Interest::OnHold) => "on_hold".into(),
        Some(Interest::Dropped) => "dropped".into(),
        None => String::new(),
    }
}

fn bangumi_collection_result(
    subject_id: i64,
    collection: &erika_dandanplay::bangumi::site::Collection,
) -> erika::BangumiCollectionResult {
    erika::BangumiCollectionResult {
        subject_id,
        status: bangumi_interest_key(collection.interest),
        score: collection.rating,
        comment: collection.comment.clone(),
        tags: collection.tags.clone(),
        private: collection.private,
        watched_episodes: collection.episodes.iter().filter(|e| e.watched).count() as i64,
        total_episodes: collection.episodes.len() as i64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_and_disable_discard_late_results() {
        let mut e = ErikaEngine::default();
        e.state.features.account = true;
        e.state.bangumi.prompt = true;
        let old = e.bangumi.inbox.clone();
        e.close_bangumi();
        old.lock().unwrap().push(Done::Prepared(Err("late".into())));
        e.take_bangumi_results();
        assert!(!e.state.bangumi.prompt);
        assert!(e.state.bangumi.error.is_empty());
        let old = e.bangumi.inbox.clone();
        e.suspend_bangumi();
        assert!(!Arc::ptr_eq(&old, &e.bangumi.inbox));
    }
    #[test]
    fn transient_errors_keep_login_but_guest_response_expires_it() {
        let mut e = ErikaEngine::default();
        e.state.features.account = true;
        e.state.bangumi.signed_in = true;
        e.state.bangumi.name = "Bangumi Name".into();
        e.state.bangumi.avatar = Some(MediaSource::new("bangumi.png"));
        e.refresh_account_profile();
        let session = http::Session::restore("[]", None).unwrap();
        e.bangumi
            .inbox
            .lock()
            .unwrap()
            .push(Done::Checked(session, Err("offline".into())));
        e.take_bangumi_results();
        assert!(e.state.bangumi.signed_in);
        assert!(!e.state.bangumi.expired);
        assert_eq!(e.state.user_account, ProfileAccount::Bangumi);
        assert!(e.state.user_avatar.is_some());
        assert!(e.bangumi.next_check > erika_store::now());
        let session = e.bangumi.session.take().unwrap();
        e.bangumi
            .inbox
            .lock()
            .unwrap()
            .push(Done::Checked(session, Ok(None)));
        e.take_bangumi_results();
        assert!(!e.state.bangumi.signed_in);
        assert!(e.state.bangumi.expired);
        assert_eq!(e.state.user_account, ProfileAccount::Local);
        assert!(e.state.user_avatar.is_none());
    }

    #[test]
    fn direct_bangumi_commands_validate_inputs_and_auth() {
        use erika_dandanplay::bangumi::site::Interest;
        assert_eq!(parse_bangumi_interest("wish").unwrap(), Interest::Wish);
        assert_eq!(parse_bangumi_interest("do").unwrap(), Interest::Do);
        assert_eq!(parse_bangumi_interest("collect").unwrap(), Interest::Collect);
        assert_eq!(parse_bangumi_interest("watched").unwrap(), Interest::Collect);
        assert_eq!(parse_bangumi_interest("on_hold").unwrap(), Interest::OnHold);
        assert_eq!(parse_bangumi_interest("dropped").unwrap(), Interest::Dropped);
        assert_eq!(
            parse_bangumi_interest("invalid").unwrap_err().code,
            "invalid_arguments"
        );

        let mut e = ErikaEngine::default();
        e.state.features.account = true;
        // Missing fields rejected before network.
        assert_eq!(
            e.bangumi_update_collection(551918, None, None, None, None, None)
                .unwrap_err()
                .code,
            "invalid_arguments"
        );
        // Out-of-range score rejected before network.
        assert_eq!(
            e.bangumi_update_collection(551918, None, Some(11), None, None, None)
                .unwrap_err()
                .code,
            "invalid_arguments"
        );
        // Signed-out account returns bangumi_required.
        assert_eq!(
            e.bangumi_update_collection(551918, Some("collect".into()), Some(8), None, None, None)
                .unwrap_err()
                .code,
            "bangumi_required"
        );
        // Empty episode_ids rejected.
        assert_eq!(
            e.bangumi_mark_episodes(551918, Vec::new(), true)
                .unwrap_err()
                .code,
            "invalid_arguments"
        );
        // Signed-out mark_episodes returns bangumi_required.
        assert_eq!(
            e.bangumi_mark_episodes(551918, vec![12345], true)
                .unwrap_err()
                .code,
            "bangumi_required"
        );
    }
}
