//! The password file: one account per level.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::PathBuf;

use vc_api::Level;
use vc_gateway::{Authenticator, IdleLogout, LoginError, PasswordError, Session, Users};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-users-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("etc").join("users.toml")
}

#[test]
fn a_level_logs_in_with_its_own_password_and_only_that() {
    let users = Users::for_tests(temp("login"));
    assert_eq!(users.levels_with_password(), Ok(vec![]), "no file yet");
    assert_eq!(
        users.check("admin", "anything at all"),
        Err(LoginError::Refused)
    );

    users.set_password(Level::Service, "service-pass").unwrap();
    users.set_password(Level::Admin, "admin-pass-1").unwrap();
    assert_eq!(
        users.levels_with_password(),
        Ok(vec![Level::Service, Level::Admin])
    );
    assert_eq!(
        users.check("service", "service-pass"),
        Ok(Session::login(Level::Service))
    );
    assert_eq!(
        users.check(" admin ", "admin-pass-1"),
        Ok(Session::login(Level::Admin))
    );
    let session = users.check("admin", "admin-pass-1").unwrap();
    assert_eq!((session.user(), session.level()), ("admin", Level::Admin));

    // One answer for a wrong password, another level's password, a level
    // with no password, an unknown name, and Viewer.
    for (user, password) in [
        ("service", "wrong-password"),
        ("service", "admin-pass-1"),
        ("engineer", "service-pass"),
        ("j.smith", "service-pass"),
        ("viewer", ""),
        ("", ""),
    ] {
        assert_eq!(
            users.check(user, password),
            Err(LoginError::Refused),
            "{user}"
        );
    }
}

#[test]
fn a_new_password_replaces_the_old_one_and_leaves_the_others() {
    let users = Users::for_tests(temp("change"));
    users.set_password(Level::Operator, "operator-1").unwrap();
    users.set_password(Level::Process, "process-12").unwrap();
    users.set_password(Level::Operator, "operator-2").unwrap();
    assert_eq!(
        users.check("operator", "operator-1"),
        Err(LoginError::Refused)
    );
    assert!(users.check("operator", "operator-2").is_ok());
    assert!(users.check("process", "process-12").is_ok());
}

#[test]
fn passwords_are_stored_as_salted_hashes_readable_only_by_the_owner() {
    let users = Users::for_tests(temp("file"));
    users
        .set_password(Level::Engineer, "same-password")
        .unwrap();
    users.set_password(Level::Admin, "same-password").unwrap();
    let text = std::fs::read_to_string(users.path()).unwrap();
    assert!(!text.contains("same-password"));
    let hashes: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("password = "))
        .collect();
    assert_eq!(hashes.len(), 2);
    assert!(hashes.iter().all(|h| h.contains("$argon2id$")), "{text}");
    assert_ne!(hashes[0], hashes[1], "each has its own salt");
    assert!(text.contains("[engineer]") && text.contains("[admin]"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let mode = std::fs::metadata(users.path()).unwrap().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn viewer_and_short_passwords_are_refused() {
    let users = Users::for_tests(temp("refuse"));
    assert_eq!(
        users.set_password(Level::Viewer, "long-enough"),
        Err(PasswordError::Viewer)
    );
    assert_eq!(
        users.set_password(Level::Admin, "short"),
        Err(PasswordError::TooShort)
    );
    assert!(!users.path().exists(), "nothing was written");
}

#[test]
fn a_broken_file_is_reported_not_treated_as_empty() {
    let users = Users::for_tests(temp("broken"));
    std::fs::create_dir_all(users.path().parent().unwrap()).unwrap();
    std::fs::write(users.path(), "this is not toml = = =").unwrap();
    assert!(matches!(
        users.check("admin", "x"),
        Err(LoginError::Unavailable(_))
    ));
    assert!(matches!(
        users.set_password(Level::Admin, "long-enough"),
        Err(PasswordError::File(_))
    ));
}

#[test]
fn each_level_has_its_own_idle_logout_kept_beside_its_password() {
    let users = Users::for_tests(temp("idle"));
    assert_eq!(users.idle_logout(Level::Service), Ok(None), "nothing set");
    users.set_password(Level::Service, "service-pass").unwrap();
    users
        .set_idle_logout(Level::Service, IdleLogout::Minutes(5))
        .unwrap();
    users
        .set_idle_logout(Level::Operator, IdleLogout::Never)
        .unwrap();
    assert_eq!(
        users.idle_logout(Level::Service),
        Ok(Some(IdleLogout::Minutes(5)))
    );
    assert_eq!(
        users.idle_logout(Level::Operator),
        Ok(Some(IdleLogout::Never))
    );
    assert_eq!(users.idle_logout(Level::Admin), Ok(None));

    // Neither setting disturbs the other, and a level with only an idle
    // time still has no password.
    assert!(users.check("service", "service-pass").is_ok());
    users.set_password(Level::Service, "service-new1").unwrap();
    assert_eq!(
        users.idle_logout(Level::Service),
        Ok(Some(IdleLogout::Minutes(5)))
    );
    assert_eq!(users.levels_with_password(), Ok(vec![Level::Service]));
    assert_eq!(users.check("operator", ""), Err(LoginError::Refused));

    assert_eq!(
        users.set_idle_logout(Level::Admin, IdleLogout::Minutes(0)),
        Err(PasswordError::IdleTime)
    );
    assert_eq!(
        users.set_idle_logout(Level::Admin, IdleLogout::Minutes(2000)),
        Err(PasswordError::IdleTime)
    );
    assert_eq!(
        users.set_idle_logout(Level::Viewer, IdleLogout::Never),
        Err(PasswordError::Viewer)
    );
    assert_eq!(
        IdleLogout::Minutes(5).duration(),
        Some(std::time::Duration::from_secs(300))
    );
    assert_eq!(IdleLogout::Never.duration(), None);
}
