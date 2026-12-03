//! Who may sign in at the desktop's sign-in screen.

/// Whether this name and password are those of someone who may have a session on the desktop.
///
/// Root is refused: its place is the console, and a session's end is "every process of that user".
#[cfg(target_os = "redox")]
pub fn may_sign_in(name: &str, password: &str) -> bool {
    use redox_users::{All, AllUsers, Config};

    let Ok(users) = AllUsers::authenticator(Config::default()) else {
        return false;
    };
    let Some(user) = users.get_by_name(name) else {
        return false;
    };
    // As Redox's own login does, an account whose password was never set is entered without one.
    user.uid != 0 && (user.is_passwd_blank() || user.verify_passwd(password))
}

/// Only Redox's user files are read. Elsewhere the sign-in screen is tried out with one made-up account,
/// named as NAME:PASSWORD in WEBDESK_GREETER_TRY when the bridge is started.
#[cfg(not(target_os = "redox"))]
pub fn may_sign_in(name: &str, password: &str) -> bool {
    std::env::var("WEBDESK_GREETER_TRY").is_ok_and(|pair| pair == format!("{name}:{password}"))
}
