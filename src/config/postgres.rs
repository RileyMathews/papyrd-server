use std::{
    env,
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
};

use percent_encoding::percent_decode_str;
use url::Url;

use super::ConfigError;

pub fn database_url() -> Result<Url, ConfigError> {
    let raw = env::var("DATABASE_URL").map_err(|_| ConfigError::MissingDatabaseUrl)?;
    let raw = Url::parse(&raw).map_err(|_| ConfigError::InvalidDatabaseUrl)?;
    if !matches!(raw.scheme(), "postgres" | "postgresql") {
        return Err(ConfigError::InvalidDatabaseUrl);
    }
    let mut url = raw.clone();
    let mut options = env::var("PGOPTIONS").unwrap_or_default();
    {
        let mut query = url.query_pairs_mut();
        query.clear();
        // The existing PostgreSQL defaults apply only where the URL leaves a value out.
        if raw.username().is_empty() {
            let user = env::var("PGUSER")
                .ok()
                .or_else(|| whoami::username().ok())
                .unwrap_or_else(|| "unknown".into());
            query.append_pair("user", &user);
        }
        if raw.host_str().is_none_or(str::is_empty)
            && let Ok(host) = env::var("PGHOSTADDR").or_else(|_| env::var("PGHOST"))
        {
            query.append_pair("host", &host);
        }
        for (variable, field, absent) in [
            ("PGPASSWORD", "password", raw.password().is_none()),
            ("PGPORT", "port", raw.port().is_none()),
            (
                "PGDATABASE",
                "dbname",
                raw.path().trim_start_matches('/').is_empty(),
            ),
            ("PGSSLMODE", "sslmode", true),
            ("PGSSLROOTCERT", "sslrootcert", true),
            ("PGSSLCERT", "sslcert", true),
            ("PGSSLKEY", "sslkey", true),
            ("PGAPPNAME", "application_name", true),
        ] {
            if absent && let Ok(value) = env::var(variable) {
                query.append_pair(field, &value);
            }
        }

        for (key, value) in raw.query_pairs() {
            let field = match key.as_ref() {
                "ssl-root-cert" | "ssl-ca" => "sslrootcert",
                "ssl-cert" => "sslcert",
                "ssl-key" => "sslkey",
                "hostaddr" => "host",
                "options" => {
                    options.push(' ');
                    options.push_str(&value);
                    continue;
                }
                key if let Some(name) = key
                    .strip_prefix("options[")
                    .and_then(|key| key.strip_suffix(']')) =>
                {
                    // PostgreSQL parses this startup setting as a command line.
                    options.push_str(" -c ");
                    for character in name
                        .chars()
                        .chain(std::iter::once('='))
                        .chain(value.chars())
                    {
                        if character.is_ascii_whitespace() || character == '\\' {
                            options.push('\\');
                        }
                        options.push(character);
                    }
                    continue;
                }
                _ => &key,
            };
            query.append_pair(field, &value);
        }
        if !options.is_empty() {
            query.append_pair("options", options.trim_start());
        }
    }

    let port = parameter(&url, "port")
        .or_else(|| url.port().map(|port| port.to_string()))
        .unwrap_or_else(|| "5432".into());
    let host = parameter(&url, "host").or_else(|| {
        url.host_str()
            .filter(|host| !host.is_empty())
            .map(|host| decode(host.trim_start_matches('[').trim_end_matches(']')))
    });
    if host.is_none()
        && let Some(socket) = ["/var/run/postgresql", "/private/tmp", "/tmp"]
            .into_iter()
            .find(|directory| {
                Path::new(directory)
                    .join(format!(".s.PGSQL.{port}"))
                    .exists()
            })
    {
        url.query_pairs_mut().append_pair("host", socket);
    }

    if url.password().is_none() && parameter(&url, "password").is_none() {
        let host = host.unwrap_or_else(|| "localhost".into());
        let database =
            parameter(&url, "dbname").unwrap_or_else(|| decode(url.path().trim_start_matches('/')));
        let username = parameter(&url, "user").unwrap_or_else(|| decode(url.username()));
        let matching = [
            host.as_str(),
            port.as_str(),
            database.as_str(),
            username.as_str(),
        ];
        let paths = env::var_os("PGPASSFILE")
            .map(PathBuf::from)
            .into_iter()
            .chain(default_passfile());
        for path in paths {
            if let Some(password) = passfile_password(&path, matching) {
                url.query_pairs_mut().append_pair("password", &password);
                break;
            }
        }
    }
    Ok(url)
}

fn parameter(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
        .last()
}

fn decode(value: &str) -> String {
    percent_decode_str(value).decode_utf8_lossy().into_owned()
}

fn default_passfile() -> Option<PathBuf> {
    #[cfg(windows)]
    return env::var_os("APPDATA").map(|path| PathBuf::from(path).join("postgresql/pgpass.conf"));
    #[cfg(not(windows))]
    env::home_dir().map(|home| home.join(".pgpass"))
}

fn passfile_password(path: &Path, matching: [&str; 4]) -> Option<String> {
    let file = File::open(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if file.metadata().ok()?.permissions().mode() & 0o77 != 0 {
            return None;
        }
    }
    BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .find_map(|line| {
            if line.starts_with('#') {
                return None;
            }
            let mut chars = line.chars();
            for expected in matching {
                let mut field = String::new();
                loop {
                    match chars.next()? {
                        ':' => break,
                        '\\' => field.push(chars.next()?),
                        character => field.push(character),
                    }
                }
                if field != "*" && field != expected {
                    return None;
                }
            }
            let mut password = String::new();
            while let Some(character) = chars.next() {
                if character == '\\' {
                    password.push(chars.next()?);
                } else {
                    password.push(character);
                }
            }
            Some(password)
        })
}
