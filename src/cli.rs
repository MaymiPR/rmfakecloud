//! Command line user management: `setuser`, `listusers`.

use crate::config::Config;
use crate::storage::Storage;
use crate::user::{gen_password, User};
use std::sync::Arc;

pub const USAGE: &str = "Commands:
	setuser		create users / reset passwords
			-u username  -p password  -a (admin)  -s[=false] (sync15, default for new users)
	listusers	list available users
	s3push		copy everything the S3 mirror is missing to the bucket
	s3pull		restore the data directory from the S3 mirror (existing files are kept)
	health		exit 0 when the server on this machine answers (the image's health check)
";

#[derive(Debug, Default, PartialEq)]
struct SetUserArgs {
    username: String,
    password: String,
    admin: bool,
    sync15: Option<bool>,
}

fn parse_bool(v: &str) -> Option<bool> {
    match v {
        "1" | "t" | "T" | "true" | "TRUE" | "True" => Some(true),
        "0" | "f" | "F" | "false" | "FALSE" | "False" => Some(false),
        _ => None,
    }
}

/// Flag syntax of the Go version: `-u name`, `-u=name`, `--u name`, booleans as `-a` or `-a=false`.
fn parse_setuser(args: &[String]) -> Result<SetUserArgs, String> {
    let mut out = SetUserArgs::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].trim_start_matches('-');
        if arg.len() == args[i].len() {
            return Err(format!("unexpected argument {:?}", args[i]));
        }
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (arg, None),
        };
        let value = |i: &mut usize| -> Result<String, String> {
            match &inline {
                Some(v) => Ok(v.clone()),
                None => {
                    *i += 1;
                    args.get(*i).cloned().ok_or_else(|| format!("flag needs an argument: -{name}"))
                }
            }
        };
        match name {
            "u" => out.username = value(&mut i)?,
            "p" => out.password = value(&mut i)?,
            "a" => out.admin = inline.as_deref().map(|v| parse_bool(v).ok_or("invalid boolean for -a")).transpose()?.unwrap_or(true),
            "s" => out.sync15 = Some(inline.as_deref().map(|v| parse_bool(v).ok_or("invalid boolean for -s")).transpose()?.unwrap_or(true)),
            other => return Err(format!("flag provided but not defined: -{other}")),
        }
        i += 1;
    }
    Ok(out)
}

fn set_user(st: &Storage, args: &[String]) -> i32 {
    let a = match parse_setuser(args) {
        Ok(a) if !a.username.is_empty() => a,
        Ok(_) => {
            println!("{USAGE}");
            return 0;
        }
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return 2;
        }
    };
    let mut user = match st.get_user(&a.username) {
        Ok(mut u) => {
            if !a.password.is_empty() {
                if let Err(e) = u.set_password(&a.password) {
                    tracing::error!("{e}");
                    return 1;
                }
            }
            u
        }
        Err(_) => {
            let password = if a.password.is_empty() {
                let p = gen_password();
                tracing::info!("new password:{p}");
                p
            } else {
                a.password.clone()
            };
            match User::new(&a.username, &password) {
                Ok(u) if !u.id.is_empty() => u,
                Ok(_) => {
                    tracing::error!("invalid username");
                    return 1;
                }
                Err(e) => {
                    tracing::error!("{e}");
                    return 1;
                }
            }
        }
    };
    user.is_admin = a.admin;
    if let Some(s) = a.sync15 {
        user.sync15 = s;
    }
    user.updated_at = chrono::Utc::now().fixed_offset();
    match st.update_user(&user) {
        Ok(()) => {
            tracing::info!("Updated/created the user");
            0
        }
        Err(e) => {
            tracing::error!("{e}");
            1
        }
    }
}

/// Runs a cli command; returns the process exit code.
pub fn handle(cfg: &Arc<Config>, args: &[String]) -> i32 {
    let st = match Storage::new(cfg.clone()) {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("{e:#}");
            return 1;
        }
    };
    match args[0].as_str() {
        "setuser" => set_user(&st, &args[1..]),
        "listusers" => match st.get_users() {
            Ok(users) => {
                for u in users {
                    println!("{}{}", u.id, if u.is_admin { "\tadmin" } else { "" });
                }
                0
            }
            Err(e) => {
                tracing::error!("{e}");
                1
            }
        },
        cmd @ ("s3push" | "s3pull") => {
            let s3 = match crate::s3::S3Config::from_env().and_then(|c| c.ok_or_else(|| anyhow::anyhow!("RM_S3_ENDPOINT is not set"))).and_then(crate::s3::S3::new) {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!("{e}");
                    return 1;
                }
            };
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
            let result = rt.block_on(async {
                if cmd == "s3push" {
                    crate::s3::push_all(&s3, &cfg.data_dir).await.map(|(done, skipped)| format!("uploaded {done}, already there {skipped}"))
                } else {
                    crate::s3::pull_all(&s3, &cfg.data_dir).await.map(|(done, skipped)| format!("downloaded {done}, already there {skipped}"))
                }
            });
            match result {
                Ok(msg) => {
                    println!("{msg}");
                    0
                }
                Err(e) => {
                    tracing::error!("{e}");
                    1
                }
            }
        }
        other => {
            tracing::warn!("unknown command: {other}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn flag_forms() {
        assert_eq!(parse_setuser(&args("-u bob -p pw -a")).unwrap(), SetUserArgs { username: "bob".into(), password: "pw".into(), admin: true, sync15: None });
        assert_eq!(parse_setuser(&args("--u=bob -s=false")).unwrap(), SetUserArgs { username: "bob".into(), sync15: Some(false), ..Default::default() });
        assert_eq!(parse_setuser(&args("-u bob -s")).unwrap().sync15, Some(true));
        assert!(parse_setuser(&args("-u")).is_err());
        assert!(parse_setuser(&args("-x 1")).is_err());
        assert!(parse_setuser(&args("bob")).is_err());
    }

    #[test]
    fn creates_and_updates() {
        let (_d, st) = crate::storage::testutil::storage();
        assert_eq!(set_user(&st, &args("-u carol -p one")), 0);
        let u = st.get_user("carol").unwrap();
        assert!(u.sync15 && !u.is_admin && u.check_password("one").unwrap());
        assert_eq!(set_user(&st, &args("-u carol -a -s=false")), 0);
        let u = st.get_user("carol").unwrap();
        assert!(!u.sync15 && u.is_admin && u.check_password("one").unwrap(), "password kept when -p is absent");
    }
}
