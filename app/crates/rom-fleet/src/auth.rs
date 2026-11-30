// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The console's sign-in (`docs/server-fleet.md` section 5), chosen at launch and kept behind
//! one trait, [`Login`], so another provider can be added later:
//!
//! - `--auth token` (the default): a 256-bit login token from `--login-token-file <file>` (read
//!   again whenever the file changes, so `init-token` rotates it without a restart) or from
//!   `ROM_FLEET_LOGIN_TOKEN`; never a command-line value. It is compared by digest in constant
//!   time; a right one opens a session.
//! - `--auth archisource`: ArchiSource's own session, checked with its `GET /api/me`; only a
//!   principal with the `ascension.fleet` permission passes.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::http::Request;
use crate::{FleetError, secret};

/// The permission ArchiSource must grant.
pub const PERMISSION: &str = "ascension.fleet";

/// A way to sign in to the console.
pub trait Login: Send + Sync {
    /// `token` or `archisource`.
    fn kind(&self) -> &'static str;
    /// Checks a sign-in's body; who signed in, or why not.
    fn sign_in(&self, body: &Value) -> Result<String, String>;
    /// Who the request's own credentials name, without a console session (ArchiSource's
    /// cookie); `None` for a provider without such credentials.
    fn principal(&self, request: &Request) -> Option<String>;
    /// Where the console page sends a person with no session to sign in elsewhere (ArchiSource's
    /// login page); `None` when the console asks for its own sign-in.
    fn login_page(&self) -> Option<String> {
        None
    }
}

/// A file's modified time and length.
type Stamp = Option<(SystemTime, u64)>;

/// The login token.
pub struct TokenLogin {
    file: Option<PathBuf>,
    current: Mutex<Option<(Stamp, [u8; 32])>>,
}

/// The shortest login token taken.
const TOKEN_MIN: usize = 32;

impl TokenLogin {
    /// The token in a file of mode 0600 (refused when others may read it).
    pub fn from_file(path: &Path) -> Result<Self, FleetError> {
        if secret::readable_by_others(path) {
            return Err(FleetError::Invalid(
                "the login token file can be read by other users: chmod 600 it".into(),
            ));
        }
        let login = Self {
            file: Some(path.to_owned()),
            current: Mutex::new(None),
        };
        if login.digest().is_none() {
            return Err(FleetError::Invalid(format!(
                "the login token file cannot be read or holds fewer than {TOKEN_MIN} characters; \
                 run rom-fleet master init-token"
            )));
        }
        Ok(login)
    }

    /// A token given as text (the environment).
    pub fn from_text(text: &str) -> Result<Self, FleetError> {
        let text = text.trim_end_matches(['\r', '\n']);
        if text.len() < TOKEN_MIN || text.len() > 1024 {
            return Err(FleetError::Invalid(format!(
                "ROM_FLEET_LOGIN_TOKEN needs {TOKEN_MIN} to 1024 characters"
            )));
        }
        Ok(Self {
            file: None,
            current: Mutex::new(Some((None, secret::sha256(text.as_bytes())))),
        })
    }

    /// The digest now; a file is read again when it changed, and one that cannot be read
    /// keeps the last good digest.
    fn digest(&self) -> Option<[u8; 32]> {
        let mut current = self.current.lock().ok()?;
        let Some(path) = &self.file else {
            return current.as_ref().map(|(_, d)| *d);
        };
        let stamp = std::fs::metadata(path)
            .ok()
            .and_then(|m| Some((m.modified().ok()?, m.len())));
        let fresh = current.as_ref().is_some_and(|(at, _)| *at == stamp);
        if !fresh
            && stamp.is_some()
            && let Some(text) = secret::read_secret(path).filter(|t| t.len() >= TOKEN_MIN)
        {
            if current.is_some() {
                crate::log("the login token file changed: read again");
            }
            *current = Some((stamp, secret::sha256(text.as_bytes())));
        }
        current.as_ref().map(|(_, d)| *d)
    }
}

impl Login for TokenLogin {
    fn kind(&self) -> &'static str {
        "token"
    }

    fn sign_in(&self, body: &Value) -> Result<String, String> {
        let given = body.get("token").and_then(Value::as_str).unwrap_or("");
        let given = given.trim();
        let right = given.len() <= 1024
            && self
                .digest()
                .is_some_and(|d| secret::same(&secret::sha256(given.as_bytes()), &d));
        if right {
            Ok("owner".into())
        } else {
            Err("wrong token".into())
        }
    }

    fn principal(&self, _request: &Request) -> Option<String> {
        None
    }
}

/// Asks ArchiSource who a cookie belongs to.
pub trait MeClient: Send + Sync {
    /// `GET /api/me` with this `Cookie` header: its JSON, or `None` when signed out.
    fn me(&self, cookie: &str) -> Option<Value>;
}

/// ArchiSource on this machine, over plain HTTP (nginx terminates TLS in front of both).
pub struct HttpMe {
    /// Its address.
    pub addr: SocketAddr,
    /// The `Host` it expects.
    pub host: String,
}

impl HttpMe {
    /// Reads `http://<host>:<port>` (the only form taken).
    pub fn parse(url: &str) -> Result<Self, FleetError> {
        let rest = url
            .strip_prefix("http://")
            .ok_or_else(|| {
                FleetError::Invalid("--archisource-url must be http://host:port".into())
            })?
            .trim_end_matches('/');
        use std::net::ToSocketAddrs;
        let addr = rest
            .to_socket_addrs()
            .ok()
            .and_then(|mut a| a.next())
            .ok_or_else(|| FleetError::Invalid("--archisource-url: no such address".into()))?;
        Ok(Self {
            addr,
            host: rest.to_owned(),
        })
    }
}

impl MeClient for HttpMe {
    fn me(&self, cookie: &str) -> Option<Value> {
        let answer = crate::http::call(
            self.addr,
            "GET",
            "/api/me",
            &[("Cookie", cookie), ("Accept", "application/json")],
            None,
            Duration::from_secs(5),
        )
        .ok()?;
        (answer.status == 200).then(|| answer.json())
    }
}

/// Who `GET /api/me` names, when it grants the permission: the permissions may be at the top
/// or under `user`, as strings or objects with a `key` or `name`.
pub fn fleet_principal(me: &Value) -> Option<String> {
    let user = me.get("user").filter(|u| u.is_object()).unwrap_or(me);
    let lists = [me.get("permissions"), user.get("permissions")];
    let granted = lists
        .iter()
        .flatten()
        .filter_map(|l| l.as_array())
        .flatten()
        .any(|p| {
            p.as_str()
                .or_else(|| p.get("key").and_then(Value::as_str))
                .or_else(|| p.get("name").and_then(Value::as_str))
                == Some(PERMISSION)
        });
    if !granted {
        return None;
    }
    ["username", "name", "email", "id"]
        .iter()
        .find_map(|k| match user.get(*k) {
            Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
            Some(Value::Number(n)) => Some(n.to_string()),
            _ => None,
        })
        .map(|who| who.chars().filter(|c| !c.is_control()).take(80).collect())
        .or_else(|| Some("archisource user".into()))
}

/// ArchiSource's session.
pub struct ArchiSourceLogin {
    client: Box<dyn MeClient>,
    cache: Mutex<BTreeMap<String, (Instant, Option<String>)>>,
    login_page: Option<String>,
}

/// How long an answer of `/api/me` is kept.
const ME_CACHE: Duration = Duration::from_secs(30);

impl ArchiSourceLogin {
    /// With this client.
    pub fn new(client: Box<dyn MeClient>) -> Self {
        Self {
            client,
            cache: Mutex::new(BTreeMap::new()),
            login_page: None,
        }
    }

    /// With the address of ArchiSource's login page, which the console links to: `https://…`,
    /// `http://…` or a path on this site, without spaces, quotes or angle brackets.
    pub fn with_login_page(mut self, url: &str) -> Result<Self, FleetError> {
        let fits = (url.starts_with("https://") || url.starts_with("http://"))
            || (url.starts_with('/') && !url.starts_with("//"));
        if !fits
            || url.len() > 512
            || url
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || "\"'<>`\\".contains(c))
        {
            return Err(FleetError::Invalid(
                "--archisource-login must be an https:// address or a path on this site".into(),
            ));
        }
        self.login_page = Some(url.to_owned());
        Ok(self)
    }
}

impl Login for ArchiSourceLogin {
    fn kind(&self) -> &'static str {
        "archisource"
    }

    fn sign_in(&self, _body: &Value) -> Result<String, String> {
        Err("sign in on ArchiSource; the console uses its session".into())
    }

    fn principal(&self, request: &Request) -> Option<String> {
        let cookie = request.header("cookie")?;
        if cookie.len() > 8192 {
            return None;
        }
        let key = secret::digest_hex(cookie);
        let now = Instant::now();
        if let Ok(mut cache) = self.cache.lock() {
            cache.retain(|_, (at, _)| now.duration_since(*at) < ME_CACHE);
            if let Some((_, who)) = cache.get(&key) {
                return who.clone();
            }
        }
        let who = self.client.me(cookie).and_then(|me| fleet_principal(&me));
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() > 1024 {
                cache.clear();
            }
            cache.insert(key, (now, who.clone()));
        }
        who
    }

    fn login_page(&self) -> Option<String> {
        self.login_page.clone()
    }
}

/// `rom-fleet master init-token`: writes a new 256-bit token to the file (mode 0600, its
/// folder 0700) and returns it, to be printed once.
pub fn init_token(path: &Path) -> Result<String, FleetError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }
    let token = secret::new_token()?;
    secret::write_secret(path, &token)?;
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_token_file_is_read_again_when_rotated() {
        let dir = crate::test_dir("auth");
        let file = dir.join("fleet-token");
        let first = init_token(&file).unwrap();
        let login = TokenLogin::from_file(&file).unwrap();
        assert_eq!(login.sign_in(&json!({ "token": first })).unwrap(), "owner");
        assert!(login.sign_in(&json!({ "token": "nope" })).is_err());
        assert!(login.sign_in(&json!({})).is_err());
        std::thread::sleep(Duration::from_millis(20));
        let second = init_token(&file).unwrap();
        assert!(login.sign_in(&json!({ "token": first })).is_err());
        assert!(login.sign_in(&json!({ "token": second })).is_ok());
        assert!(TokenLogin::from_text("short").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(TokenLogin::from_file(&file).is_err(), "readable by others");
        }
    }

    #[test]
    fn archisource_needs_the_permission() {
        assert_eq!(
            fleet_principal(&json!({"username": "ada", "permissions": ["ascension.fleet"]})),
            Some("ada".into())
        );
        assert_eq!(
            fleet_principal(
                &json!({"user": {"email": "a@b", "permissions": [{"key": "ascension.fleet"}]}})
            ),
            Some("a@b".into())
        );
        assert_eq!(
            fleet_principal(&json!({"username": "eve", "permissions": ["site.edit"]})),
            None
        );
        assert_eq!(fleet_principal(&json!({})), None);
    }

    struct NoMe;
    impl MeClient for NoMe {
        fn me(&self, _: &str) -> Option<Value> {
            None
        }
    }

    #[test]
    fn the_login_page_is_an_address_or_a_path() {
        let page = |url: &str| ArchiSourceLogin::new(Box::new(NoMe)).with_login_page(url);
        assert_eq!(
            page("https://archisource.example/login?next=/fleet/")
                .unwrap()
                .login_page()
                .as_deref(),
            Some("https://archisource.example/login?next=/fleet/")
        );
        assert!(page("/login").is_ok());
        for bad in [
            "javascript:alert(1)",
            "//evil.example",
            "/a b",
            "/\"x",
            "https://x/<y>",
        ] {
            assert!(page(bad).is_err(), "{bad}");
        }
        assert_eq!(
            TokenLogin::from_text(&"t".repeat(40)).unwrap().login_page(),
            None
        );
    }
}
