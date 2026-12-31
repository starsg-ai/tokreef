//! Command line. Maintenance runs inside the same program so that its steps
//! always match the release being installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Command {
    Serve,
    Migrate,
    Doctor,
    InitMasterKey,
    RewrapEmployeeKeys,
    Help,
    Version,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Invocation {
    pub command: Command,
    pub config: Option<String>,
}

pub(super) const USAGE: &str = "Usage: tokreef [--config <path>] [command]

Commands:
  serve                  Start the gateway (default)
  migrate                Upgrade the database schema, then exit. Back up first
  doctor                 Check the database and employee keys without changing them
  init-master-key        Create the master key selected by TOKREEF_KEY_VERSION
  rewrap-employee-keys   Re-encrypt employee keys with the current master key

Options:
  --config <path>        Configuration file
  --help, --version";

pub(super) fn parse(args: impl IntoIterator<Item = String>) -> anyhow::Result<Invocation> {
    let mut args = args.into_iter();
    let mut command = None;
    let mut config = None;
    while let Some(arg) = args.next() {
        let selected = match arg.as_str() {
            "--config" => {
                let path = args.next().filter(|path| !path.is_empty());
                config = Some(path.ok_or_else(|| anyhow::anyhow!("--config requires a path"))?);
                continue;
            }
            "serve" => Command::Serve,
            "migrate" => Command::Migrate,
            "doctor" => Command::Doctor,
            "init-master-key" => Command::InitMasterKey,
            "rewrap-employee-keys" => Command::RewrapEmployeeKeys,
            "--help" | "-h" | "help" => Command::Help,
            "--version" | "-V" => Command::Version,
            "--upgrade-settlement" => {
                anyhow::bail!("--upgrade-settlement was replaced by the migrate command")
            }
            "--init-master-key" | "--rewrap-employee-keys" => {
                anyhow::bail!("{arg} is now a command. Use {}", arg.trim_start_matches('-'))
            }
            other => match other.strip_prefix("--config=").filter(|path| !path.is_empty()) {
                Some(path) => {
                    config = Some(path.to_owned());
                    continue;
                }
                None => anyhow::bail!("Unknown argument: {other}\n\n{USAGE}"),
            },
        };
        anyhow::ensure!(command.is_none(), "Choose only one command");
        command = Some(selected);
    }
    Ok(Invocation {
        command: command.unwrap_or(Command::Serve),
        config,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(line: &str) -> anyhow::Result<Invocation> {
        parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn commands_accept_config_on_either_side() {
        for line in [
            "--config a.toml migrate",
            "migrate --config a.toml",
            "migrate --config=a.toml",
        ] {
            let parsed = run(line).unwrap();
            assert_eq!(parsed.command, Command::Migrate);
            assert_eq!(parsed.config.as_deref(), Some("a.toml"));
        }
        assert_eq!(run("").unwrap().command, Command::Serve);
        assert_eq!(run("--config a.toml").unwrap().command, Command::Serve);
    }

    #[test]
    fn mistakes_never_start_the_gateway() {
        for line in ["migrat", "migrate doctor", "--config", "--config="] {
            assert!(run(line).is_err(), "{line}");
        }
        let renamed = run("--config a.toml --upgrade-settlement").unwrap_err();
        assert!(renamed.to_string().contains("migrate"));
        let renamed = run("--init-master-key").unwrap_err();
        assert!(renamed.to_string().ends_with("Use init-master-key"));
    }
}
